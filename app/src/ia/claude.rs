//! O Claude Code instalado pela pessoa, sem modificar. O app não faz o login nem lê credenciais: só chama o programa,
//! com as ferramentas, as configurações e os MCPs pessoais desligados.

use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::programa::{JANELA_PROPRIA, SEM_JANELA, Saida, achar, esperar, matar};
use super::{Abertura, Condicao, Conversa, Fala, Falha, Motor, Ouvir, Pergunta, Resposta, Uso, chave, servidor, tokens};

const LIMITE: Duration = Duration::from_secs(90);
const LIMITE_CONDICAO: Duration = Duration::from_secs(20);
/// O Claude Code usa outras variáveis para cobrar por uso ou mudar de servidor. Estas só dizem onde estão os arquivos dele
/// e guardam a escolha de quem desligou a coleta de dados.
const FICAM: [&str; 5] = [
    "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_GIT_BASH_PATH",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY", "CLAUDE_CODE_DISABLE_FEEDBACK_COMMAND",
];
const NAO_INSTALADO: &str = "o Claude Code não está instalado neste computador. Em Configurações, IA, você instala ou usa uma chave de API. O resto do app funciona sem isso";

pub struct ClaudeCode;

/// O instalador oficial coloca em uma pasta que às vezes fica fora do PATH.
fn programa() -> Option<PathBuf> {
    achar("claude", env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".local").join("bin")))
}

fn retirar(variavel: &str) -> bool {
    let v = variavel.to_uppercase();
    (v.starts_with("ANTHROPIC") || v.starts_with("CLAUDE")) && !FICAM.contains(&v.as_str())
}

fn comando(argumentos: &[&str]) -> Result<Command, String> {
    let mut comando = Command::new(programa().ok_or(NAO_INSTALADO)?);
    // Uma pasta sem arquivos da pessoa.
    comando.args(argumentos).current_dir(env::temp_dir());
    for (nome, _) in env::vars_os() {
        if nome.to_str().is_some_and(retirar) {
            comando.env_remove(nome);
        }
    }
    Ok(comando)
}

fn chamar(argumentos: &[&str], senha: Option<&str>) -> Result<Child, String> {
    let mut comando = comando(argumentos)?;
    comando.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(SEM_JANELA);
    if let Some(senha) = senha {
        comando.env(SENHA, senha);
    }
    comando.spawn().map_err(falha)
}

fn falha(e: std::io::Error) -> String {
    format!("não foi possível chamar o Claude Code: {e}")
}

/// `None` se ele não terminou a tempo.
fn rodar(argumentos: &[&str], entrada: &str, limite: Duration) -> Result<Option<Saida>, String> {
    esperar(chamar(argumentos, None)?, entrada, limite)
}

fn argumentos<'a>(p: &'a Pergunta, regras: &'a str, formato: &'a str) -> Vec<&'a str> {
    vec![
        "-p",
        "--output-format", "json",
        "--model", p.modelo.apelido(),
        "--effort", "low",
        "--no-session-persistence",
        "--tools=",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--setting-sources=",
        "--json-schema", formato,
        "--system-prompt", regras,
    ]
}

impl Motor for ClaudeCode {
    fn condicao(&self) -> Condicao {
        if programa().is_none() {
            return Condicao::NaoInstalado;
        }
        rodar(&["auth", "status"], "", LIMITE_CONDICAO).ok().flatten().map_or(Condicao::SemEntrar, |s| condicao_de(&s.texto))
    }

    fn entrar(&self) -> Result<(), String> {
        // Com janela própria: o programa abre o navegador e pode pedir um código.
        comando(&["auth", "login"])?.creation_flags(JANELA_PROPRIA).spawn().map(drop).map_err(falha)
    }

    fn perguntar(&self, p: &Pergunta) -> Result<Resposta, Falha> {
        // Instalado pelo npm, o programa é um .cmd, que não aceita quebra de linha.
        let (regras, formato) = (p.regras.replace('\n', " "), p.formato.to_string());
        match rodar(&argumentos(p, &regras, &formato), &p.material, LIMITE)? {
            Some(saida) => entender(&saida),
            None => {
                // O programa só diz o gasto no fim. Sem ele, fica a conta do que foi mandado.
                let lidos = tokens(regras.chars().count() + formato.chars().count() + p.material.chars().count());
                let custo = chave::custo(p.modelo.apelido(), [lidos, 0, 0, 0]);
                Err(Falha {
                    erro: format!("o Claude não respondeu em {} segundos. Tente de novo", LIMITE.as_secs()),
                    uso: Some(Uso { modelo: p.modelo.apelido().into(), lidos, escritos: 0, custo, cobrado: false }),
                })
            }
        }
    }

    fn conversar(&self, a: &Abertura, ouvir: Ouvir) -> Result<Box<dyn Conversa>, String> {
        let regras = a.regras.replace('\n', " ");
        // A senha vai pelo ambiente: na linha de comando, outros programas poderiam ver.
        let mcp = json!({ "mcpServers": { servidor::NOME: { "type": "http", "url": a.url, "headers": { "Authorization": format!("Bearer ${{{SENHA}}}") } } } }).to_string();
        let permitidas = format!("mcp__{}", servidor::NOME);
        let argumentos = [
            "-p",
            "--input-format", "stream-json",
            "--output-format", "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--model", a.modelo.apelido(),
            "--effort", "low",
            "--no-session-persistence",
            "--tools=",
            "--strict-mcp-config",
            "--mcp-config", &mcp,
            "--allowedTools", &permitidas,
            "--disable-slash-commands",
            "--setting-sources=",
            "--system-prompt", &regras,
        ];
        let filho = chamar(&argumentos, Some(&a.senha))?;
        Ok(Box::new(Sessao::nova(filho, ouvir)?))
    }
}

const SENHA: &str = "CRM_FERRAMENTAS";
/// Sem nenhum sinal do programa durante uma resposta.
const CALADO: Duration = Duration::from_secs(120);
/// Sem mensagens da pessoa. A conversa continua depois: o app conta o que já foi dito.
const PARADA: Duration = Duration::from_secs(15 * 60);

/// Um Claude Code que fica aberto entre uma mensagem e outra.
struct Sessao {
    pid: u32,
    entrada: ChildStdin,
    turno: Arc<Mutex<Turno>>,
}

struct Turno {
    respondendo: bool,
    fechado: bool,
    demorou: bool,
    ultimo: Instant,
}

fn trancar(t: &Mutex<Turno>) -> std::sync::MutexGuard<'_, Turno> {
    t.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sessao {
    fn nova(mut filho: Child, ouvir: Ouvir) -> Result<Self, String> {
        let pid = filho.id();
        let (entrada, saida, mut falhas) =
            (filho.stdin.take().ok_or("sem entrada")?, filho.stdout.take().ok_or("sem saída")?, filho.stderr.take().ok_or("sem saída")?);
        let turno = Arc::new(Mutex::new(Turno { respondendo: false, fechado: false, demorou: false, ultimo: Instant::now() }));
        let erro = std::thread::spawn(move || {
            let mut bytes = vec![];
            let _ = falhas.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let t = Arc::clone(&turno);
        std::thread::spawn(move || {
            let mut leitor = Leitor::default();
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                let falas = leitor.entender(&linha);
                {
                    let mut t = trancar(&t);
                    t.ultimo = Instant::now();
                    if falas.iter().any(|f| matches!(f, Fala::Fim { .. })) {
                        t.respondendo = false;
                    }
                }
                falas.into_iter().for_each(|f| ouvir(f));
            }
            let _ = filho.wait();
            let disse = erro.join().unwrap_or_default();
            let (respondendo, demorou) = {
                let mut t = trancar(&t);
                t.fechado = true;
                (std::mem::take(&mut t.respondendo), t.demorou)
            };
            if respondendo {
                let erro = if demorou { format!("o Claude ficou {} segundos sem responder. Tente de novo", CALADO.as_secs()) } else { em_palavras(&disse) };
                ouvir(Fala::Fim { uso: leitor.ate_agora(), erro: Some(erro) });
            }
        });
        let t = Arc::clone(&turno);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let mut t = trancar(&t);
                if t.fechado {
                    return;
                }
                if t.ultimo.elapsed() > if t.respondendo { CALADO } else { PARADA } {
                    t.demorou = t.respondendo;
                    drop(t);
                    return matar(pid);
                }
            }
        });
        Ok(Self { pid, entrada, turno })
    }
}

impl Conversa for Sessao {
    fn dizer(&mut self, texto: &str) -> Result<(), String> {
        {
            let mut t = trancar(&self.turno);
            t.respondendo = true;
            t.ultimo = Instant::now();
        }
        let mut linha = json!({ "type": "user", "message": { "role": "user", "content": texto } }).to_string();
        linha.push('\n');
        // Se ele fechou, o motivo chega pela leitura da saída.
        self.entrada.write_all(linha.as_bytes()).and_then(|()| self.entrada.flush()).or_else(|e| {
            let mut t = trancar(&self.turno);
            if t.fechado {
                t.respondendo = false;
                return Err(falha(e));
            }
            Ok(())
        })
    }

    fn aberta(&self) -> bool {
        !trancar(&self.turno).fechado
    }
}

impl Drop for Sessao {
    fn drop(&mut self) {
        // Quem larga a conversa não espera mais nada dela, mas o que ela gastou ainda chega quando o programa fecha.
        if self.aberta() {
            let pid = self.pid;
            std::thread::spawn(move || matar(pid));
        }
    }
}

/// Entende a saída do Claude Code, uma linha por vez.
#[derive(Default)]
struct Leitor {
    /// O total da conversa até aqui: o programa informa o acumulado.
    custo: f64,
    /// O que a resposta de agora já gastou. O total do programa só vem no fim, e ela pode parar antes.
    modelo: String,
    /// Lidos, gravados na memória curta, relidos dela e escritos, das partes que já terminaram.
    prontas: [u64; 4],
    parte: [u64; 4],
    letras: usize,
}

impl Leitor {
    fn contar(&mut self, uso: &Value) {
        for (n, campo) in self.parte.iter_mut().zip(CAMPOS) {
            *n = uso[campo].as_u64().unwrap_or(*n);
        }
    }

    fn ate_agora(&self) -> Option<Uso> {
        let mut t = self.prontas;
        t.iter_mut().zip(self.parte).for_each(|(a, b)| *a += b);
        t[3] = t[3].max(self.prontas[3] + tokens(self.letras));
        let lidos = t[..3].iter().sum();
        (lidos > 0).then(|| Uso { modelo: self.modelo.clone(), lidos, escritos: t[3], custo: chave::custo(&self.modelo, t), cobrado: false })
    }

    fn entender(&mut self, linha: &str) -> Vec<Fala> {
        let v: Value = serde_json::from_str(linha).unwrap_or_default();
        let e = &v["event"];
        match (v["type"].as_str(), e["type"].as_str()) {
            (Some("stream_event"), Some("message_start")) => {
                let m = &e["message"];
                let parte = std::mem::take(&mut self.parte);
                self.prontas.iter_mut().zip(parte).for_each(|(a, b)| *a += b);
                self.letras = 0;
                self.modelo = m["model"].as_str().unwrap_or_default().to_owned();
                self.contar(&m["usage"]);
                vec![]
            }
            (Some("stream_event"), Some("message_delta")) => {
                self.contar(&e["usage"]);
                vec![]
            }
            (Some("stream_event"), Some("content_block_start")) => match e["content_block"]["type"].as_str() {
                Some("text") => vec![Fala::Bloco],
                Some("tool_use") => {
                    let nome = e["content_block"]["name"].as_str().unwrap_or_default();
                    vec![Fala::Usou(nome.strip_prefix(&format!("mcp__{}__", servidor::NOME)).unwrap_or(nome).to_owned())]
                }
                _ => vec![],
            },
            (Some("stream_event"), Some("content_block_delta")) => {
                self.letras += ["text", "thinking", "partial_json"].iter().filter_map(|c| e["delta"][c].as_str()).map(|t| t.chars().count()).sum::<usize>();
                e["delta"]["text"].as_str().map(|t| Fala::Texto(t.to_owned())).into_iter().collect()
            }
            (Some("result"), _) => {
                let total = v["total_cost_usd"].as_f64().unwrap_or(self.custo);
                let uso = uso(&v, total - self.custo);
                *self = Self { custo: total, ..Self::default() };
                let erro = (v["is_error"].as_bool() != Some(false))
                    .then(|| em_palavras(v["result"].as_str().or(v["errors"][0].as_str()).unwrap_or_default()));
                vec![Fala::Fim { uso: Some(uso), erro }]
            }
            _ => vec![],
        }
    }
}

const CAMPOS: [&str; 4] = ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens"];

fn uso(v: &Value, custo: f64) -> Uso {
    let numero = |campo: &str| v["usage"][campo].as_u64().unwrap_or(0);
    Uso {
        modelo: v["modelUsage"].as_object().and_then(|m| m.keys().next().cloned()).unwrap_or_default(),
        lidos: numero("input_tokens") + numero("cache_creation_input_tokens") + numero("cache_read_input_tokens"),
        escritos: numero("output_tokens"),
        custo: (custo.max(0.0) * 1_000_000.0).round() as u64,
        cobrado: false,
    }
}

fn condicao_de(json: &str) -> Condicao {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    match (v["loggedIn"].as_bool(), v["authMethod"].as_str()) {
        (Some(true), Some("claude.ai")) => Condicao::Pronto,
        (Some(true), _) => Condicao::PorUso,
        _ => Condicao::SemEntrar,
    }
}

fn entender(s: &Saida) -> Result<Resposta, Falha> {
    let v: Value = serde_json::from_str(s.texto.trim()).unwrap_or_default();
    let uso = uso(&v, v["total_cost_usd"].as_f64().unwrap_or(0.0));
    let falhou = |erro: String| Err(Falha { erro, uso: (uso.lidos + uso.escritos + uso.custo > 0).then(|| uso.clone()) });
    if !s.certo || v["is_error"].as_bool() != Some(false) {
        let disse = v["result"].as_str().filter(|t| !t.trim().is_empty()).map_or_else(|| format!("{}\n{}", s.erro, s.texto), str::to_owned);
        return falhou(em_palavras(&disse));
    }
    let valor = v["structured_output"].clone();
    if !valor.is_object() {
        return falhou("a IA respondeu fora do formato combinado. Tente de novo".into());
    }
    Ok(Resposta { valor, uso })
}

fn em_palavras(disse: &str) -> String {
    let m = disse.to_lowercase();
    let tem = |partes: &[&str]| partes.iter().any(|p| m.contains(p));
    if tem(&["/login", "auth login", "not logged in", "authenticate", "invalid api key"]) {
        return "falta entrar na sua conta do Claude. Em Configurações, IA, clique em Entrar e tente de novo".into();
    }
    let linha: String = disse.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("sem detalhes").chars().take(200).collect();
    if tem(&["usage limit", "hit your limit", "limit reached", "rate limit"]) {
        return format!("a franquia do seu plano do Claude acabou por enquanto. Ela volta sozinha, e o resto do app continua. O Claude disse: {linha}");
    }
    if tem(&["overloaded", "529"]) {
        return "o Claude está sobrecarregado. Tente de novo em alguns minutos".into();
    }
    format!("o Claude Code falhou: {linha}")
}

#[cfg(test)]
mod testes {
    use super::*;

    fn saida(certo: bool, texto: &str) -> Saida {
        Saida { certo, texto: texto.into(), erro: String::new() }
    }

    #[test]
    fn le_a_resposta_e_soma_o_que_foi_lido() {
        let r = entender(&saida(true, r#"{"is_error":false,"structured_output":{"a":1},"total_cost_usd":0.0075,"modelUsage":{"m":{}},
            "usage":{"input_tokens":2,"cache_creation_input_tokens":1300,"cache_read_input_tokens":40,"output_tokens":212}}"#)).unwrap();
        assert_eq!(r.uso, Uso { modelo: "m".into(), lidos: 1342, escritos: 212, custo: 7500, cobrado: false });
        assert!(entender(&saida(true, r#"{"is_error":false,"result":"oi"}"#)).unwrap_err().erro.contains("formato"));
        assert!(entender(&saida(true, "")).unwrap_err().uso.is_none());
        // Um pedido que falhou também gastou.
        let f = entender(&saida(false, r#"{"is_error":true,"result":"x","total_cost_usd":0.002,"usage":{"input_tokens":900,"output_tokens":3}}"#)).unwrap_err();
        assert_eq!(f.uso.map(|u| (u.lidos, u.escritos, u.custo)), Some((900, 3, 2000)));
    }

    #[test]
    fn da_conversa_saem_o_texto_as_ferramentas_e_o_gasto_de_cada_vez() {
        let mut l = Leitor::default();
        let mut ver = |t: &str| format!("{:?}", l.entender(t));
        assert_eq!(ver(r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"mcp__crm__ver_hoje"}}}"#), "[Usou(\"ver_hoje\")]");
        assert_eq!(ver(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Oi"}}}"#), "[Texto(\"Oi\")]");
        // O texto inteiro repete o que já veio aos pedaços, e o que a ferramenta devolveu não é fala da IA.
        assert_eq!(ver(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Oi"}]}}"#), "[]");
        assert_eq!(ver(r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"x"}]}}"#), "[]");
        let fim = |total: f64| json!({ "type": "result", "is_error": false, "total_cost_usd": total, "usage": { "input_tokens": 5, "output_tokens": 2 } }).to_string();
        assert!(ver(&fim(0.01)).contains("custo: 10000"));
        assert!(ver(&fim(0.012)).contains("custo: 2000"));
        assert!(ver(r#"{"type":"result","is_error":true,"result":"You've hit your limit"}"#).contains("franquia"));
        assert_eq!(ver("lixo"), "[]");
    }

    #[test]
    fn a_falha_diz_o_que_fazer() {
        let erro = |t: &str| entender(&saida(false, &serde_json::json!({ "is_error": true, "result": t }).to_string())).unwrap_err().erro;
        let entrar = erro("Not logged in · Please run /login");
        assert!(entrar.contains("clique em Entrar") && !entrar.contains("terminal"));
        assert!(erro("You've hit your limit · resets 3pm").contains("resets 3pm"));
        assert_eq!(entender(&saida(false, "algo\nmais")).unwrap_err().erro, "o Claude Code falhou: algo");
    }

    #[test]
    fn so_o_plano_conta_como_pronto() {
        assert_eq!(condicao_de(r#"{"loggedIn":true,"authMethod":"claude.ai"}"#), Condicao::Pronto);
        assert_eq!(condicao_de(r#"{"loggedIn":true,"authMethod":"console"}"#), Condicao::PorUso);
        assert_eq!(condicao_de(r#"{"loggedIn":false}"#), Condicao::SemEntrar);
        assert_eq!(condicao_de("erro"), Condicao::SemEntrar);
    }

    #[test]
    fn chaves_e_servidores_nao_passam_para_o_programa() {
        for v in ["ANTHROPIC_API_KEY", "anthropic_base_url", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDECODE"] {
            assert!(retirar(v), "{v}");
        }
        assert!(!retirar("CLAUDE_CONFIG_DIR") && !retirar("PATH"));
        // Quem desligou a coleta de dados continua com ela desligada.
        assert!(!retirar("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC") && !retirar("DISABLE_TELEMETRY"));
    }

    #[test]
    fn parar_no_meio_ainda_conta_o_que_foi_gasto() {
        let d = tempfile::tempdir().unwrap();
        let arquivo = d.path().join("saida.txt");
        std::fs::write(&arquivo, concat!(r#"{"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-haiku-5-5","usage":{"input_tokens":900,"output_tokens":1}}}}"#, "\n",
            r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"text"}}}"#, "\n")).unwrap();
        let filho = Command::new("cmd").args(["/C", "type", arquivo.to_str().unwrap(), "&", "ping", "-n", "30", "127.0.0.1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(SEM_JANELA).spawn().unwrap();
        let (envia, recebe) = std::sync::mpsc::channel();
        let mut s = Sessao::nova(filho, Arc::new(move |f| { let _ = envia.send(f); })).unwrap();
        s.dizer("oi").unwrap();
        assert!(matches!(recebe.recv_timeout(Duration::from_secs(5)).unwrap(), Fala::Bloco));
        drop(s);
        match recebe.recv_timeout(Duration::from_secs(10)) {
            Ok(Fala::Fim { uso: Some(u), .. }) => assert_eq!((u.lidos, u.escritos, u.custo), (900, 1, 91)),
            outro => panic!("o gasto se perdeu: {outro:?}"),
        }
    }

    #[test]
    fn o_gasto_ate_agora_soma_as_partes_e_zera_no_fim() {
        let mut l = Leitor::default();
        let mut ver = |v: Value| { l.entender(&v.to_string()); l.ate_agora().map(|u| (u.lidos, u.escritos)) };
        let evento = |e: Value| json!({ "type": "stream_event", "event": e });
        let comeco = |lidos: u64| evento(json!({ "type": "message_start", "message": { "model": "m", "usage": { "input_tokens": lidos, "cache_read_input_tokens": 10, "output_tokens": 1 } } }));
        assert_eq!(ver(comeco(100)), Some((110, 1)));
        assert_eq!(ver(evento(json!({ "type": "message_delta", "usage": { "output_tokens": 30 } }))), Some((110, 30)));
        assert_eq!(ver(comeco(200)), Some((320, 31)));
        assert_eq!(ver(evento(json!({ "type": "content_block_delta", "delta": { "type": "text_delta", "text": "a".repeat(40) } }))), Some((320, 40)));
        assert_eq!(ver(json!({ "type": "result", "is_error": false, "total_cost_usd": 0.1 })), None);
    }
}
