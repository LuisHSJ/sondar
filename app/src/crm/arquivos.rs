//! Fotos e documentos que vão junto das mensagens, e os materiais que a pessoa deixa prontos.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::recebidos::Recebido;
use super::{exigir, listar, texto};

pub const FOTO: &str = "image/jpeg";
pub const MARCA_FOTO: &str = "(Imagem)";
pub const MARCA_DOCUMENTO: &str = "(Documento)";
pub const MAIOR: usize = 16 * 1024 * 1024;
/// O WhatsApp corta uma legenda maior que isto.
const LEGENDA: usize = 1024;
/// Vai dentro da própria mensagem, que tem de ser pequena.
pub const MINIATURA: usize = 32 * 1024;
const MAXIMO: i64 = 30;
/// Os materiais ficam no banco, e cada cópia de segurança leva todos.
const TODOS: i64 = 100 * 1024 * 1024;
const MAXIMO_LETRAS: usize = 1000;

#[derive(Clone, PartialEq, Eq)]
pub struct Arquivo {
    pub nome: String,
    pub tipo: String,
    pub bytes: Arc<Vec<u8>>,
    pub miniatura: Option<Vec<u8>>,
}

/// Sem o nome nem o conteúdo: podem ir parar num registro.
impl std::fmt::Debug for Arquivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Arquivo({}, {} bytes)", self.tipo, self.bytes.len())
    }
}

impl Arquivo {
    /// Só a foto que a interface preparou. Outra imagem vai como documento.
    pub fn foto(&self) -> bool {
        self.tipo == FOTO
    }
}

/// Um arquivo que a pessoa escolheu, com o conteúdo em base64.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Escolhido {
    nome: String,
    tipo: String,
    dados: String,
    miniatura: Option<String>,
}

pub fn e_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// Sem caminho, sem letra invisível e sem a que inverte a ordem, que faria um programa parecer um PDF.
pub fn nome_limpo(nome: &str) -> Option<String> {
    let curto = nome.rsplit(['/', '\\']).next().unwrap_or_default();
    let limpo: String = curto.chars().filter(|c| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')).collect();
    let limpo = limpo.trim();
    let letras = limpo.chars().count();
    match limpo.rsplit_once('.') {
        _ if limpo.is_empty() => None,
        // A extensão é o que faz o arquivo abrir do outro lado.
        Some((n, fim)) if letras > 120 && fim.chars().count() <= 10 => Some(format!("{}.{fim}", n.chars().take(109).collect::<String>())),
        _ => Some(limpo.chars().take(120).collect()),
    }
}

pub fn abrir(e: &Escolhido) -> Result<Arquivo> {
    ensure!(e.dados.len() <= MAIOR / 3 * 4 + 8, "o arquivo tem mais de 16 MB");
    let bytes = BASE64_STANDARD.decode(&e.dados).context("o arquivo não chegou inteiro. Tente de novo")?;
    ensure!(!bytes.is_empty(), "o arquivo está vazio");
    ensure!(bytes.len() <= MAIOR, "o arquivo tem mais de 16 MB");
    let certo = e.tipo.len() <= 120 && e.tipo.split('/').count() == 2 && e.tipo.bytes().all(|b| b.is_ascii_alphanumeric() || b"/.+-_".contains(&b));
    let tipo = if certo && (e.tipo != FOTO || e_jpeg(&bytes)) { e.tipo.clone() } else { "application/octet-stream".into() };
    let miniatura = e.miniatura.as_ref().and_then(|m| BASE64_STANDARD.decode(m).ok()).filter(|m| e_jpeg(m) && m.len() <= MINIATURA);
    Ok(Arquivo { nome: nome_limpo(&e.nome).context("o arquivo está sem nome")?, tipo, bytes: Arc::new(bytes), miniatura })
}

/// Largura e altura, que o celular usa para reservar o espaço antes de baixar a foto.
pub fn medidas(jpeg: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    loop {
        let [0xFF, marca, a, b] = *jpeg.get(i..i + 4)? else { return None };
        if matches!(marca, 0xC0..=0xCF) && !matches!(marca, 0xC4 | 0xC8 | 0xCC) {
            let m = jpeg.get(i + 5..i + 9)?;
            return Some((u32::from(m[2]) << 8 | u32::from(m[3]), u32::from(m[0]) << 8 | u32::from(m[1])));
        }
        i += 2 + (usize::from(a) << 8 | usize::from(b));
    }
}

pub fn conferir_legenda(escrito: &str) -> Result<()> {
    ensure!(escrito.chars().count() <= LEGENDA, "o texto que vai com o arquivo passou de {LEGENDA} letras");
    Ok(())
}

/// Como a mensagem fica no histórico.
pub fn no_historico(a: &Arquivo, legenda: &str) -> String {
    let (marca, separa) = if a.foto() { (MARCA_FOTO.to_owned(), " ") } else { (format!("{MARCA_DOCUMENTO} {}", a.nome), "\n") };
    if legenda.is_empty() { marca } else { format!("{marca}{separa}{legenda}") }
}

// ---------------------------------------------------------------- nas conversas

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Anexo {
    pub nome: String,
    pub foto: bool,
    pub tamanho: i64,
    /// Um endereço "data:", pronto para a tela.
    pub miniatura: Option<String>,
    /// Chegou do WhatsApp. `None`: é um arquivo da própria pessoa.
    pub recebido: Option<Recebido>,
}

pub fn na_tela(miniatura: Option<Vec<u8>>) -> Option<String> {
    miniatura.map(|m| format!("data:{FOTO};base64,{}", BASE64_STANDARD.encode(m)))
}

pub fn anexar(c: &Connection, evento: i64, a: &Arquivo) -> Result<()> {
    c.execute(
        "INSERT INTO anexos (evento_id, nome, tipo, tamanho, miniatura) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![evento, a.nome, a.tipo, i64::try_from(a.bytes.len())?, a.miniatura],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- materiais

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Material {
    pub id: i64,
    pub titulo: String,
    pub quando: String,
    pub texto: String,
    /// Sem arquivo, o material é só o texto.
    pub arquivo: Option<Anexo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NovoMaterial {
    titulo: String,
    quando: String,
    texto: String,
    /// `None` ao editar: o que havia continua.
    arquivo: Option<Escolhido>,
}

pub fn materiais(c: &Connection) -> Result<Vec<Material>> {
    listar(
        c,
        "SELECT id, titulo, coalesce(quando, ''), coalesce(texto, ''), nome, tipo, coalesce(length(bytes), 0), miniatura FROM materiais ORDER BY titulo COLLATE NOCASE, id",
        [],
        |l| {
            let nome: Option<String> = l.get(4)?;
            let arquivo = nome
                .map(|nome| Ok::<_, rusqlite::Error>(Anexo { nome, foto: l.get::<_, String>(5)? == FOTO, tamanho: l.get(6)?, miniatura: na_tela(l.get(7)?), recebido: None }))
                .transpose()?;
            Ok(Material { id: l.get(0)?, titulo: l.get(1)?, quando: l.get(2)?, texto: l.get(3)?, arquivo })
        },
    )
}

pub fn salvar(c: &Connection, id: Option<i64>, m: &NovoMaterial) -> Result<()> {
    let titulo = texto::limpo(&m.titulo).context("dê um nome ao material")?;
    ensure!([&m.titulo, &m.quando, &m.texto].iter().all(|t| t.chars().count() <= MAXIMO_LETRAS), "um dos textos passou de 1.000 letras");
    let (quando, escrito) = (texto::limpo(&m.quando), texto::limpo(&m.texto));
    let novo = m.arquivo.as_ref().map(abrir).transpose()?;
    let id = match id {
        Some(id) => {
            let tem: Option<bool> = c.query_row("SELECT bytes IS NOT NULL FROM materiais WHERE id = ?1", [id], |l| l.get(0)).optional()?;
            let tem = tem.context("esse material não existe mais. Atualize a tela")?;
            ensure!(tem || novo.is_some() || escrito.is_some(), "escolha um arquivo ou escreva um texto");
            c.execute("UPDATE materiais SET titulo = ?2, quando = ?3, texto = ?4 WHERE id = ?1", params![id, titulo, quando, escrito])?;
            id
        }
        None => {
            ensure!(novo.is_some() || escrito.is_some(), "escolha um arquivo ou escreva um texto");
            let quantos: i64 = c.query_row("SELECT count(*) FROM materiais", [], |l| l.get(0))?;
            ensure!(quantos < MAXIMO, "dá para guardar até {MAXIMO} materiais. Apague um para pôr outro");
            // O texto vazio só cobre o instante até o arquivo entrar.
            c.execute("INSERT INTO materiais (titulo, quando, texto) VALUES (?1, ?2, coalesce(?3, ''))", params![titulo, quando, escrito])?;
            c.last_insert_rowid()
        }
    };
    if let Some(a) = novo {
        c.execute(
            "UPDATE materiais SET nome = ?2, tipo = ?3, bytes = ?4, miniatura = ?5, texto = nullif(texto, '') WHERE id = ?1",
            params![id, a.nome, a.tipo, a.bytes.as_slice(), a.miniatura],
        )?;
        let soma: i64 = c.query_row("SELECT coalesce(sum(length(bytes)), 0) FROM materiais", [], |l| l.get(0))?;
        ensure!(soma <= TODOS, "os materiais juntos passariam de 100 MB. Apague um ou use um arquivo menor");
    }
    Ok(())
}

pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("DELETE FROM materiais WHERE id = ?1", [id])?, "o material")
}

pub fn do_material(c: &Connection, id: i64) -> Result<Arquivo> {
    c.query_row("SELECT nome, tipo, bytes, miniatura FROM materiais WHERE id = ?1 AND bytes IS NOT NULL", [id], |l| {
        Ok(Arquivo { nome: l.get(0)?, tipo: l.get(1)?, bytes: Arc::new(l.get(2)?), miniatura: l.get(3)? })
    })
    .optional()?
    .context("esse material não existe mais. Atualize a tela")
}

#[cfg(test)]
mod testes {
    use super::super::apoio::banco;
    use super::*;

    fn escolhido(nome: &str, tipo: &str, dados: &[u8]) -> Escolhido {
        Escolhido { nome: nome.into(), tipo: tipo.into(), dados: BASE64_STANDARD.encode(dados), miniatura: None }
    }

    fn material(titulo: &str, texto: &str, arquivo: Option<Escolhido>) -> NovoMaterial {
        NovoMaterial { titulo: titulo.into(), quando: "Quando pedirem exemplos".into(), texto: texto.into(), arquivo }
    }

    #[test]
    fn o_arquivo_e_conferido_antes_de_sair() {
        let a = abrir(&escolhido("C:\\fotos\\proposta\u{202e}fdp.exe", "application/pdf", b"%PDF")).unwrap();
        assert_eq!((a.nome.as_str(), a.tipo.as_str(), a.foto()), ("propostafdp.exe", "application/pdf", false));
        assert_eq!(abrir(&escolhido("a.jpg", FOTO, b"MZ")).unwrap().tipo, "application/octet-stream");
        assert_eq!(abrir(&escolhido("a.pdf", "x\r\ny", b"MZ")).unwrap().tipo, "application/octet-stream");
        assert!(abrir(&escolhido("a.jpg", FOTO, &[0xFF, 0xD8, 0xFF, 0])).unwrap().foto());
        assert!(abrir(&escolhido("a.pdf", "", b"")).is_err() && abrir(&escolhido(" ", "", b"x")).is_err());
        let grande = abrir(&escolhido("a.pdf", "", &vec![0; MAIOR + 1])).unwrap_err().to_string();
        assert!(grande.contains("16 MB"));
        let longo = nome_limpo(&format!("{}.pdf", "á".repeat(300))).unwrap();
        assert!(longo.ends_with("á.pdf") && longo.chars().count() <= 120);
        assert_eq!(no_historico(&a, "Segue"), "(Documento) propostafdp.exe\nSegue");
        assert_eq!(format!("{a:?}"), "Arquivo(application/pdf, 4 bytes)");
    }

    #[test]
    fn as_medidas_saem_do_proprio_jpeg() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 1, 0xFF, 0xC0, 0, 17, 8, 2, 0x58, 3, 0x20, 3];
        assert_eq!(medidas(&jpeg), Some((800, 600)));
        assert_eq!(medidas(&jpeg[..12]), None);
        assert_eq!(medidas(b""), None);
    }

    #[test]
    fn um_material_e_arquivo_texto_ou_os_dois() {
        let (_d, b) = banco();
        let c = b.conexao();
        assert!(salvar(c, None, &material("Vazio", " ", None)).unwrap_err().to_string().contains("arquivo ou escreva"));
        assert!(salvar(c, None, &material(" ", "x", None)).is_err());
        salvar(c, None, &material("Site", "https://exemplo.com", None)).unwrap();
        salvar(c, None, &material("Portfólio", "", Some(escolhido("p.pdf", "application/pdf", b"%PDF")))).unwrap();
        let todos = materiais(c).unwrap();
        assert_eq!(todos[0].arquivo, Some(Anexo { nome: "p.pdf".into(), foto: false, tamanho: 4, miniatura: None, recebido: None }));
        assert!(todos[0].texto.is_empty() && todos[1].arquivo.is_none());
        // Editar sem escolher outro arquivo mantém o que havia.
        salvar(c, Some(todos[0].id), &material("Portfólio 2027", "", None)).unwrap();
        assert_eq!(*do_material(c, todos[0].id).unwrap().bytes, b"%PDF");
        assert!(do_material(c, todos[1].id).is_err());
        assert!(salvar(c, Some(todos[1].id), &material("Site", "", None)).is_err());
        apagar(c, todos[0].id).unwrap();
        assert!(apagar(c, todos[0].id).is_err());
        assert_eq!(materiais(c).unwrap().len(), 1);
    }
}
