use anyhow::{Context, Result, bail};
use chrono::{Months, NaiveDate};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::eventos::anotar;
use super::{agora, automatica, exigir, fila, listar, tarefas, texto};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Negocio {
    pub id: i64,
    pub empresa_id: i64,
    pub empresa: String,
    pub titulo: Option<String>,
    pub valor_centavos: Option<i64>,
    pub etapa_id: i64,
    pub situacao: String,
    pub motivo_perda: Option<String>,
    pub fechado_em: Option<String>,
    /// Dias desde a última mudança de etapa ou o último registro na empresa.
    pub parado_ha: i64,
    pub proxima_tarefa: Option<String>,
    /// O dia da próxima mensagem de uma campanha que não está pausada.
    pub proxima_mensagem: Option<String>,
    /// O título da próxima tarefa, se foi uma regra que criou.
    pub tarefa_da_regra: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Novo {
    pub empresa_id: i64,
    pub titulo: String,
    pub valor_centavos: Option<i64>,
    /// Vazio: a primeira etapa, ou a que já estava.
    pub etapa_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Etapa {
    pub id: i64,
    pub nome: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EtapaEditada {
    pub id: Option<i64>,
    pub nome: String,
}

#[derive(Debug, Serialize)]
pub struct Funil {
    pub etapas: Vec<Etapa>,
    pub negocios: Vec<Negocio>,
}

const COLUNAS: &str = "
    SELECT id, empresa_id, empresa, titulo, valor_centavos, etapa_id, situacao, motivo_perda, fechado_em,
        max(0, CAST(julianday('now') - julianday(ultimo) AS INTEGER)) parado, proxima, mensagem, da_regra
    FROM (SELECT n.*, e.nome empresa,
            max(n.etapa_desde, coalesce((SELECT max(em) FROM eventos WHERE empresa_id = n.empresa_id), '')) ultimo,
            (SELECT min(dia) FROM tarefas WHERE empresa_id = n.empresa_id AND concluida_em IS NULL) proxima,
            (SELECT iif(por_regra, titulo, NULL) FROM tarefas WHERE empresa_id = n.empresa_id AND concluida_em IS NULL ORDER BY dia, hora IS NULL, hora, id LIMIT 1) da_regra,
            (SELECT min(f.dia) FROM fila f JOIN campanhas k ON k.id = f.campanha_id
                WHERE f.empresa_id = n.empresa_id AND (f.estado = 'aberto' OR f.estado = 'rascunho' AND k.pausada = 0)) mensagem
          FROM negocios n JOIN empresas e ON e.id = n.empresa_id)";

fn ler(l: &Row<'_>) -> rusqlite::Result<Negocio> {
    Ok(Negocio {
        id: l.get(0)?,
        empresa_id: l.get(1)?,
        empresa: l.get(2)?,
        titulo: l.get(3)?,
        valor_centavos: l.get(4)?,
        etapa_id: l.get(5)?,
        situacao: l.get(6)?,
        motivo_perda: l.get(7)?,
        fechado_em: l.get(8)?,
        parado_ha: l.get(9)?,
        proxima_tarefa: l.get(10)?,
        proxima_mensagem: l.get(11)?,
        tarefa_da_regra: l.get(12)?,
    })
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Negocio>> {
    listar(c, &format!("{COLUNAS} WHERE empresa_id = ?1 ORDER BY situacao <> 'aberto', id DESC"), [empresa], ler)
}

pub fn etapas(c: &Connection) -> Result<Vec<Etapa>> {
    listar(c, "SELECT id, nome FROM etapas ORDER BY ordem", [], |l| Ok(Etapa { id: l.get(0)?, nome: l.get(1)? }))
}

/// `situacao`: aberto, ganho ou perdido.
pub fn funil(c: &Connection, situacao: &str) -> Result<Funil> {
    let ordem = if situacao == "aberto" { "parado DESC, id" } else { "fechado_em DESC, id DESC" };
    Ok(Funil {
        etapas: etapas(c)?,
        negocios: listar(c, &format!("{COLUNAS} WHERE situacao = ?1 ORDER BY {ordem}"), [situacao], ler)?,
    })
}

/// Abertos há uma semana sem nada acontecer e sem próxima tarefa nem mensagem de campanha marcada.
pub fn parados(c: &Connection) -> Result<Vec<Negocio>> {
    listar(
        c,
        &format!("{COLUNAS} WHERE situacao = 'aberto' AND proxima IS NULL AND mensagem IS NULL AND parado >= 7 ORDER BY parado DESC, id LIMIT 50"),
        [],
        ler,
    )
}

fn um(c: &Connection, id: i64) -> Result<Negocio> {
    c.query_row(&format!("{COLUNAS} WHERE id = ?1"), [id], ler).optional()?.context("o negócio não existe mais")
}

fn nome_da_etapa(c: &Connection, id: i64) -> Result<String> {
    c.query_row("SELECT nome FROM etapas WHERE id = ?1", [id], |l| l.get(0)).optional()?.context("a etapa não existe mais")
}

pub fn salvar(c: &Connection, id: Option<i64>, novo: &Novo) -> Result<i64> {
    if novo.valor_centavos.is_some_and(|v| v < 0) {
        bail!("o valor não pode ser negativo");
    }
    let titulo = texto::limpo(&novo.titulo);
    if let Some(id) = id {
        let n = c.execute(
            "UPDATE negocios SET titulo = ?3, valor_centavos = ?4 WHERE id = ?1 AND empresa_id = ?2",
            params![id, novo.empresa_id, titulo, novo.valor_centavos],
        )?;
        exigir(n, "o negócio")?;
        if let Some(etapa) = novo.etapa_id {
            mover(c, id, etapa)?;
        }
        return Ok(id);
    }
    let etapa = match novo.etapa_id {
        Some(e) => e,
        None => etapas(c)?.first().context("o funil não tem etapas")?.id,
    };
    let nome = nome_da_etapa(c, etapa)?;
    c.execute(
        "INSERT INTO negocios (empresa_id, titulo, valor_centavos, etapa_id, criado_em, etapa_desde) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![novo.empresa_id, titulo, novo.valor_centavos, etapa, agora()],
    )?;
    let id = c.last_insert_rowid();
    anotar(c, novo.empresa_id, Some(id), "negocio", &format!("Entrou no funil em {nome}"))?;
    Ok(id)
}

pub fn mover(c: &Connection, id: i64, etapa: i64) -> Result<()> {
    let n = um(c, id)?;
    if n.situacao != "aberto" {
        bail!("esse negócio já foi fechado. Reabra antes de mudar a etapa");
    }
    if n.etapa_id == etapa {
        return Ok(());
    }
    let (de, para) = (nome_da_etapa(c, n.etapa_id)?, nome_da_etapa(c, etapa)?);
    c.execute("UPDATE negocios SET etapa_id = ?2, etapa_desde = ?3 WHERE id = ?1", params![id, etapa, agora()])?;
    anotar(c, n.empresa_id, Some(id), "etapa", &format!("De {de} para {para}"))
}

/// O nome da etapa de quem respondeu. Quem tirou ou renomeou essa etapa move os negócios à mão.
const CONVERSANDO: &str = "conversando";

/// A empresa respondeu: o negócio que estava antes de "Conversando" vai para lá. Quem pediu para parar não vai.
pub fn conversando(c: &Connection, empresa: i64) -> Result<()> {
    let resposta: Option<String> = c
        .query_row(
            "SELECT texto FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemRecebida' AND automatica = 0 ORDER BY em DESC, id DESC LIMIT 1",
            [empresa],
            |l| l.get(0),
        )
        .optional()?;
    if resposta.is_none_or(|r| automatica::pediu_parar(&r)) {
        return Ok(());
    }
    let etapas = etapas(c)?;
    let Some(destino) = etapas.iter().position(|e| texto::normalizar(&e.nome) == CONVERSANDO) else { return Ok(()) };
    let abertos: Vec<Negocio> = da_empresa(c, empresa)?.into_iter().filter(|n| n.situacao == "aberto").collect();
    let antes = |n: &Negocio| etapas[..destino].iter().any(|e| e.id == n.etapa_id);
    // Se outro negócio já está em conversa ou adiante, a resposta é sobre ele.
    let Some(n) = abertos.first().filter(|_| abertos.iter().all(antes)) else { return Ok(()) };
    mover(c, n.id, etapas[destino].id)?;
    c.execute("UPDATE eventos SET etapa_anterior = ?2 WHERE id = ?1", [c.last_insert_rowid(), n.etapa_id])?;
    Ok(())
}

/// A resposta não era de verdade: desfaz a mudança que o app fez, se ninguém respondeu nem mexeu no negócio depois.
pub fn nao_conversando(c: &Connection, empresa: i64) -> Result<()> {
    let mudanca: Option<(i64, i64, i64)> = c
        .query_row(
            "SELECT m.id, m.negocio_id, m.etapa_anterior FROM eventos m JOIN negocios n ON n.id = m.negocio_id
             WHERE m.empresa_id = ?1 AND m.etapa_anterior IS NOT NULL AND n.situacao = 'aberto'
                AND NOT EXISTS (SELECT 1 FROM eventos d WHERE d.negocio_id = n.id AND d.id > m.id AND d.tipo IN ('etapa', 'reaberto'))
                AND NOT EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = ?1 AND v.tipo = 'mensagemRecebida' AND v.automatica = 0
                    AND v.em >= coalesce((SELECT max(em) FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemEnviada' AND em <= m.em), ''))
             ORDER BY m.id DESC LIMIT 1",
            [empresa],
            |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
        )
        .optional()?;
    if let Some((evento, negocio, etapa)) = mudanca {
        c.execute("UPDATE negocios SET etapa_id = ?2 WHERE id = ?1", [negocio, etapa])?;
        c.execute("DELETE FROM eventos WHERE id = ?1", [evento])?;
    }
    Ok(())
}

const FECHADO: &str = "negócio fechado";

pub fn fechar(c: &Connection, id: i64, ganho: bool, motivo: &str) -> Result<()> {
    let n = um(c, id)?;
    if n.situacao != "aberto" {
        bail!("esse negócio já foi fechado");
    }
    let motivo = texto::limpo(motivo).filter(|_| !ganho);
    if !ganho && motivo.is_none() {
        bail!("escreva por que o negócio foi perdido");
    }
    let situacao = if ganho { "ganho" } else { "perdido" };
    c.execute(
        "UPDATE negocios SET situacao = ?2, motivo_perda = ?3, fechado_em = ?4 WHERE id = ?1",
        params![id, situacao, motivo, agora()],
    )?;
    fila::cancelar(c, n.empresa_id, FECHADO, true)?;
    let nota = motivo.or(n.titulo).unwrap_or_else(|| "Negócio fechado".into());
    anotar(c, n.empresa_id, Some(id), situacao, &nota)
}

const FALAR_DE_NOVO: &str = "Falar de novo";

/// O valor da venda e, se a pessoa quiser, uma tarefa para voltar a falar com quem comprou.
pub fn ganhar(c: &Connection, id: i64, valor: Option<i64>, falar_em_meses: Option<u32>, hoje: NaiveDate) -> Result<()> {
    if valor.is_some_and(|v| v < 0) {
        bail!("o valor não pode ser negativo");
    }
    let antes = um(c, id)?;
    fechar(c, id, true, "")?;
    c.execute("UPDATE negocios SET valor_centavos = ?2 WHERE id = ?1", params![id, valor])?;
    falar_de_novo(c, &antes, falar_em_meses, hoje)
}

/// O motivo da perda e, se a pessoa quiser, uma tarefa para tentar de novo mais tarde.
pub fn perder(c: &Connection, id: i64, motivo: &str, falar_em_meses: Option<u32>, hoje: NaiveDate) -> Result<()> {
    let antes = um(c, id)?;
    fechar(c, id, false, motivo)?;
    falar_de_novo(c, &antes, falar_em_meses, hoje)
}

/// Marca a tarefa e guarda o que `reabrir` desfaz. A coluna `ao_ganhar` vale também para a perda.
fn falar_de_novo(c: &Connection, antes: &Negocio, em_meses: Option<u32>, hoje: NaiveDate) -> Result<()> {
    let mut tarefa = None;
    if let Some(meses) = em_meses {
        let dia = hoje.checked_add_months(Months::new(meses.clamp(1, 24))).context("data inválida")?;
        tarefas::salvar(c, None, Some(antes.empresa_id), FALAR_DE_NOVO, &fila::dia_util(dia).to_string(), None)?;
        tarefa = Some(c.last_insert_rowid());
    }
    let desfazer = json!({ "valor": antes.valor_centavos, "tarefa": tarefa }).to_string();
    c.execute("UPDATE negocios SET ao_ganhar = ?2 WHERE id = ?1", params![antes.id, desfazer])?;
    Ok(())
}

pub fn reabrir(c: &Connection, id: i64) -> Result<()> {
    let n = um(c, id)?;
    if n.situacao == "aberto" {
        return Ok(());
    }
    // No mesmo dia, foi engano: o valor e a tarefa também voltam. Depois disso, o que a pessoa registrou fica.
    let inicio = fila::inicio_do_dia(chrono::Local::now().date_naive())?;
    c.execute(
        "DELETE FROM tarefas WHERE concluida_em IS NULL AND titulo = ?3
            AND id = (SELECT ao_ganhar ->> '$.tarefa' FROM negocios WHERE id = ?1 AND fechado_em >= ?2)",
        params![id, inicio, FALAR_DE_NOVO],
    )?;
    c.execute(
        "UPDATE negocios SET valor_centavos = ao_ganhar ->> '$.valor' WHERE id = ?1 AND ao_ganhar IS NOT NULL AND fechado_em >= ?2",
        params![id, inicio],
    )?;
    c.execute(
        "UPDATE negocios SET situacao = 'aberto', ao_ganhar = NULL, motivo_perda = NULL, fechado_em = NULL, etapa_desde = ?2 WHERE id = ?1",
        params![id, agora()],
    )?;
    fila::devolver(c, n.empresa_id, FECHADO)?;
    anotar(c, n.empresa_id, Some(id), "reaberto", &format!("Voltou para {}", nome_da_etapa(c, n.etapa_id)?))
}

pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("DELETE FROM negocios WHERE id = ?1", [id])?, "o negócio")
}

/// Troca a lista inteira. Os negócios de uma etapa retirada vão para a primeira da nova lista.
pub fn salvar_etapas(c: &Connection, novas: &[EtapaEditada]) -> Result<()> {
    let nomes: Vec<String> =
        novas.iter().map(|e| texto::limpo(&e.nome).context("toda etapa precisa de um nome")).collect::<Result<_>>()?;
    if nomes.is_empty() {
        bail!("o funil precisa de pelo menos uma etapa");
    }
    let mut vistos: Vec<String> = nomes.iter().map(|n| texto::normalizar(n)).collect();
    vistos.sort();
    if vistos.windows(2).any(|p| p[0] == p[1]) {
        bail!("há duas etapas com o mesmo nome");
    }
    let mut ids = Vec::new();
    for (ordem, (etapa, nome)) in novas.iter().zip(&nomes).enumerate() {
        let id = if let Some(id) = etapa.id {
            exigir(c.execute("UPDATE etapas SET nome = ?2, ordem = ?3 WHERE id = ?1", params![id, nome, ordem as i64])?, "a etapa")?;
            id
        } else {
            c.execute("INSERT INTO etapas (nome, ordem) VALUES (?1, ?2)", params![nome, ordem as i64])?;
            c.last_insert_rowid()
        };
        ids.push(id);
    }
    for antiga in etapas(c)?.into_iter().filter(|e| !ids.contains(&e.id)) {
        let abertos: Vec<i64> =
            listar(c, "SELECT id FROM negocios WHERE etapa_id = ?1 AND situacao = 'aberto'", [antiga.id], |l| l.get(0))?;
        for id in abertos {
            mover(c, id, ids[0])?;
        }
        c.execute("UPDATE negocios SET etapa_id = ?2 WHERE etapa_id = ?1", [antiga.id, ids[0]])?;
        c.execute("DELETE FROM etapas WHERE id = ?1", [antiga.id])?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::{eventos, tarefas};
    use super::*;

    #[test]
    fn quem_responde_vai_para_conversando_e_volta_se_era_automatica() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Pão Bom");
        let ids: Vec<i64> = etapas(c).unwrap().iter().map(|e| e.id).collect();
        let novo = |etapa| Novo { empresa_id: e, titulo: String::new(), valor_centavos: None, etapa_id: Some(etapa) };
        let etapa = || da_empresa(c, e).unwrap()[0].etapa_id;
        let ultima = || eventos::da_empresa(c, e).unwrap().into_iter().filter(|v| v.tipo == "mensagemRecebida").map(|v| v.id).max().unwrap();
        let responder = |t| eventos::registrar(c, e, None, "mensagemRecebida", t).unwrap();

        responder("oi, quem é?");
        assert!(da_empresa(c, e).unwrap().is_empty(), "resposta não cria negócio");
        eventos::apagar(c, ultima()).unwrap();

        let id = salvar(c, None, &novo(ids[1])).unwrap();
        responder("Para de mandar mensagem");
        assert_eq!(etapa(), ids[1], "pediu para parar");
        eventos::apagar(c, ultima()).unwrap();

        responder("Quanto custa?");
        assert_eq!(etapa(), ids[2]);
        eventos::marcar(c, ultima(), true).unwrap();
        assert_eq!(etapa(), ids[1], "era automática");
        assert!(eventos::da_empresa(c, e).unwrap().iter().all(|v| v.tipo != "etapa"));
        eventos::marcar(c, ultima(), false).unwrap();
        assert_eq!(etapa(), ids[2]);

        // Outra resposta de verdade segura o negócio; e o que a pessoa moveu o app não desfaz.
        responder("Tem exemplo?");
        eventos::marcar(c, ultima(), true).unwrap();
        assert_eq!(etapa(), ids[2]);
        mover(c, id, ids[3]).unwrap();
        responder("Pode ser");
        assert_eq!(etapa(), ids[3], "não volta para trás");
        mover(c, id, ids[2]).unwrap();
        for v in eventos::da_empresa(c, e).unwrap().iter().filter(|v| v.tipo == "mensagemRecebida") {
            eventos::marcar(c, v.id, true).unwrap();
        }
        assert_eq!(etapa(), ids[2]);
    }

    #[test]
    fn sem_a_etapa_conversando_a_resposta_nao_move() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "Pão Bom");
        let novas: Vec<EtapaEditada> = ["Novo", "Contato", "Proposta"].map(|n| EtapaEditada { id: None, nome: n.into() }).into();
        salvar_etapas(c, &novas).unwrap();
        salvar(c, None, &Novo { empresa_id: e, titulo: String::new(), valor_centavos: None, etapa_id: None }).unwrap();
        eventos::registrar(c, e, None, "mensagemRecebida", "Quanto custa?").unwrap();
        assert_eq!(da_empresa(c, e).unwrap()[0].etapa_id, etapas(c).unwrap()[0].id);
    }

    fn novo(empresa_id: i64) -> Novo {
        Novo { empresa_id, titulo: "Site".into(), valor_centavos: Some(150_000), etapa_id: None }
    }

    #[test]
    fn o_historico_conta_o_caminho_do_negocio() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        let n = salvar(c, None, &novo(e)).unwrap();
        let et = etapas(c).unwrap();
        mover(c, n, et[2].id).unwrap();
        mover(c, n, et[2].id).unwrap();
        assert!(fechar(c, n, false, " ").is_err(), "perda sem motivo");
        fechar(c, n, false, "Achou caro").unwrap();
        assert!(mover(c, n, et[0].id).is_err());
        assert!(fechar(c, n, true, "").is_err());
        reabrir(c, n).unwrap();
        fechar(c, n, true, "").unwrap();

        let textos: Vec<_> = eventos::da_empresa(c, e).unwrap().into_iter().rev().map(|x| x.texto).collect();
        assert_eq!(textos, ["Entrou no funil em Novo", "De Novo para Conversando", "Achou caro", "Voltou para Conversando", "Site"]);
        assert_eq!(funil(c, "ganho").unwrap().negocios[0].motivo_perda, None);
        assert!(funil(c, "aberto").unwrap().negocios.is_empty());
    }

    #[test]
    fn parado_some_quando_ha_registro_novo_ou_tarefa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let ids: Vec<i64> = ["A", "B", "C"].iter().map(|n| empresa(&b, n)).collect();
        for e in &ids {
            salvar(c, None, &novo(*e)).unwrap();
        }
        assert!(parados(c).unwrap().is_empty());
        c.execute_batch("UPDATE negocios SET etapa_desde = '2026-01-01T00:00:00Z'; UPDATE eventos SET em = '2026-01-02T00:00:00Z';").unwrap();
        assert_eq!(parados(c).unwrap().len(), 3);
        eventos::registrar(c, ids[0], None, "ligacao", "não atendeu").unwrap();
        tarefas::salvar(c, None, Some(ids[1]), "Ligar", "2099-01-01", None).unwrap();
        let p = parados(c).unwrap();
        assert_eq!(p.iter().map(|n| n.empresa.as_str()).collect::<Vec<_>>(), ["C"]);
        assert!(p[0].parado_ha > 300);

        // Quem espera a mensagem de uma campanha tem próximo passo, a não ser que ela esteja pausada.
        c.execute_batch("INSERT INTO campanhas (id, nome, criada_em) VALUES (1, 'Sites', '2026-01-01T00:00:00Z')").unwrap();
        c.execute("INSERT INTO fila (campanha_id, empresa_id, passo, dia) VALUES (1, ?1, 2, '2099-01-05')", [ids[2]]).unwrap();
        assert!(parados(c).unwrap().is_empty());
        assert_eq!(da_empresa(c, ids[2]).unwrap()[0].proxima_mensagem.as_deref(), Some("2099-01-05"));
        c.execute("UPDATE campanhas SET pausada = 1", []).unwrap();
        assert_eq!(parados(c).unwrap().len(), 1);
    }

    #[test]
    fn perder_marca_quando_falar_de_novo_e_reabrir_tira_a_tarefa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let id = salvar(c, None, &novo(e)).unwrap();
        let valor = um(c, id).unwrap().valor_centavos;
        assert!(perder(c, id, " ", Some(3), hoje).is_err());
        assert!(tarefas::pendentes_da_empresa(c, e).unwrap().is_empty());

        perder(c, id, "Preço", Some(3), hoje).unwrap();
        let n = um(c, id).unwrap();
        assert_eq!((n.situacao.as_str(), n.motivo_perda.as_deref(), n.valor_centavos), ("perdido", Some("Preço"), valor));
        let t = tarefas::pendentes_da_empresa(c, e).unwrap();
        assert_eq!((t.len(), t[0].titulo.as_str(), t[0].dia.as_str()), (1, "Falar de novo", "2027-03-29"));

        reabrir(c, id).unwrap();
        assert_eq!((um(c, id).unwrap().valor_centavos, tarefas::pendentes_da_empresa(c, e).unwrap().len()), (valor, 0));
        perder(c, id, "Preço", None, hoje).unwrap();
        assert!(tarefas::pendentes_da_empresa(c, e).unwrap().is_empty());
    }

    #[test]
    fn ganhar_guarda_o_valor_e_marca_quando_falar_de_novo() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = empresa(&b, "A");
        let hoje = NaiveDate::from_ymd_opt(2026, 8, 31).unwrap();
        let id = salvar(c, None, &novo(e)).unwrap();
        assert!(ganhar(c, id, Some(-1), None, hoje).is_err());
        // Seis meses depois é domingo, 28/02/2027: vai para o dia de trabalho seguinte.
        ganhar(c, id, Some(180_000), Some(6), hoje).unwrap();
        let n = &da_empresa(c, e).unwrap()[0];
        assert_eq!((n.situacao.as_str(), n.valor_centavos), ("ganho", Some(180_000)));
        let t = tarefas::pendentes_da_empresa(c, e).unwrap();
        assert_eq!((t[0].titulo.as_str(), t[0].dia.as_str()), ("Falar de novo", "2027-03-01"));
        // Era engano: o valor de antes e a falta de tarefa voltam.
        let de_antes = novo(e).valor_centavos;
        reabrir(c, id).unwrap();
        assert_eq!((um(c, id).unwrap().valor_centavos, tarefas::pendentes_da_empresa(c, e).unwrap().len()), (de_antes, 0));
        ganhar(c, id, Some(180_000), Some(6), hoje).unwrap();
        c.execute("UPDATE negocios SET fechado_em = '2026-08-31T12:00:00Z'", []).unwrap();
        reabrir(c, id).unwrap();
        assert_eq!((um(c, id).unwrap().valor_centavos, tarefas::pendentes_da_empresa(c, e).unwrap().len()), (Some(180_000), 1));
        let outro = salvar(c, None, &novo(e)).unwrap();
        ganhar(c, outro, None, None, hoje).unwrap();
        assert_eq!(tarefas::pendentes_da_empresa(c, e).unwrap().len(), 1);
        assert_eq!(um(c, outro).unwrap().valor_centavos, None);
    }

    #[test]
    fn retirar_etapa_leva_os_negocios_para_a_primeira() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (e, et) = (empresa(&b, "A"), etapas(c).unwrap());
        let aberto = salvar(c, None, &Novo { etapa_id: Some(et[3].id), ..novo(e) }).unwrap();
        let ganho = salvar(c, None, &Novo { etapa_id: Some(et[3].id), ..novo(e) }).unwrap();
        fechar(c, ganho, true, "").unwrap();
        let ed = |id, nome: &str| EtapaEditada { id, nome: nome.into() };
        salvar_etapas(c, &[ed(Some(et[4].id), "Orçamento"), ed(None, "Visita")]).unwrap();

        let agora = etapas(c).unwrap();
        assert_eq!(agora.iter().map(|e| e.nome.as_str()).collect::<Vec<_>>(), ["Orçamento", "Visita"]);
        assert_eq!(um(c, aberto).unwrap().etapa_id, et[4].id);
        assert_eq!(um(c, ganho).unwrap().etapa_id, et[4].id);
        assert!(salvar_etapas(c, &[]).is_err());
        assert!(salvar_etapas(c, &[ed(None, "Visita"), ed(None, "visíta")]).is_err());
    }
}
