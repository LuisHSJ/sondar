//! Os áudios das conversas. O texto de um áudio entra na própria mensagem: assim a busca, a IA e o aviso de quem pediu
//! para parar funcionam como nas mensagens escritas.

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{agora, eventos, exigir, fila, listar, texto};

pub const MARCA: &str = "(Áudio)";
/// O WhatsApp aceita até 16 MB de áudio.
pub const MAIOR: usize = 16 * 1024 * 1024;
/// Por quantos dias o som fica guardado. As cópias de segurança levam o banco inteiro.
const GUARDAR: u32 = 30;
const TENTATIVAS: u32 = 3;

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    pub estado: String,
    pub motivo: Option<String>,
    pub tem_som: bool,
    /// Dá para tentar de novo: ainda há o som, ou como baixar.
    pub repete: bool,
}

/// Chegou pelo aparelho, e a mensagem já está registrada.
pub fn chegou(c: &Connection, codigo: &str, chave: &[u8]) -> Result<()> {
    c.execute(
        "INSERT OR IGNORE INTO audios (evento_id, estado, criado_em, chave) SELECT evento_id, 'baixando', ?2, ?3 FROM lidas WHERE codigo = ?1 AND evento_id IS NOT NULL",
        params![codigo, agora(), chave],
    )?;
    Ok(())
}

pub fn tipo(som: &[u8]) -> Option<&'static str> {
    match som {
        [b'O', b'g', b'g', b'S', ..] => Some("audio/ogg"),
        [b'R', b'I', b'F', b'F', ..] => Some("audio/wav"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("audio/mp4"),
        [0xFF, b, ..] if b & 0xF6 == 0xF0 => Some("audio/aac"),
        [b'I', b'D', b'3', ..] => Some("audio/mpeg"),
        [0xFF, b, ..] if b & 0xE0 == 0xE0 => Some("audio/mpeg"),
        _ => None,
    }
}

/// Um arquivo que a pessoa pôs na conversa. Conta como mensagem do cliente.
pub fn juntar(c: &Connection, empresa: i64, som: &[u8]) -> Result<()> {
    ensure!(som.len() <= MAIOR, "o áudio tem mais de 16 MB");
    ensure!(tipo(som).is_some(), "esse arquivo não é um áudio que o app conheça. Use OGG, OPUS, MP3, M4A ou WAV");
    let repetido: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM audios a JOIN eventos v ON v.id = a.evento_id WHERE v.empresa_id = ?1 AND a.som = ?2)", params![empresa, som], |l| l.get(0))?;
    ensure!(!repetido, "esse áudio já está na conversa");
    eventos::anotar(c, empresa, None, "mensagemRecebida", MARCA)?;
    c.execute("INSERT INTO audios (evento_id, estado, criado_em, som) VALUES (?1, 'transcrever', ?2, ?3)", params![c.last_insert_rowid(), agora(), som])?;
    fila::respondeu(c, empresa)
}

pub fn por_baixar(c: &Connection) -> Result<Vec<(i64, Vec<u8>)>> {
    listar(c, "SELECT evento_id, chave FROM audios WHERE estado = 'baixando' AND chave IS NOT NULL ORDER BY evento_id LIMIT 20", [], |l| Ok((l.get(0)?, l.get(1)?)))
}

pub fn baixou(c: &Connection, evento: i64, som: &[u8]) -> Result<()> {
    if tipo(som).is_none() {
        return falhou(c, evento, "o app não conhece o formato desse áudio");
    }
    c.execute("UPDATE audios SET estado = 'transcrever', som = ?2, chave = NULL, tentativas = 0, motivo = NULL WHERE evento_id = ?1", params![evento, som])?;
    Ok(())
}

pub fn nao_baixou(c: &Connection, evento: i64) -> Result<()> {
    c.execute(
        "UPDATE audios SET tentativas = tentativas + 1, estado = iif(tentativas + 1 >= ?2, 'falhou', estado),
            motivo = iif(tentativas + 1 >= ?2, 'não deu para baixar', motivo) WHERE evento_id = ?1 AND estado = 'baixando'",
        params![evento, TENTATIVAS],
    )?;
    Ok(())
}

/// O próximo da vez. Conta a tentativa antes de começar: um áudio que derruba o app não pode derrubar para sempre.
pub fn comecar(c: &Connection) -> Result<Option<(i64, Vec<u8>)>> {
    c.execute(
        "UPDATE audios SET estado = 'falhou', motivo = 'não deu para passar para texto' WHERE estado = 'transcrever' AND tentativas >= ?1", [TENTATIVAS])?;
    Ok(c.query_row(
        "UPDATE audios SET tentativas = tentativas + 1 WHERE evento_id = (SELECT min(evento_id) FROM audios WHERE estado = 'transcrever' AND som IS NOT NULL)
         RETURNING evento_id, som", [], |l| Ok((l.get(0)?, l.get(1)?))).optional()?)
}

pub fn esperando(c: &Connection) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM audios WHERE estado = 'transcrever')", [], |l| l.get(0))?)
}

/// A mensagem pode ter sido apagada enquanto o texto saía.
pub fn transcrito(c: &Connection, evento: i64, resultado: Result<String, String>) -> Result<()> {
    let falado = match resultado {
        Ok(t) => t,
        Err(motivo) => return falhou(c, evento, &motivo),
    };
    let Some(falado) = texto::limpo(&falado) else { return falhou(c, evento, "o app não ouviu nenhuma fala") };
    if c.execute("UPDATE audios SET estado = 'pronto', motivo = NULL WHERE evento_id = ?1", [evento])? > 0 {
        c.execute("UPDATE eventos SET texto = ?2, passada = NULL WHERE id = ?1", params![evento, format!("{MARCA} {falado}")])?;
    }
    Ok(())
}

fn falhou(c: &Connection, evento: i64, motivo: &str) -> Result<()> {
    c.execute("UPDATE audios SET estado = 'falhou', motivo = ?2 WHERE evento_id = ?1", params![evento, motivo])?;
    Ok(())
}

pub fn tentar(c: &Connection, evento: i64) -> Result<()> {
    let n = c.execute(
        "UPDATE audios SET estado = iif(som IS NULL, 'baixando', 'transcrever'), motivo = NULL, tentativas = 0
         WHERE evento_id = ?1 AND estado = 'falhou' AND (som IS NOT NULL OR chave IS NOT NULL)", [evento])?;
    exigir(n, "o áudio")
}

/// O som, com o tipo dele.
pub fn ouvir(c: &Connection, evento: i64) -> Result<(&'static str, Vec<u8>)> {
    let som: Option<Vec<u8>> = c.query_row("SELECT som FROM audios WHERE evento_id = ?1", [evento], |l| l.get(0)).optional()?.flatten();
    let Some(som) = som else { bail!("o app não tem mais o som deste áudio. Ouça no WhatsApp") };
    Ok((tipo(&som).context("o app não conhece o formato desse áudio")?, som))
}

pub fn limpar(c: &Connection) -> Result<()> {
    c.execute(
        "UPDATE audios SET som = NULL, chave = NULL, estado = iif(estado = 'pronto', estado, 'falhou'),
            motivo = iif(estado = 'pronto', NULL, coalesce(motivo, 'o app guarda o som só por um tempo'))
         WHERE criado_em < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1) AND (som IS NOT NULL OR chave IS NOT NULL)",
        [format!("-{GUARDAR} days")],
    )?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::*;

    const SOM: &[u8] = b"OggS um som";

    fn audio(c: &Connection, e: i64) -> (String, Option<Audio>) {
        let v = eventos::da_empresa(c, e).unwrap().into_iter().find(|v| v.tipo == "mensagemRecebida").unwrap();
        (v.texto, v.audio)
    }

    #[test]
    fn o_arquivo_vira_mensagem_e_o_texto_entra_nela() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Pão Bom");
        assert!(juntar(c, e, b"MZ um programa").unwrap_err().to_string().contains("não é um áudio"));
        juntar(c, e, SOM).unwrap();
        assert!(juntar(c, e, SOM).unwrap_err().to_string().contains("já está"));
        assert_eq!(audio(c, e).0, MARCA);
        assert_eq!(eventos::sem_retorno(c).unwrap().len(), 1);

        let (id, som) = comecar(c).unwrap().unwrap();
        assert_eq!(som, SOM);
        transcrito(c, id, Ok("  Para de mandar mensagem. ".into())).unwrap();
        let (texto, a) = audio(c, e);
        assert_eq!(texto, "(Áudio) Para de mandar mensagem.");
        assert_eq!(a.unwrap(), Audio { estado: "pronto".into(), motivo: None, tem_som: true, repete: true });
        assert!(eventos::sem_retorno(c).unwrap()[0].pediu_parar);
        assert_eq!(ouvir(c, id).unwrap(), ("audio/ogg", SOM.to_vec()));
        assert!(!esperando(c).unwrap());
        eventos::apagar(c, id).unwrap();
        // Chegou tarde: a mensagem não existe mais.
        transcrito(c, id, Ok("oi".into())).unwrap();
        assert!(ouvir(c, id).is_err());
    }

    #[test]
    fn desiste_depois_de_algumas_e_a_pessoa_pode_tentar_de_novo() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Pão Bom");
        juntar(c, e, SOM).unwrap();
        for _ in 0..TENTATIVAS {
            assert!(comecar(c).unwrap().is_some());
        }
        assert!(comecar(c).unwrap().is_none());
        assert_eq!(audio(c, e).1.unwrap().estado, "falhou");
        let id = c.query_row("SELECT evento_id FROM audios", [], |l| l.get(0)).unwrap();
        tentar(c, id).unwrap();
        assert!(comecar(c).unwrap().is_some());
        transcrito(c, id, Ok("   ".into())).unwrap();
        assert!(audio(c, e).1.unwrap().motivo.unwrap().contains("nenhuma fala"));
    }

    #[test]
    fn o_som_sai_depois_de_um_tempo_e_o_texto_fica() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Pão Bom");
        juntar(c, e, SOM).unwrap();
        let (id, _) = comecar(c).unwrap().unwrap();
        transcrito(c, id, Ok("Oi".into())).unwrap();
        limpar(c).unwrap();
        assert!(ouvir(c, id).is_ok());
        c.execute("UPDATE audios SET criado_em = '2026-01-01T00:00:00Z'", []).unwrap();
        limpar(c).unwrap();
        assert_eq!(audio(c, e), ("(Áudio) Oi".into(), Some(Audio { estado: "pronto".into(), motivo: None, tem_som: false, repete: false })));
        assert!(ouvir(c, id).unwrap_err().to_string().contains("WhatsApp"));
    }
}
