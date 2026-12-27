//! Senhas e chaves, protegidas pela conta do Windows. Ficam em arquivos próprios, fora do banco: não entram nas cópias de segurança,
//! e em outro computador ou outra conta não abrem.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};

#[derive(Debug, Clone)]
pub struct Segredo(PathBuf);

impl Segredo {
    pub fn em(arquivo: PathBuf) -> Self {
        Self(arquivo)
    }

    pub fn existe(&self) -> bool {
        self.0.is_file()
    }

    /// `None` se não há, ou se foi guardado por outra conta do Windows.
    pub fn ler(&self) -> Option<String> {
        String::from_utf8(converter(&fs::read(&self.0).ok()?, false).ok()?).ok()
    }

    pub fn guardar(&self, texto: &str) -> Result<()> {
        if let Some(pasta) = self.0.parent() {
            fs::create_dir_all(pasta).context("não foi possível criar a pasta de senhas")?;
        }
        let fechado = converter(texto.as_bytes(), true).context("o Windows não protegeu a senha")?;
        let novo = self.0.with_extension("novo");
        fs::write(&novo, fechado).and_then(|()| fs::rename(&novo, &self.0)).context("não foi possível guardar a senha")
    }

    pub fn apagar(&self) -> Result<()> {
        match fs::remove_file(&self.0) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("não foi possível apagar a senha"),
            _ => Ok(()),
        }
    }
}

fn converter(dados: &[u8], proteger: bool) -> Result<Vec<u8>> {
    let entrada = CRYPT_INTEGER_BLOB { cbData: u32::try_from(dados.len())?, pbData: dados.as_ptr().cast_mut() };
    let mut saida = CRYPT_INTEGER_BLOB::default();
    // SAFETY: o Windows só lê a entrada, que vive até o fim da chamada, e aloca a saída, copiada e liberada aqui.
    unsafe {
        if proteger {
            CryptProtectData(&entrada, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida)?;
        } else {
            CryptUnprotectData(&entrada, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida)?;
        }
        let copia = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(saida.pbData.cast())));
        Ok(copia)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_segredo_volta_igual_e_nao_fica_legivel_no_disco() {
        let dir = tempfile::tempdir().unwrap();
        let s = Segredo::em(dir.path().join("segredos").join("chave"));
        assert!(!s.existe() && s.ler().is_none());
        s.apagar().unwrap();
        s.guardar("senha-secreta-1").unwrap();
        s.guardar("senha-secreta-2").unwrap();
        assert_eq!(s.ler().as_deref(), Some("senha-secreta-2"));
        let no_disco = fs::read(dir.path().join("segredos").join("chave")).unwrap();
        assert!(!no_disco.windows(7).any(|j| j == b"secreta"));
        fs::write(dir.path().join("segredos").join("chave"), "estragado").unwrap();
        assert!(s.existe() && s.ler().is_none());
        s.apagar().unwrap();
        assert!(!s.existe());
    }
}
