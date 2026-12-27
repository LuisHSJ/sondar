//! Onde fica cada CEP, para as empresas que só estão na Receita.

use anyhow::Result;
use rusqlite::{Connection, params};

use crate::fontes::ceps::Cep;

pub fn tem(c: &Connection, cidade: u32) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM ceps_cidades WHERE cidade = ?1)", [cidade], |l| l.get(0))?)
}

pub fn guardar(c: &Connection, cidade: u32, ceps: &[Cep]) -> Result<()> {
    let mut por = c.prepare_cached(
        "INSERT INTO ceps (cep, lat, lon, enderecos) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (cep) DO UPDATE SET lat = excluded.lat, lon = excluded.lon, enderecos = excluded.enderecos WHERE excluded.enderecos >= enderecos",
    )?;
    for k in ceps {
        por.execute(params![k.cep, k.posicao.lat, k.posicao.lon, k.enderecos])?;
    }
    c.execute("INSERT OR IGNORE INTO ceps_cidades (cidade) VALUES (?1)", [cidade])?;
    Ok(())
}
