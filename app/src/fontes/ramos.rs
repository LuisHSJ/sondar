//! Do jeito que a pessoa fala ("dentista") para o código de atividade da Receita e o termo do Maps.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::crm::texto::normalizar;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ramo {
    pub nome: String,
    /// O que escrever na busca do Maps.
    pub termo: String,
    /// Vazio quando o texto é livre e a pessoa não marcou nenhuma atividade: aí só o Maps responde.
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
    let sem_s = |x: &str| x.split(' ').map(|p| p.trim_end_matches('s').to_owned()).collect::<Vec<_>>().join(" ");
    let s = sem_s(&t);
    let mesmo = |c: &&Comum| {
        sem_s(&normalizar(&c.ramo.nome)) == s
            || sem_s(&normalizar(&c.ramo.termo)) == s
            || c.outros_nomes.iter().any(|o| sem_s(o) == s)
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

/// Um código da Receita em que a palavra da pessoa aparece.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Atividade {
    pub codigo: String,
    pub nome: String,
    /// O que o IBGE diz que entra nesse código, com a palavra.
    pub exemplo: String,
}

/// Cada linha do IBGE com as palavras no singular, entre espaços. O que vem depois de "exceto" não está no código.
static ATIVIDADES: LazyLock<Vec<(&str, &str, String)>> = LazyLock::new(|| {
    let das_listas = include_str!("../../dados/atividades.txt").lines().flat_map(|l| {
        let mut p = l.split('|');
        let codigo = p.next().unwrap_or_default();
        p.map(move |frase| (codigo, frase))
    });
    das_listas
        .chain(OFICIAIS.iter().copied())
        .map(|(codigo, frase)| {
            let dentro = normalizar(frase);
            let dentro = dentro.split(" exceto ").next().unwrap_or_default();
            (codigo, frase, format!(" {} ", dentro.split(' ').map(singular).collect::<Vec<_>>().join(" ")))
        })
        .collect()
});

const LIMITE_ATIVIDADES: usize = 12;
/// Não dizem o que a empresa faz.
const VAZIAS: [&str; 22] = [
    "de", "da", "do", "das", "dos", "e", "em", "para", "com", "a", "o", "as", "os", "empresa", "empresas", "loja", "lojas", "fabrica", "fabricas",
    "fabricante", "fabricantes", "industria",
];

/// O bastante para "elétricos" e "elétrico", "motores" e "motor" serem a mesma palavra.
fn singular(p: &str) -> String {
    if p.len() <= 3 {
        return p.to_owned();
    }
    for (fim, um) in [("oes", "ao"), ("aes", "ao"), ("ais", "al"), ("eis", "el"), ("ois", "ol"), ("ns", "m")] {
        if let Some(raiz) = p.strip_suffix(fim) {
            return format!("{raiz}{um}");
        }
    }
    let p = p.strip_suffix('s').unwrap_or(p);
    if p.ends_with("re") || p.ends_with("ze") { p[..p.len() - 1].to_owned() } else { p.to_owned() }
}

/// As palavras que dizem o que a pessoa procura, no singular.
fn palavras(texto: &str) -> Vec<String> {
    normalizar(texto).split(' ').filter(|p| !VAZIAS.contains(p)).map(singular).collect()
}

/// Os códigos em que as palavras aparecem, os mais certeiros primeiro. Vazio se o ramo já tem código.
pub fn atividades(texto: &str) -> Vec<Atividade> {
    if !entender(texto).is_ok_and(|r| r.cnaes.is_empty()) {
        return vec![];
    }
    let palavras = palavras(texto);
    let com = |depois: &str| {
        let procuradas: Vec<_> = palavras.iter().map(|p| format!(" {p}{depois}")).collect();
        let mut achadas: Vec<(usize, Atividade)> = vec![];
        for (codigo, frase, dentro) in ATIVIDADES.iter() {
            // Quanto antes a palavra aparece, mais o código é sobre ela.
            let Some(onde) = procuradas.iter().map(|p| dentro.find(p.as_str())).collect::<Option<Vec<_>>>().and_then(|x| x.into_iter().min()) else { continue };
            match achadas.iter_mut().find(|(_, a)| a.codigo == *codigo) {
                Some((antes, _)) if *antes <= onde => {}
                Some((antes, a)) => (*antes, a.exemplo) = (onde, maiuscula(frase)),
                None => achadas.push((onde, Atividade { codigo: (*codigo).into(), nome: descricao(codigo).unwrap_or_default().into(), exemplo: maiuscula(frase) })),
            }
        }
        achadas.sort_by_key(|(onde, _)| *onde);
        achadas.into_iter().take(LIMITE_ATIVIDADES).map(|(_, a)| a).collect::<Vec<_>>()
    };
    let inteiras = com(" ");
    // Sem a palavra inteira, vale o começo dela: "refrig" acha "refrigeração".
    if inteiras.is_empty() && palavras.iter().all(|p| p.len() >= 5) { com("") } else { inteiras }
}

fn maiuscula(frase: &str) -> String {
    let mut letras = frase.chars();
    letras.next().map(|l| l.to_uppercase().chain(letras).collect()).unwrap_or_default()
}

/// O começo de cada palavra que a pessoa procura, para reconhecer no nome da empresa. Só quando o código da Receita
/// traz também quem faz outra coisa: "chicot" e "eletric" em "chicotes elétricos".
pub fn no_nome(ramo: &Ramo) -> Vec<String> {
    let livre = !ramo.cnaes.is_empty() && entender(&ramo.nome).is_ok_and(|r| r.cnaes.is_empty());
    if !livre {
        return vec![];
    }
    palavras(&ramo.nome).into_iter().map(|mut p| {
        if p.len() >= 6 {
            p.pop();
        }
        p
    }).collect()
}

/// Avisa quando a Receita não separa este ramo de outro.
pub fn aviso(ramo: &Ramo) -> Option<String> {
    if !no_nome(ramo).is_empty() {
        return Some("as atividades marcadas da Receita trazem também empresas parecidas. Primeiro vêm as que têm a palavra no nome e as do Google Maps".into());
    }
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

    #[test]
    fn acha_os_codigos_pela_palavra() {
        let codigos = |t: &str| atividades(t).into_iter().map(|a| a.codigo).collect::<Vec<_>>();
        for t in ["Chicotes Elétricos", "chicote eletrico", "fábrica de chicotes elétricos"] {
            assert_eq!(codigos(t), ["2733300", "2945000"], "{t}");
        }
        let a = &atividades("chicotes elétricos")[0];
        assert_eq!((a.nome.as_str(), a.exemplo.as_str()), ("Fabricação de fios, cabos e condutores elétricos isolados", "Fabricação de chicotes elétricos, exceto para veículos"));
        assert_eq!(codigos("toldos")[0], "1354500");
        assert!(codigos("refrig").len() > 1, "pelo começo");
        assert!(codigos("ar condicionado").len() <= LIMITE_ATIVIDADES);
        // Este já tem código, este não existe em lugar nenhum, e estes não dizem nada.
        assert!(codigos("dentista").is_empty() && codigos("loja de funko").is_empty() && codigos("  ").is_empty() && codigos("fábrica").is_empty());
        for (codigo, _, _) in ATIVIDADES.iter() {
            assert!(descricao(codigo).is_some(), "{codigo}");
        }
    }

    #[test]
    fn so_a_busca_por_palavra_com_codigos_olha_o_nome() {
        let livre = entender("Chicotes Elétricos").unwrap();
        assert!(no_nome(&livre).is_empty() && aviso(&livre).is_none());
        let marcado = Ramo { cnaes: vec!["2733300".into()], ..livre };
        assert_eq!(no_nome(&marcado), ["chicot", "eletric"]);
        assert!(aviso(&marcado).is_some());
        assert!(no_nome(&entender("dentista").unwrap()).is_empty());
    }
}
