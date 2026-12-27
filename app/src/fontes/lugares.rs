//! As cidades do Brasil, com o código do IBGE e o ponto central.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::crm::texto::normalizar;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cidade {
    pub codigo: u32,
    pub nome: String,
    pub uf: String,
    pub lat: f64,
    pub lon: f64,
}

static CIDADES: LazyLock<Vec<Cidade>> = LazyLock::new(|| {
    include_str!("../../dados/municipios.txt")
        .lines()
        .filter_map(|l| {
            let mut p = l.split('|');
            Some(Cidade {
                codigo: p.next()?.parse().ok()?,
                nome: p.next()?.to_owned(),
                uf: p.next()?.to_owned(),
                lat: p.next()?.parse().ok()?,
                lon: p.next()?.parse().ok()?,
            })
        })
        .collect()
});

/// "Goiânia, GO".
pub fn nomes() -> Vec<String> {
    CIDADES.iter().map(|c| format!("{}, {}", c.nome, c.uf)).collect()
}

/// Aceita "Goiânia, GO", "goiania go" e, quando só existe uma no país, "Goiânia".
pub fn achar(texto: &str) -> Result<Cidade, String> {
    let t = normalizar(texto);
    if t.is_empty() {
        return Err("escolha a cidade".into());
    }
    if let Some(c) = CIDADES.iter().find(|c| normalizar(&format!("{} {}", c.nome, c.uf)) == t) {
        return Ok(c.clone());
    }
    let iguais: Vec<_> = CIDADES.iter().filter(|c| normalizar(&c.nome) == t).collect();
    match iguais[..] {
        [c] => Ok(c.clone()),
        [] => Err(format!("não achei a cidade \"{}\". Escolha uma da lista", texto.trim())),
        _ => {
            let ufs: Vec<_> = iguais.iter().map(|c| c.uf.as_str()).collect();
            Err(format!("há mais de uma cidade com esse nome ({}). Escolha com o estado", ufs.join(", ")))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn acha_a_cidade_certa_e_nao_adivinha_entre_iguais() {
        assert_eq!(CIDADES.len(), 5571);
        for t in ["Goiânia, GO", "goiania go", " GOIÂNIA "] {
            assert_eq!(achar(t).unwrap().codigo, 5208707, "{t}");
        }
        assert!(achar("Bom Jesus").unwrap_err().contains("mais de uma"));
        assert_eq!(achar("Bom Jesus, SC").unwrap().uf, "SC");
        assert!(achar("Atlântida").is_err());
        assert!(achar("").is_err());
    }
}
