//! Pergunta ao GitHub, uma vez por dia, se saiu versão nova. O app só avisa: quem baixa e instala é a pessoa.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Ponte, em_segundo_plano};
use crate::busca::Novidade;
use crate::fontes::Rede;
use crate::preferencias::Preferencias;

const CONSULTA: &str = "https://api.github.com/repos/LuisHSJ/sondar/releases/latest";
/// Fixa: o endereço que vem na resposta não é aberto.
pub(super) const PAGINA: &str = "https://github.com/LuisHSJ/sondar/releases/latest";
const CHAVE: &str = "versaoVista";
const ATUAL: &str = env!("CARGO_PKG_VERSION");

/// Deixa o app terminar de abrir.
const PRIMEIRA: Duration = Duration::from_secs(20);
/// Sem internet, tenta de novo. Com a resposta do dia já guardada, esta conferência não sai do computador.
const DE_NOVO: Duration = Duration::from_secs(60 * 60);
const UM_DIA: i64 = 24 * 60 * 60;

/// A última que o GitHub informou.
#[derive(Serialize, Deserialize)]
struct Vista {
    numero: String,
    em: i64,
}

pub(super) struct Versao {
    conferir_em: Instant,
}

impl Default for Versao {
    fn default() -> Self {
        Self { conferir_em: Instant::now() + PRIMEIRA }
    }
}

impl Versao {
    pub(super) fn conferir_ja(&mut self) {
        self.conferir_em = Instant::now();
    }
}

impl Ponte {
    /// `agora` em segundos desde 1970.
    pub(super) fn conferir_versao(&mut self, agora: i64) -> Result<()> {
        if Instant::now() < self.versao.conferir_em {
            return Ok(());
        }
        self.versao.conferir_em = Instant::now() + DE_NOVO;
        let vista = self.banco.ler_configuracao::<Vista>(CHAVE)?;
        // Um relógio que voltou no tempo não segura a conferência.
        if !Preferencias::ler(&self.banco)?.avisar_versao || vista.is_some_and(|v| (0..UM_DIA).contains(&(agora - v.em))) {
            return Ok(());
        }
        let (rede, enviar) = (self.rede.clone(), self.enviar.clone());
        em_segundo_plano("versao", move || enviar(Novidade::Versao { resultado: consultar(&*rede).map_err(|e| format!("{e:#}")) }))
    }

    /// Devolve o evento para a janela.
    pub(super) fn chegou_versao(&mut self, resultado: Result<String, String>, agora: i64) -> Option<String> {
        let guardar = |numero| {
            self.banco.gravar_configuracao(CHAVE, &Vista { numero, em: agora })?;
            self.versao_nova()
        };
        match resultado.map_err(anyhow::Error::msg).and_then(guardar) {
            Ok(nova) => Some(json!({ "evento": "versao", "nova": nova }).to_string()),
            Err(erro) => {
                tracing::info!(erro = %format!("{erro:#}"), "não deu para saber se há versão nova");
                None
            }
        }
    }

    /// O número da versão mais nova que esta, se a pessoa quer saber.
    pub(super) fn versao_nova(&self) -> Result<Option<String>> {
        if !Preferencias::ler(&self.banco)?.avisar_versao {
            return Ok(None);
        }
        let vista = self.banco.ler_configuracao::<Vista>(CHAVE)?;
        Ok(vista.map(|v| v.numero).filter(|n| partes(n) > partes(ATUAL)))
    }
}

fn consultar(rede: &dyn Rede) -> Result<String> {
    let r = rede.pegar(CONSULTA, Duration::from_secs(20))?;
    ensure!(r.status == 200, "o GitHub respondeu com o erro {}", r.status);
    let corpo: Value = serde_json::from_slice(&r.corpo).context("a resposta do GitHub não foi entendida")?;
    let [a, b, c] = corpo["tag_name"].as_str().and_then(partes).context("a resposta do GitHub não tem o número da versão")?;
    Ok(format!("{a}.{b}.{c}"))
}

/// "v0.21.3" ou "0.21.3".
fn partes(numero: &str) -> Option<[u32; 3]> {
    let partes: Vec<u32> = numero.strip_prefix('v').unwrap_or(numero).split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    partes.try_into().ok()
}

#[cfg(test)]
mod testes {
    use std::sync::{Arc, mpsc};

    use super::super::testes::{certo, ponte};
    use super::*;
    use crate::fontes::{Falha, apoio};

    fn github(status: u16, corpo: &'static str) -> Arc<dyn Rede> {
        Arc::new(apoio::RedeFalsa::nova(move |e, _| if e == CONSULTA { Ok(apoio::resposta(status, e, corpo)) } else { Err(Falha::NaoExiste) }))
    }

    /// Confere na hora. Nada, se o app não chegou a perguntar.
    fn conferir(p: &mut Ponte, agora: i64) -> Option<Option<String>> {
        let (envia, recebe) = mpsc::channel();
        p.enviar = Arc::new(move |n| { let _ = envia.send(n); });
        p.versao.conferir_ja();
        p.conferir_versao(agora).unwrap();
        // Sem esta cópia do canal, a espera termina assim que a thread acaba.
        p.enviar = Arc::new(|_| {});
        match recebe.recv() {
            Ok(Novidade::Versao { resultado }) => Some(p.chegou_versao(resultado, agora)),
            _ => None,
        }
    }

    #[test]
    fn avisa_da_versao_nova_e_pergunta_uma_vez_por_dia() {
        let (_d, mut p) = ponte();
        p.rede = github(200, r#"{ "tag_name": "v999.0.1", "html_url": "https://exemplo.com" }"#);
        assert_eq!(conferir(&mut p, 1_000).unwrap().unwrap(), r#"{"evento":"versao","nova":"999.0.1"}"#);
        assert_eq!(certo(&mut p, "app.estado", json!({}))["versaoNova"], "999.0.1");
        assert!(conferir(&mut p, 1_000 + UM_DIA - 1).is_none());
        assert!(conferir(&mut p, 1_000 + UM_DIA).is_some());
        assert!(conferir(&mut p, 500).is_some(), "o relógio voltou");

        // Desligado, não pergunta nem avisa do que já sabia.
        certo(&mut p, "preferencias.salvar", json!({ "avisarVersao": false }));
        assert_eq!(certo(&mut p, "app.estado", json!({}))["versaoNova"], Value::Null);
        assert!(conferir(&mut p, 1_000 + 9 * UM_DIA).is_none());
    }

    #[test]
    fn a_mesma_versao_e_a_falha_nao_viram_aviso() {
        let (_d, mut p) = ponte();
        for (status, corpo) in [(404, "{}"), (200, "oi"), (200, r#"{ "tag_name": "v1.2" }"#), (200, r#"{ "tag_name": "v9.9.9-teste" }"#)] {
            p.rede = github(status, corpo);
            assert_eq!(conferir(&mut p, 1_000), Some(None), "{corpo}");
        }
        // A falha não conta como a pergunta do dia.
        p.rede = github(200, r#"{ "tag_name": "v0.0.1" }"#);
        assert_eq!(conferir(&mut p, 1_001).unwrap().unwrap(), r#"{"evento":"versao","nova":null}"#);
        assert!(partes("0.10.0") > partes("0.9.9") && partes(ATUAL).is_some());
    }

    #[test]
    fn nao_pergunta_assim_que_abre() {
        let (_d, mut p) = ponte();
        p.enviar = Arc::new(|_| panic!("perguntou cedo demais"));
        p.conferir_versao(1_000).unwrap();
        assert!(p.versao.conferir_em > Instant::now());
    }
}
