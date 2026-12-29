use anyhow::{Context, Result};
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::negocios::{self, Negocio};
use super::{agora, exigir, listar, texto};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tarefa {
    pub id: i64,
    pub empresa_id: Option<i64>,
    pub empresa: Option<String>,
    pub titulo: String,
    pub dia: String,
    pub hora: Option<String>,
    /// Criada por uma regra do funil.
    pub por_regra: bool,
}

#[derive(Debug, Serialize)]
pub struct Hoje {
    pub dia: String,
    pub atrasadas: Vec<Tarefa>,
    pub hoje: Vec<Tarefa>,
    /// Próximos sete dias.
    pub proximas: Vec<Tarefa>,
    /// Depois dos sete dias.
    pub depois: Vec<Tarefa>,
    pub parados: Vec<Negocio>,
}

const COLUNAS: &str = "SELECT t.id, t.empresa_id, e.nome, t.titulo, t.dia, t.hora, t.por_regra
    FROM tarefas t LEFT JOIN empresas e ON e.id = t.empresa_id WHERE t.concluida_em IS NULL";
const ORDEM: &str = "ORDER BY t.dia, t.hora IS NULL, t.hora, t.id";

fn ler(l: &Row<'_>) -> rusqlite::Result<Tarefa> {
    Ok(Tarefa { id: l.get(0)?, empresa_id: l.get(1)?, empresa: l.get(2)?, titulo: l.get(3)?, dia: l.get(4)?, hora: l.get(5)?, por_regra: l.get(6)? })
}

pub fn pendentes_da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Tarefa>> {
    listar(c, &format!("{COLUNAS} AND t.empresa_id = ?1 {ORDEM}"), [empresa], ler)
}

pub fn hoje(c: &Connection, dia: NaiveDate) -> Result<Hoje> {
    let limite = dia.checked_add_days(Days::new(7)).context("data inválida")?.to_string();
    let dia = dia.to_string();
    let todas = listar(c, &format!("{COLUNAS} {ORDEM}"), [], ler)?;
    let (atrasadas, resto): (Vec<_>, Vec<_>) = todas.into_iter().partition(|t| t.dia < dia);
    let (hoje, resto): (Vec<_>, Vec<_>) = resto.into_iter().partition(|t| t.dia == dia);
    let (proximas, depois) = resto.into_iter().partition(|t| t.dia <= limite);
    Ok(Hoje { dia, atrasadas, hoje, proximas, depois, parados: negocios::parados(c)? })
}

/// As pendentes com hora marcada, de um dia a outro.
pub fn com_hora(c: &Connection, de: NaiveDate, ate: NaiveDate) -> Result<Vec<(Tarefa, NaiveDateTime)>> {
    let todas = listar(c, &format!("{COLUNAS} AND t.hora IS NOT NULL AND t.dia BETWEEN ?1 AND ?2 {ORDEM}"), [de.to_string(), ate.to_string()], ler)?;
    let momento = |t: &Tarefa| NaiveDateTime::parse_from_str(&format!("{} {}", t.dia, t.hora.as_deref()?), "%Y-%m-%d %H:%M").ok();
    Ok(todas.into_iter().filter_map(|t| momento(&t).map(|m| (t, m))).collect())
}

pub fn salvar(c: &Connection, id: Option<i64>, empresa: Option<i64>, titulo: &str, dia: &str, hora: Option<&str>) -> Result<()> {
    let titulo = texto::limpo(titulo).context("escreva a tarefa")?;
    let dia = NaiveDate::parse_from_str(dia, "%Y-%m-%d").context("escolha o dia da tarefa")?.to_string();
    let hora = match hora.and_then(texto::limpo) {
        Some(h) => Some(NaiveTime::parse_from_str(&h, "%H:%M").context("a hora não é válida")?.format("%H:%M").to_string()),
        None => None,
    };
    if let Some(id) = id {
        let n = c.execute("UPDATE tarefas SET titulo = ?2, dia = ?3, hora = ?4 WHERE id = ?1", params![id, titulo, dia, hora])?;
        return exigir(n, "a tarefa");
    }
    c.execute(
        "INSERT INTO tarefas (empresa_id, titulo, dia, hora, criada_em) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![empresa, titulo, dia, hora, agora()],
    )?;
    Ok(())
}

pub fn concluir(c: &Connection, id: i64, feita: bool) -> Result<()> {
    exigir(c.execute("UPDATE tarefas SET concluida_em = ?2 WHERE id = ?1", params![id, feita.then(agora)])?, "a tarefa")
}

/// Tudo o que é preciso para a tarefa voltar como estava.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Apagada {
    empresa_id: Option<i64>,
    titulo: String,
    dia: String,
    hora: Option<String>,
    criada_em: String,
    concluida_em: Option<String>,
    por_regra: bool,
}

pub fn apagar(c: &Connection, id: i64) -> Result<Apagada> {
    c.query_row("DELETE FROM tarefas WHERE id = ?1 RETURNING empresa_id, titulo, dia, hora, criada_em, concluida_em, por_regra", [id], |l| {
        Ok(Apagada { empresa_id: l.get(0)?, titulo: l.get(1)?, dia: l.get(2)?, hora: l.get(3)?, criada_em: l.get(4)?, concluida_em: l.get(5)?, por_regra: l.get(6)? })
    })
    .optional()?
    .context("a tarefa não existe mais. Atualize a tela")
}

/// Desfaz o apagar. A data de criação é a de antes: por ela o app sabe se a tarefa veio depois da última conversa.
pub fn voltar(c: &Connection, t: &Apagada) -> Result<()> {
    c.execute(
        "INSERT INTO tarefas (empresa_id, titulo, dia, hora, criada_em, concluida_em, por_regra) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![t.empresa_id, t.titulo, t.dia, t.hora, t.criada_em, t.concluida_em, t.por_regra],
    )?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::eventos;
    use super::*;

    #[test]
    fn hoje_separa_por_dia_e_ordena_por_hora() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        for (titulo, dia, hora) in [
            ("sem hora", "2026-12-31", None),
            ("tarde", "2026-12-31", Some("15:00")),
            ("cedo", "2026-12-31", Some("9:05")),
            ("ontem", "2026-12-30", None),
            ("ano novo", "2027-01-02", None),
            ("longe", "2027-01-08", None),
        ] {
            salvar(c, None, Some(e), titulo, dia, hora).unwrap();
        }
        let h = hoje(c, NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()).unwrap();
        let nomes = |v: &[Tarefa]| v.iter().map(|t| t.titulo.clone()).collect::<Vec<_>>();
        assert_eq!(nomes(&h.atrasadas), ["ontem"]);
        assert_eq!(nomes(&h.hoje), ["cedo", "tarde", "sem hora"]);
        assert_eq!(nomes(&h.proximas), ["ano novo"]);
        assert_eq!(nomes(&h.depois), ["longe"]);

        let id = h.atrasadas[0].id;
        concluir(c, id, true).unwrap();
        assert_eq!(eventos::da_empresa(c, e).unwrap()[0].texto, "ontem");
        concluir(c, id, false).unwrap();
        assert!(eventos::da_empresa(c, e).unwrap().is_empty());
        assert!(salvar(c, None, None, "x", "31/12/2026", None).is_err());
        assert!(salvar(c, None, None, "x", "2026-12-31", Some("25:00")).is_err());
    }

    #[test]
    fn a_tarefa_apagada_volta_como_estava() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        salvar(c, None, Some(e), "Ligar", "2026-12-31", Some("10:00")).unwrap();
        c.execute("UPDATE tarefas SET criada_em = '2026-01-02T03:04:05Z'", []).unwrap();
        let id = pendentes_da_empresa(c, e).unwrap()[0].id;
        let apagada = apagar(c, id).unwrap();
        assert!(pendentes_da_empresa(c, e).unwrap().is_empty());
        assert!(apagar(c, id).is_err());
        voltar(c, &apagada).unwrap();
        let t = &pendentes_da_empresa(c, e).unwrap()[0];
        assert_eq!((t.titulo.as_str(), t.dia.as_str(), t.hora.as_deref()), ("Ligar", "2026-12-31", Some("10:00")));
        let criada: String = c.query_row("SELECT criada_em FROM tarefas", [], |l| l.get(0)).unwrap();
        assert_eq!(criada, "2026-01-02T03:04:05Z");
    }
}
