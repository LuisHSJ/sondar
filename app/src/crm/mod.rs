//! Empresas, contatos, negócios, histórico e tarefas. Só conhece o banco: nada daqui sabe de janela ou de tela.

pub mod achados;
pub mod arquivos;
pub mod assistente;
pub mod audios;
pub mod automatica;
pub mod bloqueios;
pub mod buscas;
pub mod campanhas;
pub mod captura;
pub mod ceps;
pub mod contatos;
pub mod conversa;
pub mod empresas;
pub mod envio;
pub mod escrita;
pub mod eventos;
pub mod exportar;
pub mod fila;
pub mod importar;
pub mod meu_negocio;
pub mod negocios;
pub mod nota;
pub mod numeros;
pub mod onde_parou;
mod particular;
pub mod recebidos;
pub mod regras;
pub mod responder;
pub mod resultados;
pub mod resumo;
pub mod robo;
pub mod saindo;
pub mod sozinho;
pub mod tarefas;
pub mod texto;

use anyhow::{Result, bail};
use rusqlite::{Connection, Row};

pub fn agora() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// O dia, no horário da pessoa, de um instante guardado em UTC. Data sem hora, como a de abertura, fica como está.
fn dia_de(em: &str) -> Option<chrono::NaiveDate> {
    match chrono::DateTime::parse_from_rfc3339(em) {
        Ok(d) => Some(d.with_timezone(&chrono::Local).date_naive()),
        Err(_) => em.parse().ok(),
    }
}

/// Para mudanças que precisam ter atingido exatamente um registro.
fn exigir(linhas: usize, o_que: &str) -> Result<()> {
    if linhas == 0 {
        bail!("{o_que} não existe mais. Atualize a tela");
    }
    Ok(())
}

fn listar<T>(
    conexao: &Connection,
    sql: &str,
    parametros: impl rusqlite::Params,
    ler: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(conexao.prepare_cached(sql)?.query_map(parametros, ler)?.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod auditoria_testes;

#[cfg(test)]
mod testes {
    use chrono::{Local, NaiveDate, TimeZone, Utc};

    #[test]
    fn o_dia_e_o_do_relogio_da_pessoa() {
        let dia = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        for hora in [0, 12, 23] {
            let em = Local.from_local_datetime(&dia.and_hms_opt(hora, 30, 0).unwrap()).unwrap().with_timezone(&Utc);
            assert_eq!(super::dia_de(&em.to_rfc3339()), Some(dia), "{hora}h30");
        }
        assert_eq!(super::dia_de("2026-12-23"), Some(dia));
        assert_eq!(super::dia_de("ontem"), None);
    }
}

#[cfg(test)]
pub mod apoio {
    use super::empresas::{self, Dados};
    use crate::banco::Banco;
    use crate::caminhos::Caminhos;

    pub fn banco() -> (tempfile::TempDir, Banco) {
        let dir = tempfile::tempdir().unwrap();
        let caminhos = Caminhos::em(dir.path().to_path_buf());
        caminhos.criar().unwrap();
        let banco = Banco::abrir(&caminhos).unwrap();
        (dir, banco)
    }

    pub fn dados(nome: &str, cidade: &str) -> Dados {
        Dados { nome: nome.into(), cidade: cidade.into(), ..Dados::default() }
    }

    pub fn empresa(banco: &Banco, nome: &str) -> i64 {
        empresas::salvar(banco.conexao(), None, &dados(nome, "Goiânia"), None).unwrap()
    }
}
