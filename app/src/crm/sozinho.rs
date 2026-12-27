//! O modo automático: a IA responde aos clientes sem ninguém ler antes. Começa desligado, e o que ela não sabe continua esperando a pessoa.

use anyhow::{Result, ensure};
use chrono::{Duration, Local, NaiveDateTime, TimeZone, Utc};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{agora, audios, automatica, conversa, eventos, exigir, fila, listar, texto};
use crate::banco::Banco;

const CHAVE: &str = "modoAutomatico";
/// Quem escreve em pedaços ainda pode mandar outra. Todas são lidas juntas.
const QUIETO: Duration = Duration::seconds(40);
/// Depois disto, responder sozinho seria estranho.
const VALE: Duration = Duration::hours(72);
/// Quanto esperar um áudio virar texto.
const OUVIR: Duration = Duration::minutes(10);
const TENTATIVAS: u32 = 3;
pub const DESPEDIDA: &str = "Tudo bem, não vou mais enviar mensagens. Agradeço o retorno!";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Modo {
    pub ligado: bool,
    /// O que chegou antes de ligar continua com a pessoa.
    pub desde: Option<String>,
    /// Respostas por dia, em cada conversa e no total.
    pub por_conversa: u32,
    pub por_dia: u32,
    /// Senão, vale o horário do envio das campanhas.
    pub a_qualquer_hora: bool,
    /// A IA também escreve as mensagens das campanhas, e elas saem sem ninguém ler, se o envio não pede aprovação.
    pub campanhas: bool,
}

impl Default for Modo {
    fn default() -> Self {
        Self { ligado: false, desde: None, por_conversa: 6, por_dia: 60, a_qualquer_hora: false, campanhas: false }
    }
}

impl Modo {
    pub fn ler(b: &Banco) -> Result<Self> {
        Ok(b.ler_configuracao(CHAVE)?.unwrap_or_default())
    }

    pub fn gravar(&self, b: &Banco) -> Result<()> {
        ensure!((1..=30).contains(&self.por_conversa), "o limite por conversa precisa ser de 1 a 30 respostas");
        ensure!((1..=300).contains(&self.por_dia), "o limite por dia precisa ser de 1 a 300 respostas");
        b.gravar_configuracao(CHAVE, self)
    }

    /// O que vem de uma cópia pode não ser um valor que o app aceite.
    pub fn desligar(b: &Banco) -> Result<()> {
        let modo = Self { ligado: false, desde: None, ..Self::ler(b).unwrap_or_default() };
        modo.gravar(b).or_else(|_| Self::default().gravar(b))
    }
}

/// Uma mensagem que o modo automático ainda pode responder.
#[derive(Debug, PartialEq, Eq)]
pub struct Espera {
    pub evento: i64,
    pub empresa: i64,
    pub nome: String,
    em: String,
}

fn em_utc(t: NaiveDateTime) -> String {
    conversa::utc(Local.from_local_datetime(&t).earliest().map_or_else(Utc::now, |t| t.to_utc()))
}

/// As mais antigas primeiro. Desligado, nenhuma.
pub fn esperando(c: &Connection, m: &Modo, agora: NaiveDateTime) -> Result<Vec<Espera>> {
    let Some(desde) = m.desde.as_ref().filter(|_| m.ligado) else { return Ok(vec![]) };
    listar(
        c,
        &format!(
            "SELECT v.id, e.id, e.nome, v.em {} AND v.em >= max(?1, ?2) AND v.passada IS NULL AND e.assumida_em IS NULL
                AND NOT EXISTS (SELECT 1 FROM respostas_saindo WHERE empresa_id = e.id) ORDER BY v.em, v.id LIMIT 200",
            eventos::ESPERAM
        ),
        params![desde, em_utc(agora - VALE)],
        |l| Ok(Espera { evento: l.get(0)?, empresa: l.get(1)?, nome: l.get(2)?, em: l.get(3)? }),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Passo {
    Responder,
    /// O cliente pediu para parar: não precisa da IA.
    Despedir,
    /// Por que fica com a pessoa.
    Passar(String),
}

/// Quantas a IA já respondeu hoje, no total ou em uma conversa.
pub fn feitas(c: &Connection, empresa: Option<i64>, agora: NaiveDateTime) -> Result<u32> {
    let inicio = fila::inicio_do_dia(agora.date())?;
    Ok(c.query_row("SELECT count(*) FROM eventos WHERE por_ia = 1 AND em >= ?1 AND (?2 IS NULL OR empresa_id = ?2)", params![inicio, empresa], |l| l.get(0))?)
}

/// O que o cliente mandou desde a última mensagem enviada.
fn novas(c: &Connection, empresa: i64) -> Result<Vec<String>> {
    listar(
        c,
        "SELECT texto FROM eventos v WHERE empresa_id = ?1 AND tipo = 'mensagemRecebida' AND automatica = 0
            AND NOT EXISTS (SELECT 1 FROM eventos m WHERE m.empresa_id = ?1 AND m.tipo = 'mensagemEnviada' AND (m.em, m.id) > (v.em, v.id)) ORDER BY em, id",
        [empresa],
        |l| l.get(0),
    )
}

/// O que a IA não tem como ler.
fn so_a_pessoa(t: &str) -> Option<&'static str> {
    match t.trim() {
        conversa::NAO_ABRIU => Some("chegou uma mensagem que o app não conseguiu abrir"),
        conversa::LIGACAO => Some("o cliente ligou"),
        audios::MARCA => Some("o áudio não virou texto"),
        "(Imagem)" => Some("chegou uma foto, e a IA não vê fotos"),
        "(Vídeo)" => Some("chegou um vídeo, e a IA não vê vídeos"),
        t if t.starts_with("(Documento)") => Some("chegou um documento, e a IA não lê documentos"),
        _ => None,
    }
}

/// A próxima conversa a cuidar, e o que fazer com ela.
pub fn proxima(c: &Connection, m: &Modo, agora: NaiveDateTime) -> Result<Option<(Espera, Passo)>> {
    let cheio = feitas(c, None, agora)? >= m.por_dia;
    let (quieta, ouvida) = (em_utc(agora - QUIETO), em_utc(agora - OUVIR));
    for e in esperando(c, m, agora)? {
        if e.em > quieta {
            continue;
        }
        let novas = novas(c, e.empresa)?;
        if novas.iter().any(|t| automatica::pediu_parar(t)) {
            return Ok(Some((e, Passo::Despedir)));
        }
        let falta_ouvir: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM audios a JOIN eventos v ON v.id = a.evento_id WHERE v.empresa_id = ?1 AND a.estado IN ('baixando', 'transcrever'))", [e.empresa], |l| l.get(0))?;
        if falta_ouvir && e.em > ouvida {
            continue;
        }
        if let Some(motivo) = novas.iter().find_map(|t| so_a_pessoa(t)) {
            return Ok(Some((e, Passo::Passar(motivo.into()))));
        }
        if feitas(c, Some(e.empresa), agora)? >= m.por_conversa {
            return Ok(Some((e, Passo::Passar(format!("a IA já respondeu {} hoje nesta conversa, que é o limite", if m.por_conversa == 1 { "1 vez".into() } else { format!("{} vezes", m.por_conversa) })))));
        }
        if !cheio {
            return Ok(Some((e, Passo::Responder)));
        }
    }
    Ok(None)
}

/// A mesma mensagem de novo, para o mesmo cliente, é sinal de que a IA não entendeu.
pub fn repetida(c: &Connection, empresa: i64, escrito: &str) -> Result<bool> {
    let normal = texto::normalizar(escrito);
    let ditas: Vec<String> =
        listar(c, "SELECT texto FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemEnviada' ORDER BY em DESC, id DESC LIMIT 12", [empresa], |l| l.get(0))?;
    Ok(ditas.iter().any(|t| texto::normalizar(t) == normal))
}

pub fn passar(c: &Connection, evento: i64, motivo: &str) -> Result<()> {
    exigir(c.execute("UPDATE eventos SET passada = ?2 WHERE id = ?1", params![evento, motivo])?, "a mensagem")
}

/// Verdadeiro se a IA não deve tentar de novo.
pub fn falhou(c: &Connection, evento: i64) -> Result<bool> {
    let n: u32 = c.query_row("UPDATE eventos SET falhas_ia = falhas_ia + 1 WHERE id = ?1 RETURNING falhas_ia", [evento], |l| l.get(0))?;
    Ok(n >= TENTATIVAS)
}

/// A pessoa passa a cuidar da conversa, ou devolve para a IA.
pub fn assumir(c: &Connection, empresa: i64, sim: bool) -> Result<()> {
    exigir(c.execute("UPDATE empresas SET assumida_em = iif(?2, coalesce(assumida_em, ?3), NULL) WHERE id = ?1", params![empresa, sim, agora()])?, "a empresa")
}

/// A mensagem `codigo` foi escrita pela pessoa no celular: não é da fila nem da IA.
pub fn a_mao(c: &Connection, codigo: &str) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS (SELECT 1 FROM lidas l JOIN eventos v ON v.id = l.evento_id WHERE l.codigo = ?1 AND v.tipo = 'mensagemEnviada' AND v.por_ia = 0
            AND NOT EXISTS (SELECT 1 FROM fila WHERE evento_id = v.id))", [codigo], |l| l.get(0))?)
}

/// A IA enviou a mensagem `codigo` sem ninguém ler antes.
pub fn marcar(c: &Connection, codigo: &str) -> Result<()> {
    exigir(c.execute("UPDATE eventos SET por_ia = 1 WHERE id = (SELECT evento_id FROM lidas WHERE codigo = ?1)", [codigo])?, "a mensagem")
}

/// Um "ok" ou "obrigado" no fim da conversa. Uma mensagem maior, ou com pergunta, a pessoa confere.
pub fn so_agradece(c: &Connection, empresa: i64) -> Result<bool> {
    let novas = novas(c, empresa)?;
    Ok(novas.iter().all(|t| t.chars().count() <= 40 && !t.contains('?')))
}

#[cfg(test)]
#[path = "sozinho_testes.rs"]
mod testes;
