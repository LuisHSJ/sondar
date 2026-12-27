//! As IAs pela internet, com a chave da pessoa: OpenAI, Gemini, DeepSeek e qualquer servidor que fale como o da OpenAI.
//! Cada pedido vai com o formato escrito nas regras, porque nem todas garantem o formato, e o app confere o que volta.
//! A chave só sai do computador no próprio pedido, e nunca vai para o registro nem para a tela.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::http::Uri;
use ureq::{Agent, Error};

use super::passos::{self, somar};
use super::{Abertura, Condicao, Conversa, Falha, Modelo, Motor, Ouvir, Pergunta, Resposta, Uso, Via, tokens};
use crate::segredos::Segredo;

const LIMITE: Duration = Duration::from_secs(120);
const LIMITE_CONDICAO: Duration = Duration::from_secs(15);
/// Inclui o que a IA pensa antes de escrever.
const MAXIMO_ESCRITO: u32 = 16_000;
const MAXIMO_BYTES: u64 = 8 * 1024 * 1024;
const SEM_FORMATO: &str = "a IA respondeu fora do formato combinado. Tente de novo, ou escolha um modelo melhor";

#[derive(Clone)]
pub struct PorRede {
    via: Via,
    endereco: String,
    chave: Segredo,
    /// O modelo que a pessoa escreveu. Vazio: o do app para cada tamanho.
    modelo: String,
}

impl PorRede {
    /// `endereco` só vale para o servidor que a pessoa escolheu.
    pub fn nova(via: Via, endereco: &str, chave: Segredo, modelo: &str) -> Self {
        let endereco = match via {
            Via::Openai => "https://api.openai.com/v1",
            Via::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Via::Deepseek => "https://api.deepseek.com",
            _ => endereco,
        };
        Self { via, endereco: endereco.trim_end_matches('/').to_owned(), chave, modelo: modelo.trim().to_owned() }
    }

    fn empresa(&self) -> &'static str {
        match self.via {
            Via::Openai => "a OpenAI",
            Via::Gemini => "o Google",
            Via::Deepseek => "a DeepSeek",
            _ => "o servidor da IA",
        }
    }

    fn nome(&self, m: Modelo) -> &str {
        if self.modelo.is_empty() { do_app(self.via, m) } else { &self.modelo }
    }

    fn senha(&self) -> Result<Option<String>, String> {
        match self.chave.ler() {
            None if self.via != Via::Compativel => Err("falta a chave de API. Coloque em Configurações".into()),
            senha => Ok(senha),
        }
    }

    fn uso(&self, modelo: &str, lidos: u64, relidos: u64, escritos: u64) -> Uso {
        let paga = self.via.paga();
        let [novo, de_novo, escrito] = precos(self.via, modelo);
        let relidos = relidos.min(lidos);
        let custo = (lidos - relidos) as f64 * novo + relidos as f64 * de_novo + escritos as f64 * escrito;
        Uso { modelo: modelo.to_owned(), lidos, escritos, custo: if paga { custo.ceil() as u64 } else { 0 }, cobrado: paga }
    }

    /// `simples`: sem os extras que nem todo modelo aceita.
    fn corpo(&self, p: &Pergunta, modelo: &str, simples: bool) -> Value {
        let regras = format!("{}\n\nResponda só com um objeto JSON, sem nada antes nem depois, neste formato (JSON Schema): {}", p.regras, p.formato);
        if self.via == Via::Openai {
            let mut corpo = json!({ "model": modelo, "instructions": regras, "input": p.material, "max_output_tokens": MAXIMO_ESCRITO, "store": false });
            if !simples {
                corpo["reasoning"] = json!({ "effort": "low" });
                corpo["text"] = json!({ "format": { "type": "json_schema", "name": "resposta", "schema": p.formato, "strict": true } });
            }
            return corpo;
        }
        let mut corpo = json!({ "model": modelo, "messages": [{ "role": "system", "content": regras }, { "role": "user", "content": p.material }], "stream": false });
        if self.via != Via::Compativel {
            corpo["max_tokens"] = json!(MAXIMO_ESCRITO);
        }
        if !simples {
            // A DeepSeek não aceita o formato, só "em JSON".
            corpo["response_format"] = if self.via == Via::Deepseek { json!({ "type": "json_object" }) } else {
                json!({ "type": "json_schema", "json_schema": { "name": "resposta", "schema": p.formato, "strict": true } })
            };
            match self.via {
                Via::Deepseek => corpo["thinking"] = json!({ "type": "disabled" }),
                Via::Gemini => corpo["reasoning_effort"] = json!("low"),
                _ => {}
            }
        }
        corpo
    }

    fn mandar(&self, corpo: &Value) -> Result<Value, (u16, String)> {
        let caminho = if self.via == Via::Openai { "responses" } else { "chat/completions" };
        let senha = self.senha().map_err(|e| (0, e))?;
        let mut pedido = agente(LIMITE).post(format!("{}/{caminho}", self.endereco)).header("Content-Type", "application/json");
        if let Some(s) = senha {
            pedido = pedido.header("Authorization", format!("Bearer {s}"));
        }
        let mut r = pedido.send(corpo.to_string().as_bytes()).map_err(|e| (0, self.da_rede(&e)))?;
        let codigo = r.status().as_u16();
        let texto = r.body_mut().with_config().limit(MAXIMO_BYTES).read_to_string().map_err(|e| (0, self.da_rede(&e)))?;
        let valor: Value = serde_json::from_str(&texto).unwrap_or_default();
        if codigo == 200 { Ok(valor) } else { Err((codigo, self.em_palavras(codigo, &valor))) }
    }

    fn da_rede(&self, e: &Error) -> String {
        match e {
            Error::Timeout(_) => DEMOROU.into(),
            _ if self.via == Via::Compativel => "não foi possível falar com o servidor da IA. Confira o endereço em Configurações, e se ele está ligado".into(),
            _ => format!("não foi possível falar com {}. Confira a internet e tente de novo", self.empresa()),
        }
    }

    fn em_palavras(&self, codigo: u16, valor: &Value) -> String {
        // O Gemini às vezes responde com uma lista.
        let erro = if valor.is_array() { &valor[0]["error"] } else { &valor["error"] };
        let disse = erro["message"].as_str().or_else(|| erro.as_str()).unwrap_or_default();
        let m = disse.to_lowercase();
        let empresa = self.empresa();
        if codigo == 402 || m.contains("insufficient balance") || erro["code"] == "insufficient_quota" {
            return format!("a sua conta n{empresa} está sem créditos. Coloque créditos no site e tente de novo");
        }
        match codigo {
            401 | 403 => recusada(empresa),
            400 if m.contains("api key") => recusada(empresa),
            404 => format!("{empresa} não tem esse modelo. Confira o nome em Configurações"),
            429 => format!("a sua conta n{empresa} chegou ao limite de pedidos por agora. Tente de novo em alguns minutos"),
            500..=599 => format!("{empresa} está com problemas ou com pedidos demais. Tente de novo em alguns minutos"),
            300..=399 => "o servidor da IA mandou para outro endereço. Coloque o endereço final em Configurações".into(),
            _ => format!("{empresa} recusou o pedido: {}", disse.lines().next().filter(|l| !l.is_empty()).unwrap_or("sem detalhes").chars().take(200).collect::<String>()),
        }
    }

    /// O texto que a IA escreveu e quanto gastou.
    fn ler(&self, modelo: &str, v: &Value) -> (Uso, Result<String, String>) {
        let n = |v: &Value| v.as_u64().unwrap_or(0);
        let u = &v["usage"];
        if self.via == Via::Openai {
            let uso = self.uso(modelo, n(&u["input_tokens"]), n(&u["input_tokens_details"]["cached_tokens"]), n(&u["output_tokens"]));
            if v["status"] == "incomplete" {
                return (uso, Err(CORTADA.into()));
            }
            let vazio = vec![];
            let partes = || v["output"].as_array().unwrap_or(&vazio).iter().filter(|i| i["type"] == "message").flat_map(|i| i["content"].as_array().into_iter().flatten());
            if partes().any(|p| p["type"] == "refusal") {
                return (uso, Err(RECUSOU.into()));
            }
            return (uso, Ok(partes().filter_map(|p| p["text"].as_str()).collect()));
        }
        let lidos = n(&u["prompt_tokens"]);
        // O que ela pensou também é cobrado, e nem sempre vem somado no que escreveu.
        let escritos = n(&u["completion_tokens"]).max(n(&u["total_tokens"]).saturating_sub(lidos));
        let relidos = n(&u["prompt_cache_hit_tokens"]).max(n(&u["prompt_tokens_details"]["cached_tokens"]));
        let uso = self.uso(modelo, lidos, relidos, escritos);
        let escolha = &v["choices"][0];
        match escolha["finish_reason"].as_str() {
            Some("length") => (uso, Err(CORTADA.into())),
            Some("content_filter") => (uso, Err(RECUSOU.into())),
            _ if escolha["message"]["refusal"].is_string() => (uso, Err(RECUSOU.into())),
            _ => (uso, Ok(escolha["message"]["content"].as_str().unwrap_or_default().to_owned())),
        }
    }
}

const DEMOROU: &str = "a IA demorou demais para responder. Tente de novo";
const CORTADA: &str = "a resposta da IA ficou longa demais e foi cortada. Peça algo menor";
const RECUSOU: &str = "a IA recusou este pedido. Mude o texto e tente de novo";

fn recusada(empresa: &str) -> String {
    format!("{empresa} não aceitou a chave de API. Confira em Configurações")
}

/// Sem as variáveis do Windows e sem seguir para outro endereço: a chave só vai para onde a pessoa escolheu.
fn agente(limite: Duration) -> Agent {
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(limite))
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None)
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .new_agent()
}

/// Os modelos de 27/12/2026, do mais barato ao melhor.
fn do_app(via: Via, m: Modelo) -> &'static str {
    let [barato, medio, melhor] = match via {
        Via::Openai => ["gpt-6-luna", "gpt-6.2-sol", "gpt-6.3-astra"],
        Via::Gemini => ["gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-4-carbon"],
        Via::Deepseek => ["deepseek-flash", "deepseek-flash", "deepseek-v4-pro"],
        _ => ["", "", ""],
    };
    match m {
        Modelo::Haiku => barato,
        Modelo::Sonnet => medio,
        Modelo::Opus => melhor,
    }
}

/// Em dólares por milhão de tokens: lidos, relidos e escritos. Preços de 27/12/2026, sem descontos de horário nem de estreia.
/// De um modelo que o app não conhece, o mais caro da empresa: a conta do app nunca fica abaixo da verdadeira por causa disso.
fn precos(via: Via, modelo: &str) -> [f64; 3] {
    match via {
        Via::Openai => match modelo {
            m if m.starts_with("gpt-6-luna") => [0.1, 0.01, 0.5],
            m if m.starts_with("gpt-6.1-terra") => [1.0, 0.05, 5.0],
            m if m.starts_with("gpt-6.2-sol") => [2.0, 0.1, 10.0],
            _ => [8.0, 0.4, 40.0],
        },
        Via::Gemini => match modelo {
            "gemini-3.5-flash-lite" => [0.3, 0.3, 2.5],
            "gemini-3.8-flash" | "gemini-4-hydrogen" | "gemini-helium" => [1.5, 1.5, 7.5],
            "gemini-4-neon" => [3.0, 3.0, 15.0],
            _ => [4.0, 4.0, 20.0],
        },
        Via::Deepseek if modelo == "deepseek-flash" => [0.3, 0.006, 1.2],
        Via::Deepseek => [1.32, 0.044, 3.96],
        _ => [0.0; 3],
    }
}

/// Se a chave funciona, só a empresa diz. Aqui só se vê se ela foi colada no lugar certo.
pub fn conferir_chave(via: Via, chave: &str) -> Result<&str, String> {
    let chave = chave.trim();
    let limpa = (8..=400).contains(&chave.len()) && chave.bytes().all(|b| b.is_ascii_graphic());
    if chave.starts_with("sk-ant-") {
        return Err("essa chave é da Anthropic. Para usar, escolha o Claude por chave de API".into());
    }
    match via {
        Via::Openai | Via::Deepseek if !limpa || !chave.starts_with("sk-") => Err("isso não parece uma chave de API. Ela começa com sk-".into()),
        _ if !limpa => Err("isso não parece uma chave de API. Copie de novo, inteira e sem espaços".into()),
        _ => Ok(chave),
    }
}

/// Fora deste computador, só com a conexão protegida: vão a chave e as conversas.
pub fn conferir_endereco(endereco: &str) -> Result<String, &'static str> {
    const COMO: &str = "o endereço precisa ser completo, como https://openrouter.ai/api/v1 ou http://localhost:11434/v1";
    let endereco = endereco.trim().trim_end_matches('/').trim_end_matches("/chat/completions");
    if endereco.is_empty() {
        return Ok(String::new());
    }
    let uri: Uri = endereco.parse().map_err(|_| COMO)?;
    let maquina = uri.host().ok_or(COMO)?;
    if uri.authority().is_some_and(|a| a.as_str().contains('@')) || uri.query().is_some() || endereco.len() > 300 {
        return Err(COMO);
    }
    match uri.scheme_str() {
        Some("https") => Ok(endereco.to_owned()),
        Some("http") if ["localhost", "127.0.0.1", "[::1]"].contains(&maquina) => Ok(endereco.to_owned()),
        Some("http") => Err("fora deste computador, o endereço precisa começar com https"),
        _ => Err(COMO),
    }
}

/// O objeto que veio, mesmo com um bloco de código ou um pensamento em volta.
pub(super) fn objeto(texto: &str) -> Option<Value> {
    let texto = texto.rsplit_once("</think>").map_or(texto, |(_, depois)| depois);
    let (de, ate) = (texto.find('{')?, texto.rfind('}')?);
    serde_json::from_str(texto.get(de..=ate)?).ok()
}

/// O que veio serve para o formato pedido. Só o que os formatos do app usam.
pub(super) fn serve(v: &Value, formato: &Value) -> bool {
    let certo = match formato["type"].as_str() {
        Some("object") => v.is_object(),
        Some("array") => v.is_array(),
        Some("string") => v.is_string(),
        Some("integer") => v.is_i64() || v.is_u64(),
        Some("boolean") => v.is_boolean(),
        _ => true,
    };
    let faltam = || formato["required"].as_array().is_some_and(|r| r.iter().filter_map(Value::as_str).any(|c| v.get(c).is_none()));
    let campos = || formato["properties"].as_object().is_none_or(|p| p.iter().all(|(c, f)| v.get(c).is_none_or(|v| serve(v, f))));
    let itens = || formato.get("items").is_none_or(|f| v.as_array().is_none_or(|l| l.iter().all(|v| serve(v, f))));
    certo && formato["enum"].as_array().is_none_or(|e| e.contains(v)) && !faltam() && campos() && itens()
}

impl Motor for PorRede {
    fn condicao(&self) -> Condicao {
        let compativel = self.via == Via::Compativel;
        if compativel && (self.endereco.is_empty() || self.modelo.is_empty()) {
            return Condicao::Incompleto;
        }
        if !compativel && !self.chave.existe() {
            return Condicao::SemChave;
        }
        let Ok(senha) = self.senha() else { return Condicao::ChaveRecusada };
        // Ver a lista de modelos não é cobrado.
        let mut pedido = agente(LIMITE_CONDICAO).get(format!("{}/models", self.endereco));
        if let Some(s) = senha {
            pedido = pedido.header("Authorization", format!("Bearer {s}"));
        }
        match pedido.call().map(|r| r.status().as_u16()) {
            Ok(200) => Condicao::ComChave,
            Ok(401 | 403) => Condicao::ChaveRecusada,
            // O Google responde assim a uma chave errada.
            Ok(400) if self.via == Via::Gemini => Condicao::ChaveRecusada,
            // Nem todo servidor tem a lista. Se ele respondeu, está ligado.
            Ok(404 | 405) if compativel => Condicao::ComChave,
            _ => Condicao::SemResposta,
        }
    }

    fn perguntar(&self, p: &Pergunta) -> Result<Resposta, Falha> {
        let modelo = self.nome(p.modelo);
        if self.endereco.is_empty() || modelo.is_empty() {
            return Err("falta dizer o endereço e o modelo da IA. Coloque em Configurações".to_owned().into());
        }
        let mut total = None;
        let (mut simples, mut de_novo) = (false, true);
        loop {
            let valor = match self.mandar(&self.corpo(p, modelo, simples)) {
                Ok(v) => v,
                // Talvez o modelo não aceite os extras. O formato também está nas regras.
                Err((400 | 422, _)) if !simples => {
                    simples = true;
                    continue;
                }
                Err((500..=599, _)) if de_novo => {
                    de_novo = false;
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                Err((codigo, erro)) => {
                    if codigo == 0 && erro == DEMOROU {
                        // A empresa pode cobrar um pedido que o app desistiu de esperar.
                        somar(&mut total, self.estimar(p.modelo, tokens(p.regras.chars().count() + p.material.chars().count() + p.formato.to_string().chars().count())));
                    }
                    return Err(Falha { erro, uso: total });
                }
            };
            let (uso, texto) = self.ler(modelo, &valor);
            somar(&mut total, uso.clone());
            match texto {
                Err(erro) => return Err(Falha { erro, uso: total }),
                Ok(t) => match objeto(&t).filter(|v| serve(v, &p.formato)) {
                    Some(valor) => return Ok(Resposta { valor, uso: total.unwrap_or(uso) }),
                    None if de_novo => de_novo = false,
                    None => return Err(Falha { erro: SEM_FORMATO.into(), uso: total }),
                },
            }
        }
    }

    fn estimar(&self, modelo: Modelo, lidos: u64) -> Uso {
        self.uso(self.nome(modelo), lidos, 0, 0)
    }

    fn conversar(&self, a: &Abertura, ouvir: Ouvir) -> Result<Box<dyn Conversa>, String> {
        // Confere já: sem chave, a pessoa sabe antes de esperar.
        self.senha()?;
        Ok(passos::abrir(Arc::new(self.clone()), a, ouvir))
    }
}

#[cfg(test)]
#[path = "rede_testes.rs"]
mod testes;
