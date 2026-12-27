//! Do jeito que a pessoa fala ("dentista") para o código de atividade da Receita e o termo do Maps.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::crm::texto::normalizar;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ramo {
    pub nome: String,
    /// O que escrever na busca do Maps.
    pub termo: String,
    /// Vazio quando o texto é livre: aí só o Maps responde.
    pub cnaes: Vec<String>,
}

struct Comum {
    ramo: Ramo,
    outros_nomes: Vec<String>,
    /// O que vem junto da Receita, quando o código dela vale para mais de um ramo.
    junto: Option<&'static str>,
}

static COMUNS: LazyLock<Vec<Comum>> = LazyLock::new(|| {
    include_str!("../../dados/ramos.txt")
        .lines()
        .filter_map(|l| {
            let mut p = l.split('|');
            let ramo = Ramo {
                nome: p.next()?.to_owned(),
                termo: p.next()?.to_owned(),
                cnaes: p.next()?.split(',').map(str::to_owned).collect(),
            };
            Some(Comum { ramo, outros_nomes: p.next()?.split(' ').map(normalizar).collect(), junto: p.next() })
        })
        .collect()
});

static OFICIAIS: LazyLock<Vec<(&str, &str)>> =
    LazyLock::new(|| include_str!("../../dados/cnaes.txt").lines().filter_map(|l| l.split_once('|')).collect());

/// Primeiro os comuns, depois a lista oficial.
pub fn nomes() -> Vec<String> {
    COMUNS.iter().map(|c| c.ramo.nome.clone()).chain(OFICIAIS.iter().map(|(_, d)| (*d).to_owned())).collect()
}

pub fn entender(texto: &str) -> Result<Ramo, String> {
    let t = normalizar(texto);
    if t.len() < 3 {
        return Err("escreva o ramo das empresas, como \"padarias\"".into());
    }
    let singular = |x: &str| x.split(' ').map(|p| p.trim_end_matches('s').to_owned()).collect::<Vec<_>>().join(" ");
    let s = singular(&t);
    let mesmo = |c: &&Comum| {
        singular(&normalizar(&c.ramo.nome)) == s
            || singular(&normalizar(&c.ramo.termo)) == s
            || c.outros_nomes.iter().any(|o| singular(o) == s)
    };
    if let Some(c) = COMUNS.iter().find(mesmo) {
        return Ok(c.ramo.clone());
    }
    if let Some((codigo, descricao)) = OFICIAIS.iter().find(|(_, d)| normalizar(d) == t) {
        // A descrição oficial é comprida: o começo costuma dizer o que é.
        let termo = descricao.split([',', '(', '-']).next().unwrap_or(descricao).trim().to_lowercase();
        return Ok(Ramo { nome: (*descricao).to_owned(), termo, cnaes: vec![(*codigo).to_owned()] });
    }
    let livre = texto.trim().to_owned();
    Ok(Ramo { nome: livre.clone(), termo: livre, cnaes: vec![] })
}

/// Avisa quando a Receita não separa este ramo de outro.
pub fn aviso(ramo: &Ramo) -> Option<String> {
    let junto = COMUNS.iter().find(|c| c.ramo == *ramo)?.junto?;
    Some(format!("a Receita não separa {} de outros ramos parecidos: dela vêm também {junto}", ramo.nome.to_lowercase()))
}

/// O nome oficial de um código.
pub fn descricao(codigo: &str) -> Option<&'static str> {
    OFICIAIS.iter().find(|(c, _)| *c == codigo).map(|(_, d)| *d)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todo_ramo_comum_usa_codigos_que_existem() {
        assert_eq!(OFICIAIS.len(), 1332);
        for c in COMUNS.iter() {
            for codigo in &c.ramo.cnaes {
                assert!(descricao(codigo).is_some(), "{} em {}", codigo, c.ramo.nome);
            }
        }
    }

    #[test]
    fn ramos_com_o_mesmo_codigo_avisam_que_vem_o_outro_junto() {
        for c in COMUNS.iter() {
            let repetido = COMUNS.iter().any(|o| o.ramo.nome != c.ramo.nome && o.ramo.cnaes.iter().any(|x| c.ramo.cnaes.contains(x)));
            assert!(!repetido || c.junto.is_some(), "{}", c.ramo.nome);
        }
        assert!(aviso(&entender("pizzaria").unwrap()).unwrap().ends_with("pizzarias de outros ramos parecidos: dela vêm também todos os restaurantes"));
        assert_eq!(aviso(&entender("dentista").unwrap()), None);
    }

    #[test]
    fn entende_nome_comum_oficial_e_livre() {
        for t in ["Clínicas odontológicas", "clinica odontologica", "dentista", "Dentistas"] {
            assert_eq!(entender(t).unwrap().cnaes, ["8630504"], "{t}");
        }
        assert_eq!(entender("Ensino de música").unwrap().cnaes, ["8592903"]);
        assert_eq!(entender("loja de vinil").unwrap(), Ramo { nome: "loja de vinil".into(), termo: "loja de vinil".into(), cnaes: vec![] });
        assert!(entender(" ").is_err());
    }
}
