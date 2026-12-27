//! Registra as conversas do WhatsApp, vindas da janela ou do aparelho conectado. Só entra conversa de quem já está no CRM.

use anyhow::Result;
use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone, Timelike, Utc};
use rusqlite::{Connection, OptionalExtension, params};

use super::arquivos::{self, Arquivo};
use super::{agora, audios, automatica, fila, listar, recebidos, texto};
use crate::canais::aparelho::Recebida;
use crate::canais::leitura::{Lado, Mensagem, Tipo, numero_do_topo};

#[derive(Debug, PartialEq, Eq)]
pub enum Leitura {
    /// O número no topo não é de nenhuma empresa.
    DeFora,
    /// O topo mostra um nome que o app ainda não ligou a uma empresa.
    Desconhecida,
    Cliente { empresa: i64, mudou: bool },
}

pub(super) fn utc(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn em_utc(d: NaiveDateTime) -> Option<DateTime<Utc>> {
    Some(Local.from_local_datetime(&d).earliest()?.to_utc())
}

/// O WhatsApp só mostra até o minuto.
fn no_minuto(em: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(em).ok()?.to_utc().with_second(0)
}

/// Duas formas, para caber na consulta. O fixo repete a única.
fn formas(fone: &str) -> [String; 2] {
    let mut v = texto::formas(fone).into_iter();
    [v.next().unwrap_or_default(), v.next().unwrap_or_else(|| fone.to_owned())]
}

pub(super) fn do_numero(c: &Connection, fone: &str) -> Result<Vec<i64>> {
    let [a, b] = formas(fone);
    listar(c, "SELECT DISTINCT empresa_id FROM canais_contato WHERE tipo = 'telefone' AND valor IN (?1, ?2)", [a, b], |l| l.get(0))
}

/// O telefone da empresa que é este número, com ou sem o nono dígito.
pub(super) fn canal_do_numero(c: &Connection, empresa: i64, fone: &str) -> Result<Option<i64>> {
    let [a, b] = formas(fone);
    Ok(c.query_row(
        "SELECT id FROM canais_contato WHERE empresa_id = ?1 AND tipo = 'telefone' AND valor IN (?2, ?3) ORDER BY valor = ?2 DESC LIMIT 1",
        params![empresa, a, b], |l| l.get(0)).optional()?)
}

/// `teste`: o número que recebe tudo no modo de teste.
pub fn do_topo(c: &Connection, nome: &str, teste: Option<&str>) -> Result<Option<i64>> {
    if let Some(t) = teste {
        let e_o_do_teste = match numero_do_topo(nome) {
            Some(n) => formas(t).contains(&n),
            None => c.query_row("SELECT EXISTS (SELECT 1 FROM conversas WHERE nome = ?1)", [nome], |l| l.get(0))?,
        };
        return if e_o_do_teste { ultima_aberta(c) } else { Ok(None) };
    }
    if let Some(fone) = numero_do_topo(nome) {
        return Ok(match do_numero(c, &fone)?[..] {
            [uma] => Some(uma),
            _ => None,
        });
    }
    Ok(c.query_row("SELECT empresa_id FROM conversas WHERE nome = ?1", [nome], |l| l.get(0)).optional()?)
}

pub fn ligar(c: &Connection, nome: &str, empresa: i64) -> Result<()> {
    c.execute("INSERT INTO conversas (nome, empresa_id) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET empresa_id = excluded.empresa_id", params![nome, empresa])?;
    Ok(())
}

/// As empresas cuja mensagem da fila aparece enviada nesta conversa.
fn pelo_texto(c: &Connection, vistas: &[(Mensagem, DateTime<Utc>)]) -> Result<Vec<i64>> {
    let abertas: Vec<(i64, String, String)> = listar(
        c,
        "SELECT empresa_id, texto, aberto_em FROM fila WHERE texto IS NOT NULL AND aberto_em IS NOT NULL
            AND (estado = 'aberto' OR estado = 'enviado' AND enviado_em >= ?1)",
        [utc(Utc::now() - chrono::Days::new(1))],
        |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
    )?;
    let mut achadas: Vec<i64> = abertas
        .into_iter()
        .filter(|(_, texto, aberta)| {
            let (texto, aberta) = (texto::normalizar(texto), no_minuto(aberta));
            vistas.iter().any(|(m, em)| m.lado == Some(Lado::Enviada) && aberta.is_some_and(|a| *em >= a) && texto::normalizar(&m.texto) == texto)
        })
        .map(|(e, ..)| e)
        .collect();
    achadas.dedup();
    Ok(achadas)
}

/// No teste, um número só faz o papel de todas as empresas: vale a última que a pessoa abriu.
fn ultima_aberta(c: &Connection) -> Result<Option<i64>> {
    let sql = "SELECT id FROM empresas WHERE id = (SELECT CAST(valor AS INTEGER) FROM configuracoes WHERE chave = 'empresaNoTeste')";
    if let Some(e) = c.query_row(sql, [], |l| l.get(0)).optional()? {
        return Ok(Some(e));
    }
    let sql = "SELECT empresa_id FROM fila WHERE aberto_em IS NOT NULL AND estado IN ('aberto', 'enviado') ORDER BY aberto_em DESC, id DESC LIMIT 1";
    Ok(c.query_row(sql, [], |l| l.get(0)).optional()?)
}

/// A mesma mensagem, com ou sem ajustes: pelo menos metade das palavras em comum. Um "oi" solto não é a abordagem.
fn parecidas(preparada: &str, enviada: &str) -> bool {
    let (a, b) = (texto::normalizar(preparada), texto::normalizar(enviada));
    let (a, mut resto): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let total = a.len() + resto.len();
    let comuns = a.iter().filter(|p| resto.iter().position(|r| r == *p).map(|i| resto.swap_remove(i)).is_some()).count();
    a == b.split(' ').collect::<Vec<_>>() || 4 * comuns >= total
}

/// O WhatsApp Web devolve linhas em branco a mais entre os parágrafos: fica uma só.
fn sem_linhas_a_mais(t: &str) -> String {
    let mut linhas: Vec<&str> = t.lines().map(str::trim_end).collect();
    linhas.dedup_by(|b, a| a.is_empty() && b.is_empty());
    linhas.join("\n")
}

/// O texto do histórico quando o app só sabe que algo chegou.
pub(super) const NAO_ABRIU: &str = "(O app não conseguiu abrir esta mensagem. Veja no celular)";
pub(super) const LIGACAO: &str = "(Ligação perdida no WhatsApp)";

fn conteudo(m: &Mensagem) -> Option<String> {
    let nome = match m.tipo {
        Tipo::Texto => return texto::limpo(&sem_linhas_a_mais(&m.texto)),
        Tipo::Audio => "Áudio",
        Tipo::Imagem => "Imagem",
        Tipo::Documento => "Documento",
        Tipo::Video => "Vídeo",
        Tipo::Contato => "Contato",
        Tipo::Figurinha => "Figurinha",
        Tipo::Localizacao => "Localização",
        Tipo::NaoAbriu => return Some(NAO_ABRIU.into()),
        Tipo::Ligacao => return Some(LIGACAO.into()),
        Tipo::Outro => return None,
    };
    Some(texto::limpo(&m.texto).map_or_else(|| format!("({nome})"), |t| format!("({nome}) {t}")))
}

pub fn registrar(c: &Connection, nome: &str, idioma: Option<&str>, mensagens: Vec<Mensagem>, hoje: chrono::NaiveDate, teste: Option<&str>) -> Result<Leitura> {
    let agora_utc = Utc::now();
    // Sem dia ou sem lado certo, não dá para saber se é uma resposta nova.
    let vistas: Vec<(Mensagem, DateTime<Utc>)> = mensagens
        .into_iter()
        .filter(|m| !m.codigo.is_empty() && m.lado.is_some())
        .filter_map(|m| {
            let em = em_utc(m.momento(idioma, hoje)?)?;
            Some((m, em))
        })
        .collect();

    let numero = numero_do_topo(nome);
    let candidatas = numero.as_deref().map(|n| do_numero(c, n)).transpose()?;
    let achadas = pelo_texto(c, &vistas)?;
    // Com duas possíveis, nenhuma.
    let pelo_texto = if let [uma] = achadas[..] { Some(uma) } else { None };
    let no_teste = match teste {
        Some(_) if numero.is_none() && !achadas.is_empty() => ultima_aberta(c)?,
        Some(_) => do_topo(c, nome, teste)?,
        None => None,
    };
    if teste.is_some() && no_teste.is_none() && numero.is_some() {
        return Ok(Leitura::DeFora);
    }
    let empresa = match &candidatas {
        _ if no_teste.is_some() => {
            let e = no_teste.unwrap_or_default();
            if numero.is_none() {
                ligar(c, nome, e)?;
            }
            e
        }
        Some(v) if v.is_empty() => return Ok(Leitura::DeFora),
        Some(v) if v.len() == 1 => v[0],
        Some(v) => match pelo_texto.filter(|e| v.contains(e)) {
            Some(e) => e,
            None => return Ok(Leitura::Desconhecida),
        },
        None => match pelo_texto {
            Some(e) => {
                ligar(c, nome, e)?;
                e
            }
            None => match do_topo(c, nome, teste)? {
                Some(e) => e,
                None => return Ok(Leitura::Desconhecida),
            },
        },
    };

    // O que veio antes da primeira mensagem conhecida é conversa antiga. Sem nenhuma, vale o dia de hoje.
    let primeira: Option<String> = c.query_row(
        "SELECT min(em) FROM (SELECT min(em) em FROM eventos WHERE empresa_id = ?1 AND tipo IN ('mensagemEnviada', 'mensagemRecebida')
            UNION ALL SELECT min(aberto_em) FROM fila WHERE empresa_id = ?1 AND estado IN ('aberto', 'enviado'))",
        [empresa],
        |l| l.get(0),
    )?;
    let desde = primeira.as_deref().and_then(no_minuto).or_else(|| em_utc(hoje.and_hms_opt(0, 0, 0)?)).unwrap_or(agora_utc);
    let canal = numero.as_deref().map(|n| canal_do_numero(c, empresa, n)).transpose()?.flatten();
    let mut mudou = false;
    for (m, em) in vistas.iter().filter(|(_, em)| *em >= desde) {
        mudou |= guardar(c, empresa, canal, m, (*em).min(agora_utc), hoje)?;
    }
    Ok(Leitura::Cliente { empresa, mudou })
}

/// O código interno que às vezes vem no lugar do telefone fica junto dos nomes de conversas.
fn nome_do_lid(lid: &str) -> String {
    format!("lid:{lid}")
}

pub fn ligar_lid(c: &Connection, lid: &str, empresa: i64) -> Result<()> {
    ligar(c, &nome_do_lid(lid), empresa)
}

/// Uma mensagem que chegou pelo aparelho conectado.
#[derive(Debug, PartialEq, Eq)]
pub struct Registrada {
    pub empresa: i64,
    pub mudou: bool,
    /// Um cliente escreveu ou ligou, e não foi resposta automática nem algo que o app já tinha avisado.
    pub de_gente: bool,
    /// Até aqui, quem respondia era um robô.
    pub assumiu: bool,
}

/// `None`: não é de quem está no CRM, e nada fica guardado.
pub fn do_aparelho(c: &Connection, r: &Recebida, hoje: chrono::NaiveDate, teste: Option<&str>) -> Result<Option<Registrada>> {
    let pelo_lid = || -> Result<Option<i64>> {
        let Some(lid) = &r.lid else { return Ok(None) };
        Ok(c.query_row("SELECT empresa_id FROM conversas WHERE nome = ?1", [nome_do_lid(lid)], |l| l.get(0)).optional()?)
    };
    let empresa = match (teste, &r.numero) {
        (Some(t), Some(n)) if formas(t).contains(n) => ultima_aberta(c)?,
        (Some(_), Some(_)) => None,
        (Some(_), None) => if pelo_lid()?.is_some() { ultima_aberta(c)? } else { None },
        (None, Some(n)) => match do_numero(c, n)?[..] {
            [] => None,
            [uma] => Some(uma),
            // O mesmo telefone em mais de uma: vale a última com quem se falou.
            ref varias => {
                let falou = |e: &i64| -> Result<Option<String>> {
                    Ok(c.query_row(
                        "SELECT max(em) FROM (SELECT max(em) em FROM eventos WHERE empresa_id = ?1 AND tipo IN ('mensagemEnviada', 'mensagemRecebida')
                            UNION ALL SELECT max(aberto_em) FROM fila WHERE empresa_id = ?1 AND estado = 'aberto')", [e], |l| l.get(0))?)
                };
                let mut com_data = varias.iter().map(|e| Ok((falou(e)?, -e))).collect::<Result<Vec<_>>>()?;
                com_data.sort();
                com_data.last().map(|(_, e)| -e)
            }
        },
        (None, None) => pelo_lid()?,
    };
    let Some(empresa) = empresa else { return Ok(None) };
    if let Some(lid) = &r.lid {
        ligar_lid(c, lid, empresa)?;
    }
    let lado = if r.minha { Lado::Enviada } else { Lado::Recebida };
    let escrito = match &r.midia {
        Some(m) if r.tipo == Tipo::Documento => format!("{}\n{}", recebidos::nome(r.tipo, m), r.texto),
        _ => r.texto.clone(),
    };
    let m = Mensagem { codigo: r.codigo.clone(), lado: Some(lado), dia: None, hora: None, autor: None, tipo: r.tipo, texto: escrito };
    let canal = r.numero.as_deref().map(|n| canal_do_numero(c, empresa, n)).transpose()?.flatten();
    let ja_avisou: bool = c.query_row("SELECT EXISTS (SELECT 1 FROM lidas WHERE codigo = ?1)", [&r.codigo], |l| l.get(0))?;
    let mudou = guardar(c, empresa, canal, &m, r.em.min(Utc::now()), hoje)?;
    let automatica = || c.query_row("SELECT automatica FROM eventos v JOIN lidas l ON l.evento_id = v.id WHERE l.codigo = ?1", [&r.codigo], |l| l.get::<_, bool>(0)).optional();
    if mudou && let Some(m) = &r.midia {
        if r.tipo == Tipo::Audio { audios::chegou(c, &r.codigo, &m.chave)? } else { recebidos::chegou(c, &r.codigo, r.tipo, m)? }
    }
    let de_gente = mudou && !ja_avisou && !r.minha && automatica()? == Some(false);
    let assumiu = de_gente && com_robo(c, empresa, &utc(r.em.min(Utc::now())))?;
    Ok(Some(Registrada { empresa, mudou, de_gente, assumiu }))
}

/// Uma mensagem que o app enviou fora da fila. Se ela aparecer de novo na janela, já é conhecida.
pub fn enviada_pelo_app(c: &Connection, empresa: i64, canal: Option<i64>, codigo: &str, escrito: &str, arquivo: Option<&Arquivo>) -> Result<()> {
    let escrito = arquivo.map_or_else(|| escrito.to_owned(), |a| arquivos::no_historico(a, escrito));
    super::eventos::anotar(c, empresa, None, "mensagemEnviada", &escrito)?;
    let evento = c.last_insert_rowid();
    c.execute("UPDATE eventos SET canal_id = ?2 WHERE id = ?1", params![evento, canal])?;
    if let Some(a) = arquivo {
        arquivos::anexar(c, evento, a)?;
    }
    ja_conhecida(c, codigo, empresa, Some(evento))
}

/// O celular do cliente recebeu ou leu o que foi enviado. Devolve os códigos que o app ainda não conhece.
pub fn recibo(c: &Connection, codigos: &[String], lida: bool, em: DateTime<Utc>) -> Result<Vec<String>> {
    let em = utc(em.min(Utc::now()));
    let mut faltam = vec![];
    for codigo in codigos {
        let n = c.execute(
            "UPDATE eventos SET entregue_em = coalesce(entregue_em, ?2), lida_em = iif(?3, coalesce(lida_em, ?2), lida_em)
             WHERE tipo = 'mensagemEnviada' AND id = (SELECT evento_id FROM lidas WHERE codigo = ?1)",
            params![codigo, em, lida],
        )?;
        if n == 0 {
            faltam.push(codigo.clone());
        }
    }
    Ok(faltam)
}

/// A mensagem que não abria chegou inteira: ela entra no lugar do aviso. Se era automática, os retornos voltam a valer.
fn abriu(c: &Connection, empresa: i64, codigos: [&str; 2], m: &Mensagem) -> Result<bool> {
    let aviso: Option<(i64, String)> = c
        .query_row(
            "SELECT v.id, v.em FROM lidas l JOIN eventos v ON v.id = l.evento_id WHERE l.codigo IN (?1, ?2) AND v.empresa_id = ?3 AND v.texto = ?4",
            params![codigos[0], codigos[1], empresa, NAO_ABRIU],
            |l| Ok((l.get(0)?, l.get(1)?)),
        )
        .optional()?;
    let (Some((evento, em)), Some(escrito)) = (aviso, conteudo(m).filter(|t| t != NAO_ABRIU)) else { return Ok(false) };
    let enviada: Option<String> =
        c.query_row("SELECT max(em) FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemEnviada' AND em <= ?2", params![empresa, em], |l| l.get(0))?;
    let depois = enviada.and_then(|e| Some(DateTime::parse_from_rfc3339(&em).ok()? - DateTime::parse_from_rfc3339(&e).ok()?));
    c.execute("UPDATE eventos SET texto = ?2, sugestao = NULL, passada = NULL WHERE id = ?1", params![evento, escrito])?;
    if automatica::reconhecer(&escrito, depois, com_robo(c, empresa, &em)?) {
        super::eventos::marcar(c, evento, true)?;
    }
    Ok(true)
}

/// Até `quando`, a pessoa estava respondendo a um robô: a última enviada não é de campanha, e a recebida antes dela era automática.
pub(super) fn com_robo(c: &Connection, empresa: i64, quando: &str) -> Result<bool> {
    Ok(c.query_row(
        "SELECT coalesce((SELECT (SELECT r.automatica FROM eventos r WHERE r.empresa_id = m.empresa_id AND r.tipo = 'mensagemRecebida' AND (r.em, r.id) < (m.em, m.id) ORDER BY r.em DESC, r.id DESC LIMIT 1)
            AND NOT EXISTS (SELECT 1 FROM fila WHERE evento_id = m.id)
         FROM eventos m WHERE m.empresa_id = ?1 AND m.tipo = 'mensagemEnviada' AND m.em <= ?2 ORDER BY m.em DESC, m.id DESC LIMIT 1), 0)",
        params![empresa, quando],
        |l| l.get(0),
    )?)
}

pub fn ja_conhecida(c: &Connection, codigo: &str, empresa: i64, evento: Option<i64>) -> Result<()> {
    c.execute("INSERT OR IGNORE INTO lidas (codigo, empresa_id, evento_id) VALUES (?1, ?2, ?3)", params![codigo, empresa, evento])?;
    Ok(())
}

fn guardar(c: &Connection, empresa: i64, canal: Option<i64>, m: &Mensagem, em: DateTime<Utc>, hoje: chrono::NaiveDate) -> Result<bool> {
    // "true_5562...@c.us_3EB0..." na janela é "3EB0..." no aparelho.
    let curto = m.codigo.rsplit('_').next().unwrap_or_default();
    let lida: bool = c.prepare_cached("SELECT EXISTS (SELECT 1 FROM lidas WHERE codigo IN (?1, ?2))")?.query_row([&m.codigo, curto], |l| l.get(0))?;
    if lida {
        return abriu(c, empresa, [&m.codigo, curto], m);
    }
    let Some(escrito) = conteudo(m) else { return Ok(false) };
    let enviada = m.lado == Some(Lado::Enviada);
    let anotar_lida = |evento: Option<i64>| {
        c.execute("INSERT INTO lidas (codigo, empresa_id, evento_id) VALUES (?1, ?2, ?3)", params![curto, empresa, evento])
    };

    // A mensagem da fila que a pessoa abriu e acabou de enviar. Outra coisa que ela escreva ali entra só no histórico.
    if enviada {
        let aberta: Option<(i64, String, String)> = c
            .query_row("SELECT id, aberto_em, texto FROM fila WHERE empresa_id = ?1 AND estado = 'aberto' ORDER BY aberto_em LIMIT 1", [empresa], |l| {
                Ok((l.get(0)?, l.get(1)?, l.get::<_, Option<String>>(2)?.unwrap_or_default()))
            })
            .optional()?;
        if let Some((id, aberto_em, preparada)) = aberta.filter(|(_, a, t)| no_minuto(a).is_some_and(|a| em >= a) && parecidas(t, &escrito)) {
            // Vale o que foi enviado de fato, que a pessoa pode ter mudado no WhatsApp. Sem mudança, fica o texto preparado.
            if texto::normalizar(&preparada) != texto::normalizar(&escrito) {
                c.execute("UPDATE fila SET texto = ?2 WHERE id = ?1", params![id, escrito])?;
            }
            fila::enviei(c, id, hoje)?;
            let quando = utc(em).max(aberto_em);
            let evento: Option<i64> = c.query_row("SELECT evento_id FROM fila WHERE id = ?1", [id], |l| l.get(0))?;
            c.execute("UPDATE fila SET enviado_em = ?2 WHERE id = ?1", params![id, quando])?;
            c.execute("UPDATE eventos SET em = ?2 WHERE id = ?1", params![evento, quando])?;
            anotar_lida(evento)?;
            return Ok(true);
        }
    }

    // A pessoa pode ter registrado a mesma mensagem com o botão ou o atalho.
    let tipo = if enviada { "mensagemEnviada" } else { "mensagemRecebida" };
    let normal = texto::normalizar(&escrito);
    let registradas: Vec<(i64, String)> = listar(
        c,
        "SELECT id, texto FROM eventos WHERE empresa_id = ?1 AND tipo = ?2 AND em >= ?3 AND id NOT IN (SELECT evento_id FROM lidas WHERE evento_id IS NOT NULL)
            AND id NOT IN (SELECT evento_id FROM audios)",
        params![empresa, tipo, utc(em - chrono::Duration::hours(1))],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?;
    if let Some((evento, _)) = registradas.iter().find(|(_, t)| texto::normalizar(t) == normal && *t != "") {
        anotar_lida(Some(*evento))?;
        return Ok(false);
    }

    // No mesmo minuto, a ordem é a da tela.
    let ultima: Option<(String, String)> = c
        .query_row(
            "SELECT em, tipo FROM eventos WHERE empresa_id = ?1 AND tipo IN ('mensagemEnviada', 'mensagemRecebida') ORDER BY em DESC, id DESC LIMIT 1",
            [empresa],
            |l| Ok((l.get(0)?, l.get(1)?)),
        )
        .optional()?;
    let mesmo_minuto = ultima.as_ref().filter(|(u, _)| no_minuto(u) == no_minuto(&utc(em)));
    let quando = mesmo_minuto.map_or_else(|| utc(em), |(u, _)| utc(em).max(u.clone()));
    let depois = ultima
        .filter(|(_, t)| t == "mensagemEnviada")
        .and_then(|(u, _)| Some(DateTime::parse_from_rfc3339(&quando).ok()? - DateTime::parse_from_rfc3339(&u).ok()?));
    let automatica = !enviada && automatica::reconhecer(&escrito, depois, com_robo(c, empresa, &quando)?);
    c.execute(
        "INSERT INTO eventos (empresa_id, tipo, texto, em, automatica, canal_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![empresa, tipo, escrito, quando.min(agora()), automatica, canal],
    )?;
    anotar_lida(Some(c.last_insert_rowid()))?;
    if !enviada {
        // Quem escreve por ele tem WhatsApp.
        super::contatos::vigiar(c, empresa, || Ok(c.execute("UPDATE canais_contato SET estado = 'confirmado' WHERE id = ?1", [canal])?))?;
    }
    if !enviada && !automatica {
        fila::respondeu(c, empresa)?;
    }
    Ok(true)
}

#[cfg(test)]
mod testes {
    use chrono::Duration;

    use super::super::apoio::{banco, empresa};
    use super::super::campanhas::{self, Nova, Passo};
    use super::super::contatos::{self, NovoCanal, Tipo as Canal};
    use super::super::eventos;
    use super::*;

    fn msg(codigo: &str, lado: Option<Lado>, ha_minutos: i64, texto: &str) -> Mensagem {
        let em = Local::now() - Duration::minutes(ha_minutos);
        Mensagem {
            codigo: codigo.into(),
            lado,
            dia: Some(em.format("%d/%m/%Y").to_string()),
            hora: Some(em.format("%H:%M").to_string()),
            autor: None,
            tipo: Tipo::Texto,
            texto: texto.into(),
        }
    }

    const EU: Option<Lado> = Some(Lado::Enviada);
    const ELA: Option<Lado> = Some(Lado::Recebida);

    fn cenario(b: &crate::banco::Banco, nome: &str, fone: &str, texto: &str) -> (i64, i64) {
        let c = b.conexao();
        let hoje = Local::now().date_naive();
        let e = empresa(b, nome);
        contatos::salvar_canal(c, None, &NovoCanal::simples(e, None, Canal::Telefone, fone)).unwrap();
        let passos = vec![Passo { dias: 0, texto: texto.into() }, Passo { dias: 2, texto: "Viu?".into() }];
        let k = campanhas::salvar(c, None, &Nova { nome: "x".into(), oferta: String::new(), passos }).unwrap();
        campanhas::adicionar(c, k, &[e], hoje).unwrap();
        let id = c.query_row("SELECT max(id) FROM fila", [], |l| l.get(0)).unwrap();
        fila::abrir(c, id, texto, hoje, 20).unwrap();
        (e, id)
    }

    fn ler(c: &Connection, nome: &str, m: Vec<Mensagem>) -> Leitura {
        registrar(c, nome, Some("pt-BR"), m, Local::now().date_naive(), None).unwrap()
    }

    fn historico(c: &Connection, e: i64) -> Vec<String> {
        let mut h: Vec<_> = eventos::da_empresa(c, e).unwrap().into_iter().filter(|v| v.tipo.starts_with("mensagem")).map(|v| v.texto).collect();
        h.reverse();
        h
    }

    fn estado(c: &Connection, passo: i64) -> String {
        c.query_row("SELECT estado FROM fila WHERE passo = ?1", [passo], |l| l.get(0)).unwrap()
    }

    #[test]
    fn marca_o_envio_registra_a_resposta_e_nao_repete() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (e, _) = cenario(&b, "Pão Bom", "62 99999-1234", "Oi!");
        // Conta antiga: o número aparece sem o nono dígito.
        let topo = "+55 62 9999-1234";
        let antiga = msg("a0", ELA, 60 * 24 * 40, "mensagem de outro mês");
        assert_eq!(ler(c, topo, vec![antiga.clone()]), Leitura::Cliente { empresa: e, mudou: false });
        assert_eq!(estado(c, 1), "aberto");

        let tudo = vec![antiga, msg("a1", EU, 0, "Oi, tudo bem?"), msg("a2", ELA, 0, "Seja bem-vindo!"), msg("a3", None, 0, "?")];
        assert_eq!(ler(c, topo, tudo.clone()), Leitura::Cliente { empresa: e, mudou: true });
        assert_eq!((estado(c, 1).as_str(), estado(c, 2).as_str()), ("enviado", "rascunho"));
        assert_eq!(historico(c, e), ["Oi, tudo bem?", "Seja bem-vindo!"]);
        assert!(eventos::sem_retorno(c).unwrap().is_empty(), "era automática");

        assert_eq!(ler(c, topo, tudo.clone()), Leitura::Cliente { empresa: e, mudou: false });
        ler(c, topo, [tudo, vec![msg("a4", ELA, 0, "Quanto custa?")]].concat());
        assert_eq!(historico(c, e).len(), 3);
        assert_eq!(estado(c, 2), "cancelado");
        assert_eq!(eventos::sem_retorno(c).unwrap()[0].texto, "Quanto custa?");
        // Apagada pela pessoa, não volta.
        eventos::apagar(c, eventos::sem_retorno(c).unwrap()[0].id).unwrap();
        ler(c, topo, vec![msg("a4", ELA, 0, "Quanto custa?")]);
        assert_eq!(historico(c, e).len(), 2);
    }

    #[test]
    fn outra_mensagem_na_conversa_nao_conta_como_a_abordagem() {
        let (_d, b) = banco();
        let c = b.conexao();
        let preparada = "Olá, tudo bem?\n\nEu faço sites para empresas de Goiânia e queria mostrar uma ideia. Posso mandar por aqui?";
        let (e, _) = cenario(&b, "Pão Bom", "62 99999-1234", preparada);
        let topo = "+55 62 99999-1234";
        let mut tela = vec![msg("a1", EU, 0, "Quanto custa?"), msg("a2", EU, 0, "Olá, tudo bem?")];
        ler(c, topo, tela.clone());
        assert_eq!(estado(c, 1), "aberto");
        assert_eq!(c.query_row("SELECT count(*) FROM fila", [], |l| l.get::<_, i64>(0)).unwrap(), 1, "sem retorno marcado");
        assert_eq!(historico(c, e).len(), 2);

        tela.push(msg("a3", EU, 0, &preparada.replace("\n\n", "\n\n\n\n")));
        ler(c, topo, tela);
        assert_eq!((estado(c, 1).as_str(), estado(c, 2).as_str()), ("enviado", "rascunho"));
        assert_eq!(historico(c, e).last().unwrap(), preparada);
    }

    #[test]
    fn ajuste_da_pessoa_ainda_e_a_mesma_mensagem() {
        let p = "Olá, tudo bem? Eu faço sites para empresas de Goiânia e queria mostrar uma ideia para vocês. Posso mandar por aqui?";
        assert!(parecidas(p, "Oi, tudo bem? Faço sites para empresas de Goiânia e queria mostrar uma ideia. Posso mandar?"));
        assert!(parecidas(p, "Eu faço sites para empresas de Goiânia e queria mostrar uma ideia para vocês."), "só a segunda parte");
        assert!(parecidas("👋", "👋"));
        assert!(!parecidas(p, "Oi, tudo bem?") && !parecidas(p, "(Imagem)"));
        assert_eq!(sem_linhas_a_mais("a\n\n\n\nb\nc\n \n\nd"), "a\n\nb\nc\n\nd");
    }

    #[test]
    fn nome_salvo_so_vira_empresa_com_prova_ou_com_a_pessoa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (e, _) = cenario(&b, "Pão Bom", "62 99999-1234", "Oi, Pão Bom!");
        assert_eq!(ler(c, "Mãe", vec![msg("m1", ELA, 0, "vem almoçar?"), msg("m2", EU, 0, "vou")]), Leitura::Desconhecida);
        assert!(historico(c, e).is_empty());
        assert_eq!(ler(c, "Ana", vec![msg("a1", EU, 0, "oi,  pão bom!")]), Leitura::Cliente { empresa: e, mudou: true });
        assert_eq!(do_topo(c, "Ana", None).unwrap(), Some(e));
        ler(c, "Ana", vec![msg("a2", ELA, 0, "Oi")]);
        assert_eq!(historico(c, e).len(), 2);
        assert_eq!(ler(c, "+55 11 98888-7777", vec![msg("z", ELA, 0, "oi")]), Leitura::DeFora);
    }

    #[test]
    fn o_mesmo_texto_para_duas_empresas_nao_e_prova() {
        let (_d, b) = banco();
        let c = b.conexao();
        cenario(&b, "A", "62 99999-1234", "Oi!");
        let (e, _) = cenario(&b, "B", "62 99999-1235", "Oi!");
        assert_eq!(ler(c, "Ana", vec![msg("a1", EU, 0, "Oi!")]), Leitura::Desconhecida);
        ligar(c, "Ana", e).unwrap();
        assert_eq!(ler(c, "Ana", vec![msg("a1", EU, 0, "Oi!")]), Leitura::Cliente { empresa: e, mudou: true });
    }

    #[test]
    fn no_teste_a_mesma_conversa_serve_para_todas() {
        let (_d, b) = banco();
        let c = b.conexao();
        let hoje = Local::now().date_naive();
        let teste = Some("5511955554444");
        for topo in ["+55 11 95555-4444", "Esposa"] {
            c.execute_batch("DELETE FROM lidas; DELETE FROM conversas; DELETE FROM empresas; DELETE FROM campanhas").unwrap();
            let mut tela = vec![];
            for (n, fone) in [("A", "62 99999-1234"), ("B", "62 99999-1235")] {
                let (e, id) = cenario(&b, n, fone, &format!("Oi, {n}!"));
                c.execute("UPDATE fila SET aberto_em = ?2 WHERE id = ?1", params![id, utc(Utc::now() - Duration::seconds(60 - id))]).unwrap();
                tela.push(msg(&format!("{n}1"), EU, 0, &format!("Oi, {n}!")));
                tela.push(msg(&format!("{n}2"), ELA, 0, &format!("resposta {n}")));
                let r = registrar(c, topo, Some("pt-BR"), tela.clone(), hoje, teste).unwrap();
                assert_eq!(r, Leitura::Cliente { empresa: e, mudou: true }, "{topo} {n}");
                assert_eq!(historico(c, e), [format!("Oi, {n}!"), format!("resposta {n}")]);
            }
            // Voltou à primeira para responder.
            let a: i64 = c.query_row("SELECT id FROM empresas WHERE nome = 'A'", [], |l| l.get(0)).unwrap();
            b.gravar_configuracao("empresaNoTeste", &a).unwrap();
            tela.push(msg("A3", EU, 0, "Custa mil"));
            registrar(c, topo, Some("pt-BR"), tela.clone(), hoje, teste).unwrap();
            assert_eq!(historico(c, a).last().unwrap(), "Custa mil", "{topo}");
            c.execute("DELETE FROM configuracoes WHERE chave = 'empresaNoTeste'", []).unwrap();
            assert_eq!(registrar(c, "+55 62 99999-1234", None, vec![msg("x", ELA, 0, "oi")], hoje, teste).unwrap_or(Leitura::DeFora), Leitura::DeFora);
        }
    }

    #[test]
    fn o_que_a_pessoa_ja_registrou_nao_entra_de_novo() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (e, id) = cenario(&b, "Pão Bom", "62 99999-1234", "Oi!");
        fila::enviei(c, id, Local::now().date_naive()).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "Quanto custa?").unwrap();
        ler(c, "+55 62 99999-1234", vec![msg("a1", EU, 0, "Oi!"), msg("a2", ELA, 0, "quanto custa"), msg("a3", EU, 0, "R$ 900")]);
        assert_eq!(historico(c, e), ["Oi!", "Quanto custa?", "R$ 900"]);
        assert!(eventos::sem_retorno(c).unwrap().is_empty(), "já respondeu");
    }
}
