//! O que a pessoa vende e como ela escreve. É a única fonte de preço, prazo e promessa para a IA.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::{listar, texto};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Produto {
    pub nome: String,
    pub descricao: String,
    pub preco_centavos: Option<i64>,
    /// "A partir de".
    pub a_partir: bool,
    pub prazo: String,
    /// A IA pode falar do preço e do prazo.
    pub citar: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeuNegocio {
    /// Quem assina.
    pub pessoa: String,
    pub sobre: String,
    pub estilo: String,
    pub produtos: Vec<Produto>,
    pub perguntas: Vec<Frequente>,
    /// Respostas que a pessoa ajustou. A IA imita só o jeito delas.
    pub exemplos: Vec<String>,
}

/// Uma pergunta que os clientes fazem, com a resposta da pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Frequente {
    pub pergunta: String,
    pub resposta: String,
}

const MAXIMO_PRODUTOS: usize = 20;
const MAXIMO_PERGUNTAS: i64 = 50;
const MAXIMO_EXEMPLOS: usize = 10;
/// Tudo isto vai em cada pedido à IA.
const MAXIMO_LETRAS: usize = 2000;

pub fn abrir(c: &Connection) -> Result<MeuNegocio> {
    let mut textos: HashMap<String, String> =
        listar(c, "SELECT assunto, texto FROM conhecimento", [], |l| Ok((l.get(0)?, l.get(1)?)))?.into_iter().collect();
    let mut tirar = |a: &str| textos.remove(a).unwrap_or_default();
    Ok(MeuNegocio {
        pessoa: tirar("pessoa"),
        sobre: tirar("sobre"),
        estilo: tirar("estilo"),
        produtos: listar(
            c,
            "SELECT nome, coalesce(descricao, ''), preco_centavos, a_partir, coalesce(prazo, ''), citar FROM produtos ORDER BY id",
            [],
            |l| {
                Ok(Produto {
                    nome: l.get(0)?,
                    descricao: l.get(1)?,
                    preco_centavos: l.get(2)?,
                    a_partir: l.get(3)?,
                    prazo: l.get(4)?,
                    citar: l.get(5)?,
                })
            },
        )?,
        perguntas: listar(c, "SELECT pergunta, resposta FROM perguntas ORDER BY id", [], |l| Ok(Frequente { pergunta: l.get(0)?, resposta: l.get(1)? }))?,
        exemplos: listar(c, "SELECT texto FROM exemplos ORDER BY id", [], |l| l.get(0))?,
    })
}

pub fn salvar(c: &Connection, novo: &MeuNegocio) -> Result<()> {
    if novo.produtos.len() > MAXIMO_PRODUTOS {
        bail!("dá para cadastrar até {MAXIMO_PRODUTOS} produtos ou serviços");
    }
    if novo.exemplos.len() > MAXIMO_EXEMPLOS {
        bail!("dá para guardar até {MAXIMO_EXEMPLOS} exemplos");
    }
    let longos = [&novo.pessoa, &novo.sobre, &novo.estilo].into_iter().chain(novo.produtos.iter().flat_map(|p| [&p.nome, &p.descricao, &p.prazo]))
        .chain(novo.perguntas.iter().flat_map(|p| [&p.pergunta, &p.resposta])).chain(&novo.exemplos);
    if longos.into_iter().any(|t| t.chars().count() > MAXIMO_LETRAS) {
        bail!("um dos textos passou de 2.000 letras. Deixe só o essencial");
    }
    c.execute_batch("DELETE FROM conhecimento; DELETE FROM produtos; DELETE FROM perguntas; DELETE FROM exemplos;")?;
    for (assunto, t) in [("pessoa", &novo.pessoa), ("sobre", &novo.sobre), ("estilo", &novo.estilo)] {
        if let Some(t) = texto::limpo(t) {
            c.execute("INSERT INTO conhecimento (assunto, texto) VALUES (?1, ?2)", [assunto, &t])?;
        }
    }
    for (i, p) in novo.produtos.iter().enumerate() {
        let nome = texto::limpo(&p.nome).with_context(|| format!("escreva o nome do {}º produto ou serviço, ou retire-o", i + 1))?;
        c.execute(
            "INSERT INTO produtos (nome, descricao, preco_centavos, a_partir, prazo, citar) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![nome, texto::limpo(&p.descricao), p.preco_centavos, p.a_partir, texto::limpo(&p.prazo), p.citar],
        )?;
    }
    novo.perguntas.iter().try_for_each(|p| guardar_pergunta(c, p))?;
    // Um exemplo apagado até ficar vazio sai da lista.
    novo.exemplos.iter().filter(|e| !e.trim().is_empty()).try_for_each(|e| guardar_exemplo(c, e))
}

/// Com a lista cheia, o mais antigo sai. A mesma resposta, guardada de novo, passa a ser a mais nova.
pub fn guardar_exemplo(c: &Connection, escrito: &str) -> Result<()> {
    let escrito = texto::limpo(escrito).context("o exemplo está vazio")?;
    if escrito.chars().count() > MAXIMO_LETRAS {
        bail!("o exemplo passou de 2.000 letras. Deixe só o essencial");
    }
    c.execute("INSERT OR REPLACE INTO exemplos (texto, normal) VALUES (?1, ?2)", params![escrito, texto::normalizar(&escrito)])?;
    c.execute("DELETE FROM exemplos WHERE id NOT IN (SELECT id FROM exemplos ORDER BY id DESC LIMIT ?1)", [i64::try_from(MAXIMO_EXEMPLOS)?])?;
    Ok(())
}

/// A mesma pergunta troca a resposta que havia.
pub fn guardar_pergunta(c: &Connection, p: &Frequente) -> Result<()> {
    let pergunta = texto::limpo(&p.pergunta).context("escreva a pergunta, ou retire-a")?;
    let resposta = texto::limpo(&p.resposta).with_context(|| format!("escreva a resposta de \"{pergunta}\""))?;
    if [&pergunta, &resposta].iter().any(|t| t.chars().count() > MAXIMO_LETRAS) {
        bail!("um dos textos passou de 2.000 letras. Deixe só o essencial");
    }
    c.execute(
        "INSERT INTO perguntas (pergunta, normal, resposta) VALUES (?1, ?2, ?3)
         ON CONFLICT (normal) DO UPDATE SET pergunta = excluded.pergunta, resposta = excluded.resposta",
        params![pergunta, texto::normalizar(&pergunta), resposta],
    )?;
    let quantas: i64 = c.query_row("SELECT count(*) FROM perguntas", [], |l| l.get(0))?;
    if quantas > MAXIMO_PERGUNTAS {
        bail!("dá para guardar até {MAXIMO_PERGUNTAS} perguntas. Retire uma em Meu negócio");
    }
    Ok(())
}

/// 150000 vira "R$ 1.500", e 9990 vira "R$ 99,90".
pub fn reais(centavos: i64) -> String {
    let inteiro = (centavos / 100).to_string();
    let mut saida = String::from("R$ ");
    for (i, letra) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            saida.push('.');
        }
        saida.push(letra);
    }
    match centavos % 100 {
        0 => saida,
        resto => format!("{saida},{resto:02}"),
    }
}

#[cfg(test)]
mod testes {
    use super::super::apoio::banco;
    use super::*;

    #[test]
    fn salvar_troca_tudo_e_o_erro_nao_apaga_o_que_havia() {
        let (_d, b) = banco();
        assert_eq!(abrir(b.conexao()).unwrap(), MeuNegocio::default());
        let site = Produto { nome: "Site".into(), descricao: String::new(), preco_centavos: Some(150_000), a_partir: true, prazo: "10 dias".into(), citar: true };
        let novo = MeuNegocio { pessoa: "Ana".into(), estilo: "Direto".into(), produtos: vec![site.clone()], ..MeuNegocio::default() };
        b.escrever(|c| salvar(c, &novo)).unwrap();
        assert_eq!(abrir(b.conexao()).unwrap(), novo);
        let faz = |pergunta: &str, resposta: &str| Frequente { pergunta: pergunta.into(), resposta: resposta.into() };
        for p in [faz("Faz loja?", "Não"), faz("Dá nota fiscal?", "Sim"), faz("faz LOJA", "Sim, a partir de março")] {
            b.escrever(|c| guardar_pergunta(c, &p)).unwrap();
        }
        assert!(guardar_pergunta(b.conexao(), &faz("Faz app?", " ")).is_err());
        let novo = MeuNegocio { perguntas: vec![faz("faz LOJA", "Sim, a partir de março"), faz("Dá nota fiscal?", "Sim")], ..novo };
        assert_eq!(abrir(b.conexao()).unwrap(), novo);
        b.escrever(|c| salvar(c, &novo)).unwrap();
        assert_eq!(abrir(b.conexao()).unwrap(), novo);
        let ruim = MeuNegocio { produtos: vec![Produto { nome: " ".into(), ..site }], ..MeuNegocio::default() };
        assert!(b.escrever(|c| salvar(c, &ruim)).is_err());
        assert_eq!(abrir(b.conexao()).unwrap(), novo);
    }

    #[test]
    fn os_exemplos_nao_se_repetem_e_o_mais_antigo_sai() {
        let (_d, b) = banco();
        for n in 0..12 {
            b.escrever(|c| guardar_exemplo(c, &format!("Resposta {n}"))).unwrap();
        }
        b.escrever(|c| guardar_exemplo(c, "resposta 5!")).unwrap();
        let m = abrir(b.conexao()).unwrap();
        assert_eq!((m.exemplos.len(), &*m.exemplos[0], &*m.exemplos[9]), (10, "Resposta 2", "resposta 5!"));
        assert!(guardar_exemplo(b.conexao(), "  ").is_err());
        b.escrever(|c| salvar(c, &MeuNegocio { exemplos: vec!["Um".into(), " ".into()], ..m })).unwrap();
        assert_eq!(abrir(b.conexao()).unwrap().exemplos, ["Um"]);
    }

    #[test]
    fn dinheiro_por_extenso() {
        assert_eq!([150_000, 9_990, 123_456_789, 5].map(reais), ["R$ 1.500", "R$ 99,90", "R$ 1.234.567,89", "R$ 0,05"]);
    }
}
