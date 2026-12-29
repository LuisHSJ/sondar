//! Repete, uma vez por semana, as buscas que a pessoa acompanha. As empresas novas esperam por ela: nada entra no cadastro sozinho.

use std::time::{Duration, Instant};

use anyhow::Result;

use super::Ponte;
use crate::crm::buscas;
use crate::preferencias::Preferencias;

/// Dá tempo de a pessoa começar a busca dela primeiro.
const PRIMEIRA: Duration = Duration::from_secs(2 * 60);
/// Uma busca por vez, com folga entre elas.
const DE_NOVO: Duration = Duration::from_secs(60 * 60);

pub(super) struct Acompanhar {
    conferir_em: Instant,
}

impl Default for Acompanhar {
    fn default() -> Self {
        Self { conferir_em: Instant::now() + PRIMEIRA }
    }
}

impl Ponte {
    /// Verdadeiro se uma busca começou.
    pub(super) fn repetir_buscas(&mut self) -> Result<bool> {
        if Instant::now() < self.acompanhar.conferir_em {
            return Ok(false);
        }
        self.acompanhar.conferir_em = Instant::now() + DE_NOVO;
        let c = self.banco.conexao();
        // As consultas ao Google desta hora ficam para quem está usando o app. No teste, os dados vão embora.
        if self.teste.is_some() || self.buscador.rodando().is_some() || buscas::consultas_na_hora(c)? > 0 {
            return Ok(false);
        }
        let com_maps = Preferencias::ler(&self.banco)?.buscar_no_maps;
        for id in buscas::a_repetir(c)? {
            let (ramo, cidade) = buscas::alvo(self.banco.conexao(), id)?;
            match self.buscador.iniciar(&mut self.banco, &ramo.nome, &cidade.rotulo(), com_maps) {
                Ok(_) => return Ok(true),
                // Uma que não pode mais rodar não segura as outras.
                Err(erro) => tracing::warn!(erro = %format!("{erro:#}"), id, "a busca acompanhada não começou"),
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod testes {
    use std::sync::Arc;

    use serde_json::{Value, json};

    use super::super::testes::{certo, escutar, ponte};
    use super::*;
    use crate::busca::{Buscador, Novidade};
    use crate::fontes::{Falha, apoio};

    const RECEITA: &str = include_str!("../../testes/receita.json");
    const MAPS: &str = include_str!("../../testes/maps.txt");

    /// Na primeira vez só o Google responde. Depois, a Receita também.
    fn com_internet(p: &mut Ponte, receita: bool) -> std::sync::mpsc::Receiver<Novidade> {
        let recebe = escutar(p);
        p.rede = Arc::new(apoio::RedeFalsa::nova(move |e, _| match e {
            _ if e.contains("minhareceita") && receita => Ok(apoio::resposta(200, e, RECEITA)),
            _ if e.contains("minhareceita") => Ok(apoio::resposta(200, e, r#"{"data":[]}"#)),
            _ if e.contains("maps.google") => Ok(apoio::resposta(200, e, MAPS)),
            _ => Err(Falha::NaoExiste),
        }));
        p.buscador = Buscador::novo(p.rede.clone(), p.enviar.clone());
        recebe
    }

    /// Os pedidos do teste trocam o buscador: a internet é preparada logo antes de cada busca.
    fn ate_o_fim(p: &mut Ponte, recebe: &std::sync::mpsc::Receiver<Novidade>) -> Option<String> {
        let mut dito = None;
        while p.buscador.rodando().is_some() {
            dito = p.receber(recebe.recv_timeout(Duration::from_secs(20)).unwrap());
        }
        dito
    }

    fn primeira(p: &mut Ponte, receita: bool) -> Value {
        let recebe = com_internet(p, receita);
        let id = p.buscador.iniciar(&mut p.banco, "dentista", "Goiânia, GO", true).unwrap();
        ate_o_fim(p, &recebe);
        json!(id)
    }

    /// Repete até o fim e devolve o que a janela ficou sabendo.
    fn repetida(p: &mut Ponte) -> Option<String> {
        let recebe = com_internet(p, true);
        assert!(repetir(p));
        ate_o_fim(p, &recebe)
    }

    fn envelhecer(p: &Ponte, dias: i64) {
        let em = (chrono::Utc::now() - chrono::TimeDelta::days(dias)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        p.banco.conexao().execute("UPDATE buscas SET em = ?1, maps_em = ?1", [em]).unwrap();
    }

    fn repetir(p: &mut Ponte) -> bool {
        p.acompanhar.conferir_em = Instant::now();
        p.repetir_buscas().unwrap()
    }

    fn busca(p: &mut Ponte) -> Value {
        certo(p, "achar.abrir", json!({}))["buscas"][0].clone()
    }

    fn novas(p: &mut Ponte, id: &Value) -> Vec<Value> {
        let q = json!({ "busca": id, "texto": "", "filtro": "novas", "noMapa": false, "aproximadas": false, "limite": 100 });
        certo(p, "achar.listar", q)["itens"].as_array().unwrap().clone()
    }

    #[test]
    fn repete_toda_semana_e_avisa_so_do_que_nao_tinha_aparecido() {
        let (_d, mut p) = ponte();
        let id = primeira(&mut p, false);
        envelhecer(&p, 30);
        assert!(!repetir(&mut p), "só repete a que a pessoa pediu");
        certo(&mut p, "achar.acompanhar", json!({ "id": id, "acompanhar": true }));
        let b = busca(&mut p);
        assert_eq!((&b["acompanhada"], &b["novas"]), (&json!(true), &json!(0)), "as que já estavam não são novas");

        envelhecer(&p, 6);
        assert!(!repetir(&mut p), "ainda não faz uma semana");
        envelhecer(&p, 8);
        assert_eq!(repetida(&mut p).as_deref(), Some(r#"{"evento":"mudou"}"#));
        assert!(!repetir(&mut p), "acabou de rodar");

        // Das 2 da Receita, uma já tinha vindo do Google.
        assert_eq!(busca(&mut p)["novas"], 1);
        assert_eq!(certo(&mut p, "hoje.abrir", json!({}))["empresasNovas"], 1);
        assert_eq!(p.banco.conexao().query_row("SELECT count(*) FROM empresas", [], |l| l.get::<_, i64>(0)).unwrap(), 0, "nada entra no cadastro sozinho");
        let achadas = novas(&mut p, &id);
        assert_eq!(achadas.len(), 1);

        // Vistas, saem do aviso e continuam na lista até a próxima vez.
        certo(&mut p, "achar.verNovas", json!({ "id": id }));
        assert_eq!(certo(&mut p, "hoje.abrir", json!({}))["empresasNovas"], 0);
        assert_eq!(novas(&mut p, &id).len(), 1);
        envelhecer(&p, 8);
        repetida(&mut p);
        assert_eq!(novas(&mut p, &id).len(), 0);
        assert_eq!(busca(&mut p)["total"], 3);
    }

    #[test]
    fn as_que_ninguem_viu_esperam_e_a_descartada_sai_da_conta() {
        let (_d, mut p) = ponte();
        let recebe = com_internet(&mut p, false);
        let id = json!(p.buscador.iniciar(&mut p.banco, "dentista", "Goiânia, GO", true).unwrap());
        assert!(p.atender(&json!({ "id": 1, "metodo": "achar.acompanhar", "parametros": { "id": id, "acompanhar": true } }).to_string()).0.unwrap().contains("Espere"), "no meio da primeira, tudo pareceria novo");
        ate_o_fim(&mut p, &recebe);
        certo(&mut p, "achar.acompanhar", json!({ "id": id, "acompanhar": true }));
        for _ in 0..2 {
            envelhecer(&p, 8);
            repetida(&mut p);
            assert_eq!(busca(&mut p)["novas"], 1);
        }
        let nova = novas(&mut p, &id)[0]["id"].clone();
        certo(&mut p, "achar.descartar", json!({ "ids": [nova], "descartar": true }));
        assert_eq!(certo(&mut p, "hoje.abrir", json!({}))["empresasNovas"], 0);
        certo(&mut p, "achar.descartar", json!({ "ids": [nova], "descartar": false }));
        certo(&mut p, "achar.acompanhar", json!({ "id": id, "acompanhar": false }));
        assert_eq!(busca(&mut p)["novas"], 0);
        envelhecer(&p, 30);
        assert!(!repetir(&mut p));
    }

    #[test]
    fn a_que_falhou_tenta_no_dia_seguinte_e_nao_gasta_as_consultas_da_pessoa() {
        let (_d, mut p) = ponte();
        let id = primeira(&mut p, true);
        certo(&mut p, "achar.acompanhar", json!({ "id": id, "acompanhar": true }));
        envelhecer(&p, 2);
        assert!(!repetir(&mut p));
        buscas::andar(p.banco.conexao(), id.as_i64().unwrap(), |a| a.receita.estado = buscas::Estado::Falhou).unwrap();
        // Outra busca acabou de consultar o Google.
        p.banco.conexao().execute("INSERT INTO buscas (chave, ramo, cidade, em, andamento, maps_em, maps_consultas) SELECT 'x', ramo, cidade, em, andamento, ?1, 5 FROM buscas", [crate::crm::agora()]).unwrap();
        assert!(!repetir(&mut p));
        p.banco.conexao().execute("DELETE FROM buscas WHERE chave = 'x'", []).unwrap();
        repetida(&mut p);
        assert_eq!(busca(&mut p)["novas"], 0);
    }

    #[test]
    fn nao_repete_assim_que_abre() {
        let (_d, mut p) = ponte();
        assert!(!p.repetir_buscas().unwrap());
        assert!(p.acompanhar.conferir_em > Instant::now());
    }
}
