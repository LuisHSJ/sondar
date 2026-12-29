use anyhow::{Context, Result, bail};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use serde::{Deserialize, Serialize};

use super::achados::{self, Achado};
use super::contatos::{self, Canal, Contato, NovoCanal, Tipo};
use super::eventos::{self, Evento};
use super::negocios::{self, Negocio};
use super::onde_parou::{self, OndeParou};
use super::tarefas::{self, Tarefa};
use super::{agora, bloqueios, exigir, fila, listar, texto};

/// O formulário inteiro: campo vazio apaga o que havia.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Dados {
    pub nome: String,
    pub razao_social: String,
    pub cnpj: String,
    pub atividade: String,
    pub cidade: String,
    pub uf: String,
    pub endereco: String,
    pub site: String,
}

/// Quem atende, para preencher junto com uma empresa nova.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrimeiroContato {
    pub nome: String,
    pub telefone: String,
    pub email: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filtro {
    Todas,
    SemNegocio,
    EmAndamento,
    Clientes,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ordem {
    #[default]
    Nome,
    Cidade,
    Etapa,
    ProximaTarefa,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Consulta {
    pub busca: String,
    pub cidade: Option<String>,
    pub filtro: Filtro,
    pub inicio: u32,
    pub limite: u32,
    #[serde(default)]
    pub ordem: Ordem,
    #[serde(default)]
    pub descendente: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub nome: String,
    pub cidade: Option<String>,
    pub uf: Option<String>,
    pub atividade: Option<String>,
    pub telefone: Option<String>,
    pub etapa: Option<String>,
    pub proxima_tarefa: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Lista {
    pub total: i64,
    pub itens: Vec<Item>,
    pub cidades: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Repetida {
    pub id: i64,
    pub nome: String,
    pub cidade: Option<String>,
    /// "nome", "telefone" ou "email".
    pub igual: String,
}

#[derive(Debug, Serialize)]
pub struct Origem {
    pub fonte: String,
    pub detalhe: Option<String>,
    pub em: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ficha {
    pub id: i64,
    /// Desde quando pediu para não receber mensagens.
    pub bloqueada_em: Option<String>,
    pub dados: Dados,
    pub origens: Vec<Origem>,
    pub contatos: Vec<Contato>,
    pub canais: Vec<Canal>,
    pub negocios: Vec<Negocio>,
    pub tarefas: Vec<Tarefa>,
    pub campanhas: Vec<fila::Esperando>,
    pub eventos: Vec<Evento>,
    pub repetidas: Vec<Repetida>,
    /// O que as fontes dizem dela, se veio de uma busca ou foi conferida.
    pub pesquisa: Option<Achado>,
    /// O que a IA escreveu sobre a conversa, se a pessoa pediu.
    pub onde_parou: Option<OndeParou>,
}

struct Conferidos {
    nome: String,
    razao_social: Option<String>,
    cnpj: Option<String>,
    atividade: Option<String>,
    cidade: Option<String>,
    uf: Option<String>,
    endereco: Option<String>,
    site: Option<String>,
}

fn conferir(d: &Dados) -> Result<Conferidos> {
    Ok(Conferidos {
        nome: texto::limpo(&d.nome).context("escreva o nome da empresa")?,
        razao_social: texto::limpo(&d.razao_social),
        cnpj: texto::cnpj(&d.cnpj)?,
        atividade: texto::limpo(&d.atividade),
        cidade: texto::limpo(&d.cidade),
        uf: texto::uf(&d.uf)?,
        endereco: texto::limpo(&d.endereco),
        site: texto::site(&d.site)?,
    })
}

pub fn salvar(c: &Connection, id: Option<i64>, dados: &Dados, contato: Option<&PrimeiroContato>) -> Result<i64> {
    let d = conferir(dados)?;
    if let Some(cnpj) = &d.cnpj {
        let dona: Option<(i64, String)> = c
            .query_row("SELECT id, nome FROM empresas WHERE cnpj = ?1", [cnpj], |l| Ok((l.get(0)?, l.get(1)?)))
            .optional()?;
        if let Some((_, nome)) = dona.filter(|(dona, _)| Some(*dona) != id) {
            bail!("esse CNPJ já está em \"{nome}\"");
        }
    }
    let campos = named_params! {
        ":id": id, ":nome": d.nome, ":normal": texto::normalizar(&d.nome), ":razao": d.razao_social,
        ":cnpj": d.cnpj, ":atividade": d.atividade, ":cidade": d.cidade, ":uf": d.uf,
        ":endereco": d.endereco, ":site": d.site, ":agora": agora(),
    };
    let id = if let Some(id) = id {
        let n = c.execute(
            "UPDATE empresas SET nome = :nome, nome_normal = :normal, razao_social = :razao, cnpj = :cnpj,
                atividade = :atividade, cidade = :cidade, uf = :uf, endereco = :endereco, site = :site,
                atualizada_em = :agora WHERE id = :id",
            campos,
        )?;
        exigir(n, "a empresa")?;
        id
    } else {
        c.execute(
            "INSERT INTO empresas (id, nome, nome_normal, razao_social, cnpj, atividade, cidade, uf, endereco, site,
                criada_em, atualizada_em)
             VALUES (:id, :nome, :normal, :razao, :cnpj, :atividade, :cidade, :uf, :endereco, :site, :agora, :agora)",
            campos,
        )?;
        let id = c.last_insert_rowid();
        registrar_origem(c, id, "manual", None)?;
        id
    };
    if let Some(cnpj) = &d.cnpj {
        bloqueios::ao_ganhar_canal(c, id, &bloqueios::do_cnpj(cnpj))?;
    }
    if let Some(p) = contato {
        let pessoa = match texto::limpo(&p.nome) {
            Some(nome) => Some(contatos::salvar(c, None, id, &nome, "")?),
            None => None,
        };
        for (tipo, valor) in [(Tipo::Telefone, &p.telefone), (Tipo::Email, &p.email)] {
            if texto::limpo(valor).is_some() {
                contatos::salvar_canal(c, None, &NovoCanal::simples(id, pessoa, tipo, valor))?;
            }
        }
    }
    indexar(c, id)?;
    Ok(id)
}

pub fn registrar_origem(c: &Connection, empresa: i64, fonte: &str, detalhe: Option<&str>) -> Result<()> {
    c.execute(
        "INSERT INTO origens (empresa_id, fonte, detalhe, em) VALUES (?1, ?2, ?3, ?4)",
        params![empresa, fonte, detalhe, agora()],
    )?;
    Ok(())
}

/// Refaz a linha da busca. Chamar depois de mudar a empresa, as pessoas ou os canais dela.
pub fn indexar(c: &Connection, id: i64) -> Result<()> {
    c.prepare_cached("DELETE FROM empresas_busca WHERE rowid = ?1")?.execute([id])?;
    c.prepare_cached(
        "INSERT INTO empresas_busca (rowid, texto)
         SELECT id, concat_ws(' ', nome, razao_social, atividade, cidade, uf,
            (SELECT group_concat(concat_ws(' ', nome, cargo), ' ') FROM contatos WHERE empresa_id = e.id),
            (SELECT group_concat(valor, ' ') FROM canais_contato WHERE empresa_id = e.id AND tipo = 'email'))
         FROM empresas e WHERE id = ?1",
    )?
    .execute([id])?;
    Ok(())
}

pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("DELETE FROM empresas WHERE id = ?1", [id])?, "a empresa")
}

const ONDE: &str = "
    (:cidade IS NULL OR e.cidade = :cidade)
    AND (:palavras IS NULL AND :digitos IS NULL
        OR e.id IN (SELECT rowid FROM empresas_busca WHERE empresas_busca MATCH :palavras)
        OR e.cnpj LIKE '%' || :digitos || '%'
        OR e.id IN (SELECT empresa_id FROM canais_contato WHERE tipo = 'telefone' AND valor LIKE '%' || :digitos || '%'))
    AND CASE :filtro
        WHEN 'semNegocio' THEN NOT EXISTS (SELECT 1 FROM negocios WHERE empresa_id = e.id)
        WHEN 'emAndamento' THEN EXISTS (SELECT 1 FROM negocios WHERE empresa_id = e.id AND situacao = 'aberto')
        WHEN 'clientes' THEN EXISTS (SELECT 1 FROM negocios WHERE empresa_id = e.id AND situacao = 'ganho')
        ELSE 1 END";

pub fn consultar(c: &Connection, q: &Consulta) -> Result<Lista> {
    // Cada palavra vale como começo de palavra: "pad ana" acha "Padaria da Ana".
    let normal = texto::normalizar(&q.busca);
    let palavras = (!normal.is_empty())
        .then(|| normal.split(' ').map(|p| format!("\"{p}\"*")).collect::<Vec<_>>().join(" "));
    // Sem letras e com quatro números ou mais, procura também em telefone e CNPJ.
    let digitos: String = q.busca.chars().filter(char::is_ascii_digit).collect();
    let digitos = (digitos.len() >= 4 && !q.busca.chars().any(char::is_alphabetic)).then_some(digitos);
    if palavras.is_none() && texto::limpo(&q.busca).is_some() {
        return Ok(Lista { total: 0, itens: vec![], cidades: cidades(c)? });
    }
    let chave = match q.ordem {
        Ordem::Nome => "e.nome_normal",
        // O banco compara letra por letra e, sem isto, deixaria "Águas" depois de "Zacarias".
        Ordem::Cidade => {
            c.create_scalar_function("normalizar", 1, FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC, |v| {
                Ok(v.get::<Option<String>>(0)?.map(|x| texto::normalizar(&x)))
            })?;
            "normalizar(e.cidade)"
        }
        // A mesma etapa que a tela mostra: a do negócio aberto e, sem ele, Cliente ou Perdido.
        Ordem::Etapa => "coalesce(
            (SELECT t.ordem FROM negocios n JOIN etapas t ON t.id = n.etapa_id
                WHERE n.empresa_id = e.id AND n.situacao = 'aberto' ORDER BY n.id DESC LIMIT 1),
            (SELECT min(iif(situacao = 'ganho', 1000000, 1000001)) FROM negocios WHERE empresa_id = e.id))",
        Ordem::ProximaTarefa => "(SELECT min(dia) FROM tarefas WHERE empresa_id = e.id AND concluida_em IS NULL)",
    };
    let sentido = if q.descendente { "DESC" } else { "ASC" };
    let filtro = match q.filtro {
        Filtro::Todas => "todas",
        Filtro::SemNegocio => "semNegocio",
        Filtro::EmAndamento => "emAndamento",
        Filtro::Clientes => "clientes",
    };
    let total = c.prepare_cached(&format!("SELECT count(*) FROM empresas e WHERE {ONDE}"))?.query_row(
        named_params! { ":cidade": q.cidade, ":palavras": palavras, ":digitos": digitos, ":filtro": filtro },
        |l| l.get(0),
    )?;
    let itens = listar(
        c,
        &format!(
            "SELECT e.id, e.nome, e.cidade, e.uf, e.atividade,
                (SELECT valor FROM canais_contato WHERE empresa_id = e.id AND tipo = 'telefone'
                    ORDER BY estado = 'confirmado' DESC, estado = 'semWhatsapp', id LIMIT 1) telefone,
                (SELECT t.nome FROM negocios n JOIN etapas t ON t.id = n.etapa_id
                    WHERE n.empresa_id = e.id AND n.situacao = 'aberto' ORDER BY n.id DESC LIMIT 1) etapa,
                (SELECT min(dia) FROM tarefas WHERE empresa_id = e.id AND concluida_em IS NULL) proxima
             FROM empresas e WHERE {ONDE} ORDER BY {chave} {sentido} NULLS LAST, e.nome_normal, e.id LIMIT :limite OFFSET :inicio"
        ),
        named_params! {
            ":cidade": q.cidade, ":palavras": palavras, ":digitos": digitos, ":filtro": filtro,
            ":limite": q.limite.min(500), ":inicio": q.inicio,
        },
        |l| {
            Ok(Item {
                id: l.get(0)?,
                nome: l.get(1)?,
                cidade: l.get(2)?,
                uf: l.get(3)?,
                atividade: l.get(4)?,
                telefone: l.get(5)?,
                etapa: l.get(6)?,
                proxima_tarefa: l.get(7)?,
            })
        },
    )?;
    Ok(Lista { total, itens, cidades: cidades(c)? })
}

fn cidades(c: &Connection) -> Result<Vec<String>> {
    let mut todas: Vec<String> = listar(c, "SELECT DISTINCT cidade FROM empresas WHERE cidade IS NOT NULL ORDER BY cidade", [], |l| l.get(0))?;
    todas.sort_by_cached_key(|x| texto::normalizar(x));
    Ok(todas)
}

fn ler_dados(l: &Row<'_>) -> rusqlite::Result<Dados> {
    let t = |i| l.get::<_, Option<String>>(i).map(Option::unwrap_or_default);
    Ok(Dados {
        nome: t(0)?,
        razao_social: t(1)?,
        cnpj: t(2)?,
        atividade: t(3)?,
        cidade: t(4)?,
        uf: t(5)?,
        endereco: t(6)?,
        site: t(7)?,
    })
}

pub fn dados(c: &Connection, id: i64) -> Result<Dados> {
    c.prepare_cached("SELECT nome, razao_social, cnpj, atividade, cidade, uf, endereco, site FROM empresas WHERE id = ?1")?
        .query_row([id], ler_dados)
        .optional()?
        .context("a empresa não existe mais")
}

pub fn abrir(c: &Connection, id: i64) -> Result<Ficha> {
    Ok(Ficha {
        id,
        bloqueada_em: bloqueios::da_empresa(c, id)?,
        dados: dados(c, id)?,
        origens: listar(c, "SELECT fonte, detalhe, em FROM origens WHERE empresa_id = ?1 ORDER BY id", [id], |l| {
            Ok(Origem { fonte: l.get(0)?, detalhe: l.get(1)?, em: l.get(2)? })
        })?,
        contatos: contatos::da_empresa(c, id)?,
        canais: contatos::canais_da_empresa(c, id)?,
        negocios: negocios::da_empresa(c, id)?,
        tarefas: tarefas::pendentes_da_empresa(c, id)?,
        campanhas: fila::da_empresa(c, id)?,
        eventos: eventos::da_empresa(c, id)?,
        repetidas: repetidas(c, id)?,
        pesquisa: achados::da_empresa(c, id)?,
        onde_parou: onde_parou::da_empresa(c, id)?,
    })
}

/// Outras empresas que parecem a mesma. CNPJs diferentes provam que não são.
fn repetidas(c: &Connection, id: i64) -> Result<Vec<Repetida>> {
    listar(
        c,
        "SELECT o.id, o.nome, o.cidade,
            CASE WHEN o.nome_normal = e.nome_normal THEN 'nome'
                 ELSE (SELECT a.tipo FROM canais_contato a JOIN canais_contato b USING (tipo, valor)
                       WHERE a.empresa_id = e.id AND b.empresa_id = o.id ORDER BY a.tipo DESC LIMIT 1) END igual
         FROM empresas e JOIN empresas o ON o.id <> e.id AND (e.cnpj IS NULL OR o.cnpj IS NULL)
         WHERE e.id = ?1 AND (
            o.nome_normal = e.nome_normal AND (e.cidade IS NULL OR o.cidade IS NULL OR e.cidade = o.cidade)
            OR o.id IN (SELECT b.empresa_id FROM canais_contato a JOIN canais_contato b USING (tipo, valor)
                        WHERE a.empresa_id = e.id))
         ORDER BY o.id LIMIT 5",
        [id],
        |l| Ok(Repetida { id: l.get(0)?, nome: l.get(1)?, cidade: l.get(2)?, igual: l.get(3)? }),
    )
}

/// Cidade, estado e endereço andam juntos. O que vier de outro lugar não completa o daqui: viraria um endereço que não existe.
fn mesmo_lugar(ficha: &Dados, novo: &Conferidos) -> bool {
    let combina = |a: &str, b: &Option<String>| a.is_empty() || b.as_deref().is_none_or(|b| texto::normalizar(a) == texto::normalizar(b));
    let mesmo_estado = novo.uf.as_deref() == Some(&ficha.uf);
    match &novo.cidade {
        // Só o estado, sem dizer a cidade, não prova que é o da cidade da ficha.
        None if !ficha.cidade.is_empty() => novo.uf.is_none() || mesmo_estado,
        Some(_) if ficha.cidade.is_empty() => (ficha.uf.is_empty() || mesmo_estado) && combina(&ficha.endereco, &novo.endereco),
        _ => combina(&ficha.cidade, &novo.cidade) && combina(&ficha.uf, &novo.uf),
    }
}

/// Preenche só o que está vazio. Verdadeiro se algo mudou.
pub fn completar(c: &Connection, id: i64, novo: &Dados) -> Result<bool> {
    let mut d = conferir(novo)?;
    let antes = dados(c, id)?;
    if !mesmo_lugar(&antes, &d) {
        (d.cidade, d.uf, d.endereco) = (None, None, None);
    }
    c.prepare_cached(
        "UPDATE empresas SET razao_social = coalesce(razao_social, ?2), cnpj = coalesce(cnpj, ?3),
            atividade = coalesce(atividade, ?4), cidade = coalesce(cidade, ?5), uf = coalesce(uf, ?6),
            endereco = coalesce(endereco, ?7), site = coalesce(site, ?8), atualizada_em = ?9 WHERE id = ?1",
    )?
    .execute(params![id, d.razao_social, d.cnpj, d.atividade, d.cidade, d.uf, d.endereco, d.site, agora()])?;
    if let Some(cnpj) = d.cnpj.as_ref().filter(|_| antes.cnpj.is_empty()) {
        bloqueios::ao_ganhar_canal(c, id, &bloqueios::do_cnpj(cnpj))?;
    }
    Ok(dados(c, id)? != antes)
}

/// Passa tudo de `remover` para `manter`. O que não couber nos campos fica escrito no histórico.
pub fn juntar(c: &Connection, manter: i64, remover: i64) -> Result<()> {
    if manter == remover {
        bail!("escolha duas empresas diferentes");
    }
    let (fica, sai) = (dados(c, manter)?, dados(c, remover)?);
    if !fica.cnpj.is_empty() && !sai.cnpj.is_empty() {
        bail!("as duas têm CNPJ, e eles são diferentes. São empresas distintas");
    }
    // O CNPJ é único, então sai de uma antes de entrar na outra.
    c.execute("UPDATE empresas SET cnpj = NULL WHERE id = ?1", [remover])?;
    completar(c, manter, &sai)?;
    let ficou = dados(c, manter)?;
    let sobras: Vec<String> = [
        ("Razão social", &ficou.razao_social, &sai.razao_social),
        ("Atividade", &ficou.atividade, &sai.atividade),
        ("Cidade", &ficou.cidade, &sai.cidade),
        ("Estado", &ficou.uf, &sai.uf),
        ("Endereço", &ficou.endereco, &sai.endereco),
        ("Site", &ficou.site, &sai.site),
    ]
    .iter()
    .filter(|(_, a, b)| !b.is_empty() && a != b)
    .map(|(rotulo, _, b)| format!("{rotulo}: {b}"))
    .collect();
    // Telefone repetido: a pessoa ligada a ele continua ligada.
    c.execute(
        "UPDATE canais_contato SET contato_id = coalesce(contato_id, (SELECT o.contato_id FROM canais_contato o
            WHERE o.empresa_id = ?2 AND o.tipo = canais_contato.tipo AND o.valor = canais_contato.valor))
         WHERE empresa_id = ?1",
        [manter, remover],
    )?;
    c.execute(
        "UPDATE eventos SET canal_id = (SELECT f.id FROM canais_contato s JOIN canais_contato f ON f.empresa_id = ?1 AND f.tipo = s.tipo AND f.valor = s.valor WHERE s.id = eventos.canal_id)
         WHERE empresa_id = ?2 AND EXISTS (SELECT 1 FROM canais_contato s JOIN canais_contato f ON f.empresa_id = ?1 AND f.tipo = s.tipo AND f.valor = s.valor WHERE s.id = eventos.canal_id)",
        [manter, remover],
    )?;
    c.execute("UPDATE OR IGNORE canais_contato SET empresa_id = ?1 WHERE empresa_id = ?2", [manter, remover])?;
    for tabela in ["contatos", "negocios", "eventos", "tarefas", "origens", "achados", "lidas", "conversas"] {
        c.execute(&format!("UPDATE {tabela} SET empresa_id = ?1 WHERE empresa_id = ?2"), [manter, remover])?;
    }
    c.execute("UPDATE OR IGNORE respostas_saindo SET empresa_id = ?1 WHERE empresa_id = ?2", [manter, remover])?;
    // Na mesma mensagem da mesma campanha, fica a linha mais adiantada: o que uma já recebeu não volta para a fila pela outra.
    // Sem WhatsApp vem por último, porque agora há outro telefone para tentar.
    const ADIANTADA: &str = "CASE X.estado WHEN 'enviado' THEN 5 WHEN 'aberto' THEN 4 WHEN 'pulado' THEN 3 WHEN 'cancelado' THEN iif(X.motivo = 'sem WhatsApp', 0, 2) ELSE 1 END";
    c.execute(
        &format!(
            "DELETE FROM fila WHERE id IN (SELECT iif({} > {}, f.id, s.id) FROM fila f JOIN fila s USING (campanha_id, passo) WHERE f.empresa_id = ?1 AND s.empresa_id = ?2)",
            ADIANTADA.replace("X.", "s."),
            ADIANTADA.replace("X.", "f.")
        ),
        [manter, remover],
    )?;
    c.execute("UPDATE OR IGNORE fila SET empresa_id = ?1 WHERE empresa_id = ?2", [manter, remover])?;
    // Os telefones das duas agora são de uma só, e o destino pode ter mudado.
    fila::mudou_o_telefone(c, manter)?;
    c.execute(
        "UPDATE empresas SET bloqueada_em = coalesce(bloqueada_em, (SELECT bloqueada_em FROM empresas WHERE id = ?2)),
            assumida_em = coalesce(assumida_em, (SELECT assumida_em FROM empresas WHERE id = ?2)) WHERE id = ?1",
        [manter, remover],
    )?;
    // Quem já respondeu a uma não recebe o retorno que estava marcado na outra.
    c.execute(
        "UPDATE fila SET estado = 'cancelado', motivo = ?2 WHERE empresa_id = ?1 AND estado = 'rascunho'
            AND EXISTS (SELECT 1 FROM fila x JOIN eventos v ON v.empresa_id = x.empresa_id AND v.em >= x.enviado_em
                WHERE x.empresa_id = ?1 AND x.campanha_id = fila.campanha_id AND x.estado = 'enviado' AND v.tipo = 'mensagemRecebida' AND v.automatica = 0)",
        params![manter, fila::RESPONDEU],
    )?;
    if bloqueios::da_empresa(c, manter)?.is_some() {
        fila::cancelar(c, manter, bloqueios::MOTIVO, true)?;
        // Os telefones que vieram da outra também não recebem mais.
        bloqueios::guardar_codigos(c, manter)?;
    }
    let mut nota = format!("Juntada com o cadastro \"{}\"", sai.nome);
    if !sobras.is_empty() {
        nota.push_str(&format!(", que tinha outros dados.\n{}", sobras.join("\n")));
    }
    eventos::anotar(c, manter, None, "juncao", &nota)?;
    apagar(c, remover)?;
    indexar(c, manter)
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, dados as novos, empresa};
    use super::*;

    fn buscar(c: &Connection, busca: &str) -> Vec<String> {
        let q = Consulta { busca: busca.into(), cidade: None, filtro: Filtro::Todas, inicio: 0, limite: 50, ordem: Ordem::Nome, descendente: false };
        let l = consultar(c, &q).unwrap();
        assert_eq!(l.total as usize, l.itens.len());
        l.itens.into_iter().map(|i| i.nome).collect()
    }

    #[test]
    fn busca_por_nome_pessoa_telefone_e_cnpj() {
        let (_d, b) = banco();
        let c = b.conexao();
        let d = Dados { cnpj: "11.222.333/0001-81".into(), ..novos("Padaria São João", "Goiânia") };
        let p = PrimeiroContato { nome: "Márcia Lima".into(), telefone: "62 99999-1234".into(), email: "m@pao.com".into() };
        let id = salvar(c, None, &d, Some(&p)).unwrap();
        empresa(&b, "Oficina Central");

        for q in ["sao", "PÃO", "joao pad", "marcia", "goiania sao", "99999-1234", "(62) 9999", "11.222.333", "m@pao.com"] {
            let esperado = if q == "PÃO" { vec!["Padaria São João"] } else { vec!["Padaria São João"] };
            assert_eq!(buscar(c, q), esperado, "{q}");
        }
        for q in ["xyz", "\"", "%%%%", "OR", "sao AND", "9876-5432"] {
            assert!(buscar(c, q).is_empty(), "{q}");
        }
        assert_eq!(buscar(c, "").len(), 2);

        salvar(c, Some(id), &novos("Confeitaria", "Goiânia"), None).unwrap();
        assert!(buscar(c, "padaria").is_empty());
        apagar(c, id).unwrap();
        assert!(buscar(c, "marcia").is_empty());
    }

    #[test]
    fn ordena_pelas_colunas_e_quem_nao_tem_o_dado_fica_no_fim() {
        let (_d, b) = banco();
        let c = b.conexao();
        let nova = |nome: &str, cidade: &str| salvar(c, None, &novos(nome, cidade), None).unwrap();
        let (a, z, m, s) = (nova("A", "Zacarias"), nova("Z", "Águas Lindas"), nova("M", "Goiânia"), nova("S", ""));
        let negocio = |empresa_id, etapa_id| negocios::salvar(c, None, &negocios::Novo { empresa_id, titulo: "Site".into(), valor_centavos: None, etapa_id }).unwrap();
        negocio(a, Some(5));
        negocio(z, Some(1));
        negocio(m, None);
        c.execute("UPDATE negocios SET situacao = 'ganho' WHERE empresa_id = ?1", [m]).unwrap();
        tarefas::salvar(c, None, Some(m), "Ligar", "2026-01-02", None).unwrap();
        tarefas::salvar(c, None, Some(z), "Ligar", "2026-01-10", None).unwrap();

        let ids = |ordem, descendente| {
            let q = Consulta { busca: String::new(), cidade: None, filtro: Filtro::Todas, inicio: 0, limite: 50, ordem, descendente };
            consultar(c, &q).unwrap().itens.into_iter().map(|i| i.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(Ordem::Nome, false), [a, m, s, z]);
        assert_eq!(ids(Ordem::Nome, true), [z, s, m, a]);
        assert_eq!(ids(Ordem::Cidade, false), [z, m, a, s]);
        assert_eq!(ids(Ordem::Cidade, true), [a, m, z, s]);
        assert_eq!(ids(Ordem::Etapa, false), [z, a, m, s]);
        assert_eq!(ids(Ordem::Etapa, true), [m, a, z, s]);
        assert_eq!(ids(Ordem::ProximaTarefa, false), [m, z, a, s]);
        assert_eq!(ids(Ordem::ProximaTarefa, true), [z, m, a, s]);
    }

    /// `cargo test --release ordenar_e_rapido -- --ignored --nocapture`
    #[test]
    #[ignore = "mede o tempo"]
    fn ordenar_e_rapido() {
        let (_d, b) = banco();
        let c = b.conexao();
        c.execute_batch("BEGIN").unwrap();
        for i in 0..20_000 {
            c.execute(
                "INSERT INTO empresas (nome, nome_normal, cidade, criada_em, atualizada_em) VALUES (?1, ?1, ?2, '2026-01-01', '2026-01-01')",
                params![format!("empresa {}", i * 7919 % 20_000), format!("Cidade {}", i % 5000)],
            )
            .unwrap();
        }
        c.execute_batch("COMMIT").unwrap();
        for ordem in [Ordem::Nome, Ordem::Cidade, Ordem::Etapa, Ordem::ProximaTarefa] {
            let t = std::time::Instant::now();
            let q = Consulta { busca: String::new(), cidade: None, filtro: Filtro::Todas, inicio: 0, limite: 100, ordem, descendente: false };
            consultar(c, &q).unwrap();
            eprintln!("{ordem:?}: {:?}", t.elapsed());
        }
    }

    #[test]
    fn cnpj_repetido_diz_de_quem_e() {
        let (_d, b) = banco();
        let d = |n| Dados { cnpj: "11222333000181".into(), ..novos(n, "") };
        let id = salvar(b.conexao(), None, &d("A"), None).unwrap();
        assert!(salvar(b.conexao(), None, &d("B"), None).unwrap_err().to_string().contains("\"A\""));
        salvar(b.conexao(), Some(id), &d("A2"), None).unwrap();
    }

    #[test]
    fn juntar_nao_perde_nada() {
        let (_d, b) = banco();
        let c = b.conexao();
        let p = |nome: &str, tel: &str| PrimeiroContato { nome: nome.into(), telefone: tel.into(), email: String::new() };
        let a = salvar(c, None, &Dados { atividade: "Padaria".into(), ..novos("Pão Bom", "Goiânia") }, Some(&p("", "62999991234"))).unwrap();
        let outra = Dados { atividade: "Confeitaria".into(), cnpj: "11222333000181".into(), ..novos("Pao bom", "") };
        let o = salvar(c, None, &outra, Some(&p("Ana", "62999991234"))).unwrap();
        contatos::salvar_canal(c, None, &NovoCanal::simples(o, None, Tipo::Telefone, "6232221234")).unwrap();
        negocios::salvar(c, None, &negocios::Novo { empresa_id: o, titulo: "Site".into(), valor_centavos: None, etapa_id: None }).unwrap();
        tarefas::salvar(c, None, Some(o), "Ligar", "2026-12-24", None).unwrap();
        eventos::registrar(c, o, None, "nota", "gostou").unwrap();
        assert_eq!(abrir(c, a).unwrap().repetidas[0].id, o);

        juntar(c, a, o).unwrap();
        let f = abrir(c, a).unwrap();
        assert_eq!((f.dados.nome.as_str(), f.dados.cnpj.as_str(), f.dados.atividade.as_str()), ("Pão Bom", "11222333000181", "Padaria"));
        assert_eq!((f.contatos.len(), f.canais.len(), f.negocios.len(), f.tarefas.len(), f.origens.len()), (1, 2, 1, 1, 2));
        assert_eq!(f.canais[0].contato_id, Some(f.contatos[0].id));
        assert!(f.eventos.iter().any(|e| e.texto.contains("Confeitaria")) && f.eventos.iter().any(|e| e.texto == "gostou"));
        assert!(f.repetidas.is_empty());
        assert!(abrir(c, o).is_err());
        assert_eq!(buscar(c, "ana"), ["Pão Bom"]);
    }

    #[test]
    fn juntar_nao_manda_de_novo_a_primeira_mensagem() {
        use super::super::campanhas::{self, Nova, Passo};
        for (recebeu_a_que_sai, respondeu) in [(true, false), (false, false), (true, true)] {
            let (_d, b) = banco();
            let c = b.conexao();
            let hoje = chrono::Local::now().date_naive();
            let com = |n: &str| salvar(c, None, &novos(n, "Goiânia"), Some(&PrimeiroContato { telefone: "62999991234".into(), ..Default::default() })).unwrap();
            let (a, o) = (com("Pão Bom"), com("Pao Bom"));
            let p = |dias, t: &str| Passo { dias, texto: t.into() };
            let k = campanhas::salvar(c, None, &Nova { nome: "x".into(), oferta: String::new(), passos: vec![p(0, "Oi"), p(2, "Viu?")] }).unwrap();
            let (recebeu, nao) = if recebeu_a_que_sai { (o, a) } else { (a, o) };
            campanhas::adicionar(c, k, &[recebeu], hoje).unwrap();
            let id = fila::do_dia(c, hoje, 20, "").unwrap().itens[0].id;
            fila::abrir(c, id, "Oi", hoje, 20).unwrap();
            fila::enviei(c, id, hoje).unwrap();
            campanhas::adicionar(c, k, &[nao], hoje).unwrap();
            if respondeu {
                eventos::registrar(c, nao, None, "mensagemRecebida", "Quero").unwrap();
            }
            juntar(c, a, o).unwrap();
            let linhas = listar(c, "SELECT passo, estado FROM fila WHERE empresa_id = ?1 ORDER BY passo", [a], |l| Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?))).unwrap();
            assert_eq!(linhas, [(1, "enviado".to_owned()), (2, if respondeu { "cancelado" } else { "rascunho" }.to_owned())], "só o retorno, se não respondeu");
        }
    }

    #[test]
    fn juntar_nao_mistura_cidade_de_uma_com_estado_da_outra() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = salvar(c, None, &novos("Pão Bom", "Goiânia"), None).unwrap();
        let o = salvar(c, None, &Dados { uf: "SP".into(), endereco: "Rua 1".into(), ..novos("Pão Bom", "Campinas") }, None).unwrap();
        juntar(c, a, o).unwrap();
        let f = abrir(c, a).unwrap();
        assert_eq!((f.dados.cidade.as_str(), f.dados.uf.as_str(), f.dados.endereco.as_str()), ("Goiânia", "", ""));
        assert!(f.eventos.iter().any(|e| ["Campinas", "SP", "Rua 1"].iter().all(|t| e.texto.contains(t))));

        // Sem a cidade, o estado e o endereço vêm juntos; na mesma cidade, completam.
        for cidade in ["", "GOIANIA"] {
            let x = salvar(c, None, &novos("X", cidade), None).unwrap();
            completar(c, x, &Dados { uf: "GO".into(), endereco: "Rua 2".into(), ..novos("X", "Goiânia") }).unwrap();
            let d = dados(c, x).unwrap();
            assert_eq!((d.uf.as_str(), d.endereco.as_str(), texto::normalizar(&d.cidade).as_str()), ("GO", "Rua 2", "goiania"));
        }
    }

    #[test]
    fn cnpjs_diferentes_nao_sao_repetidas_nem_se_juntam() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = salvar(c, None, &Dados { cnpj: "11222333000181".into(), ..novos("Rede", "Goiânia") }, None).unwrap();
        let o = salvar(c, None, &Dados { cnpj: "12ABC34501DE35".into(), ..novos("Rede", "Goiânia") }, None).unwrap();
        assert!(abrir(c, a).unwrap().repetidas.is_empty());
        assert!(juntar(c, a, o).is_err());
    }
}
