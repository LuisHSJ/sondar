//! O texto trazido pelo atalho: de qual empresa pode ser e o que há nele.

use anyhow::Result;
use rusqlite::{Connection, params};
use serde::Serialize;

use super::{automatica, listar, texto};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Sugestao {
    pub id: i64,
    pub nome: String,
    pub cidade: Option<String>,
    /// O telefone ou e-mail dela está no texto.
    pub certa: bool,
    /// Quando recebeu a última mensagem.
    pub em: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Captura {
    pub empresas: Vec<Sugestao>,
    pub telefone: Option<String>,
    pub email: Option<String>,
    pub automatica: bool,
}

/// O primeiro telefone escrito no meio de um texto.
fn telefone_em(t: &str) -> Option<String> {
    t.split(|c: char| !(c.is_ascii_digit() || "+()- \u{a0}.".contains(c)))
        .filter(|p| p.chars().filter(char::is_ascii_digit).count() >= 10)
        .find_map(|p| texto::telefone(p).ok()?)
}

fn email_em(t: &str) -> Option<String> {
    t.split(|c: char| c.is_whitespace() || "<>(),;:\"".contains(c))
        .filter(|p| p.contains('@'))
        .find_map(|p| texto::email(p.trim_end_matches('.')).ok()?)
}

pub fn sugerir(c: &Connection, escrito: &str) -> Result<Captura> {
    let (telefone, email) = (telefone_em(escrito), email_em(escrito));
    // Quem está há menos tempo esperando uma resposta costuma ser quem respondeu.
    let empresas = listar(
        c,
        "SELECT e.id, e.nome, e.cidade, e.id IN (SELECT empresa_id FROM canais_contato WHERE valor IN (?1, ?2)) certa, v.em
         FROM empresas e LEFT JOIN eventos v ON v.id = (
            SELECT id FROM eventos WHERE empresa_id = e.id AND tipo = 'mensagemEnviada' ORDER BY em DESC, id DESC LIMIT 1)
         WHERE certa OR v.id IS NOT NULL ORDER BY certa DESC, v.em DESC, v.id DESC LIMIT 8",
        params![telefone, email],
        |l| Ok(Sugestao { id: l.get(0)?, nome: l.get(1)?, cidade: l.get(2)?, certa: l.get::<_, Option<bool>>(3)?.unwrap_or(false), em: l.get(4)? }),
    )?;
    Ok(Captura { empresas, telefone, email, automatica: automatica::reconhecer(escrito, None, false) })
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::contatos::{self, NovoCanal, Tipo};
    use super::super::eventos;
    use super::*;

    #[test]
    fn acha_telefone_e_email_no_meio_do_texto() {
        assert_eq!(telefone_em("Fale com a Ana, (62) 99999-1234, até as 18h").as_deref(), Some("5562999991234"));
        assert_eq!(telefone_em("CEP 74115-060, das 8 às 18"), None);
        assert_eq!(email_em("escreva para <Ana@pao.com.br>.").as_deref(), Some("ana@pao.com.br"));
    }

    #[test]
    fn quem_tem_o_telefone_vem_antes_de_quem_recebeu_mensagem() {
        let (_d, b) = banco();
        let c = b.conexao();
        let [a, com_fone, _nada] = ["A", "B", "C"].map(|n| empresa(&b, n));
        eventos::registrar(c, a, None, "mensagemEnviada", "oi").unwrap();
        contatos::salvar_canal(c, None, &NovoCanal::simples(com_fone, None, Tipo::Telefone, "62 99999-1234")).unwrap();
        let ids = |t: &str| sugerir(c, t).unwrap().empresas.iter().map(|s| (s.id, s.certa)).collect::<Vec<_>>();
        assert_eq!(ids("quanto custa?"), [(a, false)]);
        assert_eq!(ids("me liga 62 99999-1234"), [(com_fone, true), (a, false)]);
    }
}
