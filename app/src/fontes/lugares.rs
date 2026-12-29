//! As cidades do Brasil, com o código do IBGE e o ponto central.

use std::collections::HashMap;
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

impl Cidade {
    /// O lugar de uma busca só por ramo. O código zero não é de nenhuma cidade.
    pub fn brasil() -> Self {
        Self { codigo: 0, nome: "Brasil inteiro".into(), uf: String::new(), lat: -14.24, lon: -51.93 }
    }

    pub fn pais_inteiro(&self) -> bool {
        self.codigo == 0
    }

    /// "Goiânia, GO" ou "Brasil inteiro".
    pub fn rotulo(&self) -> String {
        if self.pais_inteiro() { self.nome.clone() } else { format!("{}, {}", self.nome, self.uf) }
    }
}

/// As capitais, da mais populosa para a menos.
const CAPITAIS: [u32; 27] = [
    3_550_308, 3_304_557, 5_300_108, 2_304_400, 2_927_408, 3_106_200, 1_302_603, 4_106_902, 2_611_606, 5_208_707, 1_501_402, 4_314_902, 2_111_300, 2_704_302,
    5_002_704, 2_211_001, 2_507_507, 2_408_102, 5_103_403, 2_800_308, 4_205_407, 1_100_205, 1_600_303, 1_400_100, 1_200_401, 3_205_309, 1_721_000,
];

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

static POR_CODIGO: LazyLock<HashMap<u32, &'static Cidade>> = LazyLock::new(|| CIDADES.iter().map(|c| (c.codigo, c)).collect());
static POR_NOME: LazyLock<HashMap<String, &'static Cidade>> = LazyLock::new(|| CIDADES.iter().map(|c| (normalizar(&c.rotulo()), c)).collect());

/// "Goiânia, GO".
pub fn nomes() -> Vec<String> {
    CIDADES.iter().map(Cidade::rotulo).collect()
}

pub fn pelo_codigo(codigo: u32) -> Option<&'static Cidade> {
    POR_CODIGO.get(&codigo).copied()
}

/// O nome vem como a fonte escreve, com ou sem acento.
pub fn pelo_nome(nome: &str, uf: &str) -> Option<&'static Cidade> {
    POR_NOME.get(&normalizar(&format!("{nome} {uf}"))).copied()
}

pub fn capitais() -> impl Iterator<Item = &'static Cidade> {
    CAPITAIS.iter().filter_map(|c| pelo_codigo(*c))
}

/// Onde buscar: uma cidade ou, com o campo em branco, o Brasil inteiro.
pub fn onde(texto: &str) -> Result<Cidade, String> {
    match normalizar(texto).as_str() {
        "" | "brasil" | "brasil inteiro" => Ok(Cidade::brasil()),
        _ => achar(texto),
    }
}

/// Aceita "Goiânia, GO", "goiania go" e, quando só existe uma no país, "Goiânia".
pub fn achar(texto: &str) -> Result<Cidade, String> {
    let t = normalizar(texto);
    if t.is_empty() {
        return Err("escolha a cidade".into());
    }
    if let Some(c) = POR_NOME.get(&t) {
        return Ok((*c).clone());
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

    #[test]
    fn sem_cidade_e_o_brasil_inteiro() {
        for t in ["", "  ", "Brasil", "brasil inteiro", &Cidade::brasil().rotulo()] {
            assert!(onde(t).unwrap().pais_inteiro(), "{t}");
        }
        assert_eq!(onde("Goiânia, GO").unwrap().codigo, 5_208_707);
        assert!(onde("Atlântida").is_err(), "um erro de digitação não vira o país inteiro");
    }

    #[test]
    fn ha_uma_capital_por_estado() {
        let ufs: std::collections::HashSet<_> = capitais().map(|c| c.uf.as_str()).collect();
        assert_eq!((capitais().count(), ufs.len()), (27, 27));
        assert_eq!(CIDADES.len(), POR_NOME.len(), "nome e estado não se repetem");
    }
}
