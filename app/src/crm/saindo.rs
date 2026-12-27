//! Respostas que o app mandou e o WhatsApp ainda não confirmou. Gravadas antes de sair: se o app fechar no meio, a pessoa confere.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{agora, eventos, exigir};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saindo {
    pub id: i64,
    pub texto: String,
    pub em: String,
    /// O app não sabe se saiu, e a pessoa precisa conferir.
    pub duvida: bool,
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Option<Saindo>> {
    Ok(c.prepare_cached("SELECT id, texto, em, estado = 'duvida' FROM respostas_saindo WHERE empresa_id = ?1")?
        .query_row([empresa], |l| Ok(Saindo { id: l.get(0)?, texto: l.get(1)?, em: l.get(2)?, duvida: l.get(3)? }))
        .optional()?)
}

pub fn comecar(c: &Connection, empresa: i64, canal: i64, texto: &str, por_ia: bool) -> Result<i64> {
    match da_empresa(c, empresa)? {
        Some(s) if s.duvida => bail!("o app não sabe se a resposta anterior saiu. Confira no WhatsApp antes de enviar outra"),
        Some(_) => bail!("a resposta anterior ainda está saindo. Espere um instante"),
        None => {}
    }
    c.execute("INSERT INTO respostas_saindo (empresa_id, canal_id, texto, em, por_ia) VALUES (?1, ?2, ?3, ?4, ?5)", params![empresa, canal, texto, agora(), por_ia])?;
    Ok(c.last_insert_rowid())
}

/// O WhatsApp já disse o que houve com ela.
pub fn acabou(c: &Connection, id: i64) -> Result<()> {
    c.execute("DELETE FROM respostas_saindo WHERE id = ?1", [id])?;
    Ok(())
}

pub fn em_duvida(c: &Connection, id: i64) -> Result<()> {
    c.execute("UPDATE respostas_saindo SET estado = 'duvida' WHERE id = ?1", [id])?;
    Ok(())
}

pub fn conferir_interrompidas(c: &Connection) -> Result<()> {
    c.execute("UPDATE respostas_saindo SET estado = 'duvida'", [])?;
    Ok(())
}

/// A pessoa olhou no WhatsApp.
pub fn conferir(c: &Connection, id: i64, saiu: bool) -> Result<()> {
    let (empresa, canal, texto, em, por_ia): (i64, Option<i64>, String, String, bool) = c
        .query_row("SELECT empresa_id, canal_id, texto, em, por_ia FROM respostas_saindo WHERE id = ?1 AND estado = 'duvida'", [id], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?, l.get(4)?)))
        .optional()?
        .context("essa resposta já foi conferida. Atualize a tela")?;
    if saiu {
        eventos::anotar(c, empresa, None, "mensagemEnviada", &texto)?;
        exigir(c.execute("UPDATE eventos SET em = ?2, canal_id = ?3, por_ia = ?4 WHERE id = ?1", params![c.last_insert_rowid(), em, canal, por_ia])?, "a mensagem")?;
    }
    acabou(c, id)
}
