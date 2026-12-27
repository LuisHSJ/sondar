//! Onde cada coisa fica no computador da pessoa.

use std::path::PathBuf;

use anyhow::{Context, Result};

/// Usa outra pasta de dados. Serve para testes e para rodar uma cópia separada da instalada.
pub const VAR_PASTA_DADOS: &str = "CRM_PASTA_DADOS";

#[derive(Debug, Clone)]
pub struct Caminhos {
    pub raiz: PathBuf,
    pub banco: PathBuf,
    pub copias: PathBuf,
    pub exportacoes: PathBuf,
    pub registros: PathBuf,
    pub navegador: PathBuf,
    /// O login do WhatsApp Web. Não entra nas cópias.
    pub whatsapp: PathBuf,
    /// O login do aparelho conectado. Quem tem estes arquivos usa a conta: não entra nas cópias.
    pub aparelho: PathBuf,
    /// O modelo que passa áudio para texto. Dá para baixar de novo: não entra nas cópias.
    pub modelos: PathBuf,
    /// As ruas do mapa que a pessoa já olhou. Dá para baixar de novo: não entram nas cópias.
    pub mapa: PathBuf,
    /// Senhas e chaves, protegidas pela conta do Windows. Não entram nas cópias.
    pub segredos: PathBuf,
}

impl Caminhos {
    pub fn em(raiz: PathBuf) -> Self {
        Self {
            banco: raiz.join("crm.db"),
            copias: raiz.join("copias"),
            exportacoes: raiz.join("exportacoes"),
            registros: raiz.join("registros"),
            navegador: raiz.join("navegador"),
            whatsapp: raiz.join("whatsapp"),
            aparelho: raiz.join("aparelho"),
            modelos: raiz.join("modelos"),
            mapa: raiz.join("mapa"),
            segredos: raiz.join("segredos"),
            raiz,
        }
    }

    pub fn do_usuario() -> Result<Self> {
        if let Some(pasta) = pasta_alternativa() {
            return Ok(Self::em(pasta));
        }
        let local = std::env::var_os("LOCALAPPDATA").context("o Windows não informou a pasta de dados do usuário")?;
        Ok(Self::em(PathBuf::from(local).join(crate::nome::ID)))
    }

    pub fn criar(&self) -> Result<()> {
        for pasta in [&self.raiz, &self.copias, &self.registros, &self.navegador] {
            std::fs::create_dir_all(pasta).with_context(|| format!("não foi possível criar a pasta {}", pasta.display()))?;
        }
        Ok(())
    }
}

/// A versão de desenvolvimento nunca usa os dados do app instalado: sem a variável, vai para uma pasta própria.
pub fn pasta_alternativa() -> Option<PathBuf> {
    let pedida = std::env::var_os(VAR_PASTA_DADOS).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(debug_assertions) && pedida.is_none() {
        return std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(format!("{}-dev", crate::nome::ID)));
    }
    pedida
}
