//! Tudo que está no banco, em arquivos que outros programas abrem.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};

use super::listar;

/// `local(x)`: a hora guardada em UTC sai no relógio da pessoa. No JSON, que é para outros programas, ela continua como está no banco.
const PLANILHAS: [(&str, &str); 5] = [
    (
        "empresas",
        "SELECT id, nome, razao_social, cnpj, atividade, cidade, uf, endereco, site, local(criada_em) criada_em FROM empresas ORDER BY id",
    ),
    (
        "contatos",
        "SELECT k.empresa_id, e.nome empresa, p.nome pessoa, p.cargo, k.tipo, k.valor, k.estado
         FROM canais_contato k JOIN empresas e ON e.id = k.empresa_id LEFT JOIN contatos p ON p.id = k.contato_id
         UNION ALL SELECT p.empresa_id, e.nome, p.nome, p.cargo, NULL, NULL, NULL FROM contatos p
         JOIN empresas e ON e.id = p.empresa_id WHERE NOT EXISTS (SELECT 1 FROM canais_contato WHERE contato_id = p.id)
         ORDER BY 1",
    ),
    (
        "negocios",
        "SELECT n.id, n.empresa_id, e.nome empresa, n.titulo, iif(n.valor_centavos IS NULL, NULL, printf('%d,%02d', n.valor_centavos / 100, n.valor_centavos % 100)) valor,
            t.nome etapa, n.situacao, n.motivo_perda, local(n.criado_em) criado_em, local(n.fechado_em) fechado_em
         FROM negocios n JOIN empresas e ON e.id = n.empresa_id JOIN etapas t ON t.id = n.etapa_id ORDER BY n.id",
    ),
    (
        "historico",
        "SELECT v.empresa_id, e.nome empresa, local(v.em) em, v.tipo, v.texto FROM eventos v JOIN empresas e ON e.id = v.empresa_id ORDER BY v.em, v.id",
    ),
    (
        "tarefas",
        "SELECT t.empresa_id, e.nome empresa, t.titulo, t.dia, t.hora, local(t.concluida_em) concluida_em
         FROM tarefas t LEFT JOIN empresas e ON e.id = t.empresa_id ORDER BY t.dia, t.id",
    ),
];

/// Cria uma pasta com cinco planilhas CSV e um JSON completo. Devolve o caminho dela.
pub fn exportar(c: &Connection, destino: &Path) -> Result<PathBuf> {
    let pasta = destino.join(format!("exportacao-{}", chrono::Local::now().format("%Y-%m-%d-%H%M%S%3f")));
    fs::create_dir_all(&pasta).context("não foi possível criar a pasta da exportação")?;
    for (nome, sql) in PLANILHAS {
        planilha(c, &no_relogio(sql), &pasta.join(format!("{nome}.csv")))?;
    }
    let mut tudo = Map::new();
    let tabelas: Vec<String> = listar(
        c,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'empresas_busca%'
         AND name <> 'configuracoes' ORDER BY name",
        [],
        |l| l.get(0),
    )?;
    for t in tabelas {
        tudo.insert(t.clone(), registros(c, &t)?);
    }
    fs::write(pasta.join("tudo.json"), serde_json::to_vec_pretty(&Value::Object(tudo))?)?;
    Ok(pasta)
}

fn no_relogio(sql: &str) -> String {
    let mut partes = sql.split("local(");
    let mut saida = partes.next().unwrap_or_default().to_owned();
    for p in partes {
        saida += &format!("strftime('%Y-%m-%d %H:%M:%S', {}", p.replacen(')', ", 'localtime')", 1));
    }
    saida
}

fn planilha(c: &Connection, sql: &str, arquivo: &Path) -> Result<()> {
    let mut saida = fs::File::create(arquivo)?;
    // Marca de UTF-8 e ponto e vírgula: é o que o Excel em português espera.
    saida.write_all("\u{feff}".as_bytes())?;
    let mut csv = csv::WriterBuilder::new().delimiter(b';').from_writer(saida);
    let mut consulta = c.prepare(sql)?;
    let colunas = consulta.column_count();
    csv.write_record(consulta.column_names())?;
    let mut linhas = consulta.query([])?;
    while let Some(l) = linhas.next()? {
        let celulas = (0..colunas).map(|i| Ok(celula(l.get_ref(i)?))).collect::<Result<Vec<_>>>()?;
        csv.write_record(celulas)?;
    }
    csv.flush()?;
    Ok(())
}

fn celula(v: ValueRef<'_>) -> String {
    let Ok(t) = v.as_str() else { return v.as_i64().map_or(String::new(), |n| n.to_string()) };
    // Texto que começa assim seria executado como fórmula pelo Excel.
    if t.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{t}") } else { t.to_owned() }
}

fn registros(c: &Connection, tabela: &str) -> Result<Value> {
    let mut consulta = c.prepare(&format!("SELECT * FROM \"{tabela}\""))?;
    let nomes: Vec<String> = consulta.column_names().into_iter().map(str::to_owned).collect();
    let mut linhas = consulta.query([])?;
    let mut lista = Vec::new();
    while let Some(l) = linhas.next()? {
        let mut r = Map::new();
        for (i, nome) in nomes.iter().enumerate() {
            let valor = match l.get_ref(i)? {
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(n) => json!(n),
                ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                ValueRef::Null | ValueRef::Blob(_) => Value::Null,
            };
            r.insert(nome.clone(), valor);
        }
        lista.push(Value::Object(r));
    }
    Ok(Value::Array(lista))
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::{eventos, negocios};
    use super::*;

    #[test]
    fn exporta_tudo_e_nao_deixa_formula_passar() {
        let (d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "=HYPERLINK(\"x\")");
        eventos::registrar(c, e, None, "nota", "linha 1\nlinha \"2\"; fim").unwrap();
        negocios::salvar(c, None, &negocios::Novo { empresa_id: e, titulo: "Site".into(), valor_centavos: Some(150_005), etapa_id: None }).unwrap();
        let pasta = exportar(c, d.path()).unwrap();

        let ler = |n: &str| fs::read_to_string(pasta.join(n)).unwrap();
        assert!(ler("empresas.csv").contains("\"'=HYPERLINK(\"\"x\"\")\""));
        assert!(ler("negocios.csv").contains(";1500,05;"));
        assert!(ler("historico.csv").contains("\"linha 1\nlinha \"\"2\"\"; fim\""));
        let tudo: Value = serde_json::from_str(&ler("tudo.json")).unwrap();
        assert_eq!(tudo["empresas"][0]["nome"], "=HYPERLINK(\"x\")");
        assert_eq!(tudo["etapas"].as_array().unwrap().len(), 5);
        assert!(tudo.get("empresas_busca").is_none());
    }

    #[test]
    fn sem_valor_sai_vazio_e_a_hora_e_a_do_relogio_da_pessoa() {
        let (d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        negocios::salvar(c, None, &negocios::Novo { empresa_id: e, titulo: "Site".into(), valor_centavos: None, etapa_id: None }).unwrap();
        c.execute("UPDATE negocios SET criado_em = '2026-12-24T01:30:00Z'", []).unwrap();
        let pasta = exportar(c, d.path()).unwrap();
        let t = fs::read_to_string(pasta.join("negocios.csv")).unwrap();
        let hora = chrono::DateTime::parse_from_rfc3339("2026-12-24T01:30:00Z").unwrap().with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S");
        assert!(t.contains(";criado_em;fechado_em") && t.contains(&format!(";Site;;Novo;aberto;;{hora};\n")), "{t}");
        assert!(fs::read_to_string(pasta.join("tudo.json")).unwrap().contains("2026-12-24T01:30:00Z"));
    }
}
