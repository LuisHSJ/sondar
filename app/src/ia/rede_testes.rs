use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::sync::mpsc;

use super::super::Fala;
use super::*;

type Vistos = Arc<Mutex<Vec<(String, Value)>>>;

/// Um servidor de mentira, que devolve as respostas na ordem e guarda o que recebeu.
fn servidor(respostas: Vec<(u16, Value)>) -> (String, Vistos) {
    let escuta = TcpListener::bind("127.0.0.1:0").unwrap();
    let endereco = format!("http://{}", escuta.local_addr().unwrap());
    let vistos = Vistos::default();
    let guarda = Arc::clone(&vistos);
    std::thread::spawn(move || {
        for (codigo, corpo) in respostas {
            let (mut s, _) = escuta.accept().unwrap();
            let mut lido = vec![];
            let (cabeca, inicio, tamanho) = loop {
                let mut parte = [0; 4096];
                let n = s.read(&mut parte).unwrap();
                lido.extend_from_slice(&parte[..n]);
                if let Some(i) = lido.windows(4).position(|w| w == b"\r\n\r\n") {
                    let cabeca = String::from_utf8_lossy(&lido[..i]).to_lowercase();
                    let tamanho = cabeca.lines().find_map(|l| l.strip_prefix("content-length: ")).map_or(0, |t| t.parse().unwrap());
                    break (cabeca, i + 4, tamanho);
                }
            };
            while lido.len() < inicio + tamanho {
                let mut parte = [0; 4096];
                let n = s.read(&mut parte).unwrap();
                lido.extend_from_slice(&parte[..n]);
            }
            guarda.lock().unwrap().push((cabeca, serde_json::from_slice(&lido[inicio..]).unwrap_or_default()));
            let corpo = corpo.to_string();
            let _ = write!(s, "HTTP/1.1 {codigo} X\r\nContent-Type: application/json\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}", corpo.len());
        }
    });
    (endereco, vistos)
}

fn motor(via: Via, endereco: &str, pasta: &tempfile::TempDir) -> PorRede {
    let chave = Segredo::em(pasta.path().join("chave"));
    chave.guardar("sk-de-mentira").unwrap();
    PorRede { endereco: endereco.into(), ..PorRede::nova(via, "", chave, if via == Via::Compativel { "llama" } else { "" }) }
}

fn pergunta(modelo: Modelo) -> Pergunta {
    Pergunta { modelo, regras: "Regras".into(), material: "Material".into(), formato: json!({ "type": "object", "properties": { "a": { "type": "integer" } }, "required": ["a"], "additionalProperties": false }) }
}

fn conversa(texto: &str) -> Value {
    json!({ "choices": [{ "finish_reason": "stop", "message": { "content": texto } }], "usage": { "prompt_tokens": 1000, "completion_tokens": 100, "total_tokens": 1150, "prompt_cache_hit_tokens": 400 } })
}

#[test]
fn a_openai_vai_pelo_caminho_dela() {
    let pasta = tempfile::tempdir().unwrap();
    let (e, vistos) = servidor(vec![(200, json!({ "status": "completed", "output": [{ "type": "reasoning" }, { "type": "message", "content": [{ "type": "output_text", "text": "{\"a\":1}" }] }],
        "usage": { "input_tokens": 1000, "input_tokens_details": { "cached_tokens": 400 }, "output_tokens": 100 } }))]);
    let r = motor(Via::Openai, &e, &pasta).perguntar(&pergunta(Modelo::Sonnet)).unwrap();
    // 600 x 2 + 400 x 0,10 + 100 x 10, em milionésimos de dólar.
    assert_eq!((r.valor, r.uso), (json!({ "a": 1 }), Uso { modelo: "gpt-6.2-sol".into(), lidos: 1000, escritos: 100, custo: 2240, cobrado: true }));
    let v = vistos.lock().unwrap();
    assert!(v[0].0.starts_with("post /responses ") && v[0].0.contains("authorization: bearer sk-de-mentira"));
    assert_eq!((&v[0].1["store"], &v[0].1["text"]["format"]["strict"], &v[0].1["input"]), (&json!(false), &json!(true), &json!("Material")));
}

#[test]
fn as_outras_vao_pelo_caminho_comum() {
    let pasta = tempfile::tempdir().unwrap();
    let (e, vistos) = servidor(vec![(200, conversa("{\"a\":1}")), (200, conversa("```json\n{\"a\":2}\n```")), (200, conversa("<think>{hum}</think>\n{\"a\":3}"))]);
    let r = motor(Via::Deepseek, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap();
    // 600 x 0,30 + 400 x 0,006 + 150 x 1,20. O que ela pensou entra na conta.
    assert_eq!((r.uso.custo, r.uso.escritos), (363, 150));
    assert_eq!(motor(Via::Gemini, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap().valor, json!({ "a": 2 }));
    let r = motor(Via::Compativel, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap();
    assert_eq!((r.valor, r.uso.custo, r.uso.cobrado), (json!({ "a": 3 }), 0, false));
    let v = vistos.lock().unwrap();
    assert_eq!((&v[0].1["response_format"]["type"], &v[0].1["thinking"]["type"]), (&json!("json_object"), &json!("disabled")));
    assert!(v[0].1["messages"][0]["content"].as_str().unwrap().contains("JSON Schema"));
    assert_eq!((&v[1].1["model"], &v[1].1["response_format"]["type"]), (&json!("gemini-3.5-flash-lite"), &json!("json_schema")));
    assert_eq!(v[2].1["model"], "llama");
}

#[test]
fn insiste_do_jeito_certo() {
    let pasta = tempfile::tempdir().unwrap();
    // Não aceitou os extras, depois respondeu errado, e na última acertou.
    let (e, vistos) = servidor(vec![(400, json!({ "error": { "message": "unknown field" } })), (200, conversa("{\"a\":\"um\"}")), (200, conversa("{\"a\":1}"))]);
    let r = motor(Via::Compativel, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap();
    assert_eq!(r.uso.lidos, 2000);
    let v = vistos.lock().unwrap();
    assert!(v[0].1.get("response_format").is_some() && v[1].1.get("response_format").is_none());
    drop(v);
    let (e, _) = servidor(vec![(200, conversa("")), (200, conversa("nada"))]);
    let f = motor(Via::Deepseek, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap_err();
    assert!(f.erro.contains("formato") && f.uso.is_some_and(|u| u.lidos == 2000 && u.cobrado));
}

#[test]
fn a_falha_diz_o_que_fazer() {
    let pasta = tempfile::tempdir().unwrap();
    let erro = |via: Via, codigo: u16, corpo: Value| {
        let (e, _) = servidor(vec![(codigo, corpo.clone()), (codigo, corpo)]);
        motor(via, &e, &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap_err().erro
    };
    let disse = |m: &str| json!({ "error": { "message": m } });
    let errada = erro(Via::Openai, 401, disse("Incorrect API key provided: sk-de-mentira"));
    assert!(errada.contains("a OpenAI não aceitou a chave") && !errada.contains("mentira"));
    assert!(erro(Via::Gemini, 400, json!([{ "error": { "message": "API key not valid." } }])).contains("o Google não aceitou"));
    assert!(erro(Via::Deepseek, 402, disse("Insufficient Balance")).contains("na DeepSeek está sem créditos"));
    assert!(erro(Via::Gemini, 429, disse("x")).contains("no Google chegou ao limite"));
    assert!(erro(Via::Compativel, 404, disse("x")).contains("não tem esse modelo"));
    // A chave não segue para outro endereço.
    assert!(erro(Via::Compativel, 302, json!({})).contains("outro endereço"));
    assert!(erro(Via::Compativel, 413, disse("grande demais")).contains("grande demais"));
    let longe = motor(Via::Compativel, "http://127.0.0.1:1", &pasta).perguntar(&pergunta(Modelo::Haiku)).unwrap_err().erro;
    assert!(longe.contains("Confira o endereço"), "{longe}");
}

#[test]
fn a_condicao_vem_da_lista_de_modelos() {
    let pasta = tempfile::tempdir().unwrap();
    let com = |via: Via, codigo: u16| motor(via, &servidor(vec![(codigo, json!({}))]).0, &pasta).condicao();
    assert_eq!(com(Via::Openai, 200), Condicao::ComChave);
    assert_eq!(com(Via::Deepseek, 401), Condicao::ChaveRecusada);
    assert_eq!(com(Via::Gemini, 400), Condicao::ChaveRecusada);
    assert_eq!(com(Via::Compativel, 404), Condicao::ComChave);
    assert_eq!(com(Via::Openai, 503), Condicao::SemResposta);
    let sem = |via| PorRede::nova(via, "", Segredo::em(pasta.path().join("nenhuma")), "").condicao();
    assert_eq!((sem(Via::Openai), sem(Via::Compativel)), (Condicao::SemChave, Condicao::Incompleto));
}

#[test]
fn chaves_e_enderecos_no_lugar_certo() {
    assert_eq!(conferir_chave(Via::Openai, " sk-abc12345 "), Ok("sk-abc12345"));
    assert!(conferir_chave(Via::Deepseek, "AIzaSyExemplo").is_err() && conferir_chave(Via::Gemini, "AIzaSyExemplo").is_ok());
    assert!(conferir_chave(Via::Openai, "sk-ant-api03-exemplo").unwrap_err().contains("Anthropic"));
    assert!(conferir_chave(Via::Compativel, "duas palavras").is_err());
    assert_eq!(conferir_endereco(" http://localhost:11434/v1/ ").unwrap(), "http://localhost:11434/v1");
    assert_eq!(conferir_endereco("https://openrouter.ai/api/v1/chat/completions").unwrap(), "https://openrouter.ai/api/v1");
    assert_eq!(conferir_endereco("").unwrap(), "");
    for ruim in ["http://exemplo.com/v1", "localhost:11434", "ftp://x/v1", "https://a:b@x.com/v1", "http://localhost.exemplo.com/v1"] {
        assert!(conferir_endereco(ruim).is_err(), "{ruim}");
    }
}

#[test]
fn a_conversa_usa_as_ferramentas_passo_a_passo() {
    let pasta = tempfile::tempdir().unwrap();
    let passo = |texto: &str, ferramentas: Value| conversa(&json!({ "texto": texto, "ferramentas": ferramentas }).to_string());
    let (e, vistos) = servidor(vec![
        (200, passo("", json!([{ "nome": "ver_hoje", "argumentos": "{\"dias\":7}" }, { "nome": "ver_hoje", "argumentos": "torto" }]))),
        (200, passo("Há 2 tarefas.", json!([]))),
        (200, passo("De nada.", json!([]))),
        (401, json!({})),
    ]);
    let (envia, recebe) = mpsc::channel();
    let abertura = Abertura {
        modelo: Modelo::Haiku, regras: "Regras".into(), url: String::new(), senha: String::new(),
        ferramentas: vec![json!({ "name": "ver_hoje", "description": "O dia", "inputSchema": { "type": "object", "properties": {} } })],
        usar: Arc::new(|nome, a| Ok(format!("{nome} {a}"))),
    };
    let mut c = motor(Via::Deepseek, &e, &pasta).conversar(&abertura, Arc::new(move |f| { let _ = envia.send(f); })).unwrap();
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
    assert_eq!(falas[..4], [r#"Usou("ver_hoje")"#, r#"Usou("ver_hoje")"#, "Bloco", r#"Texto("Há 2 tarefas.")"#]);
    assert!(falas[4].contains("lidos: 2000") && falas[4].contains("erro: None"), "{}", falas[4]);
    c.dizer("Obrigado").unwrap();
    ate_o_fim();
    assert!(c.aberta());
    c.dizer("Mais uma").unwrap();
    assert!(ate_o_fim().last().unwrap().contains("não aceitou a chave") && !c.aberta());

    let v = vistos.lock().unwrap();
    let material = |i: usize| v[i].1["messages"][1]["content"].as_str().unwrap().to_owned();
    assert!(material(1).starts_with(&material(0)) && material(2).starts_with(&material(1)), "o começo não muda");
    assert!(material(1).contains(r#""resultado":"ver_hoje {\"dias\":7}""#) && material(1).contains("não são um objeto JSON"));
    assert_eq!(v[0].1["messages"][0], v[2].1["messages"][0]);
}

#[test]
fn quem_para_nao_espera_a_ia() {
    let pasta = tempfile::tempdir().unwrap();
    // Aceita a conexão e nunca responde.
    let escuta = TcpListener::bind("127.0.0.1:0").unwrap();
    let e = format!("http://{}", escuta.local_addr().unwrap());
    let (envia, recebe) = mpsc::channel();
    let abertura = Abertura { modelo: Modelo::Haiku, regras: "Regras".into(), url: String::new(), senha: String::new(), ferramentas: vec![], usar: Arc::new(|_, _| Ok(String::new())) };
    let mut c = motor(Via::Openai, &e, &pasta).conversar(&abertura, Arc::new(move |f| { let _ = envia.send(f); })).unwrap();
    c.dizer("Oi").unwrap();
    drop(c);
    let Fala::Fim { uso, erro } = recebe.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("devia acabar") };
    assert!(erro.unwrap().contains("parou") && uso.is_some_and(|u| u.lidos > 0 && u.cobrado), "o que saiu conta");
}
