//! A fila de mensagens das campanhas. O app prepara e agenda. Quem envia é a pessoa, ou o app, quando ela liga o envio automático.
//! Só o envio confirmado conta no dia, entra no histórico e marca o retorno.

use anyhow::{Context, Result, bail};
use chrono::{Datelike, Days, Local, NaiveDate, TimeZone, Weekday};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::escrita::{Citado, Escrita};
use super::eventos::anotar;
use super::negocios::{self, Novo};
use super::nota::Motivo;
use super::{agora, bloqueios, campanhas, empresas, exigir, listar, texto};
use crate::fontes::na_consulta;

/// O que cada mensagem pode usar entre chaves.
pub(super) const VARIAVEIS: [&str; 5] = ["empresa", "pessoa", "cidade", "atividade", "negocio"];

/// O telefone com mais chance de ter WhatsApp: confirmado, depois celular, depois fixo. Usa `e.id`.
pub const MELHOR_CANAL: &str = "SELECT id FROM canais_contato WHERE empresa_id = e.id AND tipo = 'telefone' AND estado <> 'semWhatsapp'
    ORDER BY estado = 'confirmado' DESC, length(valor) = 13 DESC, id LIMIT 1";

/// Quantas outras empresas têm o telefone `k.valor`, escrito com ou sem o nono dígito, como em `texto::formas`. Usa `k`.
pub const OUTRAS: &str = "SELECT count(DISTINCT o.empresa_id) - 1 FROM canais_contato o WHERE o.tipo = 'telefone' AND o.valor IN (k.valor,
    CASE WHEN k.valor GLOB '55[0-9][0-9]9[6-9]*' AND length(k.valor) = 13 THEN substr(k.valor, 1, 4) || substr(k.valor, 6)
         WHEN k.valor GLOB '55[0-9][0-9][6-9]*' AND length(k.valor) = 12 THEN substr(k.valor, 1, 4) || '9' || substr(k.valor, 5) END)";

/// O Windows e os navegadores cortam endereços maiores que isto, e a mensagem abriria pela metade.
const ENDERECO: usize = 2000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub empresa_id: i64,
    pub empresa: String,
    pub cidade: Option<String>,
    pub atividade: Option<String>,
    pub campanha: String,
    pub passo: i64,
    pub passos: i64,
    pub texto: String,
    pub telefone: Option<String>,
    /// Outras empresas com o mesmo telefone.
    pub outras: i64,
    /// Já foi aberto no WhatsApp e espera a pessoa dizer se enviou.
    pub aberto: bool,
    pub dia: String,
    pub nota: Option<i64>,
    pub motivos: Vec<Motivo>,
    pub origem: Origem,
    /// Em que a IA se baseou.
    pub fatos: Vec<Citado>,
    /// A pessoa leu e deixou o app enviar.
    pub aprovada: bool,
    /// Só com `aberto`: "enviando", ou "duvida" quando o app não sabe se saiu.
    pub saida: Option<String>,
    /// Por que o app não envia esta sozinho.
    pub impedimento: Option<Impedimento>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Impedimento {
    pub texto: String,
    /// A pessoa pode aprovar mesmo assim.
    pub aprovavel: bool,
}

fn impedimento(i: &Item) -> Option<Impedimento> {
    let nao = |texto: String| Some(Impedimento { texto, aprovavel: false });
    if i.telefone.is_none() {
        return nao("Sem telefone para o WhatsApp".into());
    }
    if i.texto.trim().is_empty() {
        return nao("A mensagem está vazia".into());
    }
    if let Some(falta) = chaves(&i.texto).next() {
        return nao(format!("Falta trocar {{{falta}}}"));
    }
    (i.outras > 0).then(|| Impedimento { texto: "O telefone também é de outra empresa".into(), aprovavel: true })
}

/// De onde veio o texto. "Ia" continua valendo depois de um ajuste da pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Origem {
    Campanha,
    Pessoa,
    Ia,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fila {
    pub limite: u32,
    pub enviadas: u32,
    /// Prontas para hoje, contando as que passam do limite.
    pub prontas: u32,
    pub itens: Vec<Item>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NaCampanha {
    pub id: i64,
    pub empresa_id: i64,
    pub empresa: String,
    pub passo: i64,
    pub estado: String,
    pub motivo: Option<String>,
    pub dia: String,
    pub enviado_em: Option<String>,
    pub respondeu: bool,
    /// O que só a pessoa resolve: "confirmar" se a mensagem saiu, ou "semNumero" para tentar.
    pub pendencia: Option<String>,
}

pub fn motivos(json: Option<String>) -> Vec<Motivo> {
    json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

// ---------------------------------------------------------------- texto

fn chaves(texto: &str) -> impl Iterator<Item = &str> {
    texto.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(nome, _)| nome))
}

/// O primeiro `{nome}` que não é uma das variáveis.
pub fn desconhecido(texto: &str) -> Option<&str> {
    chaves(texto).find(|n| !VARIAVEIS.contains(n))
}

/// "MARIA SOUZA" vira "Maria".
pub(super) fn primeiro_nome(nome: &str) -> String {
    let p = nome.split_whitespace().next().unwrap_or_default();
    let mut letras = p.chars();
    letras.next().map(|i| i.to_uppercase().chain(letras.flat_map(char::to_lowercase)).collect()).unwrap_or_default()
}

/// "Clínica Exemplo - Saúde e Estética" vira "Clínica Exemplo": o Google junta ao nome o bairro e as especialidades.
pub(super) fn nome_curto(nome: &str) -> &str {
    let curto = ["|", "- ", " – ", " — "].iter().filter_map(|s| nome.find(s)).min().map_or(nome, |i| nome[..i].trim());
    if curto.chars().count() < 3 { nome } else { curto }
}

/// O que não se sabe continua entre chaves: a pessoa completa ou retira, e o app não abre a mensagem assim.
pub(super) fn preencher(c: &Connection, modelo: &str, empresa: i64, negocio: &str) -> Result<String> {
    let d = empresas::dados(c, empresa)?;
    let pessoa: Option<String> = c
        .prepare_cached("SELECT nome FROM contatos WHERE empresa_id = ?1 ORDER BY id LIMIT 1")?
        .query_row([empresa], |l| l.get(0))
        .optional()?;
    let pessoa = pessoa.map(|p| primeiro_nome(&p)).unwrap_or_default();
    let mut saida = String::new();
    let mut resto = modelo;
    // Numa passada só: um nome de empresa com chaves não vira variável.
    while let Some((antes, depois)) = resto.split_once('{') {
        saida.push_str(antes);
        let achado = depois.split_once('}').and_then(|(nome, fim)| {
            let valor = match nome {
                "empresa" => nome_curto(&d.nome),
                "pessoa" => pessoa.as_str(),
                "cidade" => &d.cidade,
                "atividade" => &d.atividade,
                "negocio" => negocio,
                _ => return None,
            };
            (!valor.is_empty()).then_some((valor, fim))
        });
        match achado {
            Some((valor, fim)) => {
                saida.push_str(valor);
                resto = fim;
            }
            None => {
                saida.push('{');
                resto = depois;
            }
        }
    }
    Ok(saida + resto)
}

// ---------------------------------------------------------------- o dia

pub(super) fn inicio_do_dia(hoje: NaiveDate) -> Result<String> {
    let inicio = Local.from_local_datetime(&hoje.and_hms_opt(0, 0, 0).context("data inválida")?).earliest().context("data inválida")?;
    Ok(inicio.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub(super) fn enviadas(c: &Connection, hoje: NaiveDate) -> Result<u32> {
    let inicio = inicio_do_dia(hoje)?;
    Ok(c.prepare_cached("SELECT count(*) FROM fila WHERE estado = 'enviado' AND enviado_em >= ?1")?.query_row([inicio], |l| l.get(0))?)
}

/// Para escolher e aprovar, sem o limite do dia nem o da tela.
pub(super) const TODAS: u32 = u32::MAX;
const NA_TELA: i64 = 200;

/// As abertas e sem resposta primeiro, depois os retornos e por fim as abordagens novas, da maior nota para a menor.
pub fn do_dia(c: &Connection, hoje: NaiveDate, limite: u32, negocio: &str) -> Result<Fila> {
    const ONDE: &str = "(f.estado = 'aberto' OR f.estado = 'rascunho' AND p.pausada = 0 AND f.dia <= ?1)";
    let enviadas = enviadas(c, hoje)?;
    let dia = hoje.to_string();
    let prontas = c
        .prepare_cached(&format!("SELECT count(*) FROM fila f JOIN campanhas p ON p.id = f.campanha_id WHERE {ONDE}"))?
        .query_row([&dia], |l| l.get(0))?;
    let mut itens = listar(
        c,
        &format!(
            "SELECT f.id, e.id, e.nome, e.cidade, e.atividade, p.nome, f.passo, (SELECT count(*) FROM passos WHERE campanha_id = p.id),
                f.texto, s.texto, (SELECT valor FROM canais_contato WHERE id = coalesce(f.canal_id, ({MELHOR_CANAL}))),
                f.estado = 'aberto', f.dia, a.nota, a.motivos,
                coalesce((SELECT ({OUTRAS}) FROM canais_contato k WHERE k.id = coalesce(f.canal_id, ({MELHOR_CANAL}))), 0), f.ia, f.aprovada_em IS NOT NULL, f.saida
             FROM fila f JOIN campanhas p ON p.id = f.campanha_id JOIN empresas e ON e.id = f.empresa_id
             LEFT JOIN passos s ON s.campanha_id = p.id AND s.ordem = f.passo
             LEFT JOIN achados a ON a.id = (SELECT id FROM achados WHERE empresa_id = e.id ORDER BY nota DESC, id LIMIT 1)
             WHERE {ONDE}
             ORDER BY f.estado = 'aberto' DESC, f.passo > 1 DESC, CASE WHEN f.passo > 1 THEN f.dia END, a.nota DESC, f.id LIMIT ?2"
        ),
        params![dia, if limite == TODAS { -1 } else { NA_TELA }],
        |l| {
            let escrito: Option<String> = l.get(8)?;
            let modelo: Option<String> = l.get(9)?;
            let ia: Option<String> = l.get(16)?;
            let item = Item {
                id: l.get(0)?,
                empresa_id: l.get(1)?,
                empresa: l.get(2)?,
                cidade: l.get(3)?,
                atividade: l.get(4)?,
                campanha: l.get(5)?,
                passo: l.get(6)?,
                passos: l.get(7)?,
                texto: escrito.clone().unwrap_or_else(|| modelo.unwrap_or_default()),
                telefone: l.get(10)?,
                aberto: l.get(11)?,
                dia: l.get(12)?,
                nota: l.get(13)?,
                motivos: motivos(l.get(14)?),
                outras: l.get(15)?,
                origem: match (&escrito, &ia) {
                    (None, _) => Origem::Campanha,
                    (_, None) => Origem::Pessoa,
                    _ => Origem::Ia,
                },
                fatos: ia.and_then(|j| serde_json::from_str::<Escrita>(&j).ok()).map(|e| e.fatos).unwrap_or_default(),
                aprovada: l.get(17)?,
                saida: l.get(18)?,
                impedimento: None,
            };
            Ok((item, escrito.is_none()))
        },
    )?;
    let abertos = itens.iter().filter(|(i, _)| i.aberto).count();
    itens.truncate(abertos.max(limite.saturating_sub(enviadas) as usize));
    let itens = itens
        .into_iter()
        .map(|(mut i, do_modelo)| {
            if do_modelo {
                i.texto = preencher(c, &i.texto, i.empresa_id, negocio)?;
            }
            i.impedimento = impedimento(&i);
            Ok(i)
        })
        .collect::<Result<_>>()?;
    Ok(Fila { limite, enviadas, prontas, itens })
}

pub fn da_campanha(c: &Connection, campanha: i64) -> Result<Vec<NaCampanha>> {
    listar(
        c,
        &format!("SELECT f.id, e.id, e.nome, f.passo, f.estado, f.motivo, f.dia, f.enviado_em,
            EXISTS (SELECT 1 FROM eventos v JOIN fila x ON x.empresa_id = v.empresa_id AND x.campanha_id = f.campanha_id
                WHERE v.empresa_id = e.id AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND x.estado = 'enviado' AND v.em >= x.enviado_em),
            CASE WHEN f.estado = 'aberto' AND f.saida IS NOT 'enviando' THEN 'confirmar'
                WHEN (f.estado = 'rascunho' OR f.estado = 'cancelado' AND f.motivo = '{SEM_WHATSAPP}') AND e.bloqueada_em IS NULL AND ({MELHOR_CANAL}) IS NULL THEN 'semNumero' END
         FROM fila f JOIN empresas e ON e.id = f.empresa_id
         WHERE f.campanha_id = ?1 AND f.passo = (SELECT max(passo) FROM fila WHERE campanha_id = ?1 AND empresa_id = e.id)
         ORDER BY f.estado NOT IN ('rascunho', 'aberto'), f.dia, e.nome_normal, f.id"),
        [campanha],
        |l| {
            Ok(NaCampanha {
                id: l.get(0)?,
                empresa_id: l.get(1)?,
                empresa: l.get(2)?,
                passo: l.get(3)?,
                estado: l.get(4)?,
                motivo: l.get(5)?,
                dia: l.get(6)?,
                enviado_em: l.get(7)?,
                respondeu: l.get(8)?,
                pendencia: l.get(9)?,
            })
        },
    )
}

/// Uma campanha que ainda vai mandar mensagem a esta empresa.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Esperando {
    /// O da mensagem na fila.
    pub id: i64,
    pub campanha: String,
    pub passo: i64,
    pub passos: i64,
    pub dia: String,
    pub pausada: bool,
    /// Já foi aberta no WhatsApp e falta dizer se saiu.
    pub aberta: bool,
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Esperando>> {
    listar(
        c,
        "SELECT f.id, k.nome, f.passo, (SELECT count(*) FROM passos WHERE campanha_id = k.id), f.dia, k.pausada, f.estado = 'aberto'
         FROM fila f JOIN campanhas k ON k.id = f.campanha_id
         WHERE f.empresa_id = ?1 AND f.estado IN ('rascunho', 'aberto') ORDER BY f.dia, f.id",
        [empresa],
        |l| {
            Ok(Esperando { id: l.get(0)?, campanha: l.get(1)?, passo: l.get(2)?, passos: l.get(3)?, dia: l.get(4)?, pausada: l.get(5)?, aberta: l.get(6)? })
        },
    )
}

// ---------------------------------------------------------------- ações

struct Linha {
    campanha: i64,
    empresa: i64,
    passo: i64,
    estado: String,
    texto: Option<String>,
    canal: Option<i64>,
    aberto_em: Option<String>,
    enviado_em: Option<String>,
    evento: Option<i64>,
    negocio: Option<i64>,
    etapa_anterior: Option<i64>,
    saida: Option<String>,
}

fn abrir_linha(c: &Connection, id: i64, estados: &[&str]) -> Result<Linha> {
    let l = c
        .query_row(
            "SELECT campanha_id, empresa_id, passo, estado, texto, canal_id, aberto_em, enviado_em, evento_id, negocio_id, etapa_anterior, saida
             FROM fila WHERE id = ?1",
            [id],
            |l| {
                Ok(Linha {
                    campanha: l.get(0)?,
                    empresa: l.get(1)?,
                    passo: l.get(2)?,
                    estado: l.get(3)?,
                    texto: l.get(4)?,
                    canal: l.get(5)?,
                    aberto_em: l.get(6)?,
                    enviado_em: l.get(7)?,
                    evento: l.get(8)?,
                    negocio: l.get(9)?,
                    etapa_anterior: l.get(10)?,
                    saida: l.get(11)?,
                })
            },
        )
        .optional()?
        .context("essa mensagem saiu da fila. Atualize a tela")?;
    if !estados.contains(&l.estado.as_str()) {
        bail!("essa mensagem mudou de situação. Atualize a tela");
    }
    Ok(l)
}

pub const RESPONDEU: &str = "respondeu";
const SEM_WHATSAPP: &str = "sem WhatsApp";
const PENDENTE: &[&str] = &["rascunho", "aberto"];

/// Guarda o texto que a pessoa ajustou, antes de abrir. Vazio, volta ao texto da campanha. A aprovação valia para o texto anterior.
pub fn escrever(c: &Connection, id: i64, escrito: &str) -> Result<()> {
    abrir_linha(c, id, PENDENTE)?;
    c.execute("UPDATE fila SET texto = ?2, ia = iif(?2 IS NULL, NULL, ia), aprovada_em = iif(texto IS ?2, aprovada_em, NULL) WHERE id = ?1", params![id, texto::limpo(escrito)])?;
    Ok(())
}

/// O endereço que abre a conversa com o texto pronto.
pub(super) fn conversa_com(fone: &str, escrito: &str) -> Result<String> {
    let endereco = format!("https://wa.me/{fone}?text={}", na_consulta(escrito));
    if endereco.len() > ENDERECO {
        bail!("a mensagem está longa demais para abrir pronta. Deixe com menos de 1.000 letras");
    }
    Ok(endereco)
}

/// Devolve o endereço que abre a conversa com o texto pronto. Nada é enviado.
pub fn abrir(c: &Connection, id: i64, escrito: &str, hoje: NaiveDate, limite: u32) -> Result<String> {
    let l = abrir_linha(c, id, PENDENTE)?;
    let (_, fone, escrito) = preparar(c, id, l, escrito, hoje, limite, None)?;
    conversa_com(&fone, &escrito)
}

/// Marca que o app vai enviar esta. Fica gravado antes: se o app fechar no meio, ele não envia de novo.
/// Devolve a empresa, o telefone e o texto.
pub fn mandar(c: &Connection, id: i64, escrito: &str, hoje: NaiveDate, limite: u32) -> Result<(i64, String, String)> {
    let l = abrir_linha(c, id, &["rascunho"])?;
    preparar(c, id, l, escrito, hoje, limite, Some("enviando"))
}

fn preparar(c: &Connection, id: i64, l: Linha, escrito: &str, hoje: NaiveDate, limite: u32, saida: Option<&str>) -> Result<(i64, String, String)> {
    bloqueios::conferir_empresa(c, l.empresa)?;
    if l.estado == "rascunho" && enviadas(c, hoje)? >= limite {
        bail!("você já chegou ao limite de {limite} mensagens de hoje. Dá para mudar o limite em Configurações");
    }
    let escrito = texto::limpo(escrito).context("escreva a mensagem")?;
    if let Some(falta) = chaves(&escrito).next() {
        bail!("falta trocar {{{falta}}} na mensagem");
    }
    let (canal, fone): (i64, String) = c
        .query_row(
            &format!("SELECT k.id, k.valor FROM empresas e JOIN canais_contato k ON k.id = coalesce(?2, ({MELHOR_CANAL})) WHERE e.id = ?1"),
            params![l.empresa, l.canal],
            |l| Ok((l.get(0)?, l.get(1)?)),
        )
        .optional()?
        .context("essa empresa não tem telefone para o WhatsApp")?;
    if saida.is_none() {
        conversa_com(&fone, &escrito)?;
    }
    c.execute("UPDATE fila SET estado = 'aberto', texto = ?2, canal_id = ?3, aberto_em = ?4, saida = ?5 WHERE id = ?1", params![id, escrito, canal, agora(), saida])?;
    Ok((l.empresa, fone, escrito))
}

/// Volta para a fila: esta não chegou a sair. Se a empresa escreveu nesse meio-tempo, não volta: a conversa já começou.
pub fn nao_saiu(c: &Connection, id: i64) -> Result<()> {
    abrir_linha(c, id, &["aberto"])?;
    c.execute("UPDATE fila SET estado = iif(motivo IS ?2, 'cancelado', 'rascunho'), aberto_em = NULL, saida = NULL WHERE id = ?1", params![id, RESPONDEU])?;
    Ok(())
}

pub fn em_duvida(c: &Connection, id: i64) -> Result<()> {
    c.execute("UPDATE fila SET saida = 'duvida' WHERE id = ?1 AND estado = 'aberto'", [id])?;
    Ok(())
}

/// O app fechou enquanto enviava. A pessoa confere no WhatsApp.
pub fn conferir_interrompidas(c: &Connection) -> Result<()> {
    c.execute("UPDATE fila SET saida = 'duvida' WHERE saida = 'enviando' AND estado = 'aberto'", [])?;
    Ok(())
}

/// Aprova ou volta atrás. O texto fica guardado: sai o que a pessoa leu, mesmo que a campanha mude. Devolve quantas mudaram.
pub fn aprovar(c: &Connection, ids: &[i64], sim: bool, hoje: NaiveDate, negocio: &str) -> Result<u32> {
    if !sim {
        let mut n = 0;
        for id in ids {
            n += c.execute("UPDATE fila SET aprovada_em = NULL WHERE id = ?1 AND estado = 'rascunho' AND aprovada_em IS NOT NULL", [id])? as u32;
        }
        return Ok(n);
    }
    let mut n = 0;
    for i in do_dia(c, hoje, TODAS, negocio)?.itens.iter().filter(|i| !i.aberto && ids.contains(&i.id)) {
        match &i.impedimento {
            // Uma só: a pessoa precisa saber por quê.
            Some(m) if ids.len() == 1 && !m.aprovavel => bail!("{}", m.texto),
            Some(_) if ids.len() > 1 => {}
            _ => n += c.execute("UPDATE fila SET aprovada_em = ?2, texto = ?3 WHERE id = ?1", params![i.id, agora(), i.texto])? as u32,
        }
    }
    Ok(n)
}

/// Os nacionais. Os do estado, os da cidade e o Carnaval não entram.
pub(super) fn feriado(dia: NaiveDate) -> bool {
    const FIXOS: [(u32, u32); 9] = [(1, 1), (21, 4), (1, 5), (7, 9), (12, 10), (2, 11), (15, 11), (20, 11), (25, 12)];
    FIXOS.contains(&(dia.day(), dia.month())) || dia + Days::new(2) == pascoa(dia.year())
}

/// O domingo de Páscoa, pelo cálculo de Meeus.
fn pascoa(ano: i32) -> NaiveDate {
    let (a, b, c) = (ano % 19, ano / 100, ano % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(ano, (n / 31) as u32, (n % 31 + 1) as u32).unwrap_or_default()
}

/// Fim de semana e feriado passam para o próximo dia de trabalho.
pub(super) fn dia_util(mut dia: NaiveDate) -> NaiveDate {
    while matches!(dia.weekday(), Weekday::Sat | Weekday::Sun) || feriado(dia) {
        dia = dia + Days::new(1);
    }
    dia
}

pub fn enviei(c: &Connection, id: i64, hoje: NaiveDate) -> Result<()> {
    let l = abrir_linha(c, id, &["aberto"])?;
    let escrito = l.texto.context("a mensagem está vazia")?;
    // Se já responderam enquanto a pessoa voltava ao app, o retorno nasce cancelado. Volta se a resposta era automática.
    let respondeu: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemRecebida' AND automatica = 0 AND em >= ?2)
            OR EXISTS (SELECT 1 FROM fila WHERE id = ?3 AND motivo = ?4)",
        params![l.empresa, l.aberto_em, id, RESPONDEU],
        |l| l.get(0),
    )?;
    // A confirmação pode vir bem depois do envio. Com a hora dela, a pergunta que o cliente já fez pareceria respondida.
    let quando = l.aberto_em.filter(|_| respondeu || l.saida.as_deref() == Some("duvida")).unwrap_or_else(agora);
    anotar(c, l.empresa, None, "mensagemEnviada", &escrito)?;
    let evento = c.last_insert_rowid();
    c.execute("UPDATE eventos SET em = ?2, canal_id = ?3 WHERE id = ?1", params![evento, quando, l.canal])?;
    c.execute("UPDATE canais_contato SET estado = 'confirmado' WHERE id = ?1 AND estado = 'provavel'", [l.canal])?;
    let (negocio, anterior) = andar_no_funil(c, l.empresa)?;
    c.execute(
        "UPDATE fila SET estado = 'enviado', enviado_em = ?2, evento_id = ?3, negocio_id = ?4, etapa_anterior = ?5, saida = NULL, motivo = NULL WHERE id = ?1",
        params![id, quando, evento, negocio, anterior],
    )?;
    if let Some(proximo) = campanhas::passos(c, l.campanha)?.get(l.passo as usize) {
        c.execute(
            "INSERT INTO fila (campanha_id, empresa_id, passo, dia, estado, motivo) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT DO UPDATE SET estado = excluded.estado, motivo = excluded.motivo, dia = excluded.dia WHERE estado = 'cancelado'",
            params![
                l.campanha,
                l.empresa,
                l.passo + 1,
                dia_util(hoje + Days::new(proximo.dias.into())).to_string(),
                if respondeu { "cancelado" } else { "rascunho" },
                respondeu.then_some(RESPONDEU),
            ],
        )?;
    }
    if respondeu {
        negocios::conversando(c, l.empresa)?;
    }
    Ok(())
}

/// Quem está na primeira etapa passa para a segunda; quem não tem negócio ganha um. O resto fica onde está.
fn andar_no_funil(c: &Connection, empresa: i64) -> Result<(Option<i64>, Option<i64>)> {
    let etapas = negocios::etapas(c)?;
    let (primeira, segunda) = match &etapas[..] {
        [a, b, ..] => (a.id, b.id),
        _ => return Ok((None, None)),
    };
    let todos = negocios::da_empresa(c, empresa)?;
    if todos.is_empty() {
        let novo = Novo { empresa_id: empresa, titulo: String::new(), valor_centavos: None, etapa_id: Some(segunda) };
        return Ok((Some(negocios::salvar(c, None, &novo)?), None));
    }
    match todos.iter().find(|n| n.situacao == "aberto" && n.etapa_id == primeira) {
        Some(n) => {
            negocios::mover(c, n.id, segunda)?;
            Ok((Some(n.id), Some(primeira)))
        }
        None => Ok((None, None)),
    }
}

/// Verdadeiro se a empresa tem outro telefone para tentar. Ele pode ser de outra pessoa: a mensagem precisa de aprovação de novo.
pub fn sem_whatsapp(c: &Connection, id: i64) -> Result<bool> {
    let l = abrir_linha(c, id, PENDENTE)?;
    let melhor = |c: &Connection| -> Result<Option<i64>> {
        Ok(c.query_row(&format!("SELECT ({MELHOR_CANAL}) FROM empresas e WHERE e.id = ?1"), [l.empresa], |l| l.get(0))?)
    };
    let canal = match l.canal {
        Some(k) => Some(k),
        None => melhor(c)?,
    };
    c.execute("UPDATE canais_contato SET estado = 'semWhatsapp' WHERE id = ?1", [canal])?;
    let outro = melhor(c)?.is_some();
    c.execute(
        "UPDATE fila SET canal_id = ?4, aberto_em = NULL, saida = NULL, aprovada_em = NULL, estado = iif(?2 AND motivo IS NOT ?5, 'rascunho', 'cancelado'),
            motivo = iif(motivo IS ?5, motivo, ?3) WHERE id = ?1",
        params![id, outro, (!outro).then_some(SEM_WHATSAPP), canal.filter(|_| !outro), RESPONDEU],
    )?;
    Ok(outro)
}

/// Saiu, mas a linha mudou enquanto ia: a empresa foi bloqueada, tirada da campanha ou o negócio fechou. Sem isto, ela voltaria para a fila.
pub fn saiu_depois_de_tirada(c: &Connection, id: i64, evento: i64) -> Result<()> {
    c.execute(
        "UPDATE fila SET estado = 'enviado', enviado_em = ?2, evento_id = ?3, saida = NULL, motivo = NULL WHERE id = ?1 AND estado <> 'enviado'",
        params![id, agora(), evento],
    )?;
    Ok(())
}

/// O telefone que a pessoa viu ao aprovar mudou: ela aprova de novo.
pub fn mudou_o_telefone(c: &Connection, empresa: i64) -> Result<()> {
    c.prepare_cached("UPDATE fila SET aprovada_em = NULL WHERE empresa_id = ?1 AND estado = 'rascunho'")?.execute([empresa])?;
    Ok(())
}

/// O telefone que receberia a mensagem agora.
pub fn destino(c: &Connection, empresa: i64) -> Result<Option<String>> {
    let sql = format!("SELECT (SELECT valor FROM canais_contato WHERE id = ({MELHOR_CANAL})) FROM empresas e WHERE e.id = ?1");
    Ok(c.prepare_cached(&sql)?.query_row([empresa], |l| l.get(0)).optional()?.flatten())
}

/// Tira a empresa desta campanha.
pub fn pular(c: &Connection, id: i64) -> Result<()> {
    abrir_linha(c, id, PENDENTE)?;
    c.execute("UPDATE fila SET estado = 'pulado', saida = NULL WHERE id = ?1", [id])?;
    Ok(())
}

/// Se a empresa escreveu com a mensagem aberta, não há o que adiar: a conversa já começou.
pub fn adiar(c: &Connection, id: i64, hoje: NaiveDate) -> Result<()> {
    abrir_linha(c, id, PENDENTE)?;
    c.execute(
        "UPDATE fila SET estado = iif(motivo IS ?3, 'cancelado', 'rascunho'), aberto_em = NULL, saida = NULL, dia = ?2 WHERE id = ?1",
        params![id, dia_util(hoje + Days::new(1)).to_string(), RESPONDEU],
    )?;
    Ok(())
}

/// Volta atrás num "Enviei", "Pular" ou "Não tem WhatsApp" marcado por engano.
pub fn desfazer(c: &Connection, id: i64) -> Result<()> {
    let l = abrir_linha(c, id, &["enviado", "pulado", "cancelado"])?;
    bloqueios::conferir_empresa(c, l.empresa)?;
    if c.query_row("SELECT apagada_em IS NOT NULL FROM campanhas WHERE id = ?1", [l.campanha], |l| l.get(0))? {
        bail!("essa campanha foi apagada");
    }
    if l.estado != "enviado" && c.query_row(&format!("SELECT {JA_RESPONDEU} FROM fila WHERE id = ?1"), [id], |l| l.get(0))? {
        bail!("essa empresa já respondeu, e a mensagem não volta para a fila");
    }
    if l.estado == "cancelado" {
        let n = c.execute("UPDATE fila SET estado = 'rascunho', motivo = NULL WHERE id = ?1 AND motivo = ?2", params![id, SEM_WHATSAPP])?;
        exigir(n, "essa mensagem na fila")?;
        c.execute("UPDATE canais_contato SET estado = 'provavel' WHERE id = ?1", [l.canal])?;
        return Ok(());
    }
    if l.estado == "pulado" {
        c.execute("UPDATE fila SET estado = 'rascunho', aberto_em = NULL, motivo = NULL, aprovada_em = NULL WHERE id = ?1", [id])?;
        return Ok(());
    }
    let seguiu: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM fila WHERE campanha_id = ?1 AND empresa_id = ?2 AND passo > ?3 AND estado IN ('aberto', 'enviado'))",
        params![l.campanha, l.empresa, l.passo],
        |l| l.get(0),
    )?;
    if seguiu {
        bail!("já houve outra mensagem depois dessa");
    }
    c.execute("DELETE FROM fila WHERE campanha_id = ?1 AND empresa_id = ?2 AND passo > ?3", params![l.campanha, l.empresa, l.passo])?;
    c.execute("DELETE FROM eventos WHERE id = ?1", [l.evento])?;
    if let Some(n) = l.negocio {
        // Só se o negócio não mudou de novo depois do envio.
        let segunda = negocios::etapas(c)?.get(1).map(|e| e.id);
        let igual: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM negocios WHERE id = ?1 AND situacao = 'aberto' AND etapa_id = ?2)",
            params![n, segunda],
            |l| l.get(0),
        )?;
        if igual {
            c.execute("DELETE FROM eventos WHERE negocio_id = ?1 AND tipo IN ('negocio', 'etapa') AND em >= ?2", params![n, l.enviado_em])?;
            match l.etapa_anterior {
                Some(etapa) => c.execute("UPDATE negocios SET etapa_id = ?2 WHERE id = ?1", [n, etapa])?,
                None => c.execute("DELETE FROM negocios WHERE id = ?1", [n])?,
            };
        }
    }
    let n = c.execute(
        "UPDATE fila SET estado = 'aberto', enviado_em = NULL, evento_id = NULL, negocio_id = NULL, etapa_anterior = NULL WHERE id = ?1",
        [id],
    )?;
    exigir(n, "a mensagem")
}

/// `abertas`: também as que já foram abertas no WhatsApp e ainda esperam a confirmação.
pub fn cancelar(c: &Connection, empresa: i64, motivo: &str, abertas: bool) -> Result<()> {
    c.execute(
        "UPDATE fila SET estado = 'cancelado', motivo = ?2 WHERE empresa_id = ?1 AND (estado = 'rascunho' OR ?3 AND estado = 'aberto')",
        params![empresa, motivo, abertas],
    )?;
    Ok(())
}

/// Alguém respondeu de verdade: os retornos param e o negócio vai para "Conversando".
pub fn respondeu(c: &Connection, empresa: i64) -> Result<()> {
    cancelar(c, empresa, RESPONDEU, false)?;
    // A que está aberta pode já ter saído. Se não saiu, também não sai mais.
    c.execute("UPDATE fila SET aprovada_em = NULL, motivo = ?2 WHERE empresa_id = ?1 AND estado = 'aberto'", params![empresa, RESPONDEU])?;
    negocios::conversando(c, empresa)
}

/// Alguém respondeu de verdade depois do último envio desta campanha. Sem nenhum envio, vale desde que a campanha existe. Usa `fila`.
const JA_RESPONDEU: &str = "EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = fila.empresa_id AND v.tipo = 'mensagemRecebida' AND v.automatica = 0
    AND v.em >= coalesce((SELECT max(enviado_em) FROM fila x WHERE x.campanha_id = fila.campanha_id AND x.empresa_id = fila.empresa_id),
        (SELECT criada_em FROM campanhas WHERE id = fila.campanha_id)))";

/// Volta a valer a última mensagem que `motivo` cancelou, se ninguém respondeu de verdade depois do último envio. A pessoa aprova de novo.
pub fn devolver(c: &Connection, empresa: i64, motivo: &str) -> Result<()> {
    c.execute(
        &format!("UPDATE fila SET motivo = NULL, aprovada_em = NULL, estado = iif(aberto_em IS NULL, 'rascunho', 'aberto'), saida = iif(saida IS NULL, NULL, 'duvida')
         WHERE id = (SELECT max(id) FROM fila WHERE empresa_id = ?1 AND estado = 'cancelado' AND motivo = ?2)
            AND NOT EXISTS (SELECT 1 FROM campanhas WHERE id = fila.campanha_id AND apagada_em IS NOT NULL)
            AND NOT {JA_RESPONDEU}
            AND NOT EXISTS (SELECT 1 FROM fila x WHERE x.empresa_id = ?1 AND x.estado IN ('rascunho', 'aberto'))
            AND EXISTS (SELECT 1 FROM empresas WHERE id = ?1 AND bloqueada_em IS NULL)"),
        params![empresa, motivo],
    )?;
    Ok(())
}

/// A pessoa deu um número a quem não tinha nenhum com WhatsApp: a mensagem que parou por isso volta para a fila.
pub fn ganhou_numero(c: &Connection, empresa: i64) -> Result<()> {
    devolver(c, empresa, SEM_WHATSAPP)?;
    // Ela guardava o número que não serviu.
    c.execute(
        "UPDATE fila SET canal_id = NULL WHERE empresa_id = ?1 AND estado = 'rascunho' AND canal_id IN (SELECT id FROM canais_contato WHERE estado = 'semWhatsapp')",
        [empresa],
    )?;
    Ok(())
}

/// A resposta era automática: o negócio volta à etapa em que estava, e o retorno que ela cancelou volta a valer, se ninguém respondeu de verdade depois do envio.
pub fn voltar_a_esperar(c: &Connection, empresa: i64) -> Result<()> {
    negocios::nao_conversando(c, empresa)?;
    c.execute(
        "UPDATE fila SET motivo = NULL WHERE empresa_id = ?1 AND estado = 'aberto' AND motivo = ?2
            AND NOT EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = ?1 AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND v.em >= fila.aberto_em)",
        params![empresa, RESPONDEU],
    )?;
    devolver(c, empresa, RESPONDEU)
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::campanhas::{Nova, Passo};
    use super::super::contatos::{self, NovoCanal, Tipo};
    use super::super::eventos;
    use super::*;

    const QUARTA: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();

    /// O dia de verdade: o limite diário conta pelo relógio.
    fn hoje() -> NaiveDate {
        Local::now().date_naive()
    }

    fn com_fone(c: &Connection, e: i64, fone: &str) {
        contatos::salvar_canal(c, None, &NovoCanal::simples(e, None, Tipo::Telefone, fone)).unwrap();
    }

    fn campanha(c: &Connection) -> i64 {
        let p = |dias, t: &str| Passo { dias, texto: t.into() };
        let nova = Nova { nome: "Sites".into(), oferta: String::new(), passos: vec![p(0, "Oi, {empresa} de {cidade}!"), p(2, "Conseguiu ver?")] };
        campanhas::salvar(c, None, &nova).unwrap()
    }

    fn cenario(b: &crate::banco::Banco) -> (i64, i64) {
        let c = b.conexao();
        let e = empresa(b, "Pão Bom");
        com_fone(c, e, "62 3333-1234");
        com_fone(c, e, "62 99999-1234");
        let k = campanha(c);
        assert_eq!(campanhas::adicionar(c, k, &[e, e], hoje()).unwrap(), 1);
        (k, e)
    }

    fn itens(c: &Connection) -> Vec<Item> {
        do_dia(c, hoje(), 20, "Ana Sites").unwrap().itens
    }

    #[test]
    fn abrir_nao_conta_e_enviei_registra_agenda_e_anda_no_funil() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (_, e) = cenario(&b);
        let i = &itens(c)[0];
        assert_eq!((i.texto.as_str(), i.telefone.as_deref()), ("Oi, Pão Bom de Goiânia!", Some("5562999991234")));
        assert!(enviei(c, i.id, QUARTA).is_err(), "nem foi aberta");
        assert_eq!(abrir(c, i.id, "Olá & bom dia", hoje(), 20).unwrap(), "https://wa.me/5562999991234?text=Ol%C3%A1%20%26%20bom%20dia");
        assert_eq!(do_dia(c, hoje(), 20, "").unwrap().enviadas, 0);
        assert!(itens(c)[0].aberto && eventos::da_empresa(c, e).unwrap().is_empty());

        let id = i.id;
        enviei(c, id, QUARTA).unwrap();
        assert!(enviei(c, id, QUARTA).is_err(), "duas vezes");
        assert_eq!(do_dia(c, hoje(), 20, "").unwrap().enviadas, 1);
        // Quarta mais dois dias: sexta de Natal, que vira segunda.
        let dia: String = c.query_row("SELECT dia FROM fila WHERE passo = 2", [], |l| l.get(0)).unwrap();
        assert_eq!(dia, "2026-12-28");
        for (de, para) in [("2026-12-26", "2026-12-28"), ("2026-12-24", "2026-12-24"), ("2027-01-01", "2027-01-04"), ("2027-03-26", "2027-03-29"),
            ("2026-04-03", "2026-04-06"), ("2027-04-21", "2027-04-22"), ("2028-04-14", "2028-04-17")] {
            assert_eq!(dia_util(de.parse().unwrap()).to_string(), para, "{de}");
        }
        let etapas = negocios::etapas(c).unwrap();
        assert_eq!(negocios::da_empresa(c, e).unwrap()[0].etapa_id, etapas[1].id);
        assert!(contatos::canais_da_empresa(c, e).unwrap().iter().any(|k| k.estado == "confirmado"));

        // Sair da campanha e voltar atrás não adianta o retorno.
        let retorno = da_empresa(c, e).unwrap().remove(0);
        assert_eq!((retorno.passo, retorno.dia.as_str(), retorno.pausada, retorno.aberta), (2, "2026-12-28", false, false));
        pular(c, retorno.id).unwrap();
        assert!(da_empresa(c, e).unwrap().is_empty());
        desfazer(c, retorno.id).unwrap();
        assert_eq!(da_empresa(c, e).unwrap()[0].dia, "2026-12-28");

        desfazer(c, id).unwrap();
        assert!(eventos::da_empresa(c, e).unwrap().is_empty() && negocios::da_empresa(c, e).unwrap().is_empty());
        assert_eq!(c.query_row("SELECT count(*) FROM fila", [], |l| l.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(do_dia(c, hoje(), 20, "").unwrap().enviadas, 0);
    }

    #[test]
    fn resposta_automatica_nao_cancela_e_a_pessoa_corrige() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, e) = cenario(&b);
        let id = itens(c)[0].id;
        abrir(c, id, "Oi", hoje(), 20).unwrap();
        // Chegou antes de a pessoa confirmar o envio.
        eventos::registrar(c, e, None, "mensagemRecebida", "Seja bem-vindo!").unwrap();
        enviei(c, id, hoje()).unwrap();
        let retorno = || c.query_row("SELECT estado FROM fila WHERE passo = 2", [], |l| l.get::<_, String>(0)).unwrap();
        assert_eq!(retorno(), "cancelado");
        let evento = eventos::sem_retorno(c).unwrap().first().map(|r| r.id);
        let evento = evento.unwrap_or_else(|| c.query_row("SELECT id FROM eventos WHERE tipo = 'mensagemRecebida'", [], |l| l.get(0)).unwrap());
        eventos::marcar(c, evento, true).unwrap();
        assert_eq!(retorno(), "rascunho");
        assert!(!da_campanha(c, k).unwrap()[0].respondeu && eventos::sem_retorno(c).unwrap().is_empty());
        eventos::marcar(c, evento, false).unwrap();
        assert_eq!(retorno(), "cancelado");
        eventos::marcar(c, evento, true).unwrap();
        assert!(eventos::registrar(c, e, None, "mensagemRecebida", "Esta é uma mensagem automática").unwrap());
        assert_eq!(retorno(), "rascunho");
    }

    #[test]
    fn resposta_do_cliente_cancela_o_retorno() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, e) = cenario(&b);
        let id = itens(c)[0].id;
        abrir(c, id, "Oi", hoje(), 20).unwrap();
        enviei(c, id, hoje()).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "quanto custa?").unwrap();
        let linha = &da_campanha(c, k).unwrap()[0];
        assert_eq!((linha.estado.as_str(), linha.motivo.as_deref(), linha.respondeu), ("cancelado", Some("respondeu"), true));
        assert_eq!(campanhas::todas(c).unwrap()[0].responderam, 1);

        assert_eq!(eventos::sem_retorno(c).unwrap().len(), 1);
        assert!(eventos::respondidas(c).unwrap().is_empty());
        eventos::registrar(c, e, None, "mensagemEnviada", "R$ 1.500").unwrap();
        assert!(eventos::sem_retorno(c).unwrap().is_empty());
        // Respondida, continua à vista até o cliente voltar, a pessoa encerrar ou passarem 14 dias.
        assert_eq!(eventos::respondidas(c).unwrap()[0].texto, "R$ 1.500");
        eventos::registrar(c, e, None, "mensagemRecebida", "ok, obrigado").unwrap();
        assert!(eventos::respondidas(c).unwrap().is_empty());
        let pendente = eventos::sem_retorno(c).unwrap().remove(0);
        eventos::registrar(c, e, None, "mensagemEnviada", "Eu que agradeço").unwrap();
        c.execute_batch("SAVEPOINT velha; UPDATE eventos SET em = strftime('%Y-%m-%dT%H:%M:%SZ', em, '-15 days');").unwrap();
        assert!(eventos::respondidas(c).unwrap().is_empty());
        c.execute_batch("ROLLBACK TO velha").unwrap();
        assert_eq!(eventos::respondidas(c).unwrap()[0].id, pendente.id);
        eventos::encerrar(c, pendente.id).unwrap();
        assert!(eventos::sem_retorno(c).unwrap().is_empty() && eventos::respondidas(c).unwrap().is_empty());
    }

    #[test]
    fn o_limite_do_dia_segura_a_fila_mas_nao_o_que_ja_foi_aberto() {
        let (_d, b) = banco();
        let c = b.conexao();
        let k = campanha(c);
        for n in ["A", "B", "C"] {
            let e = empresa(&b, n);
            com_fone(c, e, &format!("62 9999{}-1234", e));
            campanhas::adicionar(c, k, &[e], hoje()).unwrap();
        }
        let f = do_dia(c, hoje(), 2, "").unwrap();
        assert_eq!((f.itens.len(), f.prontas), (2, 3));
        let (a, bb) = (f.itens[0].id, f.itens[1].id);
        abrir(c, a, "oi", hoje(), 1).unwrap();
        abrir(c, bb, "oi", hoje(), 1).unwrap();
        enviei(c, a, hoje()).unwrap();
        let f = do_dia(c, hoje(), 1, "").unwrap();
        assert_eq!(f.itens.iter().map(|i| i.id).collect::<Vec<_>>(), [bb]);
        enviei(c, bb, hoje()).unwrap();
        let terceira = do_dia(c, hoje(), 9, "").unwrap().itens[0].id;
        assert!(abrir(c, terceira, "oi", hoje(), 2).unwrap_err().to_string().contains("limite"));

        campanhas::pausar(c, k, true).unwrap();
        assert!(do_dia(c, hoje(), 9, "").unwrap().itens.is_empty());
    }

    #[test]
    fn a_mensagem_usa_o_nome_sem_os_enfeites() {
        for (nome, curto) in [
            ("Clínica Exemplo - Saúde e Estética", "Clínica Exemplo"),
            ("Clínica Lua | Odontologia", "Clínica Lua"),
            ("Sorriso Odontologia- Dr. Beto", "Sorriso Odontologia"),
            ("Auto-Peças Silva", "Auto-Peças Silva"),
            ("JS - Oficina", "JS - Oficina"),
        ] {
            assert_eq!(nome_curto(nome), curto);
        }
    }

    #[test]
    fn sem_whatsapp_tenta_o_outro_numero_e_depois_desiste() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, _) = cenario(&b);
        let id = itens(c)[0].id;
        assert!(sem_whatsapp(c, id).unwrap());
        assert_eq!(itens(c)[0].telefone.as_deref(), Some("556233331234"));
        assert!(!sem_whatsapp(c, id).unwrap());
        assert_eq!(da_campanha(c, k).unwrap()[0].motivo.as_deref(), Some("sem WhatsApp"));
        desfazer(c, id).unwrap();
        assert_eq!(itens(c)[0].telefone.as_deref(), Some("556233331234"));
    }

    #[test]
    fn numero_novo_na_ficha_devolve_a_empresa_a_campanha() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, e) = cenario(&b);
        let pendencia = || da_campanha(c, k).unwrap()[0].pendencia.clone();
        assert_eq!(pendencia(), None);
        let id = itens(c)[0].id;
        abrir(c, id, "Oi", hoje(), 20).unwrap();
        assert_eq!(pendencia().as_deref(), Some("confirmar"));
        c.execute("UPDATE fila SET saida = 'enviando' WHERE id = ?1", [id]).unwrap();
        assert_eq!(pendencia(), None, "ainda está saindo");
        assert!(sem_whatsapp(c, id).unwrap() && !sem_whatsapp(c, id).unwrap());
        assert_eq!(pendencia().as_deref(), Some("semNumero"));
        assert!(itens(c).is_empty());

        com_fone(c, e, "62 98888-1234");
        let i = &itens(c)[0];
        assert_eq!((i.id, i.telefone.as_deref(), i.aprovada, pendencia()), (id, Some("5562988881234"), false, None));
    }

    #[test]
    fn numero_novo_nao_devolve_quem_pediu_para_parar_ou_respondeu() {
        for bloqueou in [true, false] {
            let (_d, b) = banco();
            let c = b.conexao();
            let (k, e) = cenario(&b);
            let id = itens(c)[0].id;
            assert!(sem_whatsapp(c, id).unwrap() && !sem_whatsapp(c, id).unwrap());
            if bloqueou {
                c.execute("UPDATE empresas SET bloqueada_em = ?2 WHERE id = ?1", params![e, agora()]).unwrap();
                assert_eq!(da_campanha(c, k).unwrap()[0].pendencia, None);
            } else {
                anotar(c, e, None, "mensagemRecebida", "Oi").unwrap();
            }
            com_fone(c, e, "62 98888-1234");
            assert!(itens(c).is_empty());
        }
    }

    #[test]
    fn mensagem_incompleta_ou_para_quem_pediu_para_parar_nao_abre() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, e) = cenario(&b);
        let id = itens(c)[0].id;
        assert_eq!(preencher(c, "Oi {pessoa}, {empresa}", e, "").unwrap(), "Oi {pessoa}, Pão Bom");
        assert!(abrir(c, id, "Oi {pessoa}", hoje(), 20).unwrap_err().to_string().contains("{pessoa}"));
        assert!(abrir(c, id, &"ação ".repeat(300), hoje(), 20).unwrap_err().to_string().contains("longa"));
        contatos::salvar(c, None, e, "MARIA SOUZA", "").unwrap();
        assert_eq!(preencher(c, "Oi {pessoa}, {x} {", e, "").unwrap(), "Oi Maria, {x} {");

        bloqueios::bloquear(c, e).unwrap();
        assert!(itens(c).is_empty());
        let outra = campanha(c);
        assert_eq!(campanhas::adicionar(c, outra, &[e], hoje()).unwrap(), 0);
        bloqueios::desbloquear(c, e).unwrap();
        assert_eq!(itens(c)[0].id, id, "voltar atrás devolve a mensagem");
        assert_eq!(campanhas::adicionar(c, k, &[e], hoje()).unwrap(), 0, "já está nesta campanha");
        pular(c, id).unwrap();
        assert_eq!(campanhas::adicionar(c, outra, &[e], hoje()).unwrap(), 1);
    }

    #[test]
    fn apagar_a_campanha_para_os_retornos_e_nao_zera_o_limite_do_dia() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, _) = cenario(&b);
        let id = itens(c)[0].id;
        abrir(c, id, "Oi", hoje(), 20).unwrap();
        enviei(c, id, hoje()).unwrap();
        campanhas::apagar(c, k).unwrap();
        assert_eq!(enviadas(c, hoje()).unwrap(), 1);
        assert!(campanhas::todas(c).unwrap().is_empty() && desfazer(c, id).is_err());
        let estado: String = c.query_row("SELECT estado FROM fila WHERE passo = 2", [], |l| l.get(0)).unwrap();
        assert_eq!(estado, "cancelado");
        assert!(campanhas::apagar(c, k).is_err() && campanhas::pausar(c, k, false).is_err());
    }

    #[test]
    fn apagar_a_resposta_errada_devolve_o_retorno() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (_, e) = cenario(&b);
        let id = itens(c)[0].id;
        abrir(c, id, "Oi", hoje(), 20).unwrap();
        enviei(c, id, hoje()).unwrap();
        let retorno = || c.query_row("SELECT estado FROM fila WHERE passo = 2", [], |l| l.get::<_, String>(0)).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "quanto custa?").unwrap();
        assert_eq!(retorno(), "cancelado");
        let r: i64 = c.query_row("SELECT id FROM eventos WHERE tipo = 'mensagemRecebida'", [], |l| l.get(0)).unwrap();
        eventos::apagar(c, r).unwrap();
        assert_eq!(retorno(), "rascunho");
        // Fechar o negócio sem querer e reabrir também devolve.
        let n = negocios::da_empresa(c, e).unwrap()[0].id;
        negocios::fechar(c, n, true, "").unwrap();
        assert_eq!(retorno(), "cancelado");
        negocios::reabrir(c, n).unwrap();
        assert_eq!(retorno(), "rascunho");
    }

    #[test]
    fn nao_saiu_nao_devolve_a_fila_quem_ja_respondeu() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (_, e) = cenario(&b);
        let id = itens(c)[0].id;
        aprovar(c, &[id], true, hoje(), "").unwrap();
        mandar(c, id, "Oi", hoje(), 20).unwrap();
        em_duvida(c, id).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "Quero sim, me liga").unwrap();
        nao_saiu(c, id).unwrap();
        let proxima = super::super::envio::escolher(c, hoje(), true, false, "").unwrap().item;
        assert!(proxima.is_none(), "mandaria a campanha para quem já respondeu");
        let estado: String = c.query_row("SELECT estado FROM fila WHERE id = ?1", [id], |l| l.get(0)).unwrap();
        assert_eq!(estado, "cancelado");
    }

    #[test]
    fn confirmar_depois_nao_esconde_a_resposta_que_ja_chegou() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (k, e) = cenario(&b);
        let id = itens(c)[0].id;
        mandar(c, id, "Oi", hoje(), 20).unwrap();
        em_duvida(c, id).unwrap();
        c.execute("UPDATE fila SET aberto_em = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-10 minutes') WHERE id = ?1", [id]).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "Quanto custa?").unwrap();
        c.execute("UPDATE eventos SET em = strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-5 minutes') WHERE tipo = 'mensagemRecebida'", []).unwrap();
        assert_eq!(eventos::sem_retorno(c).unwrap().len(), 1);
        enviei(c, id, hoje()).unwrap();
        assert_eq!(eventos::sem_retorno(c).unwrap().len(), 1, "ninguém respondeu ao cliente ainda");
        assert!(da_campanha(c, k).unwrap()[0].respondeu);
    }

    #[test]
    fn mudar_o_texto_ou_o_numero_pede_aprovacao_de_novo() {
        let (_d, b) = banco();
        let c = b.conexao();
        cenario(&b);
        let id = itens(c)[0].id;
        let aprovada = || itens(c)[0].aprovada;
        aprovar(c, &[id], true, hoje(), "").unwrap();
        escrever(c, id, &itens(c)[0].texto).unwrap();
        assert!(aprovada(), "o texto é o mesmo");
        escrever(c, id, "Oi, tud").unwrap();
        assert!(!aprovada());
        aprovar(c, &[id], true, hoje(), "").unwrap();
        assert!(sem_whatsapp(c, id).unwrap());
        assert!(!aprovada(), "o outro número pode ser de outra pessoa");
    }

    #[test]
    fn a_lista_da_campanha_conta_quem_nao_tem_contato() {
        let (_d, b) = banco();
        let c = b.conexao();
        let k = campanha(c);
        let (a, _sem) = (empresa(&b, "Com fone"), empresa(&b, "Sem fone"));
        com_fone(c, a, "62 99999-1234");
        let q = |filtro| campanhas::Consulta { id: k, texto: "fone".into(), cidade: Some("Goiânia".into()), filtro, sem_site: true, limite: 50 };
        let r = campanhas::candidatas(c, &q(campanhas::Filtro::Novas)).unwrap();
        assert_eq!((r.total, r.sem_contato, r.itens.len(), r.itens[0].id), (1, 1, 1, a));
        eventos::registrar(c, a, None, "mensagemEnviada", "oi").unwrap();
        assert_eq!(campanhas::candidatas(c, &q(campanhas::Filtro::Novas)).unwrap().total, 0);
        assert_eq!(campanhas::candidatas(c, &q(campanhas::Filtro::Todas)).unwrap().total, 1);
        let ruim = Nova { nome: "x".into(), oferta: String::new(), passos: vec![Passo { dias: 0, texto: "Oi {nome}".into() }] };
        assert!(campanhas::salvar(c, None, &ruim).unwrap_err().to_string().contains("{nome}"));
    }
}
