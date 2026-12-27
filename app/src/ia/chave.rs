//! O Claude pela chave de API da pessoa, para quem não tem o Claude Code. Cada pedido é cobrado na conta dela na Anthropic.
//! Usa a biblioteca oficial. A chave só sai do computador no próprio pedido, e nunca vai para o registro nem para a tela.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anthropic::types::beta::messages::{
    BetaCacheControlEphemeral, BetaContentBlock, BetaContentBlockStartEventContentBlock, BetaEffortLevel, BetaFallbacksParam, BetaJsonOutputFormat, BetaMessage,
    BetaMessageParam, BetaMessageStreamEvent, BetaOutputConfig, BetaStopReason, BetaTool, BetaToolInputSchema, BetaUsage, MessageCreateParams,
};
use anthropic::types::models::ModelListParams;
use anthropic::{ApiErrorKind, CallError, Client, StreamError};
use serde_json::Value;
use tokio::sync::Notify;

use super::servidor::Usar;
use super::{Abertura, Condicao, Conversa, Fala, Falha, Modelo, Motor, Ouvir, Pergunta, Resposta, Uso, tokens};
use crate::segredos::Segredo;

const LIMITE: Duration = Duration::from_secs(90);
const LIMITE_CONDICAO: Duration = Duration::from_secs(20);
/// Sem nenhum sinal durante uma resposta.
const CALADO: Duration = Duration::from_secs(120);
/// Inclui o que a IA pensa antes de escrever.
const MAXIMO_ESCRITO: i64 = 16_000;
/// As ferramentas têm o próprio limite. Este só impede uma conversa sem fim.
const MAXIMO_VOLTAS: usize = 40;
const OUTRO_MODELO: &str = "server-side-fallback-2026-07-01";

type Cliente = Arc<dyn Fn() -> Result<Client, String> + Send + Sync>;

pub struct PorChave {
    chave: Segredo,
    cliente: Cliente,
}

impl PorChave {
    pub fn nova(chave: Segredo) -> Self {
        let guardada = chave.clone();
        let cliente = Arc::new(move || {
            let chave = guardada.ler().ok_or("falta a chave de API. Coloque em Configurações")?;
            // Sem ler variáveis do Windows: outro programa poderia mudar o servidor.
            Client::builder().api_key(chave).max_retries(1).build().map_err(|_| "a chave de API guardada não serve. Coloque de novo em Configurações".to_owned())
        });
        Self { chave, cliente }
    }
}

/// O formato das chaves da Anthropic. Se ela funciona, só a Anthropic diz.
pub fn conferir(chave: &str) -> Result<&str, &'static str> {
    let chave = chave.trim();
    let certo = chave.starts_with("sk-ant-") && (20..=300).contains(&chave.len()) && chave.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if certo { Ok(chave) } else { Err("isso não parece uma chave de API da Anthropic. Ela começa com sk-ant-") }
}

fn nome(m: Modelo) -> &'static str {
    match m {
        Modelo::Haiku => "claude-haiku-5-5",
        Modelo::Sonnet => "claude-sonnet-5-6",
        Modelo::Opus => "claude-opus-5-6",
    }
}

/// Em dólares por milhão de tokens: lidos, gravados na memória curta, relidos dela e escritos. Preços de 25/12/2026.
fn precos(modelo: &str, lidos: u64) -> [f64; 4] {
    if modelo.contains("haiku") {
        // Este cobra mais por pedidos longos.
        return if lidos > 100_000 { [0.5, 0.625, 0.05, 2.5] } else { [0.1, 0.125, 0.01, 0.5] };
    }
    if modelo.contains("sonnet") {
        return [2.0, 2.5, 0.1, 10.0];
    }
    if modelo.starts_with("claude-opus-5-") || modelo == "opus" { [4.0, 5.0, 0.2, 20.0] } else { [5.0, 6.25, 0.5, 25.0] }
}

/// Em milionésimos de dólar. `partes`: na ordem dos preços.
pub(super) fn custo(modelo: &str, partes: [u64; 4]) -> u64 {
    let custo: f64 = precos(modelo, partes[..3].iter().sum()).iter().zip(partes).map(|(preco, tokens)| preco * tokens as f64).sum();
    custo.ceil() as u64
}

fn uso(modelo: &str, u: &BetaUsage) -> Uso {
    let n = |v: Option<i64>| v.unwrap_or(0).unsigned_abs();
    let partes = [u.input_tokens.unsigned_abs(), n(u.cache_creation_input_tokens), n(u.cache_read_input_tokens), u.output_tokens.unsigned_abs()];
    let lidos = partes[..3].iter().sum();
    Uso { modelo: modelo.to_owned(), lidos, escritos: partes[3], custo: custo(modelo, partes), cobrado: true }
}

fn somar(total: &mut Uso, u: Uso) {
    total.modelo = u.modelo;
    total.lidos += u.lidos;
    total.escritos += u.escritos;
    total.custo += u.custo;
    total.cobrado = true;
}

fn pedido(modelo: Modelo, regras: &str, mensagens: Vec<BetaMessageParam>, saida: BetaOutputConfig) -> MessageCreateParams {
    let p = MessageCreateParams::new(nome(modelo), mensagens, MAXIMO_ESCRITO)
        .system(regras)
        .output_config(saida.effort(BetaEffortLevel::Low))
        .cache_control(BetaCacheControlEphemeral::new());
    // Se o modelo recusar por engano, a Anthropic tenta com outro. O Haiku não tem essa opção.
    if modelo == Modelo::Haiku { p } else { p.add_beta(OUTRO_MODELO).fallbacks(BetaFallbacksParam::Default) }
}

fn esperar<T>(futuro: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let fio = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| format!("não foi possível falar com a Anthropic: {e}"))?;
    fio.block_on(futuro)
}

impl Motor for PorChave {
    fn condicao(&self) -> Condicao {
        if !self.chave.existe() {
            return Condicao::SemChave;
        }
        // Ver a lista de modelos não é cobrado.
        let vista = (self.cliente)().map_err(|_| Condicao::ChaveRecusada).and_then(|c| {
            let ver = async { Ok(c.models().list(ModelListParams::new().limit(1)).timeout(LIMITE_CONDICAO).await.map(|_| ())) };
            esperar(ver).map_err(|_| Condicao::SemResposta)
        });
        match vista {
            Ok(Ok(())) => Condicao::ComChave,
            Ok(Err(CallError::Api(e))) if matches!(e.kind(), ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied) => Condicao::ChaveRecusada,
            Ok(Err(_)) => Condicao::SemResposta,
            Err(condicao) => condicao,
        }
    }

    fn perguntar(&self, p: &Pergunta) -> Result<Resposta, Falha> {
        let cliente = (self.cliente)()?;
        let saida = BetaOutputConfig::new().format(BetaJsonOutputFormat::new(p.formato.clone()));
        let params = pedido(p.modelo, &p.regras, vec![BetaMessageParam::user(p.material.as_str())], saida);
        // Fora do pedido: se ele falhar, o que já foi gasto continua contado.
        let mut total = Uso::default();
        let r = esperar(async {
            for vez in 0.. {
                let m = match cliente.beta().messages().create(&params).timeout(LIMITE).await {
                    Ok(m) => m,
                    Err(e) => {
                        if matches!(e, CallError::Timeout(_)) {
                            // A Anthropic pode cobrar um pedido que o app desistiu de esperar.
                            let lidos = tokens(p.regras.chars().count() + p.material.chars().count() + p.formato.to_string().chars().count());
                            somar(&mut total, Uso { modelo: nome(p.modelo).into(), lidos, escritos: 0, custo: custo(nome(p.modelo), [lidos, 0, 0, 0]), cobrado: true });
                        }
                        return Err(da_chamada(&e));
                    }
                };
                somar(&mut total, uso(&m.model.to_string(), &m.usage));
                match motivo(&m) {
                    None => {
                        let valor: Value = serde_json::from_str(&m.text()).unwrap_or_default();
                        if valor.is_object() {
                            return Ok(valor);
                        }
                    }
                    // O formato falhou: pedir de novo costuma resolver.
                    Some(SEM_FORMATO) if vez == 0 => continue,
                    Some(erro) => return Err(erro.into()),
                }
                break;
            }
            Err(SEM_FORMATO.into())
        });
        match r {
            Ok(valor) => Ok(Resposta { valor, uso: total }),
            Err(erro) => Err(Falha { erro, uso: total.cobrado.then_some(total) }),
        }
    }

    fn conversar(&self, a: &Abertura, ouvir: Ouvir) -> Result<Box<dyn Conversa>, String> {
        // Confere já: sem chave, a pessoa sabe antes de esperar.
        (self.cliente)()?;
        let ferramentas = a.ferramentas.iter().map(|f| {
            let campos = BetaToolInputSchema::try_from(f["inputSchema"].clone()).map_err(|e| e.to_string())?;
            Ok(BetaTool::new(f["name"].as_str().unwrap_or_default(), campos).description(f["description"].as_str().unwrap_or_default()))
        });
        Ok(Box::new(Sessao(Arc::new(Dentro {
            cliente: Arc::clone(&self.cliente),
            modelo: a.modelo,
            regras: a.regras.clone(),
            ferramentas: ferramentas.collect::<Result<_, String>>()?,
            usar: Arc::clone(&a.usar),
            ouvir,
            mensagens: Mutex::default(),
            fechada: AtomicBool::new(false),
            parar: Notify::new(),
        }))))
    }
}

const SEM_FORMATO: &str = "a IA respondeu fora do formato combinado. Tente de novo";

/// Por que a resposta não vale. `None` se terminou bem.
fn motivo(m: &BetaMessage) -> Option<&'static str> {
    match &m.stop_reason {
        Some(BetaStopReason::EndTurn | BetaStopReason::StopSequence | BetaStopReason::ToolUse) => None,
        Some(BetaStopReason::MaxTokens) => Some("a resposta da IA ficou longa demais e foi cortada. Peça algo menor"),
        Some(BetaStopReason::Refusal) => Some("o Claude recusou este pedido. Mude o texto e tente de novo"),
        Some(r) if serde_json::to_value(r).is_ok_and(|v| v == "schema_enforcement_failed") => Some(SEM_FORMATO),
        _ => Some("a resposta da IA parou no meio. Tente de novo"),
    }
}

struct Sessao(Arc<Dentro>);

struct Dentro {
    cliente: Cliente,
    modelo: Modelo,
    regras: String,
    ferramentas: Vec<BetaTool>,
    usar: Usar,
    ouvir: Ouvir,
    /// Só cresce: a Anthropic recusa uma conversa com o passado mudado.
    mensagens: Mutex<Vec<BetaMessageParam>>,
    fechada: AtomicBool,
    parar: Notify,
}

impl Conversa for Sessao {
    fn dizer(&mut self, texto: &str) -> Result<(), String> {
        let dentro = Arc::clone(&self.0);
        dentro.trancar().push(BetaMessageParam::user(texto));
        let abriu = std::thread::Builder::new().name("ia-conversa".into()).spawn(move || {
            let gasto = Mutex::new(Uso::default());
            let r = esperar(async {
                tokio::select! {
                    r = dentro.responder(&gasto) => r,
                    () = dentro.parar.notified() => Err("Você parou a resposta".into()),
                }
            });
            if r.is_err() {
                // A conversa ficou pela metade: a próxima mensagem começa outra, e o app conta o que já foi dito.
                dentro.fechada.store(true, Ordering::Relaxed);
            }
            let gasto = gasto.into_inner().unwrap_or_else(PoisonError::into_inner);
            (dentro.ouvir)(Fala::Fim { uso: gasto.cobrado.then_some(gasto), erro: r.err() });
        });
        abriu.map(|_| ()).map_err(|e| format!("não foi possível falar com a Anthropic: {e}"))
    }

    fn aberta(&self) -> bool {
        !self.0.fechada.load(Ordering::Relaxed)
    }
}

impl Drop for Sessao {
    fn drop(&mut self) {
        self.0.parar.notify_one();
    }
}

impl Dentro {
    fn trancar(&self) -> std::sync::MutexGuard<'_, Vec<BetaMessageParam>> {
        self.mensagens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn responder(&self, gasto: &Mutex<Uso>) -> Result<(), String> {
        let cliente = (self.cliente)()?;
        for _ in 0..MAXIMO_VOLTAS {
            let mut params = pedido(self.modelo, &self.regras, self.trancar().clone(), BetaOutputConfig::new());
            for f in &self.ferramentas {
                params = params.add_tool(f.clone());
            }
            let mut m = self.uma(&cliente, params, gasto).await?;
            if let Some(erro) = motivo(&m) {
                return Err(erro.into());
            }
            let resultados: Vec<_> = if m.stop_reason == Some(BetaStopReason::ToolUse) {
                m.tool_uses()
                    .map(|u| match u.parse_input::<Value>().map_err(|e| e.to_string()).and_then(|a| (self.usar)(&u.name, a)) {
                        Ok(texto) => u.result(texto),
                        Err(erro) => u.error_result(erro),
                    })
                    .collect()
            } else {
                vec![]
            };
            limpar(&mut m);
            let acabou = resultados.is_empty();
            let mut mensagens = self.trancar();
            if !m.content.is_empty() {
                mensagens.push(m.into());
            }
            if acabou {
                return Ok(());
            }
            mensagens.push(BetaMessageParam::user(resultados));
        }
        Err("a IA deu voltas demais e parou. Tente de novo com um pedido menor".into())
    }

    /// Uma ida e volta. O que já foi gasto conta mesmo se ela parar no meio.
    async fn uma(&self, cliente: &Client, params: MessageCreateParams, gasto: &Mutex<Uso>) -> Result<BetaMessage, String> {
        let calada = || format!("a Anthropic ficou {} segundos sem responder. Tente de novo", CALADO.as_secs());
        let antes = gasto.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let por_agora = |u: Uso| {
            let mut total = antes.clone();
            somar(&mut total, u);
            *gasto.lock().unwrap_or_else(PoisonError::into_inner) = total;
        };
        let abrir = async { cliente.beta().messages().create_stream(params).accumulate().await };
        let mut fluxo = tokio::time::timeout(CALADO, abrir).await.map_err(|_| calada())?.map_err(|e| da_chamada(&e))?;
        // O começo diz quanto foi lido, e só o fim diz quanto foi escrito. No meio, fica a conta pelas letras.
        let (mut comeco, mut letras) = (Uso::default(), 0);
        while let Some(evento) = tokio::time::timeout(CALADO, fluxo.try_next()).await.map_err(|_| calada())?.map_err(|e| do_fluxo(&e))? {
            match &evento {
                BetaMessageStreamEvent::MessageStart(e) => {
                    comeco = uso(&e.message.model.to_string(), &e.message.usage);
                    por_agora(comeco.clone());
                }
                BetaMessageStreamEvent::ContentBlockStart(e) => match &e.content_block {
                    BetaContentBlockStartEventContentBlock::Text(_) => (self.ouvir)(Fala::Bloco),
                    BetaContentBlockStartEventContentBlock::ToolUse(u) => (self.ouvir)(Fala::Usou(u.name.clone())),
                    _ => {}
                },
                _ => {
                    if let Some(t) = evento.text_delta() {
                        letras += t.chars().count();
                        let escritos = tokens(letras).max(comeco.escritos);
                        let a_mais = custo(&comeco.modelo, [0, 0, 0, escritos - comeco.escritos]);
                        por_agora(Uso { escritos, custo: comeco.custo + a_mais, ..comeco.clone() });
                        (self.ouvir)(Fala::Texto(t.to_owned()));
                    }
                }
            }
        }
        let m = fluxo.final_message().await.map_err(|e| do_fluxo(&e))?;
        por_agora(uso(&m.model.to_string(), &m.usage));
        Ok(m)
    }
}

/// Tira o que a Anthropic não aceita de volta: textos vazios e, se outro modelo assumiu, o que o primeiro pensou e pediu.
fn limpar(m: &mut BetaMessage) {
    let troca = m.content.iter().rposition(|b| matches!(b, BetaContentBlock::Fallback(_))).unwrap_or(0);
    let mut i = 0;
    m.content.retain(|b| {
        i += 1;
        match b {
            BetaContentBlock::Text(t) => !t.text.is_empty(),
            BetaContentBlock::Thinking(_) | BetaContentBlock::RedactedThinking(_) | BetaContentBlock::ToolUse(_) => i > troca,
            _ => true,
        }
    });
}

fn da_chamada(e: &CallError) -> String {
    match e {
        CallError::Api(e) => em_palavras(e.kind(), e.message().unwrap_or_default()),
        CallError::Timeout(_) => "a Anthropic demorou demais para responder. Tente de novo".into(),
        CallError::Connection(_) => SEM_INTERNET.into(),
        _ => "a Anthropic respondeu algo que o app não entendeu. Tente de novo".into(),
    }
}

fn do_fluxo(e: &StreamError) -> String {
    match e {
        StreamError::Event(e) => em_palavras(e.kind(), e.message().unwrap_or_default()),
        StreamError::Timeout(_) => "a Anthropic demorou demais para responder. Tente de novo".into(),
        StreamError::Connection(_) => SEM_INTERNET.into(),
        _ => "a Anthropic respondeu algo que o app não entendeu. Tente de novo".into(),
    }
}

const SEM_INTERNET: &str = "não foi possível falar com a Anthropic. Confira a internet e tente de novo";

fn em_palavras(tipo: ApiErrorKind, disse: &str) -> String {
    let m = disse.to_lowercase();
    if tipo == ApiErrorKind::PaymentRequired || m.contains("credit balance") {
        return "a sua conta na Anthropic está sem créditos. Compre em platform.claude.com, em Billing, e tente de novo".into();
    }
    match tipo {
        ApiErrorKind::Authentication | ApiErrorKind::PermissionDenied => "a Anthropic não aceitou a chave de API. Confira em Configurações".into(),
        ApiErrorKind::RateLimit => "a sua conta na Anthropic chegou ao limite de pedidos por agora. Tente de novo em alguns minutos".into(),
        ApiErrorKind::Overloaded | ApiErrorKind::ServiceUnavailable | ApiErrorKind::InternalServerError => {
            "o Claude está sobrecarregado. Tente de novo em alguns minutos".into()
        }
        _ => format!("a Anthropic recusou o pedido: {}", disse.lines().next().filter(|l| !l.is_empty()).unwrap_or("sem detalhes").chars().take(200).collect::<String>()),
    }
}

#[cfg(test)]
mod testes {
    use std::sync::mpsc;

    use anthropic::transport::mock::MockHttpClient;
    use serde_json::json;

    use super::*;

    fn motor(m: &MockHttpClient) -> PorChave {
        let (m, chave) = (m.clone(), Segredo::em(std::env::temp_dir().join("nao-existe-chave-do-crm")));
        PorChave { chave, cliente: Arc::new(move || Ok(m.client())) }
    }

    fn resposta(modelo: &str, parou: &str, conteudo: Value) -> Value {
        json!({ "id": "msg_1", "type": "message", "role": "assistant", "model": modelo, "content": conteudo, "stop_reason": parou, "stop_sequence": null,
            "container": null, "context_management": null, "stop_details": null,
            "usage": { "input_tokens": 1000, "output_tokens": 100, "cache_creation_input_tokens": 200, "cache_read_input_tokens": 4000 } })
    }

    fn pergunta(modelo: Modelo) -> Pergunta {
        Pergunta { modelo, regras: "Regras".into(), material: "Material".into(), formato: json!({ "type": "object" }) }
    }

    #[test]
    fn a_pergunta_volta_no_formato_com_o_preco() {
        let m = MockHttpClient::new();
        m.push_json(200, resposta("claude-haiku-5-5", "end_turn", json!([{ "type": "text", "text": "{\"a\":1}", "citations": null }])));
        let r = motor(&m).perguntar(&pergunta(Modelo::Haiku)).unwrap();
        // 1000 x 0,10 + 200 x 0,125 + 4000 x 0,01 + 100 x 0,50, em milionésimos de dólar.
        assert_eq!(r, Resposta { valor: json!({ "a": 1 }), uso: Uso { modelo: "claude-haiku-5-5".into(), lidos: 5200, escritos: 100, custo: 215, cobrado: true } });
        let enviado = m.last_request().json();
        assert_eq!((&enviado["model"], &enviado["system"], &enviado["output_config"]["effort"]), (&json!("claude-haiku-5-5"), &json!("Regras"), &json!("low")));
        assert_eq!(enviado["output_config"]["format"]["type"], "json_schema");
        assert!(enviado.get("fallbacks").is_none());

        m.push_json(200, resposta("claude-opus-5-6", "refusal", json!([])));
        let f = motor(&m).perguntar(&pergunta(Modelo::Opus)).unwrap_err();
        assert!(f.erro.contains("recusou") && f.uso.is_some_and(|u| u.lidos == 5200 && u.cobrado), "a recusa também é cobrada");
        assert_eq!(m.last_request().json()["fallbacks"], "default");
    }

    #[test]
    fn formato_quebrado_pede_de_novo_uma_vez() {
        let m = MockHttpClient::new();
        m.push_json(200, resposta("claude-sonnet-5-6", "schema_enforcement_failed", json!([])));
        m.push_json(200, resposta("claude-sonnet-5-6", "end_turn", json!([{ "type": "text", "text": "{}", "citations": null }])));
        assert_eq!(motor(&m).perguntar(&pergunta(Modelo::Sonnet)).unwrap().uso.escritos, 200);
        for _ in 0..2 {
            m.push_json(200, resposta("claude-sonnet-5-6", "schema_enforcement_failed", json!([])));
        }
        assert!(motor(&m).perguntar(&pergunta(Modelo::Sonnet)).unwrap_err().erro.contains("formato"));
        assert_eq!(m.requests().len(), 4);
    }

    #[test]
    fn a_falha_diz_o_que_fazer() {
        let erro = |codigo: u16, tipo: &str, disse: &str| {
            let m = MockHttpClient::new();
            for _ in 0..5 {
                m.push_json(codigo, json!({ "type": "error", "error": { "type": tipo, "message": disse } }));
            }
            motor(&m).perguntar(&pergunta(Modelo::Haiku)).unwrap_err().erro
        };
        assert!(erro(401, "authentication_error", "invalid x-api-key").contains("não aceitou a chave"));
        assert!(erro(400, "invalid_request_error", "Your credit balance is too low").contains("sem créditos"));
        assert!(erro(429, "rate_limit_error", "x").contains("limite de pedidos"));
        assert!(erro(529, "overloaded_error", "x").contains("sobrecarregado"));
        assert!(erro(400, "invalid_request_error", "campo ruim").contains("campo ruim"));
        assert_eq!(motor(&MockHttpClient::new()).condicao(), Condicao::SemChave);
    }

    fn fluxo(m: &MockHttpClient, parou: &str, blocos: &[(Value, Value)]) {
        let mut inicio = resposta("claude-haiku-5-5", parou, json!([]));
        inicio["stop_reason"] = Value::Null;
        inicio["usage"]["output_tokens"] = json!(1);
        let mut eventos = vec![("message_start", json!({ "type": "message_start", "message": inicio }))];
        for (i, (comeco, pedaco)) in blocos.iter().enumerate() {
            eventos.push(("content_block_start", json!({ "type": "content_block_start", "index": i, "content_block": comeco })));
            eventos.push(("content_block_delta", json!({ "type": "content_block_delta", "index": i, "delta": pedaco })));
            eventos.push(("content_block_stop", json!({ "type": "content_block_stop", "index": i })));
        }
        eventos.push(("message_delta", json!({ "type": "message_delta", "context_management": null, "delta": { "stop_reason": parou, "stop_sequence": null, "container": null, "stop_details": null },
            "usage": { "input_tokens": 1000, "output_tokens": 100, "cache_creation_input_tokens": 200, "cache_read_input_tokens": 4000, "server_tool_use": null, "iterations": null } })));
        eventos.push(("message_stop", json!({ "type": "message_stop" })));
        m.push_events(eventos);
    }

    #[test]
    fn a_conversa_usa_as_ferramentas_e_guarda_o_que_foi_dito() {
        let m = MockHttpClient::new();
        let texto = |t: &str| (json!({ "type": "text", "text": "", "citations": null }), json!({ "type": "text_delta", "text": t }));
        let pensou = (json!({ "type": "thinking", "thinking": "", "signature": "" }), json!({ "type": "signature_delta", "signature": "abc" }));
        let usa = (json!({ "type": "tool_use", "id": "toolu_1", "name": "ver_hoje", "input": {} }), json!({ "type": "input_json_delta", "partial_json": "{\"dias\":7}" }));
        fluxo(&m, "tool_use", &[pensou, usa]);
        fluxo(&m, "end_turn", &[texto("Há 2 tarefas.")]);
        fluxo(&m, "end_turn", &[texto("De nada.")]);

        let (envia, recebe) = mpsc::channel();
        let abertura = Abertura {
            modelo: Modelo::Haiku, regras: "Regras".into(), url: String::new(), senha: String::new(),
            ferramentas: vec![json!({ "name": "ver_hoje", "description": "O dia", "inputSchema": { "type": "object", "properties": {} } })],
            usar: Arc::new(|nome, a| Ok(format!("{nome} {a}"))),
        };
        let mut c = motor(&m).conversar(&abertura, Arc::new(move |f| { let _ = envia.send(f); })).unwrap();
        let ate_o_fim = || {
            let mut falas = vec![];
            loop {
                let f = recebe.recv_timeout(Duration::from_secs(10)).unwrap();
                let fim = matches!(f, Fala::Fim { .. });
                falas.push(format!("{f:?}"));
                if fim { return falas; }
            }
        };
        c.dizer("O que tenho hoje?").unwrap();
        let falas = ate_o_fim();
        assert_eq!(falas[..3], [r#"Usou("ver_hoje")"#, "Bloco", r#"Texto("Há 2 tarefas.")"#]);
        assert!(falas[3].contains("custo: 430") && falas[3].contains("erro: None"), "{}", falas[3]);
        c.dizer("Obrigado").unwrap();
        assert!(ate_o_fim()[2].contains("custo: 215"));
        assert!(c.aberta());

        let ultima = m.last_request().json();
        let papeis: Vec<_> = ultima["messages"].as_array().unwrap().iter().map(|x| x["role"].as_str().unwrap().to_owned()).collect();
        assert_eq!(papeis, ["user", "assistant", "user", "assistant", "user"]);
        assert_eq!(ultima["messages"][1]["content"][0]["signature"], "abc");
        assert!(ultima["messages"][2]["content"][0].to_string().contains(r#"ver_hoje {\"dias\":7}"#), "{ultima}");
        assert_eq!(ultima["tools"][0]["name"], "ver_hoje");

        // Uma falha fecha a conversa: a próxima mensagem abre outra.
        fluxo(&m, "max_tokens", &[texto("Muito")]);
        c.dizer("Mais").unwrap();
        assert!(ate_o_fim().last().unwrap().contains("cortada"));
        assert!(!c.aberta());
    }

    #[test]
    fn largar_a_conversa_para_a_resposta() {
        let m = MockHttpClient::new();
        m.push_handler(|_, _| std::future::pending());
        let m2 = m.clone();
        let (envia, recebe) = mpsc::channel();
        let motor = PorChave { chave: Segredo::em("x".into()), cliente: Arc::new(move || {
            Ok(Client::builder().api_key("k").http_client(m2.clone()).build().unwrap())
        }) };
        let abertura = Abertura { modelo: Modelo::Haiku, regras: String::new(), url: String::new(), senha: String::new(), ferramentas: vec![], usar: Arc::new(|_, _| Ok(String::new())) };
        let mut c = motor.conversar(&abertura, Arc::new(move |f| { let _ = envia.send(f); })).unwrap();
        c.dizer("Oi").unwrap();
        drop(c);
        assert!(matches!(recebe.recv_timeout(Duration::from_secs(5)).unwrap(), Fala::Fim { uso: None, erro: Some(_) }));
    }

    #[test]
    fn so_aceita_o_que_parece_uma_chave() {
        assert_eq!(conferir("  sk-ant-api03-abcDEF_123-456 \n"), Ok("sk-ant-api03-abcDEF_123-456"));
        for ruim in ["", "sk-ant-", "sk-proj-abcdefghijklmnopq", "sk-ant-api03 com espaço no meio"] {
            assert!(conferir(ruim).is_err(), "{ruim}");
        }
    }
}
