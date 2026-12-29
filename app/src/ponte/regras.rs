//! Confere as regras do funil de tempo em tempo, com o app aberto na janela ou na bandeja.

use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::NaiveDate;

use super::{Ponte, Saida, evento_mudou};
use crate::crm::regras::{self, Painel, Regras};

/// As regras contam em dias: de dez em dez minutos basta.
const CONFERIR: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(super) struct Vigia {
    vista_em: Option<Instant>,
    ligada: bool,
}

impl Vigia {
    pub(super) fn acordar_em(&self) -> Option<Duration> {
        self.ligada.then(|| self.vista_em.map_or(Duration::ZERO, |v| CONFERIR.saturating_sub(v.elapsed())))
    }
}

impl Ponte {
    pub(super) fn conferir_regras(&mut self, hoje: NaiveDate) -> Result<()> {
        if self.regras.vista_em.is_some_and(|v| v.elapsed() < CONFERIR) {
            return Ok(());
        }
        self.regras.vista_em = Some(Instant::now());
        let r = Regras::ler(&self.banco)?;
        self.regras.ligada = r.alguma();
        if self.regras.ligada && !self.banco.escrever(|c| regras::aplicar(c, &r, hoje))?.is_empty() {
            self.saidas.push(Saida::Json(evento_mudou()));
        }
        Ok(())
    }

    /// `desfazer`: tarefas que a mudança anterior criou e a pessoa não quis.
    pub(super) fn salvar_regras(&mut self, novas: Regras, desfazer: &[i64], hoje: NaiveDate) -> Result<Painel> {
        self.banco.escrever(|c| regras::desfazer(c, desfazer))?;
        let r = novas.gravar(&self.banco)?;
        self.regras = Vigia { vista_em: Some(Instant::now()), ligada: r.alguma() };
        let criadas = self.banco.escrever(|c| regras::aplicar(c, &r, hoje))?;
        regras::painel(self.banco.conexao(), r, criadas)
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::super::testes::{certo, ponte, povoar};
    use super::*;

    #[test]
    fn a_reuniao_registrada_cria_a_tarefa_na_hora_e_o_relogio_cuida_do_resto() {
        let (_d, mut p) = ponte();
        povoar(&mut p);
        let hoje = chrono::Local::now().naive_local();
        assert!(p.tocar(hoje).is_empty());
        assert_eq!(p.regras.acordar_em(), None, "desligadas, o app não acorda por elas");

        let c = p.banco.conexao();
        c.execute_batch("INSERT INTO empresas (id, nome, nome_normal, criada_em, atualizada_em) VALUES (70, 'Bia', 'bia', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'), (71, 'Sol', 'sol', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
            INSERT INTO negocios (empresa_id, etapa_id, criado_em, etapa_desde) VALUES (70, 3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'), (71, 3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');").unwrap();
        let mut regras = certo(&mut p, "regras.abrir", json!({}))["regras"].clone();
        regras["reuniao"]["ligada"] = json!(true);
        regras["parado"]["ligada"] = json!(true);
        certo(&mut p, "regras.salvar", json!({ "regras": regras, "desfazer": [] }));
        certo(&mut p, "evento.registrar", json!({ "empresaId": 70, "tipo": "reuniao", "texto": "Gostaram" }));
        let tarefas = certo(&mut p, "empresa.abrir", json!({ "id": 70 }))["tarefas"].clone();
        assert_eq!((tarefas[0]["titulo"].as_str(), tarefas[0]["porRegra"].as_bool()), (Some("Mandar a proposta"), Some(true)));

        p.banco.conexao().execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (71, 'ligacao', 'x', '2026-01-02T00:00:00Z')", []).unwrap();
        assert!(p.tocar(hoje).is_empty(), "ainda não deu o tempo");
        p.regras.vista_em = None;
        assert_eq!(p.regras.acordar_em(), Some(Duration::ZERO));
        assert_eq!(p.tocar(hoje).len(), 1);
        assert_eq!(certo(&mut p, "empresa.abrir", json!({ "id": 71 }))["tarefas"][0]["titulo"], "Retomar o contato");
    }
}
