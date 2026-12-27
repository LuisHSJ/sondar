//! O Codex instalado pela pessoa, sem modificar, com o plano do ChatGPT dela. O app não faz o login nem lê credenciais: só chama o programa,
//! sem as configurações pessoais e com as ferramentas dele desligadas. Se mesmo assim ele usar alguma, o app não aceita a resposta.

use std::env;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::Value;

use super::programa::{JANELA_PROPRIA, SEM_JANELA, Saida, achar, esperar};
use super::rede::{objeto, serve};
use super::{Abertura, Condicao, Conversa, Falha, Modelo, Motor, Ouvir, Pergunta, Resposta, Uso, passos, tokens};

const LIMITE: Duration = Duration::from_secs(150);
const LIMITE_CONDICAO: Duration = Duration::from_secs(20);
const NAO_INSTALADO: &str = "o Codex não está instalado neste computador. Em Configurações, IA, você vê como instalar ou escolhe outra IA. O resto do app funciona sem isso";

/// O que o Codex sabe fazer além de responder. O texto de um cliente nunca chega perto de um comando.
const DESLIGADAS: [&str; 21] = [
    "shell_tool", "unified_exec", "code_mode_host", "apps", "plugins", "remote_plugin", "multi_agent", "multi_agent_v2", "view_image", "image_generation", "goals",
    "hooks", "tool_suggest", "skill_search", "browser_use", "computer_use", "in_app_browser", "sleep_tool", "memories", "shell_snapshot", "workspace_dependencies",
];
const AJUSTES: [&str; 8] = [
    "web_search=disabled", "project_doc_max_bytes=0", "agents.enabled=false", "approval_policy=never",
    "skills.include_instructions=false", "include_environment_context=false", "include_permissions_instructions=false", "include_apps_instructions=false",
];

/// Com o modelo que a pessoa escreveu. Vazio: o do app para cada tamanho.
#[derive(Clone, Default)]
pub struct Codex(pub String);

fn programa() -> Option<PathBuf> {
    achar("codex", env::var_os("APPDATA").map(|p| PathBuf::from(p).join("npm")))
}

fn comando() -> Result<Command, String> {
    let mut comando = Command::new(programa().ok_or(NAO_INSTALADO)?);
    // Outras variáveis cobrariam por uso ou mudariam o servidor.
    for (nome, _) in env::vars_os() {
        if nome.to_str().map(str::to_uppercase).is_some_and(|n| (n.starts_with("CODEX_") && n != "CODEX_HOME") || n.starts_with("OPENAI_")) {
            comando.env_remove(nome);
        }
    }
    comando.current_dir(env::temp_dir());
    Ok(comando)
}

fn rodar(comando: &mut Command, entrada: &str, limite: Duration) -> Result<Option<Saida>, String> {
    let filho = comando.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(SEM_JANELA).spawn();
    esperar(filho.map_err(|e| format!("não foi possível chamar o Codex: {e}"))?, entrada, limite)
}

/// As regras e o formato vão em arquivos, numa pasta que só tem isso e some depois.
struct Pasta(PathBuf);

impl Pasta {
    fn com(p: &Pergunta) -> std::io::Result<Self> {
        static VEZ: AtomicU32 = AtomicU32::new(0);
        let pasta = Self(env::temp_dir().join(format!("sondar-ia-{}-{}", std::process::id(), VEZ.fetch_add(1, Ordering::Relaxed))));
        fs::create_dir_all(&pasta.0)?;
        fs::write(pasta.0.join("regras.txt"), &p.regras)?;
        fs::write(pasta.0.join("formato.json"), p.formato.to_string())?;
        Ok(pasta)
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// O modelo de sempre do Codex acompanha as versões novas. O melhor é ele pensando mais.
fn modelo(escrito: &str, m: Modelo) -> (Option<&str>, &'static str) {
    let pensa = if m == Modelo::Opus { "high" } else { "low" };
    match (escrito.trim(), m) {
        ("", Modelo::Haiku) => (Some("gpt-6-luna"), pensa),
        ("", _) => (None, pensa),
        (escrito, _) => (Some(escrito), pensa),
    }
}

fn argumentos(escrito: &str, p: &Pergunta, pasta: &Pasta) -> Vec<String> {
    let caminho = |nome: &str| pasta.0.join(nome).to_string_lossy().into_owned();
    let (nome, pensa) = modelo(escrito, p.modelo);
    let mut a: Vec<String> = ["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "--sandbox", "read-only", "--color", "never"].map(String::from).into();
    a.extend(["-C".into(), pasta.0.to_string_lossy().into_owned(), "--output-schema".into(), caminho("formato.json")]);
    if let Some(nome) = nome {
        a.extend(["-m".into(), nome.into()]);
    }
    let arquivo = format!("model_instructions_file={}", caminho("regras.txt"));
    for ajuste in AJUSTES.map(String::from).into_iter().chain([arquivo, format!("model_reasoning_effort={pensa}")]) {
        a.extend(["-c".into(), ajuste]);
    }
    for f in DESLIGADAS {
        a.extend(["--disable".into(), f.into()]);
    }
    a.push("-".into());
    a
}

fn condicao_de(s: &Saida) -> Condicao {
    let disse = format!("{} {}", s.texto, s.erro).to_lowercase();
    match () {
        () if !s.certo || !disse.contains("logged in") || disse.contains("not logged in") => Condicao::SemEntrar,
        () if disse.contains("api key") => Condicao::PorUso,
        () => Condicao::Pronto,
    }
}

fn entender(s: &Saida, formato: &Value, nome: &str) -> Result<Resposta, Falha> {
    let (mut texto, mut uso, mut erro, mut usou) = (None, None, None, false);
    for v in s.texto.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match v["type"].as_str().unwrap_or_default() {
            "item.started" | "item.completed" => match v["item"]["type"].as_str().unwrap_or_default() {
                "agent_message" => texto = v["item"]["text"].as_str().map(str::to_owned),
                // Avisos dele, que não param o pedido.
                "reasoning" | "error" | "todo_list" => {}
                _ => usou = true,
            },
            "turn.completed" => {
                let n = |c: &str| v["usage"][c].as_u64().unwrap_or(0);
                uso = Some(Uso { modelo: nome.into(), lidos: n("input_tokens"), escritos: n("output_tokens"), custo: 0, cobrado: false });
            }
            "turn.failed" => erro = v["error"]["message"].as_str().map(str::to_owned),
            "error" => erro = erro.or_else(|| v["message"].as_str().map(str::to_owned)),
            _ => {}
        }
    }
    let falhou = |erro: String, uso: &Option<Uso>| Err(Falha { erro, uso: uso.clone() });
    if usou {
        return falhou("o Codex tentou usar uma ferramenta, e o app não aceitou a resposta. Tente de novo".into(), &uso);
    }
    if !s.certo || uso.is_none() {
        return falhou(em_palavras(erro.as_deref().unwrap_or(&s.erro)), &uso);
    }
    match texto.as_deref().and_then(objeto).filter(|v| serve(v, formato)) {
        Some(valor) => Ok(Resposta { valor, uso: uso.unwrap_or_default() }),
        None => falhou("o Codex respondeu fora do formato combinado. Tente de novo".into(), &uso),
    }
}

fn em_palavras(disse: &str) -> String {
    let m = disse.to_lowercase();
    let tem = |partes: &[&str]| partes.iter().any(|p| m.contains(p));
    if tem(&["usage limit", "rate limit", "quota", "429"]) {
        "a franquia do seu plano do ChatGPT acabou por enquanto. Tente mais tarde".into()
    } else if tem(&["not logged in", "401", "unauthorized", "log in", "sign in", "refresh token"]) {
        "falta entrar na sua conta do ChatGPT pelo Codex. Entre em Configurações".into()
    } else if tem(&["model"]) && tem(&["not supported", "not found", "does not exist", "upgrade", "newer version"]) {
        "o seu Codex não tem esse modelo. Atualize o Codex, ou escolha outro modelo em Configurações".into()
    } else if tem(&["stream disconnected", "error sending request", "dns", "connection", "timed out"]) {
        "o Codex não conseguiu falar com a OpenAI. Confira a internet e tente de novo".into()
    } else {
        let motivo: String = disse.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("sem detalhes").chars().take(200).collect();
        format!("o Codex não terminou o pedido: {motivo}")
    }
}

impl Motor for Codex {
    fn condicao(&self) -> Condicao {
        let Ok(mut c) = comando() else { return Condicao::NaoInstalado };
        rodar(c.args(["login", "status"]), "", LIMITE_CONDICAO).ok().flatten().map_or(Condicao::SemEntrar, |s| condicao_de(&s))
    }

    fn entrar(&self) -> Result<(), String> {
        // Com janela própria: o programa abre o navegador e espera a pessoa entrar.
        comando()?.arg("login").creation_flags(JANELA_PROPRIA).spawn().map(drop).map_err(|e| format!("não foi possível chamar o Codex: {e}"))
    }

    fn perguntar(&self, p: &Pergunta) -> Result<Resposta, Falha> {
        let mut c = comando()?;
        let pasta = Pasta::com(p).map_err(|e| format!("não foi possível preparar o pedido para o Codex: {e}"))?;
        let nome = modelo(&self.0, p.modelo).0.unwrap_or("codex");
        match rodar(c.args(argumentos(&self.0, p, &pasta)).current_dir(&pasta.0), &p.material, LIMITE)? {
            Some(saida) => entender(&saida, &p.formato, nome),
            None => {
                let lidos = tokens(p.regras.chars().count() + p.material.chars().count() + p.formato.to_string().chars().count());
                Err(Falha { erro: format!("o Codex não respondeu em {} segundos. Tente de novo", LIMITE.as_secs()), uso: Some(self.estimar(p.modelo, lidos)) })
            }
        }
    }

    fn estimar(&self, m: Modelo, lidos: u64) -> Uso {
        Uso { modelo: modelo(&self.0, m).0.unwrap_or("codex").into(), lidos, ..Uso::default() }
    }

    fn conversar(&self, a: &Abertura, ouvir: Ouvir) -> Result<Box<dyn Conversa>, String> {
        programa().ok_or(NAO_INSTALADO)?;
        Ok(passos::abrir(Arc::new(self.clone()), a, ouvir))
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::*;

    fn saida(certo: bool, texto: &str, erro: &str) -> Saida {
        Saida { certo, texto: texto.into(), erro: erro.into() }
    }

    fn formato() -> Value {
        json!({ "type": "object", "properties": { "a": { "type": "integer" } }, "required": ["a"] })
    }

    #[test]
    fn le_a_resposta_e_o_gasto() {
        let dito = r#"{"type":"thread.started","thread_id":"x"}
{"type":"item.completed","item":{"id":"0","type":"error","message":"Code Mode is unavailable"}}
aviso solto
{"type":"item.completed","item":{"id":"1","type":"agent_message","text":"{\"a\":1}"}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":9,"reasoning_output_tokens":0}}"#;
        let r = entender(&saida(true, dito, ""), &formato(), "codex").unwrap();
        assert_eq!((r.valor, r.uso.lidos, r.uso.escritos, r.uso.cobrado), (json!({ "a": 1 }), 100, 9, false));
        // Fora do formato, ou com uma ferramenta, a resposta não vale, mas o gasto conta.
        let f = entender(&saida(true, &dito.replace(r#"{\"a\":1}"#, r#"{\"a\":\"x\"}"#), ""), &formato(), "codex").unwrap_err();
        assert!(f.erro.contains("formato") && f.uso.is_some());
        let usou = dito.replace(r#""type":"error""#, r#""type":"command_execution""#);
        assert!(entender(&saida(true, &usou, ""), &formato(), "codex").unwrap_err().erro.contains("ferramenta"));
    }

    #[test]
    fn a_falha_diz_o_que_fazer() {
        let erro = |m: &str| entender(&saida(false, &json!({ "type": "turn.failed", "error": { "message": m } }).to_string(), ""), &formato(), "codex").unwrap_err().erro;
        assert!(erro("You've hit your usage limit.").contains("franquia"));
        assert!(erro("unexpected status 401 Unauthorized").contains("falta entrar"));
        assert!(erro("The 'x' model is not supported when using Codex with a ChatGPT account.").contains("não tem esse modelo"));
        assert!(entender(&saida(false, "", "algo\nquebrou"), &formato(), "codex").unwrap_err().erro.contains("quebrou"));
    }

    #[test]
    fn a_condicao_vem_do_que_ele_diz() {
        assert_eq!(condicao_de(&saida(true, "", "Logged in using ChatGPT\n")), Condicao::Pronto);
        assert_eq!(condicao_de(&saida(true, "", "Logged in using an API key - sk-***")), Condicao::PorUso);
        assert_eq!(condicao_de(&saida(false, "", "Not logged in")), Condicao::SemEntrar);
    }

    #[test]
    fn vai_sem_ferramentas_e_a_pasta_some() {
        let p = Pergunta { modelo: Modelo::Haiku, regras: "linha 1\nlinha 2".into(), material: String::new(), formato: formato() };
        let pasta = Pasta::com(&p).unwrap();
        let a = argumentos("", &p, &pasta).join(" ");
        for tem in ["--ignore-user-config", "--sandbox read-only", "--disable shell_tool", "--disable code_mode_host", "web_search=disabled", "-m gpt-6-luna", "--ephemeral"] {
            assert!(a.contains(tem), "{tem}");
        }
        assert!(!a.contains("linha 1") && a.ends_with(" -"));
        let onde = pasta.0.clone();
        assert_eq!(fs::read_to_string(onde.join("regras.txt")).unwrap(), p.regras);
        drop(pasta);
        assert!(!onde.exists());
        assert_eq!((modelo("", Modelo::Sonnet), modelo("gpt-x", Modelo::Opus)), ((None, "low"), (Some("gpt-x"), "high")));
    }
}
