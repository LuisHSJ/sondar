//! Regras que criam a próxima tarefa de um negócio que ficou sem nenhuma. Só criam tarefas: nada daqui envia mensagem.

use std::collections::HashSet;

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::{agora, eventos, fila, listar, negocios, texto};
use crate::banco::Banco;

const CHAVE: &str = "regras";
const MAXIMO_DIAS: u32 = 90;
/// Uma reunião mais antiga que isto já não pede a proposta.
const REUNIAO_RECENTE: u32 = 7;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Regra {
    pub ligada: bool,
    /// Quantos dias sem nada acontecer. A da reunião não usa.
    pub dias: u32,
    /// O título da tarefa que ela cria.
    pub tarefa: String,
}

/// Começam todas desligadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Regras {
    pub parado: Regra,
    pub proposta: Regra,
    pub reuniao: Regra,
}

impl Default for Regras {
    fn default() -> Self {
        let regra = |dias, tarefa: &str| Regra { ligada: false, dias, tarefa: tarefa.into() };
        Self { parado: regra(7, "Retomar o contato"), proposta: regra(3, "Perguntar se ficou dúvida"), reuniao: regra(0, "Mandar a proposta") }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Qual {
    Reuniao,
    Proposta,
    Parado,
}

/// Da mais específica para a mais geral: cada empresa recebe uma tarefa só.
const ORDEM: [Qual; 3] = [Qual::Reuniao, Qual::Proposta, Qual::Parado];

impl Regras {
    pub fn ler(b: &Banco) -> Result<Self> {
        Ok(b.ler_configuracao(CHAVE)?.unwrap_or_default())
    }

    /// Confere e arruma antes de guardar.
    pub fn gravar(mut self, b: &Banco) -> Result<Self> {
        for r in [&mut self.parado, &mut self.proposta] {
            ensure!((1..=MAXIMO_DIAS).contains(&r.dias), "escolha de 1 a {MAXIMO_DIAS} dias");
        }
        for r in [&mut self.parado, &mut self.proposta, &mut self.reuniao] {
            r.tarefa = texto::limpo(&r.tarefa).context("escreva a tarefa que a regra cria")?;
        }
        b.gravar_configuracao(CHAVE, &self)?;
        Ok(self)
    }

    pub fn alguma(&self) -> bool {
        self.parado.ligada || self.proposta.ligada || self.reuniao.ligada
    }

    fn uma(&self, q: Qual) -> &Regra {
        match q {
            Qual::Parado => &self.parado,
            Qual::Proposta => &self.proposta,
            Qual::Reuniao => &self.reuniao,
        }
    }
}

struct Alvo {
    empresa_id: i64,
    empresa: String,
}

/// As etapas de quem recebeu uma proposta. Quem renomeou a etapa para outra coisa fica sem essa regra.
fn etapas_de_proposta(c: &Connection) -> Result<Vec<i64>> {
    Ok(negocios::etapas(c)?.into_iter().filter(|e| texto::normalizar(&e.nome).starts_with("proposta")).map(|e| e.id).collect())
}

/// Negócios abertos em que a regra cria tarefa agora: já houve contato, ninguém espera resposta e não há próxima tarefa.
/// Tarefa concluída conta como movimento. A que a pessoa apagou não volta enquanto nada acontecer.
fn alvos(c: &Connection, r: &Regras, q: Qual) -> Result<Vec<Alvo>> {
    let etapas = etapas_de_proposta(c)?.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let parou = format!("julianday('now') - julianday(base) >= {} AND NOT EXISTS (SELECT 1 FROM fila f JOIN campanhas k ON k.id = f.campanha_id
        WHERE f.empresa_id = x.empresa_id AND (f.estado = 'aberto' OR f.estado = 'rascunho' AND k.pausada = 0))", r.uma(q).dias);
    let quando = match q {
        Qual::Proposta => format!("etapa_id IN ({etapas}) AND {parou}"),
        // Com a regra da proposta desligada, esta cuida também das propostas.
        Qual::Parado if r.proposta.ligada => format!("etapa_id NOT IN ({etapas}) AND {parou}"),
        Qual::Parado => parou,
        Qual::Reuniao => format!("etapa_id NOT IN ({etapas}) AND EXISTS (SELECT 1 FROM eventos v WHERE v.empresa_id = x.empresa_id AND v.tipo = 'reuniao'
            AND v.em >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-{REUNIAO_RECENTE} days') AND v.em > feita AND v.em > coalesce(regra_em, ''))"),
    };
    let mut vistas = HashSet::new();
    let todos = listar(
        c,
        &format!(
            "SELECT empresa_id, empresa FROM (SELECT y.*, max(ultimo, feita) base FROM (SELECT n.id, n.empresa_id, n.etapa_id, n.regra_em, e.nome empresa,
                    max(n.etapa_desde, coalesce((SELECT max(em) FROM eventos WHERE empresa_id = e.id), '')) ultimo,
                    coalesce((SELECT max(concluida_em) FROM tarefas WHERE empresa_id = e.id), '') feita
                FROM negocios n JOIN empresas e ON e.id = n.empresa_id
                WHERE n.situacao = 'aberto' AND e.bloqueada_em IS NULL
                    AND NOT EXISTS (SELECT 1 FROM tarefas WHERE empresa_id = e.id AND concluida_em IS NULL)
                    AND EXISTS (SELECT 1 FROM eventos WHERE empresa_id = e.id AND tipo IN ('mensagemEnviada', 'mensagemRecebida', 'ligacao', 'email', 'reuniao'))) y) x
             WHERE (regra_em IS NULL OR regra_em < base) AND {quando} AND empresa_id NOT IN (SELECT e.id {ESPERAM})
             ORDER BY base, id",
            ESPERAM = eventos::ESPERAM
        ),
        [],
        |l| Ok(Alvo { empresa_id: l.get(0)?, empresa: l.get(1)? }),
    )?;
    Ok(todos.into_iter().filter(|a| vistas.insert(a.empresa_id)).collect())
}

/// Cria as tarefas das regras ligadas, para hoje ou o próximo dia útil. Devolve os números delas.
pub fn aplicar(c: &Connection, r: &Regras, hoje: NaiveDate) -> Result<Vec<i64>> {
    let dia = fila::dia_util(hoje).to_string();
    let mut criadas = vec![];
    for q in ORDEM.into_iter().filter(|q| r.uma(*q).ligada) {
        for a in alvos(c, r, q)? {
            let em = agora();
            c.execute(
                "INSERT INTO tarefas (empresa_id, titulo, dia, criada_em, por_regra) VALUES (?1, ?2, ?3, ?4, 1)",
                params![a.empresa_id, r.uma(q).tarefa, dia, em],
            )?;
            criadas.push(c.last_insert_rowid());
            c.execute("UPDATE negocios SET regra_em = ?2 WHERE empresa_id = ?1 AND situacao = 'aberto'", params![a.empresa_id, em])?;
        }
    }
    Ok(criadas)
}

/// A pessoa desfez logo depois de ligar: as tarefas somem, e a regra pode criar de novo se for ligada outra vez.
pub fn desfazer(c: &Connection, tarefas: &[i64]) -> Result<()> {
    for id in tarefas {
        let empresa: Option<i64> = c
            .query_row("DELETE FROM tarefas WHERE id = ?1 AND por_regra = 1 AND concluida_em IS NULL RETURNING empresa_id", [id], |l| l.get(0))
            .optional()?;
        c.execute("UPDATE negocios SET regra_em = NULL WHERE empresa_id = ?1 AND situacao = 'aberto'", [empresa])?;
    }
    Ok(())
}

/// As empresas que receberiam uma tarefa agora, em cada regra.
#[derive(Debug, Serialize)]
pub struct Agora {
    pub parado: Vec<String>,
    pub proposta: Vec<String>,
    pub reuniao: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Painel {
    pub regras: Regras,
    pub agora: Agora,
    /// O funil tem uma etapa de proposta.
    pub tem_proposta: bool,
    /// As tarefas criadas por esta mudança.
    pub criadas: Vec<i64>,
}

pub fn painel(c: &Connection, regras: Regras, criadas: Vec<i64>) -> Result<Painel> {
    let nomes = |q| -> Result<Vec<String>> { Ok(alvos(c, &regras, q)?.into_iter().map(|a| a.empresa).collect()) };
    let agora = Agora { parado: nomes(Qual::Parado)?, proposta: nomes(Qual::Proposta)?, reuniao: nomes(Qual::Reuniao)? };
    Ok(Painel { agora, tem_proposta: !etapas_de_proposta(c)?.is_empty(), criadas, regras })
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::tarefas;
    use super::*;

    const QUARTA: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
    const SABADO: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();

    fn ha(dias: i64) -> String {
        (chrono::Utc::now() - chrono::TimeDelta::days(dias) - chrono::TimeDelta::minutes(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    }

    /// Um negócio aberto na etapa dada, com um registro feito há tantos dias.
    fn negocio(b: &Banco, nome: &str, etapa: i64, tipo: &str, dias: i64) -> i64 {
        let e = empresa(b, nome);
        let c = b.conexao();
        c.execute("INSERT INTO negocios (empresa_id, etapa_id, criado_em, etapa_desde) VALUES (?1, ?2, ?3, ?3)", params![e, etapa, ha(dias)]).unwrap();
        c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, ?2, 'x', ?3)", params![e, tipo, ha(dias)]).unwrap();
        e
    }

    fn ligadas() -> Regras {
        let mut r = Regras::default();
        (r.parado.ligada, r.proposta.ligada, r.reuniao.ligada) = (true, true, true);
        r
    }

    fn titulos(c: &Connection, e: i64) -> Vec<String> {
        tarefas::pendentes_da_empresa(c, e).unwrap().into_iter().map(|t| t.titulo).collect()
    }

    #[test]
    fn desligadas_nao_criam_e_cada_empresa_recebe_uma_so() {
        let (_d, b) = banco();
        let c = b.conexao();
        let parado = negocio(&b, "Parado", 3, "ligacao", 8);
        let recente = negocio(&b, "Recente", 3, "ligacao", 6);
        let proposta = negocio(&b, "Proposta", 5, "email", 4);
        let reuniao = negocio(&b, "Reunião", 4, "reuniao", 1);
        let frio = negocio(&b, "Sem contato", 1, "nota", 30);
        assert!(aplicar(c, &Regras::default(), QUARTA).unwrap().is_empty());

        let p = painel(c, Regras::default(), vec![]).unwrap();
        assert_eq!((p.agora.parado, p.agora.proposta, p.agora.reuniao), (vec!["Parado".to_owned()], vec!["Proposta".to_owned()], vec!["Reunião".to_owned()]));

        assert_eq!(aplicar(c, &ligadas(), QUARTA).unwrap().len(), 3);
        assert!(aplicar(c, &ligadas(), QUARTA).unwrap().is_empty(), "não repete");
        assert_eq!(titulos(c, parado), ["Retomar o contato"]);
        assert_eq!(titulos(c, proposta), ["Perguntar se ficou dúvida"]);
        assert_eq!(titulos(c, reuniao), ["Mandar a proposta"]);
        assert!(titulos(c, recente).is_empty() && titulos(c, frio).is_empty());
        let t = &tarefas::pendentes_da_empresa(c, parado).unwrap()[0];
        assert_eq!((t.dia.as_str(), t.por_regra), ("2026-12-23", true));
        assert_eq!(negocios::da_empresa(c, parado).unwrap()[0].tarefa_da_regra.as_deref(), Some("Retomar o contato"));
    }

    #[test]
    fn a_apagada_so_volta_depois_de_algo_acontecer_e_a_concluida_conta_como_movimento() {
        let (_d, b) = banco();
        let c = b.conexao();
        let r = ligadas();
        let e = negocio(&b, "Parado", 3, "ligacao", 20);
        let criar = || aplicar(c, &r, QUARTA).unwrap();
        let id = criar()[0];
        tarefas::apagar(c, id).unwrap();
        assert!(criar().is_empty(), "a pessoa não quis");

        // Uma ligação depois disso, e o negócio parou de novo.
        c.execute("UPDATE negocios SET regra_em = ?2 WHERE empresa_id = ?1", params![e, ha(15)]).unwrap();
        c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, 'ligacao', 'x', ?2)", params![e, ha(9)]).unwrap();
        let id = criar()[0];
        tarefas::concluir(c, id, true).unwrap();
        assert!(criar().is_empty(), "acabou de concluir");
        c.execute("UPDATE negocios SET regra_em = ?2 WHERE empresa_id = ?1", params![e, ha(9)]).unwrap();
        c.execute("UPDATE tarefas SET concluida_em = ?1", [ha(8)]).unwrap();
        assert_eq!(criar().len(), 1, "parou outra vez");
    }

    #[test]
    fn nao_cria_para_quem_espera_resposta_tem_tarefa_pediu_para_parar_ou_fechou() {
        let (_d, b) = banco();
        let c = b.conexao();
        negocio(&b, "Espera você", 3, "mensagemRecebida", 10);
        let com = negocio(&b, "Com tarefa", 3, "ligacao", 10);
        tarefas::salvar(c, None, Some(com), "Ligar", "2099-01-01", None).unwrap();
        let parou = negocio(&b, "Parou", 3, "ligacao", 10);
        c.execute("UPDATE empresas SET bloqueada_em = 'x' WHERE id = ?1", [parou]).unwrap();
        let fechou = negocio(&b, "Fechou", 3, "ligacao", 10);
        c.execute("UPDATE negocios SET situacao = 'ganho', fechado_em = ?2 WHERE empresa_id = ?1", params![fechou, ha(9)]).unwrap();
        assert!(aplicar(c, &ligadas(), QUARTA).unwrap().is_empty());
    }

    #[test]
    fn sem_a_regra_da_proposta_a_geral_cuida_dela_e_reuniao_antiga_nao_conta() {
        let (_d, b) = banco();
        let c = b.conexao();
        let proposta = negocio(&b, "Proposta", 5, "email", 8);
        let antiga = negocio(&b, "Antiga", 4, "reuniao", 30);
        let mut r = ligadas();
        r.proposta.ligada = false;
        aplicar(c, &r, SABADO).unwrap();
        assert_eq!((titulos(c, proposta), titulos(c, antiga)), (vec!["Retomar o contato".to_owned()], vec!["Retomar o contato".to_owned()]));
        assert_eq!(tarefas::pendentes_da_empresa(c, antiga).unwrap()[0].dia, "2026-12-28", "sábado passa para segunda");
        c.execute("UPDATE etapas SET nome = 'Orçamento' WHERE id = 5", []).unwrap();
        assert!(!painel(c, r, vec![]).unwrap().tem_proposta);
    }

    #[test]
    fn desfazer_tira_so_as_que_a_regra_criou_e_deixa_ligar_de_novo() {
        let (_d, b) = banco();
        let c = b.conexao();
        let e = negocio(&b, "Parado", 3, "ligacao", 8);
        let ids = aplicar(c, &ligadas(), QUARTA).unwrap();
        tarefas::salvar(c, None, None, "Minha", "2099-01-01", None).unwrap();
        let minha = c.last_insert_rowid();
        desfazer(c, &[ids[0], minha, 999]).unwrap();
        assert!(titulos(c, e).is_empty());
        assert_eq!(c.query_row("SELECT count(*) FROM tarefas", [], |l| l.get::<_, i64>(0)).unwrap(), 1);
        assert_eq!(aplicar(c, &ligadas(), QUARTA).unwrap().len(), 1);
    }

    #[test]
    fn guarda_so_o_que_vale() {
        let (_d, b) = banco();
        assert_eq!(Regras::ler(&b).unwrap(), Regras::default());
        let mut r = ligadas();
        r.parado.dias = 0;
        assert!(r.clone().gravar(&b).is_err());
        r.parado.dias = 15;
        r.reuniao.tarefa = "  ".into();
        assert!(r.clone().gravar(&b).is_err());
        r.reuniao.tarefa = " Agradecer ".into();
        assert_eq!(r.gravar(&b).unwrap().reuniao.tarefa, "Agradecer");
        assert_eq!(Regras::ler(&b).unwrap().parado.dias, 15);
    }
}
