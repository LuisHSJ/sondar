//! Fotos e documentos que chegam pelo WhatsApp. O nome, a miniatura e o conteúdo são de quem mandou: nada aqui é de confiança.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::arquivos::{self, FOTO, MAIOR, MINIATURA};
use super::{agora, exigir, listar};
use crate::canais::aparelho::Midia;
use crate::canais::leitura::Tipo;

pub const MAIOR_DOCUMENTO: u64 = 64 * 1024 * 1024;
/// Por quantos dias a foto fica no app. As cópias de segurança levam o banco inteiro.
const GUARDAR: u32 = 90;
const TENTATIVAS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Recebido {
    /// "esperando", "baixando", "pronto" ou "falhou".
    pub estado: String,
    pub motivo: Option<String>,
}

pub fn nome(tipo: Tipo, m: &Midia) -> String {
    if tipo == Tipo::Imagem {
        return format!("Foto de {}.jpg", chrono::Local::now().format("%d-%m-%Y"));
    }
    m.nome.as_deref().and_then(arquivos::nome_limpo).unwrap_or_else(|| "documento".into())
}

/// A mensagem já está registrada.
pub fn chegou(c: &Connection, codigo: &str, tipo: Tipo, m: &Midia) -> Result<()> {
    let evento: Option<i64> = c.query_row("SELECT evento_id FROM lidas WHERE codigo = ?1", [codigo], |l| l.get(0)).optional()?.flatten();
    let Some(evento) = evento else { return Ok(()) };
    let foto = tipo == Tipo::Imagem;
    let miniatura = m.miniatura.as_ref().filter(|m| arquivos::e_jpeg(m) && m.len() <= MINIATURA);
    let limite = if foto { MAIOR as u64 } else { MAIOR_DOCUMENTO };
    let grande = (m.tamanho > limite).then(|| format!("tem mais de {} MB. Abra no WhatsApp", limite / 1024 / 1024));
    c.execute(
        "INSERT OR IGNORE INTO anexos (evento_id, nome, tipo, tamanho, miniatura) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![evento, nome(tipo, m), if foto { FOTO } else { "application/octet-stream" }, i64::try_from(m.tamanho).unwrap_or(i64::MAX), miniatura],
    )?;
    c.execute(
        "INSERT OR IGNORE INTO recebidos (evento_id, estado, motivo, criado_em, foto, chave) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![evento, if grande.is_some() { "falhou" } else if foto { "baixando" } else { "esperando" }, grande, agora(), foto, Some(&m.chave).filter(|_| grande.is_none())],
    )?;
    Ok(())
}

pub fn por_baixar(c: &Connection) -> Result<Vec<(i64, Tipo, Vec<u8>)>> {
    listar(c, "SELECT evento_id, foto, chave FROM recebidos WHERE estado = 'baixando' AND chave IS NOT NULL ORDER BY foto, evento_id LIMIT 20", [], |l| {
        Ok((l.get(0)?, if l.get(1)? { Tipo::Imagem } else { Tipo::Documento }, l.get(2)?))
    })
}

pub fn conhece(c: &Connection, evento: i64) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM recebidos WHERE evento_id = ?1)", [evento], |l| l.get(0))?)
}

/// Os formatos de foto que a janela mostra. Um desenho com código dentro, como o SVG, não passa.
fn formato(b: &[u8]) -> Option<&'static str> {
    match b {
        [0xFF, 0xD8, 0xFF, ..] => Some(FOTO),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// A foto fica no banco. Do documento, volta o nome: ele vai para a pasta Downloads.
pub fn baixou(c: &Connection, evento: i64, bytes: &[u8]) -> Result<Option<String>> {
    let pedido: Option<(bool, String)> = c
        .query_row("SELECT r.foto, x.nome FROM recebidos r JOIN anexos x USING (evento_id) WHERE evento_id = ?1 AND r.estado = 'baixando'", [evento], |l| Ok((l.get(0)?, l.get(1)?)))
        .optional()?;
    let Some((foto, nome)) = pedido else { return Ok(None) };
    if foto && formato(bytes).is_none() {
        c.execute("UPDATE recebidos SET estado = 'falhou', motivo = 'o app não conhece o formato dessa foto', chave = NULL WHERE evento_id = ?1", [evento])?;
        return Ok(None);
    }
    c.execute("UPDATE anexos SET tamanho = ?2 WHERE evento_id = ?1", params![evento, i64::try_from(bytes.len())?])?;
    if foto {
        c.execute("UPDATE recebidos SET estado = 'pronto', bytes = ?2, chave = NULL, tentativas = 0, motivo = NULL WHERE evento_id = ?1", params![evento, bytes])?;
        return Ok(None);
    }
    c.execute("UPDATE recebidos SET estado = 'esperando', tentativas = 0, motivo = NULL WHERE evento_id = ?1", [evento])?;
    Ok(Some(nome))
}

/// A foto é tentada de novo sozinha. No documento, a pessoa está esperando: ela decide.
pub fn nao_baixou(c: &Connection, evento: i64) -> Result<()> {
    c.execute(
        "UPDATE recebidos SET tentativas = tentativas + 1, estado = iif(NOT foto OR tentativas + 1 >= ?2, 'falhou', estado),
            motivo = iif(NOT foto OR tentativas + 1 >= ?2, 'não deu para baixar. Se continuar assim, abra no WhatsApp', motivo) WHERE evento_id = ?1 AND estado = 'baixando'",
        params![evento, TENTATIVAS],
    )?;
    Ok(())
}

/// O nome e o conteúdo, se o app já tem. `None`: foi pedido, e chega depois.
pub fn pedir(c: &Connection, evento: i64, conectado: bool) -> Result<Option<(String, Vec<u8>)>> {
    let achado: Option<(String, Option<Vec<u8>>, bool)> = c
        .query_row("SELECT x.nome, r.bytes, r.chave IS NOT NULL FROM recebidos r JOIN anexos x USING (evento_id) WHERE evento_id = ?1", [evento], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)))
        .optional()?;
    let (nome, bytes, tem_chave) = achado.context("esse arquivo não existe mais. Atualize a tela")?;
    if let Some(bytes) = bytes {
        return Ok(Some((nome, bytes)));
    }
    ensure!(tem_chave, "o app não tem mais este arquivo. Abra no WhatsApp");
    ensure!(conectado, "conecte o WhatsApp para baixar o arquivo");
    exigir(c.execute("UPDATE recebidos SET estado = 'baixando', motivo = NULL, tentativas = 0 WHERE evento_id = ?1", [evento])?, "o arquivo")?;
    Ok(None)
}

/// A foto, com o tipo dela.
pub fn ver(c: &Connection, evento: i64) -> Result<(&'static str, Vec<u8>)> {
    let bytes: Option<Vec<u8>> = c.query_row("SELECT bytes FROM recebidos WHERE evento_id = ?1", [evento], |l| l.get(0)).optional()?.flatten();
    let Some(bytes) = bytes else { bail!("o app não tem mais esta foto. Veja no WhatsApp") };
    Ok((formato(&bytes).context("o app não conhece o formato dessa foto")?, bytes))
}

/// Ao abrir os dados. Um documento pedido antes de o app fechar não abre sozinho agora.
pub fn limpar(c: &Connection) -> Result<()> {
    c.execute("UPDATE recebidos SET estado = 'esperando' WHERE estado = 'baixando' AND NOT foto", [])?;
    c.execute(
        "UPDATE recebidos SET bytes = NULL, chave = NULL, estado = 'falhou', motivo = 'o app guarda o arquivo só por um tempo. Veja no WhatsApp'
         WHERE criado_em < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1) AND (bytes IS NOT NULL OR chave IS NOT NULL)",
        [format!("-{GUARDAR} days")],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- no disco

/// Só o que se lê ou se vê. Programa, atalho, página e documento com macro a pessoa abre por conta própria.
const ABRE: [&str; 23] = [
    "pdf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv", "jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "mp4", "mov", "mp3", "m4a", "ogg", "wav",
];

pub fn pode_abrir(caminho: &Path) -> bool {
    caminho.extension().and_then(|e| e.to_str()).is_some_and(|e| ABRE.contains(&e.to_ascii_lowercase().as_str()))
}

/// Dois-pontos esconderiam o conteúdo dentro de outro arquivo, e alguns nomes são de aparelhos no Windows.
fn nome_no_disco(nome: &str) -> String {
    let limpo: String = arquivos::nome_limpo(nome).unwrap_or_default().chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c }).collect();
    // O Windows tira pontos e espaços do fim, e a extensão conferida seria outra.
    let limpo = limpo.trim_end_matches(['.', ' ']);
    let raiz = limpo.split('.').next().unwrap_or_default().trim().to_ascii_uppercase();
    let reservado = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&raiz.as_str()) || (raiz.chars().count() == 4 && (raiz.starts_with("COM") || raiz.starts_with("LPT")));
    if limpo.is_empty() { "arquivo".into() } else if reservado { format!("_{limpo}") } else { limpo.into() }
}

/// Nunca escreve por cima do que a pessoa tem. O mesmo arquivo aberto duas vezes fica um só.
pub fn gravar(pasta: &Path, nome: &str, bytes: &[u8]) -> Result<PathBuf> {
    let nome = nome_no_disco(nome);
    let (raiz, fim) = nome.rsplit_once('.').map_or((nome.as_str(), String::new()), |(r, f)| (r, format!(".{f}")));
    for n in 1..1000 {
        let caminho = pasta.join(if n == 1 { nome.clone() } else { format!("{raiz} ({n}){fim}") });
        match std::fs::File::create_new(&caminho) {
            Ok(mut f) => {
                f.write_all(bytes).and_then(|()| f.sync_all()).inspect_err(|_| _ = std::fs::remove_file(&caminho)).context("não foi possível guardar o arquivo")?;
                drop(f);
                // Avisa o Windows de que veio da internet: o Office abre protegido. Um disco que não guarda isso ainda serve.
                let _ = std::fs::write(format!("{}:Zone.Identifier", caminho.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
                return Ok(caminho);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let igual = std::fs::metadata(&caminho).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64) && std::fs::read(&caminho).is_ok_and(|b| b == bytes);
                if igual {
                    return Ok(caminho);
                }
            }
            Err(e) => return Err(e).context("não foi possível guardar o arquivo"),
        }
    }
    bail!("há arquivos demais com esse nome na pasta Downloads")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_nome_de_quem_mandou_nao_escapa_da_pasta_nem_engana() {
        for (veio, fica) in [
            ("..\\..\\x.pdf", "x.pdf"), ("a.pdf:b.exe", "a.pdf_b.exe"), ("a.exe. .", "a.exe"), ("NUL.pdf", "_NUL.pdf"), ("com1", "_com1"), ("...", "arquivo"),
            ("proposta\u{202e}fdp.exe", "propostafdp.exe"), ("Contrato 2026.pdf", "Contrato 2026.pdf"),
        ] {
            assert_eq!(nome_no_disco(veio), fica);
        }
        assert!(pode_abrir(Path::new("a.PDF")) && pode_abrir(Path::new("a.b.docx")));
        for ruim in ["a.exe", "a.pdf.exe", "a.lnk", "a.docm", "a.html", "a.svg", "a.url", "a", "pdf", "a.zip", "a.hta", "a.js"] {
            assert!(!pode_abrir(Path::new(ruim)), "{ruim}");
        }
    }

    #[test]
    fn nao_escreve_por_cima_e_marca_que_veio_da_internet() {
        let d = tempfile::tempdir().unwrap();
        let a = gravar(d.path(), "c.pdf", b"um").unwrap();
        assert_eq!(gravar(d.path(), "c.pdf", b"um").unwrap(), a);
        let b = gravar(d.path(), "c.pdf", b"outro").unwrap();
        assert_eq!((b.file_name().unwrap().to_str().unwrap(), std::fs::read(&a).unwrap()), ("c (2).pdf", b"um".to_vec()));
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", b.display())).unwrap().contains("ZoneId=3"));
    }
}
