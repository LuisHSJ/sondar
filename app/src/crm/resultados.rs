//! O que aconteceu num período e o que pede atenção agora. As contas são do código: a IA só explica.

use std::collections::HashMap;

use anyhow::Result;
use chrono::{Datelike, Days, NaiveDate};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};

use super::{campanhas, dia_de, eventos, fila, listar, meu_negocio, negocios, tarefas};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Periodo {
    pub de: String,
    pub ate: String,
    /// Empresas que receberam a primeira mensagem de uma campanha no período.
    pub abordadas: i64,
    /// Quantas dessas já responderam, sem contar resposta automática.
    pub responderam: i64,
    pub mensagens: i64,
    pub ligacoes: i64,
    pub reunioes: i64,
    pub ganhos: i64,
    pub ganho_centavos: i64,
    pub perdidos: i64,
    pub tarefas_feitas: i64,
}

pub fn periodo(c: &Connection, de: NaiveDate, ate: NaiveDate) -> Result<Periodo> {
    let p = params![de.to_string(), ate.to_string()];
    let (mensagens, ligacoes, reunioes) = c.query_row(
        "SELECT count(*) FILTER (WHERE tipo = 'mensagemEnviada'), count(*) FILTER (WHERE tipo = 'ligacao'), count(*) FILTER (WHERE tipo = 'reuniao')
         FROM eventos WHERE date(em, 'localtime') BETWEEN ?1 AND ?2",
        p,
        |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
    )?;
    let (abordadas, responderam) = c.query_row(
        "SELECT count(DISTINCT f.empresa_id), count(DISTINCT f.empresa_id) FILTER (WHERE EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = f.empresa_id
            AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND v.em >= f.enviado_em))
         FROM fila f WHERE f.passo = 1 AND f.estado = 'enviado' AND date(f.enviado_em, 'localtime') BETWEEN ?1 AND ?2",
        p,
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?;
    let (ganhos, ganho_centavos, perdidos) = c.query_row(
        "SELECT count(*) FILTER (WHERE situacao = 'ganho'), coalesce(sum(valor_centavos) FILTER (WHERE situacao = 'ganho'), 0),
            count(*) FILTER (WHERE situacao = 'perdido')
         FROM negocios WHERE date(fechado_em, 'localtime') BETWEEN ?1 AND ?2",
        p,
        |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
    )?;
    let tarefas_feitas = c.query_row("SELECT count(*) FROM tarefas WHERE date(concluida_em, 'localtime') BETWEEN ?1 AND ?2", p, |l| l.get(0))?;
    Ok(Periodo { de: de.to_string(), ate: ate.to_string(), abordadas, responderam, mensagens, ligacoes, reunioes, ganhos, ganho_centavos, perdidos, tarefas_feitas })
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Semana {
    pub passada: Periodo,
    /// A que veio antes, para comparar.
    pub anterior: Periodo,
}

pub fn segunda(dia: NaiveDate) -> NaiveDate {
    dia - Days::new(dia.weekday().num_days_from_monday().into())
}

/// A semana que terminou, de segunda a domingo. `None` se não houve trabalho nela.
pub fn semana_passada(c: &Connection, hoje: NaiveDate) -> Result<Option<Semana>> {
    let fim = segunda(hoje) - Days::new(1);
    let s = Semana { passada: periodo(c, fim - Days::new(6), fim)?, anterior: periodo(c, fim - Days::new(13), fim - Days::new(7))? };
    let p = &s.passada;
    let houve = p.mensagens + p.ligacoes + p.reunioes + p.ganhos + p.perdidos + p.tarefas_feitas > 0;
    Ok(houve.then_some(s))
}

/// Abaixo disto, a taxa de resposta muda muito com uma resposta a mais.
const POUCAS: i64 = 30;

/// O que está travando agora, do mais urgente para o menos.
pub fn sinais(c: &Connection, hoje: NaiveDate, limite: u32, dias: &Periodo) -> Result<Vec<String>> {
    let mut s = vec![];
    let esperando = eventos::sem_retorno(c)?;
    if let Some(antiga) = esperando.iter().filter_map(|r| dia_de(&r.em)).min() {
        let ha = (hoje - antiga).num_days();
        s.push(format!("{} cliente(s) esperando resposta. A mais antiga chegou há {ha} dia(s)", esperando.len()));
    }
    let t = tarefas::hoje(c, hoje)?;
    if !t.atrasadas.is_empty() {
        s.push(format!("{} tarefa(s) atrasada(s)", t.atrasadas.len()));
    }
    let f = fila::do_dia(c, hoje, limite, "")?;
    if f.prontas > 0 {
        s.push(format!("{} mensagem(ns) pronta(s) para enviar hoje, e {} já enviada(s), com limite de {}", f.prontas, f.enviadas, f.limite));
    }
    let ativas: Vec<_> = campanhas::todas(c)?.into_iter().filter(|p| !p.pausada).collect();
    if ativas.is_empty() {
        s.push("Nenhuma campanha ativa: não há a quem escrever pela primeira vez".into());
    } else if ativas.iter().all(|p| p.na_fila == 0) {
        s.push("As campanhas ativas não têm mais empresas na fila".into());
    }
    if !t.parados.is_empty() {
        s.push(format!("{} negócio(s) aberto(s) parado(s) há 7 dias ou mais e sem próxima tarefa", t.parados.len()));
    }
    if dias.abordadas == 0 {
        s.push("Nenhuma empresa nova abordada no período".into());
    } else if dias.abordadas < POUCAS {
        s.push(format!("Só {} empresa(s) abordada(s) no período: é cedo para julgar a mensagem ou o público. Com {POUCAS} dá para começar a comparar", dias.abordadas));
    } else if dias.responderam * 20 < dias.abordadas {
        s.push("Menos de 5% responderam: vale testar outra primeira mensagem ou outro público".into());
    }
    let n = meu_negocio::abrir(c)?;
    if n.produtos.is_empty() {
        s.push("Meu negócio não tem nenhum produto cadastrado: a IA não pode falar de preço nem prazo".into());
    }
    Ok(s)
}

/// Até onde chegaram as empresas que receberam a primeira mensagem no período. O que veio depois dele também conta.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Caminho {
    pub abordadas: i64,
    pub responderam: i64,
    /// Têm uma reunião registrada, ou um negócio que chegou na etapa Reunião.
    pub reuniao: i64,
    pub compraram: i64,
    pub vendido_centavos: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Grupo {
    pub nome: String,
    pub abordadas: i64,
    pub responderam: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Motivo {
    pub motivo: Option<String>,
    pub vezes: i64,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct DaSemana {
    pub segunda: String,
    pub abordadas: i64,
}

/// O que a tela Resultados mostra.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Painel {
    pub de: String,
    pub ate: String,
    /// O dia da primeira mensagem de todas. `None`: ainda não houve nenhuma.
    pub primeira: Option<String>,
    pub caminho: Caminho,
    /// Os mesmos dias, logo antes. `None` quando o período é tudo.
    pub anterior: Option<Caminho>,
    pub ramos: Vec<Grupo>,
    pub cidades: Vec<Grupo>,
    pub campanhas: Vec<Grupo>,
    pub perdidos: i64,
    pub motivos: Vec<Motivo>,
    pub semanas: Vec<DaSemana>,
    /// Tudo o que foi ganho desde o dia 1 deste mês, tenha vindo de campanha ou não.
    pub vendido_no_mes: i64,
}

/// Mais semanas que isto não cabem no gráfico: ficam as últimas.
const SEMANAS: usize = 14;

fn caminho(c: &Connection, de: NaiveDate, ate: NaiveDate) -> Result<Caminho> {
    Ok(c.query_row(
        "WITH a AS (SELECT empresa_id, min(enviado_em) em FROM fila
            WHERE passo = 1 AND estado = 'enviado' AND date(enviado_em, 'localtime') BETWEEN ?1 AND ?2 GROUP BY empresa_id),
         b AS (SELECT
            EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = a.empresa_id AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND v.em >= a.em) respondeu,
            EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = a.empresa_id AND v.em >= a.em AND (v.tipo = 'reuniao'
                OR (v.tipo = 'etapa' AND v.texto LIKE '% para reuni%') OR (v.tipo = 'negocio' AND v.texto LIKE '% em reuni%'))) reuniu,
            (SELECT count(*) FROM negocios n WHERE n.empresa_id = a.empresa_id AND n.situacao = 'ganho' AND n.fechado_em >= a.em) ganhos,
            (SELECT sum(valor_centavos) FROM negocios n WHERE n.empresa_id = a.empresa_id AND n.situacao = 'ganho' AND n.fechado_em >= a.em) valor
            FROM a)
         SELECT count(*), count(*) FILTER (WHERE respondeu), count(*) FILTER (WHERE reuniu), count(*) FILTER (WHERE ganhos > 0), coalesce(sum(valor), 0) FROM b",
        params![de.to_string(), ate.to_string()],
        |l| Ok(Caminho { abordadas: l.get(0)?, responderam: l.get(1)?, reuniao: l.get(2)?, compraram: l.get(3)?, vendido_centavos: l.get(4)? }),
    )?)
}

/// `nome`: o que separa os grupos, em SQL.
fn grupos(c: &Connection, nome: &str, de: NaiveDate, ate: NaiveDate) -> Result<Vec<Grupo>> {
    listar(
        c,
        &format!(
            "SELECT {nome}, count(DISTINCT e.id), count(DISTINCT e.id) FILTER (WHERE EXISTS (SELECT 1 FROM eventos v
                WHERE v.empresa_id = e.id AND v.tipo = 'mensagemRecebida' AND v.automatica = 0 AND v.em >= f.enviado_em))
             FROM fila f JOIN empresas e ON e.id = f.empresa_id JOIN campanhas p ON p.id = f.campanha_id
             WHERE f.passo = 1 AND f.estado = 'enviado' AND date(f.enviado_em, 'localtime') BETWEEN ?1 AND ?2 GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 8"
        ),
        params![de.to_string(), ate.to_string()],
        |l| Ok(Grupo { nome: l.get(0)?, abordadas: l.get(1)?, responderam: l.get(2)? }),
    )
}

const RAMO: &str = "coalesce(e.atividade, 'Sem ramo')";

fn motivos(c: &Connection, de: NaiveDate, ate: NaiveDate) -> Result<Vec<Motivo>> {
    listar(
        c,
        "SELECT motivo_perda, count(*) FROM negocios WHERE situacao = 'perdido' AND date(fechado_em, 'localtime') BETWEEN ?1 AND ?2
         GROUP BY lower(motivo_perda) ORDER BY 2 DESC LIMIT 10",
        params![de.to_string(), ate.to_string()],
        |l| Ok(Motivo { motivo: l.get(0)?, vezes: l.get(1)? }),
    )
}

/// Semana sem mensagem também aparece, com zero.
fn semanas(c: &Connection, de: NaiveDate, ate: NaiveDate) -> Result<Vec<DaSemana>> {
    let contas: HashMap<String, i64> = listar(
        c,
        "SELECT date(enviado_em, 'localtime', 'weekday 0', '-6 days'), count(DISTINCT empresa_id) FROM fila
         WHERE passo = 1 AND estado = 'enviado' AND date(enviado_em, 'localtime') BETWEEN ?1 AND ?2 GROUP BY 1",
        params![de.to_string(), ate.to_string()],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?
    .into_iter()
    .collect();
    let mut todas: Vec<_> = (0..SEMANAS as u64)
        .map(|n| segunda(ate) - Days::new(7 * n))
        .take_while(|s| *s >= segunda(de))
        .map(|s| s.to_string())
        .map(|segunda| DaSemana { abordadas: contas.get(&segunda).copied().unwrap_or(0), segunda })
        .collect();
    todas.reverse();
    Ok(todas)
}

/// Sem `dias`: desde a primeira mensagem.
pub fn painel(c: &Connection, hoje: NaiveDate, dias: Option<u32>) -> Result<Painel> {
    let primeira: Option<String> =
        c.query_row("SELECT min(date(enviado_em, 'localtime')) FROM fila WHERE passo = 1 AND estado = 'enviado'", [], |l| l.get(0))?;
    let dias = dias.map(|d| u64::from(d.clamp(1, 3650)));
    let de = match dias {
        Some(d) => hoje - Days::new(d - 1),
        None => c.query_row(
            "SELECT min(d) FROM (SELECT ?1 d UNION ALL SELECT min(date(fechado_em, 'localtime')) FROM negocios WHERE situacao = 'perdido')",
            [&primeira],
            |l| l.get::<_, Option<String>>(0),
        )?
        .map_or(Ok(hoje), |d| d.parse())?,
    };
    Ok(Painel {
        de: de.to_string(),
        ate: hoje.to_string(),
        primeira,
        caminho: caminho(c, de, hoje)?,
        anterior: dias.map(|d| caminho(c, de - Days::new(d), de - Days::new(1))).transpose()?,
        ramos: grupos(c, RAMO, de, hoje)?,
        cidades: grupos(c, "coalesce(e.cidade, 'Sem cidade')", de, hoje)?,
        campanhas: grupos(c, "p.nome", de, hoje)?,
        perdidos: periodo(c, de, hoje)?.perdidos,
        vendido_no_mes: periodo(c, hoje.with_day(1).unwrap_or(hoje), hoje)?.ganho_centavos,
        motivos: motivos(c, de, hoje)?,
        semanas: semanas(c, de, hoje)?,
    })
}

/// Tudo que o diagnóstico usa, para a IA explicar. Sem `dias`: a semana passada, de segunda a domingo.
pub fn completo(c: &Connection, hoje: NaiveDate, dias: Option<u32>, limite: u32) -> Result<Value> {
    let (de, ate, dias) = match dias {
        Some(d) => (hoje - Days::new(u64::from(d.clamp(1, 365)) - 1), hoje, u64::from(d.clamp(1, 365))),
        None => (segunda(hoje) - Days::new(7), segunda(hoje) - Days::new(1), 7),
    };
    let atual = periodo(c, de, ate)?;
    let ramos: Vec<Value> = grupos(c, RAMO, de, ate)?
        .into_iter()
        .map(|g| json!({ "ramo": g.nome, "abordadas": g.abordadas, "responderam": g.responderam }))
        .collect();
    let funil = negocios::funil(c, "aberto")?;
    let etapas: Vec<Value> = funil
        .etapas
        .iter()
        .map(|e| {
            let nela: Vec<_> = funil.negocios.iter().filter(|n| n.etapa_id == e.id).collect();
            json!({ "etapa": e.nome, "negocios": nela.len(), "valor": meu_negocio::reais(nela.iter().filter_map(|n| n.valor_centavos).sum()) })
        })
        .collect();
    Ok(json!({
        "pede_atencao": sinais(c, hoje, limite, &atual)?,
        "periodo": atual,
        "periodo_anterior": periodo(c, de - Days::new(dias), de - Days::new(1))?,
        "motivos_de_perda": motivos(c, de, ate)?,
        "por_ramo": ramos,
        "funil_agora": etapas,
    }))
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::*;

    const HOJE: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();

    #[test]
    fn a_semana_conta_de_segunda_a_domingo_e_so_a_resposta_de_verdade() {
        let (_d, b) = banco();
        let c = b.conexao();
        assert_eq!(semana_passada(c, HOJE).unwrap(), None);
        let vazia = periodo(c, HOJE, HOJE).unwrap();
        let s = sinais(c, HOJE, 20, &vazia).unwrap();
        assert!(s[0].starts_with("Nenhuma campanha ativa") && s.last().unwrap().starts_with("Meu negócio"));

        c.execute("INSERT INTO campanhas (nome, criada_em) VALUES ('Sites', 'x')", []).unwrap();
        // 14/12 é a segunda da semana passada, e 21/12 já é desta.
        for (nome, dia, automatica) in [("A", 14, Some(0)), ("B", 20, Some(1)), ("C", 21, None), ("D", 9, None)] {
            let e = empresa(&b, nome);
            let em = format!("2026-12-{dia:02}T15:00:00Z");
            c.execute("INSERT INTO fila (campanha_id, empresa_id, passo, estado, dia, enviado_em) VALUES (1, ?1, 1, 'enviado', '2026-12-01', ?2)", params![e, em]).unwrap();
            c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, 'mensagemEnviada', 'oi', ?2)", params![e, em]).unwrap();
            if let Some(a) = automatica {
                c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em, automatica) VALUES (?1, 'mensagemRecebida', 'oi', '2026-12-20T16:00:00Z', ?2)", params![e, a]).unwrap();
            }
        }
        let s = semana_passada(c, HOJE).unwrap().unwrap();
        assert_eq!((s.passada.de.as_str(), s.passada.ate.as_str()), ("2026-12-14", "2026-12-20"));
        assert_eq!((s.passada.abordadas, s.passada.responderam, s.passada.mensagens, s.anterior.abordadas), (2, 1, 2, 1));
        let tudo = completo(c, HOJE, Some(30), 20).unwrap();
        assert_eq!(tudo["periodo"]["abordadas"], 4);
        assert_eq!(completo(c, HOJE, None, 20).unwrap()["periodo"]["abordadas"], 2);
        assert_eq!(tudo["por_ramo"][0]["responderam"], 1);
        let sinais = tudo["pede_atencao"].to_string();
        assert!(sinais.contains("1 cliente(s) esperando resposta") && sinais.contains("há 3 dia(s)") && sinais.contains("cedo para julgar"), "{sinais}");
    }

    #[test]
    fn o_painel_segue_cada_empresa_ate_a_venda() {
        let (_d, b) = banco();
        let c = b.conexao();
        let vazio = painel(c, HOJE, None).unwrap();
        assert_eq!((vazio.primeira, vazio.caminho, vazio.semanas.len()), (None, Caminho::default(), 1));

        c.execute("INSERT INTO campanhas (nome, criada_em) VALUES ('Sites', 'x'), ('Cardápio', 'x')", []).unwrap();
        let abordar = |nome: &str, campanha: i64, dia: &str| {
            let e = empresa(&b, nome);
            c.execute("INSERT INTO fila (campanha_id, empresa_id, passo, estado, dia, enviado_em) VALUES (?1, ?2, 1, 'enviado', 'x', ?3)",
                params![campanha, e, format!("{dia}T15:00:00Z")]).unwrap();
            e
        };
        let evento = |e: i64, tipo: &str, texto: &str, dia: &str| {
            c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, ?2, ?3, ?4)", params![e, tipo, texto, format!("{dia}T16:00:00Z")]).unwrap();
        };
        let negocio = |e: i64, situacao: &str, dia: &str| {
            c.execute("INSERT INTO negocios (empresa_id, valor_centavos, etapa_id, situacao, motivo_perda, criado_em, etapa_desde, fechado_em)
                VALUES (?1, 1000, 1, ?2, 'Preço', 'x', 'x', ?3)", params![e, situacao, format!("{dia}T16:00:00Z")]).unwrap();
        };
        let comprou = abordar("Comprou", 1, "2026-12-02");
        evento(comprou, "mensagemRecebida", "quero", "2026-12-03");
        evento(comprou, "etapa", "De Conversando para Reunião", "2026-12-04");
        negocio(comprou, "ganho", "2026-12-10");
        negocio(comprou, "ganho", "2026-12-11");
        // A reunião e a venda de antes da mensagem não são resultado dela.
        let antiga = abordar("Antiga", 2, "2026-12-15");
        evento(antiga, "reuniao", "x", "2026-12-01");
        negocio(antiga, "ganho", "2026-12-01");
        // A mesma empresa em outra campanha é uma empresa só.
        c.execute("INSERT INTO fila (campanha_id, empresa_id, passo, estado, dia, enviado_em) VALUES (1, ?1, 1, 'enviado', 'x', '2026-12-16T15:00:00Z')", [antiga]).unwrap();
        let velha = abordar("Velha", 1, "2026-11-10");
        negocio(velha, "perdido", "2026-12-20");

        let p = painel(c, HOJE, Some(30)).unwrap();
        assert_eq!(p.caminho, Caminho { abordadas: 2, responderam: 1, reuniao: 1, compraram: 1, vendido_centavos: 2000 });
        assert_eq!(p.anterior.unwrap().abordadas, 1);
        assert_eq!((p.de.as_str(), p.primeira.as_deref()), ("2026-11-24", Some("2026-11-10")));
        assert_eq!(p.campanhas[0], Grupo { nome: "Sites".into(), abordadas: 2, responderam: 1 });
        assert_eq!((p.perdidos, p.motivos[0].vezes), (1, 1));
        assert_eq!(p.vendido_no_mes, 3000, "toda venda do mês conta, a de antes da mensagem também");
        let contas: Vec<_> = p.semanas.iter().map(|s| (s.segunda.as_str(), s.abordadas)).collect();
        assert_eq!(contas, [("2026-11-23", 0), ("2026-11-30", 1), ("2026-12-07", 0), ("2026-12-14", 1), ("2026-12-21", 0)]);
        let tudo = painel(c, HOJE, None).unwrap();
        assert_eq!((tudo.caminho.abordadas, tudo.anterior, tudo.de.as_str()), (3, None, "2026-11-10"));
    }
}
