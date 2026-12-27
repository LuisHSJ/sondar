//! Quem escreveu no WhatsApp conectado e não está no cadastro. O app avisa que alguém escreveu, sem guardar o que foi dito.

use anyhow::{Context, Result};
use chrono::{Days, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{bloqueios, contatos, conversa, eventos, fila, listar, texto};
use crate::canais::aparelho::Recebida;
use crate::canais::leitura::Tipo;

/// Por quantos dias um número fica à vista. O que chega mais velho que isto nem entra.
const A_VISTA: u64 = 14;
const LID: &str = "lid:";
const SEM_TEXTO: &str = "(Escreveu pelo WhatsApp antes de entrar no cadastro. Leia a mensagem no celular)";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Novo {
    pub id: i64,
    /// `None`: o WhatsApp não informou o telefone.
    pub numero: Option<String>,
    pub em: String,
}

/// Verdadeiro se a lista mudou.
pub fn chegou(c: &Connection, r: &Recebida) -> Result<bool> {
    let limite = Utc::now() - Days::new(A_VISTA);
    c.execute("DELETE FROM numeros_novos WHERE ignorado = 0 AND em < ?1", [conversa::utc(limite)])?;
    // Ligação de estranho costuma ser golpe ou engano.
    if r.minha || r.em < limite || r.tipo == Tipo::Ligacao {
        return Ok(false);
    }
    let Some(chave) = r.numero.clone().or_else(|| r.lid.as_ref().map(|l| format!("{LID}{l}"))) else { return Ok(false) };
    let ignorado: bool = c.query_row("SELECT EXISTS (SELECT 1 FROM numeros_novos WHERE chave = ?1 AND ignorado)", [bloqueios::codigo(c, &chave)?], |l| l.get(0))?;
    if ignorado || bloqueios::tem(c, &chave)? {
        return Ok(false);
    }
    c.execute(
        "INSERT INTO numeros_novos (chave, em) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET em = max(em, excluded.em)",
        params![chave, conversa::utc(r.em.min(Utc::now()))],
    )?;
    Ok(true)
}

/// Os mais recentes primeiro. Quem já entrou no cadastro por outro caminho não aparece.
pub fn novos(c: &Connection) -> Result<Vec<Novo>> {
    let limite = conversa::utc(Utc::now() - Days::new(A_VISTA));
    let todos = listar(c, "SELECT id, chave, em FROM numeros_novos WHERE ignorado = 0 AND em >= ?1 ORDER BY em DESC, id DESC LIMIT 50", [limite], |l| {
        let chave: String = l.get(1)?;
        Ok(Novo { id: l.get(0)?, numero: (!chave.starts_with(LID)).then_some(chave), em: l.get(2)? })
    })?;
    let mut novos = vec![];
    for n in todos {
        if match &n.numero { Some(f) => conversa::do_numero(c, f)?.is_empty(), None => true } {
            novos.push(n);
        }
    }
    Ok(novos)
}

/// `empresa`: de quem é o número. `None`: não é cliente, e o app não avisa mais.
pub fn resolver(c: &Connection, id: i64, empresa: Option<i64>) -> Result<()> {
    let (chave, em): (String, String) = c
        .query_row("SELECT chave, em FROM numeros_novos WHERE id = ?1 AND ignorado = 0", [id], |l| Ok((l.get(0)?, l.get(1)?)))
        .optional()?
        .context("esse número já foi resolvido. Atualize a tela")?;
    let Some(empresa) = empresa else {
        c.execute("UPDATE numeros_novos SET chave = ?2, ignorado = 1 WHERE id = ?1", params![id, bloqueios::codigo(c, &chave)?])?;
        return Ok(());
    };
    let mut canal = None;
    if let Some(lid) = chave.strip_prefix(LID) {
        conversa::ligar_lid(c, lid, empresa)?;
    } else {
        if !conversa::do_numero(c, &chave)?.contains(&empresa) {
            let fone = texto::telefone(&format!("+{chave}"))?.context("o número não é válido")?;
            contatos::acrescentar_canal(c, empresa, None, "telefone", &fone)?;
        }
        canal = conversa::canal_do_numero(c, empresa, &chave)?;
    }
    c.execute("DELETE FROM numeros_novos WHERE id = ?1", [id])?;
    eventos::anotar(c, empresa, None, "mensagemRecebida", SEM_TEXTO)?;
    c.execute("UPDATE eventos SET em = ?2, canal_id = ?3 WHERE id = ?1", params![c.last_insert_rowid(), em, canal])?;
    fila::respondeu(c, empresa)
}
