//! Empresas encontradas nas buscas: juntar as fontes, dar a nota, listar e levar para o CRM as escolhidas.

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, Row, named_params, params};
use serde::{Deserialize, Serialize};

use super::empresas::{self, Dados};
use super::negocios::{self, Novo};
use super::nota::{self, Fatos, Motivo, Pesos};
use super::texto::{self, normalizar};
use super::{agora, bloqueios, campanhas, contatos, escrita, exigir, importar, listar};
use crate::fontes::lugares::Cidade;
use crate::fontes::site::{Achados, Analise};
use crate::fontes::{Destino, Fonte, Posicao, Registro, classificar};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Telefone {
    pub valor: String,
    pub fonte: String,
}

#[derive(Debug, Serialize)]
pub struct Talvez {
    pub id: i64,
    pub nome: String,
    pub endereco: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Achado {
    pub id: i64,
    pub empresa_id: Option<i64>,
    pub descartado: bool,
    pub nome: String,
    pub razao_social: Option<String>,
    pub cnpj: Option<String>,
    pub atividade: Option<String>,
    pub endereco: Option<String>,
    pub cidade: String,
    pub uf: String,
    pub telefones: Vec<Telefone>,
    pub emails: Vec<String>,
    pub site: Option<String>,
    pub rede: Option<String>,
    pub na_receita: bool,
    pub no_maps: bool,
    pub nota_google: Option<f64>,
    pub avaliacoes: Option<i64>,
    pub abertura: Option<String>,
    pub porte: Option<String>,
    pub socios: Vec<String>,
    pub situacao: Option<String>,
    pub receita_em: Option<String>,
    pub analise: Option<Analise>,
    pub nota: i64,
    pub motivos: Vec<Motivo>,
    pub talvez: Option<Talvez>,
    /// A do Google Maps ou, sem ela, o meio do CEP, se os endereços da cidade já vieram do IBGE.
    pub posicao: Option<Posicao>,
    /// A posição é a do CEP.
    pub aproximada: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Filtro {
    Todas,
    SemSite,
    SoRede,
    ComProblema,
    PoucasAvaliacoes,
    Celular,
    Recentes30,
    Recentes90,
    Recentes180,
    /// Não dá para pôr no mapa.
    SemPosicao,
    /// As que ainda não tinham aparecido numa busca acompanhada.
    Novas,
    Descartadas,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Consulta {
    pub busca: i64,
    pub texto: String,
    pub filtro: Filtro,
    /// Só as que têm posição, para a tela do mapa.
    pub no_mapa: bool,
    /// No mapa, também as que só têm a posição do CEP.
    pub aproximadas: bool,
    pub limite: u32,
}

const CAMPOS: &str = "a.id, a.empresa_id, a.descartado, a.nome, a.razao_social, a.cnpj, a.atividade, a.endereco, a.cidade, a.uf,
    (SELECT json_group_array(json_object('valor', valor, 'fonte', fonte)) FROM
        (SELECT valor, fonte FROM achados_telefones WHERE achado_id = a.id ORDER BY length(valor) DESC, fonte = 'receita', rowid)),
    a.emails, a.site, a.rede, a.receita_em, a.maps_em, a.nota_google, a.avaliacoes, a.abertura, a.porte, a.socios, a.situacao,
    a.analise, a.nota, a.motivos, t.id, t.nome, t.endereco, coalesce(a.lat, k.lat), coalesce(a.lon, k.lon), a.lat IS NULL AND k.lat IS NOT NULL
    FROM achados a LEFT JOIN achados t ON t.id = a.talvez_id
        -- Se cada uma já achou o próprio par, não há mais dúvida.
        AND (a.cnpj IS NULL OR t.cnpj IS NULL) AND (a.maps_id IS NULL OR t.maps_id IS NULL)
        LEFT JOIN ceps k ON k.cep = a.cep";

fn ler(l: &Row<'_>) -> rusqlite::Result<Achado> {
    let receita_em: Option<String> = l.get(14)?;
    let talvez = match l.get(25)? {
        Some(id) => Some(Talvez { id, nome: l.get(26)?, endereco: l.get(27)? }),
        None => None,
    };
    Ok(Achado {
        id: l.get(0)?,
        empresa_id: l.get(1)?,
        descartado: l.get(2)?,
        nome: l.get(3)?,
        razao_social: l.get(4)?,
        cnpj: l.get(5)?,
        atividade: l.get(6)?,
        endereco: l.get(7)?,
        cidade: l.get(8)?,
        uf: l.get(9)?,
        telefones: de_json(l, 10)?,
        emails: de_json(l, 11)?,
        site: l.get(12)?,
        rede: l.get(13)?,
        na_receita: receita_em.is_some(),
        receita_em,
        no_maps: l.get::<_, Option<String>>(15)?.is_some(),
        nota_google: l.get(16)?,
        avaliacoes: l.get(17)?,
        abertura: l.get(18)?,
        porte: l.get(19)?,
        socios: de_json(l, 20)?,
        situacao: l.get(21)?,
        analise: match l.get::<_, Option<String>>(22)? {
            Some(_) => Some(de_json(l, 22)?),
            None => None,
        },
        nota: l.get(23)?,
        motivos: de_json(l, 24)?,
        talvez,
        posicao: l.get::<_, Option<f64>>(28)?.zip(l.get(29)?).map(|(lat, lon)| Posicao { lat, lon }),
        aproximada: l.get(30)?,
    })
}

fn de_json<T: serde::de::DeserializeOwned>(l: &Row<'_>, i: usize) -> rusqlite::Result<T> {
    let t: String = l.get(i)?;
    serde_json::from_str(&t).map_err(|e| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e)))
}

pub fn abrir(c: &Connection, id: i64) -> Result<Achado> {
    c.prepare_cached(&format!("SELECT {CAMPOS} WHERE a.id = ?1"))?.query_row([id], ler).optional()?.context("esse resultado não existe mais")
}

/// O que se sabe de uma empresa que já está no CRM.
pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Option<Achado>> {
    let sql = format!("SELECT {CAMPOS} WHERE a.empresa_id = ?1 ORDER BY (a.receita_em IS NOT NULL) + (a.maps_em IS NOT NULL) DESC, a.id DESC LIMIT 1");
    Ok(c.prepare_cached(&sql)?.query_row([empresa], ler).optional()?)
}

/// Quantas palavras da busca a empresa tem no nome, em SQL. O Google já procura pela palavra: as dele valem todas.
/// Zero para todas quando o ramo tem código próprio.
fn certeza(c: &Connection, busca: i64) -> Result<String> {
    // Só letras e números, por causa do `normalizar`: dá para pôr direto no SQL.
    let palavras = if super::buscas::existe(c, busca)? { crate::fontes::ramos::no_nome(&super::buscas::alvo(c, busca)?.0) } else { vec![] };
    if palavras.is_empty() {
        // Um número solto no ORDER BY seria o número de uma coluna.
        return Ok("(SELECT 0)".into());
    }
    let no_nome = palavras.iter().map(|p| format!("(' ' || a.nome_normal || ' ' || lower(coalesce(a.razao_social, '')) LIKE '% {p}%')")).collect::<Vec<_>>().join(" + ");
    Ok(format!("iif(a.maps_em IS NOT NULL, {}, {no_nome})", palavras.len()))
}

pub fn consultar(c: &Connection, q: &Consulta, hoje: NaiveDate) -> Result<(i64, Vec<Achado>)> {
    const ONDE: &str = "a.id IN (SELECT achado_id FROM buscas_achados WHERE busca_id = :busca)
        AND a.descartado = (:filtro = 'descartadas')
        AND (NOT :no_mapa OR a.lat IS NOT NULL OR (:aproximadas AND EXISTS (SELECT 1 FROM ceps WHERE cep = a.cep)))
        AND (:texto = '' OR a.nome_normal LIKE '%' || :texto || '%')
        AND CASE :filtro
            WHEN 'semSite' THEN a.site IS NULL AND a.maps_em IS NOT NULL
            WHEN 'soRede' THEN a.site IS NULL AND a.rede IS NOT NULL
            WHEN 'poucasAvaliacoes' THEN a.avaliacoes < 10
            WHEN 'comProblema' THEN a.problemas > 0
            WHEN 'celular' THEN EXISTS (SELECT 1 FROM achados_telefones WHERE achado_id = a.id AND length(valor) = 13)
            WHEN 'recentes' THEN a.abertura >= :desde
            WHEN 'semPosicao' THEN a.lat IS NULL AND NOT EXISTS (SELECT 1 FROM ceps WHERE cep = a.cep)
            WHEN 'novas' THEN a.empresa_id IS NULL AND EXISTS (SELECT 1 FROM buscas_achados WHERE busca_id = :busca AND achado_id = a.id AND nova = 1)
            ELSE 1 END";
    let (filtro, dias) = match q.filtro {
        Filtro::Todas => ("todas", 0),
        Filtro::SemSite => ("semSite", 0),
        Filtro::SoRede => ("soRede", 0),
        Filtro::PoucasAvaliacoes => ("poucasAvaliacoes", 0),
        Filtro::ComProblema => ("comProblema", 0),
        Filtro::Celular => ("celular", 0),
        Filtro::Recentes30 => ("recentes", 30),
        Filtro::Recentes90 => ("recentes", 90),
        Filtro::Recentes180 => ("recentes", 180),
        Filtro::SemPosicao => ("semPosicao", 0),
        Filtro::Novas => ("novas", 0),
        Filtro::Descartadas => ("descartadas", 0),
    };
    let desde = (hoje - chrono::TimeDelta::days(dias)).to_string();
    let texto = normalizar(&q.texto);
    let total = c.prepare_cached(&format!("SELECT count(*) FROM achados a WHERE {ONDE}"))?.query_row(
        named_params! { ":busca": q.busca, ":filtro": filtro, ":texto": texto, ":desde": desde, ":no_mapa": q.no_mapa, ":aproximadas": q.aproximadas },
        |l| l.get(0),
    )?;
    let certeza = certeza(c, q.busca)?;
    let itens = listar(
        c,
        // As que já foram para o CRM vão para o fim, para a próxima leva ficar no topo. Empate: quem tem mais avaliações, depois o mais novo.
        &format!("SELECT {CAMPOS} WHERE {ONDE} ORDER BY a.empresa_id IS NOT NULL, {certeza} DESC, a.nota DESC, a.avaliacoes DESC, a.abertura DESC, a.id LIMIT :limite"),
        named_params! { ":busca": q.busca, ":filtro": filtro, ":texto": texto, ":desde": desde, ":no_mapa": q.no_mapa, ":aproximadas": q.aproximadas, ":limite": q.limite.min(2000) },
        ler,
    )?;
    Ok((total, itens))
}

/// Quantas da busca só têm a posição do CEP, e quantas não dá para pôr no mapa.
pub fn sem_posicao(c: &Connection, busca: i64) -> Result<(i64, i64)> {
    Ok(c.query_row(
        "SELECT count(k.cep), count(*) - count(k.cep) FROM buscas_achados b JOIN achados a ON a.id = b.achado_id LEFT JOIN ceps k ON k.cep = a.cep WHERE b.busca_id = ?1 AND a.descartado = 0 AND a.lat IS NULL",
        [busca],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?)
}

// ---------------------------------------------------------------- guardar

fn nome_da(fonte: Fonte) -> &'static str {
    match fonte {
        Fonte::Receita => "receita",
        Fonte::Maps => "maps",
        Fonte::Site => "site",
    }
}

/// Guarda um resultado e devolve o id. Junta com o da outra fonte só quando há certeza.
pub fn guardar(c: &Connection, fonte: Fonte, r: &Registro, cidade: &Cidade, genericas: &[String], pesos: Pesos) -> Result<i64> {
    let conhecido: Option<i64> = c
        .prepare_cached("SELECT id FROM achados WHERE cnpj = ?1 OR maps_id = ?2 LIMIT 1")?
        .query_row(params![r.cnpj, r.maps_id], |l| l.get(0))
        .optional()?;
    let par = match conhecido {
        Some(id) => Par::Certo(id),
        None => procurar_par(c, fonte, r, cidade, genericas)?,
    };
    let id = match par {
        Par::Certo(id) => id,
        Par::Talvez(_) | Par::Nenhum => {
            c.prepare_cached("INSERT INTO achados (nome, nome_normal, cidade, uf) VALUES (?1, ?2, ?3, ?4)")?
                .execute(params![r.nome, normalizar(&r.nome), cidade.nome, cidade.uf])?;
            c.last_insert_rowid()
        }
    };
    atualizar(c, id, fonte, r)?;
    if let Par::Talvez(outro) = par {
        c.execute("UPDATE achados SET talvez_id = ?2 WHERE id = ?1", [id, outro])?;
    }
    // Já é cliente ou já está no CRM: aparece marcada, em vez de virar repetida.
    let d = dados(&abrir(c, id)?);
    if let Some(empresa) = importar::existente(c, &d, Some(id))? {
        c.execute("UPDATE achados SET empresa_id = ?2 WHERE id = ?1 AND empresa_id IS NULL", [id, empresa])?;
    }
    avaliar(c, id, pesos)?;
    Ok(id)
}

fn atualizar(c: &Connection, id: i64, fonte: Fonte, r: &Registro) -> Result<()> {
    let socios = (!r.socios.is_empty()).then(|| serde_json::to_string(&r.socios)).transpose()?;
    // O nome do Maps é o da fachada: vale mais que o do cadastro.
    c.prepare_cached(
        "UPDATE achados SET
            nome = CASE WHEN :maps OR maps_em IS NULL THEN :nome ELSE nome END,
            nome_normal = CASE WHEN :maps OR maps_em IS NULL THEN :normal ELSE nome_normal END,
            razao_social = coalesce(:razao, razao_social), cnpj = coalesce(cnpj, :cnpj), maps_id = coalesce(maps_id, :maps_id),
            atividade = CASE WHEN :maps THEN coalesce(:atividade, atividade) ELSE coalesce(atividade, :atividade) END,
            endereco = CASE WHEN :maps THEN coalesce(:endereco, endereco) ELSE coalesce(endereco, :endereco) END,
            cep = coalesce(cep, :cep), lat = coalesce(:lat, lat), lon = coalesce(:lon, lon), nota_google = coalesce(:nota, nota_google), avaliacoes = coalesce(:avaliacoes, avaliacoes),
            -- O perfil do Maps mostra um endereço só: se agora é uma rede social ou um guia, o site de antes saiu de lá.
            site = CASE WHEN :maps AND :site IS NULL AND :rede IS NOT NULL THEN NULL ELSE coalesce(:site, site) END, rede = coalesce(:rede, rede), abertura = coalesce(:abertura, abertura),
            porte = coalesce(:porte, porte), socios = coalesce(:socios, socios),
            receita_em = CASE WHEN :maps THEN receita_em ELSE :agora END, maps_em = CASE WHEN :maps THEN :agora ELSE maps_em END
         WHERE id = :id",
    )?
    .execute(named_params! {
        ":id": id, ":maps": fonte == Fonte::Maps, ":nome": r.nome, ":normal": normalizar(&r.nome), ":razao": r.razao_social,
        ":cnpj": r.cnpj, ":maps_id": r.maps_id, ":atividade": r.atividade, ":endereco": r.endereco, ":cep": r.cep,
        ":lat": r.posicao.map(|p| p.lat), ":lon": r.posicao.map(|p| p.lon),
        ":nota": r.nota_google, ":avaliacoes": r.avaliacoes, ":site": r.site, ":rede": r.rede, ":abertura": r.abertura,
        ":porte": r.porte, ":socios": socios, ":agora": agora(),
    })?;
    if let Some(cnpj) = &r.cnpj && bloqueios::tem(c, &bloqueios::do_cnpj(cnpj))? {
        c.execute("UPDATE achados SET descartado = 1 WHERE id = ?1", [id])?;
    }
    acrescentar(c, id, fonte, &r.telefones, &r.emails)
}

fn acrescentar(c: &Connection, id: i64, fonte: Fonte, telefones: &[String], emails: &[String]) -> Result<()> {
    for t in telefones {
        // O telefone que aparece no Maps ou no site vale mais que o do cadastro.
        c.prepare_cached(
            "INSERT INTO achados_telefones (achado_id, valor, fonte) VALUES (?1, ?2, ?3)
             ON CONFLICT DO UPDATE SET fonte = excluded.fonte WHERE fonte = 'receita'",
        )?
        .execute(params![id, t, nome_da(fonte)])?;
        // Quem pediu para parar não volta à lista por uma busca nova.
        if bloqueios::tem(c, t)? {
            c.execute("UPDATE achados SET descartado = 1 WHERE id = ?1", [id])?;
        }
    }
    if !emails.is_empty() {
        let mut todos: Vec<String> = c.query_row("SELECT emails FROM achados WHERE id = ?1", [id], |l| de_json(l, 0))?;
        todos.extend(emails.iter().filter(|e| !todos.contains(e)).cloned().collect::<Vec<_>>());
        c.execute("UPDATE achados SET emails = ?2 WHERE id = ?1", params![id, serde_json::to_string(&todos)?])?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Par {
    Certo(i64),
    Talvez(i64),
    Nenhum,
}

/// O CEP que vale para a cidade inteira, como 75240-000: não diz nada sobre ser a mesma empresa.
fn cep_geral(cep: &str) -> bool {
    cep.ends_with("000")
}

/// Procura a mesma empresa vinda da outra fonte, pelo telefone e depois por CEP e nome.
/// Uma prova só, como o telefone, que pode ser do contador, vira pergunta: juntar errado não tem volta.
fn procurar_par(c: &Connection, fonte: Fonte, r: &Registro, cidade: &Cidade, genericas: &[String]) -> Result<Par> {
    let sem = if fonte == Fonte::Maps { "maps_id" } else { "cnpj" };
    let meus = distintivas(&[&r.nome, r.razao_social.as_deref().unwrap_or("")], genericas);
    let ler = |l: &Row<'_>| {
        Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?, l.get::<_, Option<String>>(2)?.unwrap_or_default(), l.get::<_, Option<String>>(3)?))
    };
    let comuns = |nome: &str, razao: &str| {
        let deles = distintivas(&[nome, razao], genericas);
        (meus.iter().filter(|m| deles.contains(m)).count(), meus.len().min(deles.len()))
    };

    let mut por_telefone = vec![];
    for t in &r.telefones {
        por_telefone.extend(listar(
            c,
            &format!(
                "SELECT id, nome, razao_social, cep FROM achados WHERE {sem} IS NULL AND cidade = ?2 AND uf = ?3
                 AND id IN (SELECT achado_id FROM achados_telefones WHERE valor = ?1) ORDER BY id LIMIT 50"
            ),
            params![t, cidade.nome, cidade.uf],
            ler,
        )?);
    }
    por_telefone.sort_by_key(|p| p.0);
    por_telefone.dedup_by_key(|p| p.0);
    let mesmo_cep = |cep: &Option<String>| cep.as_deref().is_some_and(|x| !cep_geral(x)) && *cep == r.cep;
    let provados: Vec<i64> = por_telefone.iter().filter(|(_, n, z, cep)| comuns(n, z).0 > 0 || mesmo_cep(cep)).map(|p| p.0).collect();
    match provados[..] {
        [um] => return Ok(Par::Certo(um)),
        [primeiro, ..] => return Ok(Par::Talvez(primeiro)),
        [] => {}
    }
    let so_telefone = por_telefone.first().map_or(Par::Nenhum, |p| Par::Talvez(p.0));

    let Some(cep) = &r.cep else { return Ok(so_telefone) };
    let vizinhas = listar(
        c,
        &format!("SELECT id, nome, razao_social, cep FROM achados WHERE {sem} IS NULL AND cep = ?1 AND cidade = ?2 AND uf = ?3 ORDER BY id LIMIT 200"),
        params![cep, cidade.nome, cidade.uf],
        ler,
    )?;
    let mut melhores: Vec<(usize, usize, i64)> =
        vizinhas.iter().map(|(id, n, z, _)| { let (iguais, de) = comuns(n, z); (iguais, de, *id) }).filter(|(iguais, ..)| *iguais > 0).collect();
    melhores.sort_by_key(|(iguais, ..)| std::cmp::Reverse(*iguais));
    let geral = cep_geral(cep);
    Ok(match melhores[..] {
        // Mesmo CEP e o nome todo, sem outra candidata igual.
        [(iguais, de, id), ref resto @ ..] if !geral && (iguais >= 2 || iguais == de) && resto.first().is_none_or(|o| o.0 < iguais) => Par::Certo(id),
        _ if so_telefone != Par::Nenhum => so_telefone,
        // Na cidade de um CEP só, uma palavra solta em comum não vale nem a pergunta.
        [(iguais, de, id), ..] if !geral || iguais >= 2 || iguais == de => Par::Talvez(id),
        _ => Par::Nenhum,
    })
}

const COMUNS: [&str; 61] = [
    "ltda", "epp", "eireli", "mei", "cia", "dra", "dr", "das", "dos", "com", "para", "por", "centro", "clinica", "clinicas", "consultorio",
    "instituto", "servicos", "servico", "comercio", "comercial", "empresa", "grupo", "loja", "lojas", "casa", "espaco", "studio", "estudio",
    "atendimento", "especializada", "especializado", "especialidades", "integrada", "avancada", "sociedade", "individual", "unipessoal",
    "advocacia", "produtos", "brasil", "atividade", "atividades", "distribuidora", "industria", "filial", "matriz", "unidade", "saude", "estetica",
    "integrado", "nucleo", "especialista", "excelencia", "tratamento", "profissional", "sao", "santo", "santa", "nossa", "senhora",
];

/// As palavras do nome que distinguem uma empresa de outra do mesmo ramo e cidade.
fn distintivas(nomes: &[&str], genericas: &[String]) -> Vec<String> {
    let mut palavras: Vec<String> = nomes
        .iter()
        .flat_map(|n| normalizar(n).split(' ').map(str::to_owned).collect::<Vec<_>>())
        .filter(|p| p.len() >= 3 && !p.bytes().all(|b| b.is_ascii_digit()) && !COMUNS.contains(&p.as_str()))
        // "odonto", "odontologia" e "odontológica" são a mesma palavra para este fim.
        .filter(|p| !genericas.iter().any(|g| p == g || (g.len() >= 5 && p.len() >= 5 && p.is_char_boundary(5) && g.starts_with(&p[..5]))))
        .collect();
    palavras.sort();
    palavras.dedup();
    palavras
}

/// As palavras do ramo e da cidade, que se repetem em quase todos os nomes.
pub fn genericas(ramo: &crate::fontes::ramos::Ramo, cidade: &Cidade) -> Vec<String> {
    normalizar(&format!("{} {} {}", ramo.nome, ramo.termo, cidade.nome)).split(' ').filter(|p| p.len() >= 3).map(str::to_owned).collect()
}

/// Junta dois resultados que a pessoa disse serem a mesma empresa.
pub fn juntar(c: &Connection, id: i64, pesos: Pesos) -> Result<()> {
    let a = abrir(c, id)?;
    let outro = abrir(c, a.talvez.as_ref().context("esse resultado já foi resolvido")?.id)?;
    let conflito = |x: &Option<String>, y: &Option<String>| x.is_some() && y.is_some() && x != y;
    if conflito(&a.cnpj, &outro.cnpj) || (a.no_maps && outro.no_maps) {
        bail!("cada uma tem o próprio cadastro. São empresas diferentes");
    }
    // Fica o do Maps, que tem o nome da fachada.
    let (fica, sai) = if a.no_maps { (a.id, outro.id) } else { (outro.id, a.id) };
    // Se uma delas já tinha aparecido, a empresa não é nova.
    c.execute(
        "INSERT INTO buscas_achados (busca_id, achado_id, nova) SELECT busca_id, ?1, nova FROM buscas_achados WHERE achado_id = ?2
         ON CONFLICT (busca_id, achado_id) DO UPDATE SET nova = min(nova, excluded.nova)",
        [fica, sai],
    )?;
    c.execute("UPDATE OR IGNORE achados_telefones SET achado_id = ?1 WHERE achado_id = ?2", [fica, sai])?;
    c.execute("UPDATE achados SET talvez_id = ?1 WHERE talvez_id = ?2 AND id <> ?1", [fica, sai])?;
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS saindo AS SELECT * FROM achados WHERE 0; DELETE FROM temp.saindo;")?;
    c.execute("INSERT INTO temp.saindo SELECT * FROM achados WHERE id = ?1", [sai])?;
    // O CNPJ é único: a linha antiga sai antes de a nova receber.
    c.execute("DELETE FROM achados WHERE id = ?1", [sai])?;
    c.execute(
        "UPDATE achados AS a SET razao_social = coalesce(a.razao_social, s.razao_social), cnpj = coalesce(a.cnpj, s.cnpj),
            endereco = coalesce(a.endereco, s.endereco), cep = coalesce(a.cep, s.cep), lat = coalesce(a.lat, s.lat), lon = coalesce(a.lon, s.lon), site = coalesce(a.site, s.site),
            abertura = coalesce(a.abertura, s.abertura), porte = coalesce(a.porte, s.porte), situacao = coalesce(a.situacao, s.situacao),
            socios = CASE a.socios WHEN '[]' THEN s.socios ELSE a.socios END, emails = CASE a.emails WHEN '[]' THEN s.emails ELSE a.emails END,
            receita_em = coalesce(a.receita_em, s.receita_em), empresa_id = coalesce(a.empresa_id, s.empresa_id), talvez_id = NULL
         FROM temp.saindo s WHERE a.id = ?1",
        [fica],
    )?;
    avaliar(c, fica, pesos)
}

pub fn separar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("UPDATE achados SET talvez_id = NULL WHERE id = ?1", [id])?, "esse resultado")
}

pub fn descartar(c: &Connection, ids: &[i64], descartar: bool) -> Result<()> {
    for id in ids {
        c.prepare_cached("UPDATE achados SET descartado = ?2 WHERE id = ?1")?.execute(params![id, descartar])?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    Site,
    Rede,
    Maps,
}

pub fn endereco(c: &Connection, id: i64, qual: Link) -> Result<String> {
    let coluna = match qual {
        Link::Site => "site",
        Link::Rede => "rede",
        Link::Maps => "maps_id",
    };
    let (nome, valor): (String, Option<String>) = c
        .query_row(&format!("SELECT nome, {coluna} FROM achados WHERE id = ?1"), [id], |l| Ok((l.get(0)?, l.get(1)?)))
        .optional()?
        .context("esse resultado não existe mais")?;
    let valor = valor.context("essa empresa não tem esse endereço")?;
    Ok(if matches!(qual, Link::Maps) { crate::fontes::maps::link(&nome, &valor) } else { valor })
}

// ---------------------------------------------------------------- nota

/// Nos testes o dia é fixo: a nota depende da idade da empresa.
fn hoje() -> NaiveDate {
    if cfg!(test) { NaiveDate::from_ymd_opt(2026, 12, 23).unwrap_or_default() } else { chrono::Local::now().date_naive() }
}

pub fn avaliar(c: &Connection, id: i64, pesos: Pesos) -> Result<()> {
    let n = nota_de(&abrir(c, id)?, pesos);
    c.prepare_cached("UPDATE achados SET nota = ?2, motivos = ?3, problemas = ?4 WHERE id = ?1")?
        .execute(params![id, n.nota, serde_json::to_string(&n.motivos)?, n.problemas])?;
    Ok(())
}

fn nota_de(a: &Achado, pesos: Pesos) -> nota::Nota {
    let celular = a.telefones.iter().any(|t| t.valor.len() == 13 && t.valor.starts_with("55"));
    nota::calcular(
        &Fatos {
            no_maps: a.no_maps,
            na_receita: a.na_receita,
            site: a.site.as_deref(),
            rede: a.rede.as_deref(),
            analise: a.analise.as_ref(),
            nota_google: a.nota_google,
            avaliacoes: a.avaliacoes,
            abertura: a.abertura.as_deref().and_then(|d| d.parse().ok()),
            celular,
            fixo: !celular && !a.telefones.is_empty(),
            email: !a.emails.is_empty(),
        },
        pesos,
        hoje(),
    )
}

/// Uma empresa no topo da lista, se a nota fosse calculada de outro jeito.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Previa {
    pub id: i64,
    pub nome: String,
    pub nota: u32,
    pub motivos: Vec<Motivo>,
    /// O lugar dela na lista de hoje, a partir de 1.
    pub antes: usize,
}

/// As primeiras da busca com estes pesos, sem guardar nada.
pub fn previa(c: &Connection, busca: i64, pesos: Pesos, quantas: usize) -> Result<Vec<Previa>> {
    const DELA: &str = "a.id IN (SELECT achado_id FROM buscas_achados WHERE busca_id = ?1) AND a.descartado = 0 AND a.empresa_id IS NULL";
    let certeza = certeza(c, busca)?;
    let todas = listar(c, &format!("SELECT {CAMPOS} WHERE {DELA} ORDER BY {certeza} DESC, a.nota DESC, a.avaliacoes DESC, a.abertura DESC, a.id"), [busca], ler)?;
    let certas: std::collections::HashMap<i64, i64> =
        listar(c, &format!("SELECT a.id, {certeza} FROM achados a WHERE {DELA}"), [busca], |l| Ok((l.get(0)?, l.get(1)?)))?.into_iter().collect();
    let mut todas: Vec<_> = todas.into_iter().enumerate().map(|(i, a)| (nota_de(&a, pesos), i + 1, a)).collect();
    todas.sort_by(|(m, _, a), (n, _, b)| {
        (certas[&b.id], n.nota, b.avaliacoes, &b.abertura, a.id).cmp(&(certas[&a.id], m.nota, a.avaliacoes, &a.abertura, b.id))
    });
    Ok(todas.into_iter().take(quantas).map(|(n, antes, a)| Previa { id: a.id, nome: a.nome, nota: n.nota, motivos: n.motivos, antes }).collect())
}

pub fn avaliar_todos(c: &Connection, pesos: Pesos) -> Result<()> {
    for id in listar(c, "SELECT id FROM achados", [], |l| l.get(0))? {
        avaliar(c, id, pesos)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- sites

/// Sites desta busca que ainda não foram vistos, ou foram há mais de 30 dias, ou antes de o app procurar o código de anúncios.
/// O que não deu para verificar volta depois de um dia. As melhores notas primeiro.
pub fn sites_para_ver(c: &Connection, busca: i64) -> Result<Vec<(i64, String)>> {
    let ha = |dias| (chrono::Utc::now() - chrono::TimeDelta::days(dias)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    listar(
        c,
        "SELECT a.id, a.site FROM achados a JOIN buscas_achados b ON b.achado_id = a.id
         WHERE b.busca_id = ?1 AND a.site IS NOT NULL AND a.descartado = 0
            AND (a.analise IS NULL OR a.analise_site <> a.site OR json_extract(a.analise, '$.em') < ?2
                OR json_extract(a.analise, '$.situacao') = 'naoVerificado' AND json_extract(a.analise, '$.em') < ?3
                OR json_type(a.analise, '$.anuncios') IS NULL)
         ORDER BY a.nota DESC, a.id",
        params![busca, ha(30), ha(1)],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )
}

pub fn guardar_analise(c: &Connection, id: i64, site: &str, analise: &Analise, achados: &Achados, pesos: Pesos) -> Result<()> {
    if achados.sem_site_proprio {
        c.execute(
            "UPDATE achados SET site = NULL, analise = NULL, analise_site = NULL, rede = coalesce(rede, ?3) WHERE id = ?1 AND site = ?2",
            params![id, site, achados.rede],
        )?;
        return if c.changes() > 0 { avaliar(c, id, pesos) } else { Ok(()) };
    }
    let n = c.execute(
        "UPDATE achados SET analise = ?3, analise_site = ?2, rede = coalesce(rede, ?4) WHERE id = ?1 AND site = ?2",
        params![id, site, serde_json::to_string(analise)?, achados.rede],
    )?;
    // Apagado ou com outro site enquanto a visita acontecia.
    if n == 0 {
        return Ok(());
    }
    acrescentar(c, id, Fonte::Site, &achados.telefones, &achados.emails)?;
    avaliar(c, id, pesos)
}

/// Qual regra para "site fora do ar" e "site próprio" estes dados já seguem.
const REGRA_DOS_SITES: &str = "regra_dos_sites";

/// Até a 0.11, demora na conexão virava "fora do ar", e a página em um guia contava como site. Essas conclusões são apagadas,
/// com a nota e o texto da IA que saíram delas: a próxima busca visita os sites de novo. Roda uma vez em cada banco.
pub fn rever_sites(c: &Connection, pesos: Pesos) -> Result<()> {
    if c.query_row("SELECT EXISTS (SELECT 1 FROM configuracoes WHERE chave = ?1)", [REGRA_DOS_SITES], |l| l.get(0))? {
        return Ok(());
    }
    let com_site = listar(
        c,
        "SELECT id, site, empresa_id, coalesce(json_extract(analise, '$.situacao') = 'foraDoAr', 0) FROM achados WHERE site IS NOT NULL",
        [],
        |l| Ok((l.get::<_, i64>(0)?, l.get::<_, String>(1)?, l.get::<_, Option<i64>>(2)?, l.get::<_, bool>(3)?)),
    )?;
    for (id, site, empresa, fora) in com_site {
        let rede = match classificar(&site) {
            Some(Destino::Rede(r)) => Some(r),
            _ => None,
        };
        if rede.is_none() && !fora {
            continue;
        }
        c.execute(
            "UPDATE achados SET analise = NULL, analise_site = NULL, site = iif(?2 IS NULL, site, NULL), rede = coalesce(rede, ?2) WHERE id = ?1",
            params![id, rede],
        )?;
        avaliar(c, id, pesos)?;
        // A mensagem que a IA escreveu com esse fato volta ao texto da campanha. Se a pessoa mudou o texto, ele fica, mas precisa de nova aprovação.
        c.execute(
            "UPDATE fila SET texto = iif(texto = json_extract(ia, '$.texto'), NULL, texto), ia = iif(texto = json_extract(ia, '$.texto'), NULL, ia), aprovada_em = NULL
             WHERE empresa_id = ?1 AND estado = 'rascunho' AND instr(ia, ?2) > 0",
            params![empresa, escrita::NAO_ABRIU],
        )?;
    }
    c.execute("INSERT INTO configuracoes (chave, valor) VALUES (?1, '2')", [REGRA_DOS_SITES])?;
    Ok(())
}

// ---------------------------------------------------------------- levar para o CRM

fn dados(a: &Achado) -> Dados {
    let t = |x: &Option<String>| x.clone().unwrap_or_default();
    Dados {
        nome: a.nome.clone(),
        razao_social: t(&a.razao_social),
        cnpj: t(&a.cnpj),
        atividade: t(&a.atividade),
        cidade: a.cidade.clone(),
        uf: a.uf.clone(),
        endereco: t(&a.endereco),
        site: t(&a.site),
    }
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Levadas {
    pub novas: u32,
    pub ja_estavam: u32,
    /// Quantas entraram na campanha escolhida.
    pub na_campanha: Option<u32>,
}

pub fn adicionar(c: &Connection, ids: &[i64], por_no_funil: bool, campanha: Option<i64>, hoje: NaiveDate) -> Result<Levadas> {
    let mut empresas_levadas = vec![];
    let mut r = Levadas::default();
    for id in ids {
        let a = abrir(c, *id)?;
        let d = dados(&a);
        let conhecida = match a.empresa_id {
            Some(e) => Some(e),
            None => importar::existente(c, &d, Some(*id))?,
        };
        let empresa = if let Some(e) = conhecida {
            // O CNPJ pode já estar em outra empresa: aí ele não é copiado.
            let livre = c.query_row("SELECT NOT EXISTS (SELECT 1 FROM empresas WHERE cnpj = ?1 AND id <> ?2)", params![d.cnpj, e], |l| l.get(0))?;
            empresas::completar(c, e, &Dados { cnpj: if livre { d.cnpj.clone() } else { String::new() }, ..d })?;
            r.ja_estavam += 1;
            e
        } else {
            let e = empresas::salvar(c, None, &d, None)?;
            c.execute("DELETE FROM origens WHERE empresa_id = ?1", [e])?;
            for (veio, fonte) in [(a.na_receita, "receita"), (a.no_maps, "maps")] {
                if veio {
                    empresas::registrar_origem(c, e, fonte, None)?;
                }
            }
            for s in a.socios.iter().take(3) {
                contatos::salvar(c, None, e, s, if a.porte.as_deref() == Some("MEI") { "Titular" } else { "Sócio" })?;
            }
            if por_no_funil {
                negocios::salvar(c, None, &Novo { empresa_id: e, titulo: String::new(), valor_centavos: None, etapa_id: None })?;
            }
            r.novas += 1;
            e
        };
        for t in &a.telefones {
            contatos::acrescentar_canal(c, empresa, None, "telefone", &t.valor)?;
        }
        for m in &a.emails {
            contatos::acrescentar_canal(c, empresa, None, "email", m)?;
        }
        c.execute("UPDATE achados SET empresa_id = ?2, descartado = 0 WHERE id = ?1", [*id, empresa])?;
        empresas::indexar(c, empresa)?;
        empresas_levadas.push(empresa);
    }
    if let Some(k) = campanha {
        r.na_campanha = Some(campanhas::adicionar_novas(c, k, &empresas_levadas, hoje)?);
    }
    Ok(r)
}

/// Guarda o que a Receita disse hoje sobre o CNPJ de uma empresa do CRM.
pub fn guardar_conferencia(c: &Connection, empresa: i64, r: &Registro, situacao: &str, pesos: Pesos) -> Result<()> {
    let d = empresas::dados(c, empresa)?;
    if r.cnpj.as_deref() != Some(d.cnpj.as_str()) {
        bail!("o CNPJ da empresa mudou durante a conferência. Tente de novo");
    }
    let id = match c.query_row("SELECT id FROM achados WHERE cnpj = ?1", [&d.cnpj], |l| l.get(0)).optional()? {
        Some(id) => id,
        None => match da_empresa(c, empresa)?.filter(|a| a.cnpj.is_none()) {
            Some(a) => a.id,
            None => {
                c.execute(
                    "INSERT INTO achados (nome, nome_normal, cidade, uf) VALUES (?1, ?2, ?3, ?4)",
                    params![d.nome, normalizar(&d.nome), d.cidade, d.uf],
                )?;
                c.last_insert_rowid()
            }
        },
    };
    atualizar(c, id, Fonte::Receita, r)?;
    c.execute("UPDATE achados SET empresa_id = ?2, situacao = ?3 WHERE id = ?1", params![id, empresa, texto::limpo(situacao)])?;
    avaliar(c, id, pesos)
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, dados as novos};
    use super::*;
    use crate::fontes::{lugares, ramos};

    fn cidade() -> Cidade {
        lugares::achar("Goiânia, GO").unwrap()
    }

    fn por(c: &Connection, fonte: Fonte, r: Registro) -> i64 {
        let g = genericas(&ramos::entender("dentista").unwrap(), &cidade());
        guardar(c, fonte, &r, &cidade(), &g, Pesos::default()).unwrap()
    }

    fn receita(nome: &str, cnpj: &str, tel: &str, cep: &str) -> Registro {
        Registro {
            nome: nome.into(), razao_social: Some(format!("{nome} Ltda")), cnpj: Some(cnpj.into()), cep: texto::limpo(cep),
            telefones: texto::limpo(tel).into_iter().collect(), abertura: Some("2026-12-01".into()), ..Registro::default()
        }
    }

    const HOJE: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();

    fn maps(nome: &str, id: &str, tel: &str, cep: &str) -> Registro {
        Registro {
            nome: nome.into(), maps_id: Some(id.into()), cep: texto::limpo(cep), telefones: texto::limpo(tel).into_iter().collect(),
            nota_google: Some(4.9), avaliacoes: Some(80), ..Registro::default()
        }
    }

    const FIXO: &str = "556230920000";

    #[test]
    fn junta_pelo_telefone_em_qualquer_ordem() {
        for receita_primeiro in [true, false] {
            let (_d, b) = banco();
            let c = b.conexao();
            let r = receita("Jose Silva", "11222333000181", FIXO, "74000001");
            let m = maps("Sorriso Mais", "m1", FIXO, "74000001");
            let (x, y) = if receita_primeiro { (por(c, Fonte::Receita, r), por(c, Fonte::Maps, m)) } else { (por(c, Fonte::Maps, m), por(c, Fonte::Receita, r)) };
            assert_eq!(x, y);
            let a = abrir(c, x).unwrap();
            assert_eq!((a.nome.as_str(), a.razao_social.as_deref()), ("Sorriso Mais", Some("Jose Silva Ltda")));
            assert_eq!((a.nota, a.na_receita, a.no_maps), (88, true, true));
            assert_eq!(a.telefones, [Telefone { valor: FIXO.into(), fonte: "maps".into() }]);
        }
    }

    #[test]
    fn telefone_de_contador_nao_junta_empresas_diferentes() {
        let (_d, b) = banco();
        let c = b.conexao();
        por(c, Fonte::Receita, receita("Alfa", "11222333000181", FIXO, ""));
        let beta = por(c, Fonte::Receita, receita("Beta Odontologia", "22333444000181", FIXO, ""));
        assert_eq!(por(c, Fonte::Maps, maps("Clínica Beta", "m1", FIXO, "")), beta);
        let alfa = abrir(c, 1).unwrap();
        let outra = por(c, Fonte::Maps, maps("Gama", "m2", FIXO, ""));
        assert!(![alfa.id, beta].contains(&outra));
        let a = abrir(c, outra).unwrap();
        assert_eq!((a.cnpj, a.talvez.map(|t| t.id)), (None, Some(alfa.id)), "só o telefone: a pessoa decide");
        // CEP geral da cidade também não prova.
        let delta = por(c, Fonte::Receita, receita("Delta", "33444555000181", "556230920009", "75240000"));
        let duvida = por(c, Fonte::Maps, maps("Épsilon", "m3", "556230920009", "75240000"));
        assert_ne!(duvida, delta);
        assert_eq!(abrir(c, duvida).unwrap().talvez.unwrap().id, delta);
    }

    #[test]
    fn telefone_de_contador_nao_junta_errado_com_o_maps_primeiro() {
        let (_d, b) = banco();
        let c = b.conexao();
        let m = por(c, Fonte::Maps, maps("Clínica Beta", "m1", FIXO, ""));
        por(c, Fonte::Receita, receita("Alfa", "11222333000181", FIXO, ""));
        assert_eq!(por(c, Fonte::Receita, receita("Beta Odontologia", "22333444000181", FIXO, "")), m);
        assert_eq!(abrir(c, m).unwrap().cnpj.as_deref(), Some("22333444000181"), "Alfa não é a Clínica Beta");
    }

    #[test]
    fn nome_de_santo_em_comum_nao_e_prova() {
        let (_d, b) = banco();
        let c = b.conexao();
        let r = por(c, Fonte::Receita, receita("Odontologia São Pedro", "11222333000181", FIXO, ""));
        assert_ne!(por(c, Fonte::Maps, maps("Clínica São José", "m1", FIXO, "")), r);
    }

    #[test]
    fn cep_da_cidade_inteira_nao_prova_que_e_a_mesma_empresa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let padaria = por(c, Fonte::Maps, maps("Padaria São João", "m1", "", "75240000"));
        assert_ne!(por(c, Fonte::Receita, receita("Odontologia São João", "11222333000181", "", "75240000")), padaria);
        let silva = por(c, Fonte::Maps, maps("Consultório Silva", "m2", "", "75240000"));
        let outra = por(c, Fonte::Receita, receita("Maria Silva Costa", "22333444000181", "", "75240000"));
        assert_ne!(outra, silva);
        assert_eq!(abrir(c, outra).unwrap().talvez.unwrap().id, silva, "pergunta");
    }

    #[test]
    fn duas_unidades_da_mesma_rede_sao_duas_empresas_a_menos_que_tenham_o_mesmo_telefone() {
        let (_d, b) = banco();
        let c = b.conexao();
        let um = por(c, Fonte::Maps, maps("Sorriso Rede", "m1", "556230920001", "74115050"));
        let dois = por(c, Fonte::Maps, maps("Sorriso Rede", "m2", "556230920002", "74371002"));
        assert_eq!(adicionar(c, &[um, dois], true, None, HOJE).unwrap().novas, 2);
        assert_ne!(abrir(c, um).unwrap().empresa_id, abrir(c, dois).unwrap().empresa_id);
        // Uma terceira, achada depois, também não aparece como se já estivesse no CRM.
        let tres = por(c, Fonte::Maps, maps("Sorriso Rede", "m3", "556230920003", ""));
        assert_eq!(abrir(c, tres).unwrap().empresa_id, None);
        let mesma = por(c, Fonte::Maps, maps("Sorriso Rede", "m4", "556230920002", ""));
        assert_eq!(abrir(c, mesma).unwrap().empresa_id, abrir(c, dois).unwrap().empresa_id);
    }

    fn com_site(c: &Connection, id_maps: &str, site: &str) -> i64 {
        c.execute("INSERT OR IGNORE INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', ?1, ?2, '2026-12-23', '{}')", [serde_json::to_string(&ramos::entender("dentista").unwrap()).unwrap(), serde_json::to_string(&cidade()).unwrap()]).unwrap();
        let a = por(c, Fonte::Maps, Registro { site: Some(site.into()), ..maps(id_maps, id_maps, "", "") });
        c.execute("INSERT INTO buscas_achados (busca_id, achado_id) VALUES (1, ?1)", [a]).unwrap();
        a
    }

    #[test]
    fn site_nao_verificado_e_visitado_de_novo_depois_de_um_dia() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_site(c, "m1", "https://a.com");
        guardar_analise(c, a, "https://a.com", &crate::fontes::site::nao_verificado("a conexão falhou"), &Achados::default(), Pesos::default()).unwrap();
        assert!(sites_para_ver(c, 1).unwrap().is_empty(), "acabou de tentar");
        let ontem = (chrono::Utc::now() - chrono::TimeDelta::hours(25)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        c.execute("UPDATE achados SET analise = json_set(analise, '$.em', ?1)", [&ontem]).unwrap();
        assert_eq!(sites_para_ver(c, 1).unwrap().len(), 1);
        c.execute("UPDATE achados SET analise = json_set(analise, '$.situacao', 'noAr')", []).unwrap();
        assert!(sites_para_ver(c, 1).unwrap().is_empty(), "o que foi verificado vale 30 dias");
    }

    #[test]
    fn endereco_que_leva_a_rede_social_ganha_os_pontos_de_quem_nao_tem_site() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_site(c, "m1", "https://clinica.com.br");
        let leva = Achados { rede: Some("https://www.instagram.com/clinica/".into()), sem_site_proprio: true, ..Achados::default() };
        guardar_analise(c, a, "https://clinica.com.br", &crate::fontes::site::nao_verificado("x"), &leva, Pesos::default()).unwrap();
        let x = abrir(c, a).unwrap();
        assert_eq!((x.site, x.rede.as_deref(), x.analise), (None, Some("https://www.instagram.com/clinica/"), None));
        assert!(x.motivos.iter().any(|m| m.texto.starts_with("Só tem rede social") && m.pontos == Some(45)));
        // O perfil trocou o site por uma rede social: o site antigo não fica.
        let outra = com_site(c, "m2", "https://b.com");
        por(c, Fonte::Maps, Registro { rede: Some("https://www.facebook.com/b".into()), ..maps("m2", "m2", "", "") });
        assert_eq!(abrir(c, outra).unwrap().site, None);
    }

    #[test]
    fn conclusoes_do_jeito_antigo_sao_revistas_uma_vez() {
        let (_d, b) = banco();
        let c = b.conexao();
        let caiu = crate::fontes::site::fora_do_ar("sem resposta a tempo");
        let (velho, guia, bom) = (com_site(c, "m1", "https://a.com"), com_site(c, "m2", "https://www.solutudo.com.br/x"), com_site(c, "m3", "https://c.com"));
        guardar_analise(c, velho, "https://a.com", &caiu, &Achados::default(), Pesos::default()).unwrap();
        let no_ar = Analise { situacao: crate::fontes::site::Situacao::NoAr, celular: Some(false), ..caiu.clone() };
        for (id, site) in [(guia, "https://www.solutudo.com.br/x"), (bom, "https://c.com")] {
            guardar_analise(c, id, site, &no_ar, &Achados::default(), Pesos::default()).unwrap();
        }
        adicionar(c, &[velho], true, None, HOJE).unwrap();
        let e = abrir(c, velho).unwrap().empresa_id.unwrap();
        let ia = serde_json::json!({ "texto": "Seu site caiu", "fatos": [{ "texto": escrita::NAO_ABRIU, "fonte": "visita" }] }).to_string();
        for (nome, texto) in [("da IA", "Seu site caiu"), ("ajustada", "Outra coisa")] {
            let passos = vec![campanhas::Passo { dias: 0, texto: "Oi".into() }];
            let k = campanhas::salvar(c, None, &campanhas::Nova { nome: nome.into(), oferta: String::new(), passos }).unwrap();
            c.execute(
                "INSERT INTO fila (campanha_id, empresa_id, passo, dia, texto, ia, aprovada_em) VALUES (?1, ?2, 1, '2026-12-23', ?3, ?4, 'x')",
                params![k, e, texto, ia],
            )
            .unwrap();
        }
        let antes = abrir(c, velho).unwrap().nota;
        rever_sites(c, Pesos::default()).unwrap();
        let v = abrir(c, velho).unwrap();
        assert!(v.analise.is_none() && v.nota == antes - 45, "{antes} {}", v.nota);
        assert_eq!(c.query_row("SELECT problemas FROM achados WHERE id = ?1", [velho], |l| l.get::<_, i64>(0)).unwrap(), 0);
        let g = abrir(c, guia).unwrap();
        assert_eq!((g.site, g.rede.as_deref(), g.analise), (None, Some("https://www.solutudo.com.br/x"), None));
        assert!(abrir(c, bom).unwrap().analise.is_some());
        assert_eq!(sites_para_ver(c, 1).unwrap(), [(velho, "https://a.com".to_owned())], "a próxima busca visita de novo");
        let textos = listar(c, "SELECT texto, aprovada_em FROM fila ORDER BY id", [], |l| Ok((l.get::<_, Option<String>>(0)?, l.get::<_, Option<String>>(1)?))).unwrap();
        assert_eq!(textos, [(None, None), (Some("Outra coisa".to_owned()), None)]);

        // O que for marcado daqui para a frente tem prova, e fica.
        guardar_analise(c, velho, "https://a.com", &caiu, &Achados::default(), Pesos::default()).unwrap();
        rever_sites(c, Pesos::default()).unwrap();
        assert!(abrir(c, velho).unwrap().analise.is_some());
    }

    #[test]
    fn mesmo_cep_precisa_do_nome_e_na_duvida_pergunta() {
        let (_d, b) = banco();
        let c = b.conexao();
        let r = por(c, Fonte::Receita, receita("Odontologia Girassol Goiânia", "11222333000181", "", "74115050"));
        assert_ne!(por(c, Fonte::Maps, maps("Clínica Odontológica Oral", "m1", "", "74115050")), r, "só palavras do ramo em comum");
        assert_eq!(por(c, Fonte::Maps, maps("Girassol Odonto", "m2", "", "74115-050".replace('-', "").as_str())), r);

        let s = por(c, Fonte::Receita, receita("Maria Souza Prado", "22333444000181", "", "74115060"));
        let duvida = por(c, Fonte::Maps, maps("Souza Implantes Dentários", "m3", "", "74115060"));
        assert_ne!(duvida, s);
        assert_eq!(abrir(c, duvida).unwrap().talvez.unwrap().id, s);
        juntar(c, duvida, Pesos::default()).unwrap();
        let a = abrir(c, duvida).unwrap();
        assert_eq!((a.cnpj.as_deref(), a.nome.as_str(), a.talvez.is_none()), (Some("22333444000181"), "Souza Implantes Dentários", true));
        assert!(abrir(c, s).is_err());
        assert!(juntar(c, duvida, Pesos::default()).is_err());
    }

    #[test]
    fn a_duvida_acaba_quando_cada_uma_acha_o_proprio_par() {
        let (_d, b) = banco();
        let c = b.conexao();
        por(c, Fonte::Receita, receita("Maria Souza Prado", "22333444000181", FIXO, "74115060"));
        let duvida = por(c, Fonte::Maps, maps("Souza Implantes Dentários", "m3", "", "74115060"));
        assert!(abrir(c, duvida).unwrap().talvez.is_some());
        por(c, Fonte::Maps, maps("Consultório Prado", "m4", FIXO, "74115060"));
        assert!(abrir(c, duvida).unwrap().talvez.is_none());
    }

    #[test]
    fn buscar_de_novo_atualiza_sem_repetir_nem_perder_a_escolha() {
        let (_d, b) = banco();
        let c = b.conexao();
        let id = por(c, Fonte::Maps, maps("Sorriso", "m1", FIXO, ""));
        descartar(c, &[id], true).unwrap();
        assert_eq!(por(c, Fonte::Maps, Registro { avaliacoes: Some(99), site: Some("https://s.com".into()), ..maps("Sorriso Novo", "m1", FIXO, "") }), id);
        let a = abrir(c, id).unwrap();
        assert_eq!((a.nome.as_str(), a.avaliacoes, a.descartado), ("Sorriso Novo", Some(99), true));
    }

    #[test]
    fn adicionar_leva_contatos_e_origem_uma_vez_so() {
        let (_d, b) = banco();
        let c = b.conexao();
        let mut r = receita("Sorriso", "11222333000181", FIXO, "");
        r.socios = vec!["Ana Lima".into()];
        r.emails = vec!["oi@s.com".into()];
        let id = por(c, Fonte::Receita, r.clone());
        por(c, Fonte::Maps, maps("Sorriso", "m1", FIXO, ""));
        assert_eq!(adicionar(c, &[id], true, None, HOJE).unwrap(), Levadas { novas: 1, ja_estavam: 0, na_campanha: None });
        assert_eq!(adicionar(c, &[id], true, None, HOJE).unwrap(), Levadas { novas: 0, ja_estavam: 1, na_campanha: None });
        let e = abrir(c, id).unwrap().empresa_id.unwrap();
        let f = empresas::abrir(c, e).unwrap();
        assert_eq!((f.canais.len(), f.contatos.len(), f.negocios.len(), f.origens.len()), (2, 1, 1, 2));
        assert_eq!(f.pesquisa.unwrap().id, id);

        // Apagar do CRM apaga também o que a busca sabia.
        empresas::apagar(c, e).unwrap();
        assert!(abrir(c, id).is_err());
    }

    #[test]
    fn vai_direto_para_a_campanha_menos_quem_ja_conversou_ou_nao_tem_telefone() {
        let (_d, b) = banco();
        let c = b.conexao();
        let passos = vec![campanhas::Passo { dias: 0, texto: "Oi".into() }];
        let k = campanhas::salvar(c, None, &campanhas::Nova { nome: "Sites".into(), oferta: String::new(), passos }).unwrap();
        let nova = por(c, Fonte::Maps, maps("Sorriso", "m1", "5562999990001", ""));
        let muda = por(c, Fonte::Maps, maps("Aurora", "m2", "", ""));
        let antiga = por(c, Fonte::Maps, maps("Pão Bom", "m3", "5562999990003", ""));
        adicionar(c, &[antiga], true, None, HOJE).unwrap();
        let e = abrir(c, antiga).unwrap().empresa_id.unwrap();
        super::super::eventos::registrar(c, e, None, "mensagemEnviada", "Oi").unwrap();
        let r = adicionar(c, &[nova, muda, antiga], true, Some(k), HOJE).unwrap();
        assert_eq!(r, Levadas { novas: 2, ja_estavam: 1, na_campanha: Some(1) });
        assert!(adicionar(c, &[nova], true, Some(99), HOJE).is_err(), "campanha apagada");
    }

    #[test]
    fn a_previa_da_nota_mostra_a_ordem_que_a_lista_teria() {
        let (_d, b) = banco();
        let c = b.conexao();
        c.execute("INSERT INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', ?1, ?2, '2026-12-23', '{}')", [serde_json::to_string(&ramos::entender("dentista").unwrap()).unwrap(), serde_json::to_string(&cidade()).unwrap()]).unwrap();
        for i in 1..=6_i64 {
            let r = Registro { nota_google: Some(4.5), avaliacoes: Some(i * 12), site: (i % 2 == 0).then(|| "https://a.com".into()), ..maps(&format!("Loja {i}"), &format!("m{i}"), "", "") };
            let a = por(c, Fonte::Maps, r);
            c.execute("INSERT INTO buscas_achados (busca_id, achado_id) VALUES (1, ?1)", [a]).unwrap();
        }
        let q = Consulta { busca: 1, texto: String::new(), filtro: Filtro::Todas, no_mapa: false, aproximadas: false, limite: 10 };
        let lista = || consultar(c, &q, HOJE).unwrap().1.into_iter().map(|a| (a.id, a.nota)).collect::<Vec<_>>();
        let antes = lista();
        for m in &nota::MODELOS {
            let p = previa(c, 1, m.pesos, 10).unwrap();
            assert_eq!(lista(), antes, "a prévia não guarda nada");
            assert!(p.iter().all(|x| antes[x.antes - 1].0 == x.id));
            avaliar_todos(c, m.pesos).unwrap();
            assert_eq!(p.iter().map(|x| (x.id, i64::from(x.nota))).collect::<Vec<_>>(), lista());
            avaliar_todos(c, Pesos::default()).unwrap();
        }
    }

    #[test]
    fn quem_so_esta_na_receita_ganha_a_posicao_do_cep() {
        use crate::fontes::ceps::Cep;
        let (_d, b) = banco();
        let c = b.conexao();
        c.execute("INSERT INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', ?1, ?2, '2026-12-23', '{}')", [serde_json::to_string(&ramos::entender("dentista").unwrap()).unwrap(), serde_json::to_string(&cidade()).unwrap()]).unwrap();
        let do_google = Registro { posicao: Some(Posicao { lat: -22.9, lon: -48.4 }), ..maps("Google", "m1", "", "18602060") };
        for a in [por(c, Fonte::Maps, do_google), por(c, Fonte::Receita, receita("Alfa", "11222333000181", "", "18602060")), por(c, Fonte::Receita, receita("Beta", "11444777000161", "", "18600000"))] {
            c.execute("INSERT INTO buscas_achados (busca_id, achado_id) VALUES (1, ?1)", [a]).unwrap();
        }
        let ver = |filtro, no_mapa, aproximadas| {
            let q = Consulta { busca: 1, texto: String::new(), filtro, no_mapa, aproximadas, limite: 10 };
            let mut r: Vec<_> = consultar(c, &q, HOJE).unwrap().1.into_iter().map(|a| (a.nome, a.posicao.map(|p| p.lat), a.aproximada)).collect();
            r.sort_by(|a, b| a.0.cmp(&b.0));
            r
        };
        assert_eq!(sem_posicao(c, 1).unwrap(), (0, 2));
        assert_eq!(ver(Filtro::Todas, true, true).len(), 1);

        let cep = |lat, enderecos| Cep { cep: "18602060".into(), posicao: Posicao { lat, lon: -48.44 }, enderecos };
        crate::crm::ceps::guardar(c, 1, &[cep(-22.88, 30)]).unwrap();
        // Na cidade vizinha, dois endereços com o CEP desta.
        crate::crm::ceps::guardar(c, 2, &[cep(-23.5, 2)]).unwrap();
        assert!(crate::crm::ceps::tem(c, 1).unwrap() && !crate::crm::ceps::tem(c, 3).unwrap());
        assert_eq!(sem_posicao(c, 1).unwrap(), (1, 1));
        let google = ("Google".to_owned(), Some(-22.9), false);
        assert_eq!(ver(Filtro::Todas, true, false), std::slice::from_ref(&google), "as do CEP só aparecem quando a pessoa pede");
        assert_eq!(ver(Filtro::Todas, true, true), [("Alfa".to_owned(), Some(-22.88), true), google]);
        assert_eq!(ver(Filtro::SemPosicao, false, false), [("Beta".to_owned(), None, false)]);
    }

    #[test]
    fn quem_ja_foi_adicionada_vai_para_o_fim() {
        let (_d, b) = banco();
        let c = b.conexao();
        c.execute("INSERT INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', ?1, ?2, '2026-12-23', '{}')", [serde_json::to_string(&ramos::entender("dentista").unwrap()).unwrap(), serde_json::to_string(&cidade()).unwrap()]).unwrap();
        for (nome, id) in [("Boa", "m1"), ("Outra", "m2")] {
            let a = por(c, Fonte::Maps, maps(nome, id, "", ""));
            c.execute("INSERT INTO buscas_achados (busca_id, achado_id) VALUES (1, ?1)", [a]).unwrap();
        }
        let nomes = || {
            let q = Consulta { busca: 1, texto: String::new(), filtro: Filtro::Todas, no_mapa: false, aproximadas: false, limite: 10 };
            consultar(c, &q, HOJE).unwrap().1.into_iter().map(|a| a.nome).collect::<Vec<_>>()
        };
        assert_eq!(nomes(), ["Boa", "Outra"]);
        adicionar(c, &[abrir(c, 1).unwrap().id], true, None, HOJE).unwrap();
        assert_eq!(nomes(), ["Outra", "Boa"]);
    }

    #[test]
    fn filtra_so_rede_social_e_poucas_avaliacoes_e_reve_analise_antiga() {
        let (_d, b) = banco();
        let c = b.conexao();
        c.execute("INSERT INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', ?1, ?2, '2026-12-23', '{}')", [serde_json::to_string(&ramos::entender("dentista").unwrap()).unwrap(), serde_json::to_string(&cidade()).unwrap()]).unwrap();
        let (site, rede) = (Some("https://a.com".to_owned()), Some("https://www.instagram.com/x/".to_owned()));
        for (nome, site, rede, avaliacoes) in [("Rede", None, rede.clone(), Some(9)), ("Os dois", site, rede, Some(10)), ("Nada", None, None, None)] {
            let a = por(c, Fonte::Maps, Registro { site, rede, avaliacoes, ..maps(nome, nome, "", "") });
            c.execute("INSERT INTO buscas_achados (busca_id, achado_id) VALUES (1, ?1)", [a]).unwrap();
        }
        let nomes = |filtro| {
            let q = Consulta { busca: 1, texto: String::new(), filtro, no_mapa: false, aproximadas: false, limite: 10 };
            consultar(c, &q, HOJE).unwrap().1.into_iter().map(|a| a.nome).collect::<Vec<_>>()
        };
        assert_eq!(nomes(Filtro::SoRede), ["Rede"]);
        assert_eq!(nomes(Filtro::PoucasAvaliacoes), ["Rede"], "sem o dado, não se afirma que são poucas");

        let (id, endereco) = sites_para_ver(c, 1).unwrap().remove(0);
        guardar_analise(c, id, &endereco, &crate::fontes::site::fora_do_ar("x"), &Achados::default(), Pesos::default()).unwrap();
        assert!(sites_para_ver(c, 1).unwrap().is_empty());
        c.execute("UPDATE achados SET analise = json_remove(analise, '$.anuncios')", []).unwrap();
        assert_eq!(sites_para_ver(c, 1).unwrap().len(), 1);
    }

    #[test]
    fn quem_ja_esta_no_crm_aparece_marcada() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresas::salvar(c, None, &novos("Sorriso", "Goiânia"), None).unwrap();
        let id = por(c, Fonte::Maps, maps("SORRISO", "m1", FIXO, ""));
        assert_eq!(abrir(c, id).unwrap().empresa_id, Some(e));
    }

    #[test]
    fn a_conferencia_completa_uma_empresa_digitada() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresas::salvar(c, None, &Dados { cnpj: "11222333000181".into(), ..novos("Loja", "") }, None).unwrap();
        guardar_conferencia(c, e, &receita("Loja", "11222333000181", FIXO, ""), "ativa", Pesos::default()).unwrap();
        guardar_conferencia(c, e, &receita("Loja", "11222333000181", FIXO, ""), "baixada", Pesos::default()).unwrap();
        let p = empresas::abrir(c, e).unwrap().pesquisa.unwrap();
        assert_eq!((p.situacao.as_deref(), p.abertura.as_deref()), (Some("baixada"), Some("2026-12-01")));
        assert!(guardar_conferencia(c, e, &receita("X", "22333444000181", "", ""), "ativa", Pesos::default()).is_err());
    }
}
