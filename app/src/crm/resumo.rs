//! O que ler antes de abordar uma empresa. Só junta o que o banco já tem, com a fonte de cada coisa.

use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::{achados, bloqueios, contatos, dia_de, empresas, escrita, fila, listar};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Linha {
    pub texto: String,
    pub fonte: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Resumo {
    pub quem: Vec<Linha>,
    pub decide: Vec<Linha>,
    pub presenca: Vec<Linha>,
    pub ganchos: Vec<Linha>,
    pub riscos: Vec<Linha>,
}

fn linha(texto: impl Into<String>, fonte: Option<&str>) -> Linha {
    Linha { texto: texto.into(), fonte: fonte.map(str::to_owned) }
}

fn data(em: &str) -> Option<String> {
    Some(dia_de(em)?.format("%d/%m/%Y").to_string())
}

fn junta(partes: &[&str]) -> String {
    partes.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

pub fn da_empresa(c: &Connection, id: i64, hoje: NaiveDate) -> Result<Resumo> {
    let d = empresas::dados(c, id)?;
    let achado = achados::da_empresa(c, id)?;
    let a = achado.as_ref();
    let maps_em: Option<String> = match a {
        Some(a) => c.query_row("SELECT maps_em FROM achados WHERE id = ?1", [a.id], |l| l.get(0))?,
        None => None,
    };
    let receita = a.and_then(|a| data(a.receita_em.as_deref()?)).map(|d| format!("Receita, {d}"));
    let google = maps_em.as_deref().and_then(data).map(|d| format!("Google, {d}"));

    let mut quem = vec![];
    let basico = junta(&[&d.atividade, &d.cidade, &d.uf]);
    if !basico.is_empty() {
        quem.push(linha(basico, None));
    }
    if let Some(aberta) = a.and_then(|a| data(a.abertura.as_deref()?)) {
        let porte = a.and_then(|a| a.porte.as_deref()).unwrap_or_default();
        quem.push(linha(junta(&[&format!("Aberta em {aberta}"), porte]), receita.as_deref()));
    }

    let mut decide: Vec<Linha> =
        contatos::da_empresa(c, id)?.iter().map(|p| linha(junta(&[&p.nome, p.cargo.as_deref().unwrap_or_default()]), None)).collect();
    if decide.is_empty() {
        decide = a.iter().flat_map(|a| &a.socios).map(|s| linha(format!("{s}, no quadro de sócios"), receita.as_deref())).collect();
    }

    let mut presenca = vec![];
    match (d.site.as_str(), a.and_then(|a| a.site.as_deref())) {
        ("", None) => {}
        ("", Some(s)) => presenca.push(linha(s, google.as_deref())),
        (s, _) => presenca.push(linha(s, None)),
    }
    if let Some(rede) = a.and_then(|a| a.rede.as_deref()) {
        presenca.push(linha(rede, google.as_deref()));
    }
    if let Some((nota, quantas)) = a.and_then(|a| Some((a.nota_google?, a.avaliacoes?))) {
        let vezes = if quantas == 1 { "avaliação" } else { "avaliações" };
        presenca.push(linha(format!("Nota {} com {quantas} {vezes}", format!("{nota:.1}").replace('.', ",")), google.as_deref()));
    }

    let ganchos = a
        .map(|a| escrita::fatos(a, maps_em.as_deref(), &d.site, hoje))
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.assunto != escrita::Assunto::Avaliacoes)
        .map(|f| Linha { texto: f.texto, fonte: Some(f.fonte) })
        .collect();

    Ok(Resumo { quem, decide, presenca, ganchos, riscos: riscos(c, id, a, receita.as_deref(), google.as_deref(), maps_em.as_deref(), hoje)? })
}

fn riscos(
    c: &Connection,
    id: i64,
    a: Option<&achados::Achado>,
    receita: Option<&str>,
    google: Option<&str>,
    maps_em: Option<&str>,
    hoje: NaiveDate,
) -> Result<Vec<Linha>> {
    let mut lista = vec![];
    if bloqueios::da_empresa(c, id)?.is_some() {
        lista.push(linha("Pediu para não receber mensagens", None));
    }
    if let Some(s) = a.and_then(|a| a.situacao.as_deref()).filter(|s| !s.eq_ignore_ascii_case("ativa")) {
        lista.push(linha(format!("Situação na Receita: {}", s.to_lowercase()), receita));
    }
    let fone: Option<(String, i64)> = c
        .query_row(
            &format!(
                "SELECT valor, ({})
                 FROM empresas e JOIN canais_contato k ON k.id = ({}) WHERE e.id = ?1",
                fila::OUTRAS,
                fila::MELHOR_CANAL
            ),
            [id],
            |l| Ok((l.get(0)?, l.get(1)?)),
        )
        .optional()?;
    match fone {
        None => lista.push(linha("Sem telefone para o WhatsApp", None)),
        Some((valor, outras)) => {
            if valor.len() == 12 && valor.starts_with("55") {
                lista.push(linha("Só tem telefone fixo, que pode não ter WhatsApp", None));
            }
            if outras > 0 {
                lista.push(linha("O telefone também está em outra empresa. Pode ser do contador", None));
            }
        }
    }
    let (enviadas, respostas): (i64, i64) = c.query_row(
        "SELECT count(*) FILTER (WHERE tipo = 'mensagemEnviada'), count(*) FILTER (WHERE tipo = 'mensagemRecebida' AND automatica = 0)
         FROM eventos WHERE empresa_id = ?1",
        [id],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?;
    if enviadas > 0 && respostas == 0 {
        let vezes = if enviadas == 1 { "1 mensagem".into() } else { format!("{enviadas} mensagens") };
        lista.push(linha(format!("Já recebeu {vezes} e não respondeu"), None));
    }
    lista.extend(listar(
        c,
        "SELECT coalesce(motivo_perda, '') FROM negocios WHERE empresa_id = ?1 AND situacao = 'perdido' ORDER BY id DESC LIMIT 2",
        params![id],
        |l| Ok(linha(junta(&["Já houve um negócio perdido", &l.get::<_, String>(0)?.to_lowercase()]), None)),
    )?);
    let antigo = maps_em.and_then(dia_de).is_some_and(|d| (hoje - d).num_days() > escrita::VALE_DIAS);
    if antigo {
        lista.push(linha(format!("O que foi visto no Google tem mais de {} dias. Confira antes de citar", escrita::VALE_DIAS), google));
    }
    if a.is_none() {
        lista.push(linha("Nada foi verificado no Google nem na Receita", None));
    }
    Ok(lista)
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::contatos::{NovoCanal, Tipo};
    use super::super::eventos;
    use super::*;

    const HOJE: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();

    #[test]
    fn mostra_o_que_se_sabe_com_a_fonte_e_avisa_dos_riscos() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Clínica Sol");
        let textos = |l: &[Linha]| l.iter().map(|x| x.texto.clone()).collect::<Vec<_>>();
        let vazio = da_empresa(c, e, HOJE).unwrap();
        assert!(vazio.decide.is_empty() && vazio.presenca.is_empty() && vazio.ganchos.is_empty());
        assert_eq!(textos(&vazio.riscos), ["Sem telefone para o WhatsApp", "Nada foi verificado no Google nem na Receita"]);

        contatos::salvar_canal(c, None, &NovoCanal::simples(e, None, Tipo::Telefone, "62 3333-1234")).unwrap();
        c.execute(
            "INSERT INTO achados (empresa_id, nome, nome_normal, cidade, uf, maps_em, receita_em, nota_google, avaliacoes, socios, situacao)
             VALUES (?1, 'x', 'x', 'Goiânia', 'GO', '2026-12-20T10:00:00Z', '2026-12-20T10:00:00Z', 4.9, 1, '[\"Ana Lima\"]', 'BAIXADA')",
            [e],
        )
        .unwrap();
        eventos::registrar(c, e, None, "mensagemEnviada", "oi").unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "Esta é uma mensagem automática").unwrap();
        let r = da_empresa(c, e, HOJE).unwrap();
        assert_eq!(textos(&r.decide), ["Ana Lima, no quadro de sócios"]);
        assert_eq!(r.presenca, [linha("Nota 4,9 com 1 avaliação", Some("Google, 20/12/2026"))]);
        assert_eq!(textos(&r.ganchos), ["O perfil da empresa no Google não mostra site"]);
        assert_eq!(textos(&r.riscos), [
            "Situação na Receita: baixada",
            "Só tem telefone fixo, que pode não ter WhatsApp",
            "Já recebeu 1 mensagem e não respondeu",
        ]);
        let depois = da_empresa(c, e, HOJE + chrono::Days::new(90)).unwrap();
        assert!(depois.ganchos.is_empty() && textos(&depois.riscos).last().unwrap().contains("60 dias"));
    }
}
