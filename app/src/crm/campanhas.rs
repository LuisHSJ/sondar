//! Campanhas: o que se oferece, a sequência de mensagens e as empresas que vão recebê-las.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, named_params, params};
use serde::{Deserialize, Serialize};

use super::nota::Motivo;
use super::{agora, exigir, fila, listar, texto};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Passo {
    /// Dias depois do envio anterior. No primeiro, não conta.
    pub dias: u32,
    pub texto: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Campanha {
    pub id: i64,
    pub nome: String,
    pub oferta: String,
    pub pausada: bool,
    pub passos: Vec<Passo>,
    pub empresas: i64,
    /// Empresas que já receberam pelo menos uma mensagem.
    pub abordadas: i64,
    pub responderam: i64,
    /// Mensagens que ainda vão aparecer em Hoje.
    pub na_fila: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Nova {
    pub nome: String,
    pub oferta: String,
    pub passos: Vec<Passo>,
}

pub const MAXIMO_PASSOS: usize = 6;

pub fn todas(c: &Connection) -> Result<Vec<Campanha>> {
    let mut campanhas = listar(
        c,
        "SELECT id, nome, coalesce(oferta, ''), pausada,
            (SELECT count(DISTINCT empresa_id) FROM fila WHERE campanha_id = p.id),
            (SELECT count(DISTINCT empresa_id) FROM fila WHERE campanha_id = p.id AND estado = 'enviado'),
            (SELECT count(DISTINCT f.empresa_id) FROM fila f JOIN eventos v ON v.empresa_id = f.empresa_id
                WHERE f.campanha_id = p.id AND f.estado = 'enviado' AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND v.em >= f.enviado_em),
            (SELECT count(*) FROM fila WHERE campanha_id = p.id AND estado IN ('rascunho', 'aberto'))
         FROM campanhas p WHERE apagada_em IS NULL ORDER BY pausada, id DESC",
        [],
        |l| {
            Ok(Campanha {
                id: l.get(0)?,
                nome: l.get(1)?,
                oferta: l.get(2)?,
                pausada: l.get(3)?,
                passos: vec![],
                empresas: l.get(4)?,
                abordadas: l.get(5)?,
                responderam: l.get(6)?,
                na_fila: l.get(7)?,
            })
        },
    )?;
    for p in &mut campanhas {
        p.passos = passos(c, p.id)?;
    }
    Ok(campanhas)
}

pub fn passos(c: &Connection, id: i64) -> Result<Vec<Passo>> {
    listar(c, "SELECT dias, texto FROM passos WHERE campanha_id = ?1 ORDER BY ordem", [id], |l| Ok(Passo { dias: l.get(0)?, texto: l.get(1)? }))
}

pub fn salvar(c: &Connection, id: Option<i64>, nova: &Nova) -> Result<i64> {
    let nome = texto::limpo(&nova.nome).context("escreva o nome da campanha")?;
    if nova.passos.is_empty() || nova.passos.len() > MAXIMO_PASSOS {
        bail!("a campanha precisa de 1 a {MAXIMO_PASSOS} mensagens");
    }
    let mut textos = vec![];
    for (i, p) in nova.passos.iter().enumerate() {
        let t = texto::limpo(&p.texto).with_context(|| format!("escreva a {}ª mensagem, ou retire-a", i + 1))?;
        if let Some(errado) = fila::desconhecido(&t) {
            bail!("a {}ª mensagem usa {{{errado}}}, que não existe", i + 1);
        }
        if i > 0 && !(1..=90).contains(&p.dias) {
            bail!("o retorno precisa ser de 1 a 90 dias depois");
        }
        textos.push(t);
    }
    let id = if let Some(id) = id {
        let n = c.execute("UPDATE campanhas SET nome = ?2, oferta = ?3 WHERE id = ?1 AND apagada_em IS NULL", params![id, nome, texto::limpo(&nova.oferta)])?;
        exigir(n, "a campanha")?;
        id
    } else {
        c.execute("INSERT INTO campanhas (nome, oferta, criada_em) VALUES (?1, ?2, ?3)", params![nome, texto::limpo(&nova.oferta), agora()])?;
        c.last_insert_rowid()
    };
    c.execute("DELETE FROM passos WHERE campanha_id = ?1", [id])?;
    for (i, (p, t)) in nova.passos.iter().zip(&textos).enumerate() {
        c.execute(
            "INSERT INTO passos (campanha_id, ordem, dias, texto) VALUES (?1, ?2, ?3, ?4)",
            params![id, i as i64 + 1, if i == 0 { 0 } else { p.dias }, t],
        )?;
    }
    c.execute(
        "UPDATE fila SET estado = 'cancelado', motivo = 'a mensagem saiu da campanha'
         WHERE campanha_id = ?1 AND estado = 'rascunho' AND passo > ?2",
        params![id, nova.passos.len() as i64],
    )?;
    Ok(id)
}

pub fn pausar(c: &Connection, id: i64, pausada: bool) -> Result<()> {
    exigir(c.execute("UPDATE campanhas SET pausada = ?2 WHERE id = ?1 AND apagada_em IS NULL", params![id, pausada])?, "a campanha")
}

/// Some da tela, e o que faltava sair não sai mais. O que já foi enviado continua no histórico, nos resultados e no limite do dia.
pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("UPDATE campanhas SET apagada_em = ?2 WHERE id = ?1 AND apagada_em IS NULL", params![id, agora()])?, "a campanha")?;
    c.execute("UPDATE fila SET estado = 'cancelado', motivo = 'a campanha foi apagada' WHERE campanha_id = ?1 AND estado IN ('rascunho', 'aberto')", [id])?;
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filtro {
    /// Nunca receberam mensagem nem têm negócio adiante no funil.
    Novas,
    Todas,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Consulta {
    pub id: i64,
    pub texto: String,
    pub cidade: Option<String>,
    pub filtro: Filtro,
    pub sem_site: bool,
    pub limite: u32,
}

#[derive(Debug, Serialize)]
pub struct Candidata {
    pub id: i64,
    pub nome: String,
    pub cidade: Option<String>,
    pub atividade: Option<String>,
    pub telefone: String,
    /// Outras empresas com o mesmo telefone: pode ser do contador.
    pub outras: i64,
    pub nota: Option<i64>,
    pub motivos: Vec<Motivo>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidatas {
    pub total: i64,
    /// Passariam no filtro, mas não têm telefone para o WhatsApp.
    pub sem_contato: i64,
    pub itens: Vec<Candidata>,
    pub cidades: Vec<String>,
}

/// Bloqueadas, já nesta campanha ou esperando mensagem de outra não aparecem.
const ONDE: &str = "e.bloqueada_em IS NULL
    AND NOT EXISTS (SELECT 1 FROM fila f WHERE f.empresa_id = e.id AND (f.campanha_id = :id OR f.estado IN ('rascunho', 'aberto')))
    AND (:cidade IS NULL OR e.cidade = :cidade)
    AND (:texto = '' OR e.nome_normal LIKE '%' || :texto || '%')
    AND (NOT :sem_site OR e.site IS NULL)
    AND (:todas OR NOT EXISTS (SELECT 1 FROM eventos WHERE empresa_id = e.id AND tipo IN ('mensagemEnviada', 'mensagemRecebida'))
        AND NOT EXISTS (SELECT 1 FROM negocios n WHERE n.empresa_id = e.id
            AND (n.situacao <> 'aberto' OR n.etapa_id <> (SELECT id FROM etapas ORDER BY ordem LIMIT 1))))";

pub fn candidatas(c: &Connection, q: &Consulta) -> Result<Candidatas> {
    let texto = texto::normalizar(&q.texto);
    let todas = matches!(q.filtro, Filtro::Todas);
    let contar = |fone: &str| -> Result<i64> {
        Ok(c.prepare_cached(&format!("SELECT count(*) FROM empresas e WHERE {ONDE} AND ({}) IS {fone} NULL", fila::MELHOR_CANAL))?.query_row(
            named_params! { ":id": q.id, ":cidade": q.cidade, ":texto": texto, ":sem_site": q.sem_site, ":todas": todas },
            |l| l.get(0),
        )?)
    };
    let itens = listar(
        c,
        &format!(
            "SELECT e.id, e.nome, e.cidade, e.atividade, (SELECT valor FROM canais_contato WHERE id = k), a.nota, a.motivos,
                (SELECT ({}) FROM canais_contato k WHERE k.id = e.k)
             FROM (SELECT e.*, ({}) k FROM empresas e WHERE {ONDE}) e
             LEFT JOIN achados a ON a.id = (SELECT id FROM achados WHERE empresa_id = e.id ORDER BY nota DESC, id LIMIT 1)
             WHERE k IS NOT NULL ORDER BY a.nota DESC, a.avaliacoes DESC, a.abertura DESC, e.nome_normal, e.id LIMIT :limite",
            fila::OUTRAS,
            fila::MELHOR_CANAL
        ),
        named_params! { ":id": q.id, ":cidade": q.cidade, ":texto": texto, ":sem_site": q.sem_site, ":todas": todas, ":limite": q.limite.min(500) },
        |l| {
            Ok(Candidata {
                id: l.get(0)?,
                nome: l.get(1)?,
                cidade: l.get(2)?,
                atividade: l.get(3)?,
                telefone: l.get(4)?,
                nota: l.get(5)?,
                motivos: fila::motivos(l.get(6)?),
                outras: l.get(7)?,
            })
        },
    )?;
    Ok(Candidatas {
        total: contar("NOT")?,
        sem_contato: contar("")?,
        itens,
        cidades: listar(c, "SELECT DISTINCT cidade FROM empresas WHERE cidade IS NOT NULL ORDER BY cidade", [], |l| l.get(0))?,
    })
}

/// Devolve quantas entraram. As que não podem mais receber são deixadas de fora.
pub fn adicionar(c: &Connection, id: i64, empresas: &[i64], hoje: chrono::NaiveDate) -> Result<u32> {
    entrar(c, id, empresas, true, hoje)
}

/// Para quem vem direto da busca: um cliente antigo que apareceu nela não recebe mensagem de primeiro contato.
pub fn adicionar_novas(c: &Connection, id: i64, empresas: &[i64], hoje: chrono::NaiveDate) -> Result<u32> {
    entrar(c, id, empresas, false, hoje)
}

fn entrar(c: &Connection, id: i64, empresas: &[i64], todas: bool, hoje: chrono::NaiveDate) -> Result<u32> {
    let existe: Option<i64> = c.query_row("SELECT id FROM campanhas WHERE id = ?1 AND apagada_em IS NULL", [id], |l| l.get(0)).optional()?;
    exigir(usize::from(existe.is_some()), "a campanha")?;
    let mut novas = 0;
    for e in empresas {
        novas += c
            .prepare_cached(&format!(
                "INSERT INTO fila (campanha_id, empresa_id, passo, dia)
                 SELECT :id, e.id, 1, :dia FROM empresas e WHERE e.id = :empresa AND {ONDE} AND ({}) IS NOT NULL",
                fila::MELHOR_CANAL
            ))?
            .execute(named_params! {
                ":id": id, ":empresa": e, ":dia": hoje.to_string(), ":cidade": None::<String>, ":texto": "", ":sem_site": false, ":todas": todas,
            })? as u32;
    }
    Ok(novas)
}
