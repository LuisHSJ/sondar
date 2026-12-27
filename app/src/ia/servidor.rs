//! O servidor de ferramentas (MCP). O assistente abre um por conversa, e a consulta por outros programas tem o dela.
//! Só atende este computador e só quem tem a senha. Ele não conhece o banco: cada pedido vai para quem o abriu.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

/// Recebe o nome e os argumentos. O erro também volta para a IA, que pode corrigir o pedido.
pub type Usar = Arc<dyn Fn(&str, Value) -> Result<String, String> + Send + Sync>;

pub const NOME: &str = "crm";
const MAXIMO_CORPO: usize = 1_000_000;
const MAXIMO_CABECALHO: u64 = 16_000;
const SEM_PEDIDOS: Duration = Duration::from_secs(20 * 60);

pub struct Servidor {
    endereco: SocketAddr,
    fechado: Arc<AtomicBool>,
    escuta: Option<JoinHandle<()>>,
}

/// O que o servidor diz e aceita.
struct Casa {
    nome: &'static str,
    aviso: &'static str,
    senha: String,
    ferramentas: Vec<Value>,
    usar: Usar,
}

struct Pedido {
    metodo: String,
    caminho: String,
    senha: Option<String>,
    de_pagina: bool,
    corpo: Vec<u8>,
}

impl Servidor {
    /// Porta zero: qualquer uma que esteja livre. `aviso`: o que a IA precisa saber sobre os dados.
    pub fn abrir(nome: &'static str, aviso: &'static str, porta: u16, senha: String, ferramentas: Vec<Value>, usar: Usar) -> std::io::Result<Self> {
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, porta))?;
        let endereco = escuta.local_addr()?;
        let fechado = Arc::new(AtomicBool::new(false));
        let parar = Arc::clone(&fechado);
        let casa = Arc::new(Casa { nome, aviso, senha, ferramentas, usar });
        let escuta = std::thread::Builder::new().name("ferramentas".into()).spawn(move || {
            for ligacao in escuta.incoming() {
                if parar.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(ligacao) = ligacao else { continue };
                let (casa, parar) = (Arc::clone(&casa), Arc::clone(&parar));
                let _ = std::thread::Builder::new().name("ferramenta".into()).spawn(move || {
                    let _ = conversar(&ligacao, &casa, &parar);
                });
            }
        })?;
        Ok(Self { endereco, fechado, escuta: Some(escuta) })
    }

    pub fn porta(&self) -> u16 {
        self.endereco.port()
    }

    pub fn url(&self) -> String {
        format!("http://{}/mcp", self.endereco)
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.fechado.store(true, Ordering::Relaxed);
        // Acorda quem espera a próxima ligação.
        let acordou = TcpStream::connect_timeout(&self.endereco, Duration::from_millis(200)).is_ok();
        // A porta só fica livre para outro servidor quando a escuta termina.
        if acordou && let Some(escuta) = self.escuta.take() {
            let _ = escuta.join();
        }
    }
}

fn conversar(ligacao: &TcpStream, casa: &Casa, parar: &AtomicBool) -> std::io::Result<()> {
    ligacao.set_read_timeout(Some(SEM_PEDIDOS))?;
    let mut leitor = BufReader::new(ligacao);
    while let Some(p) = ler(&mut leitor)? {
        if parar.load(Ordering::Relaxed) {
            break;
        }
        let (codigo, corpo) = atender(&p, casa);
        let corpo = corpo.map(|v| v.to_string()).unwrap_or_default();
        let mut saida = ligacao;
        write!(saida, "HTTP/1.1 {codigo}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{corpo}", corpo.len())?;
        saida.flush()?;
    }
    Ok(())
}

fn ler(leitor: &mut impl BufRead) -> std::io::Result<Option<Pedido>> {
    let invalido = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut cabecalho = leitor.by_ref().take(MAXIMO_CABECALHO);
    let mut linha = String::new();
    if cabecalho.read_line(&mut linha)? == 0 {
        return Ok(None);
    }
    let mut partes = linha.split_whitespace();
    let (metodo, caminho) = (partes.next().ok_or_else(invalido)?.to_owned(), partes.next().ok_or_else(invalido)?.to_owned());
    let mut p = Pedido { metodo, caminho, senha: None, de_pagina: false, corpo: vec![] };
    let mut tamanho = None;
    loop {
        linha.clear();
        if cabecalho.read_line(&mut linha)? == 0 {
            return Err(invalido());
        }
        let l = linha.trim_end();
        if l.is_empty() {
            break;
        }
        let (nome, valor) = l.split_once(':').ok_or_else(invalido)?;
        let valor = valor.trim();
        match nome.to_ascii_lowercase().as_str() {
            "content-length" if tamanho.is_none() => tamanho = Some(valor.parse().map_err(|_| invalido())?),
            "authorization" => p.senha = valor.strip_prefix("Bearer ").map(str::to_owned),
            // Só navegadores mandam. Nenhuma página da internet pode falar com o app.
            "origin" => p.de_pagina = true,
            "content-length" | "transfer-encoding" => return Err(invalido()),
            _ => {}
        }
    }
    let tamanho = tamanho.unwrap_or(0);
    if tamanho > MAXIMO_CORPO {
        return Err(invalido());
    }
    p.corpo.resize(tamanho, 0);
    leitor.read_exact(&mut p.corpo)?;
    Ok(Some(p))
}

fn atender(p: &Pedido, casa: &Casa) -> (&'static str, Option<Value>) {
    if p.de_pagina || p.senha.as_ref() != Some(&casa.senha) {
        return ("403 Forbidden", None);
    }
    if p.metodo != "POST" || p.caminho != "/mcp" {
        return ("405 Method Not Allowed", None);
    }
    let Ok(v) = serde_json::from_slice::<Value>(&p.corpo) else { return ("400 Bad Request", None) };
    // Sem id é um aviso: não tem resposta.
    let Some(id) = v.get("id") else { return ("202 Accepted", None) };
    let certo = |r: Value| json!({ "jsonrpc": "2.0", "id": id, "result": r });
    let r = match v["method"].as_str() {
        Some("initialize") => certo(json!({
            "protocolVersion": v["params"]["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": casa.nome, "version": env!("CARGO_PKG_VERSION") },
            "instructions": casa.aviso,
        })),
        Some("ping") => certo(json!({})),
        Some("tools/list") => certo(json!({ "tools": casa.ferramentas })),
        Some("tools/call") => {
            let nome = v["params"]["name"].as_str().unwrap_or_default();
            let r = if casa.ferramentas.iter().any(|f| f["name"] == nome) {
                (casa.usar)(nome, v["params"]["arguments"].clone())
            } else {
                Err("essa ferramenta não existe".into())
            };
            let (texto, errou) = r.map_or_else(|e| (e, true), |t| (t, false));
            certo(json!({ "content": [{ "type": "text", "text": texto }], "isError": errou }))
        }
        _ => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "método desconhecido" } }),
    };
    ("200 OK", Some(r))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedir(s: &Servidor, cabecalho: &str, corpo: &str) -> String {
        let mut l = TcpStream::connect(s.endereco).unwrap();
        write!(l, "POST /mcp HTTP/1.1\r\n{cabecalho}Content-Length: {}\r\n\r\n{corpo}", corpo.len()).unwrap();
        l.shutdown(std::net::Shutdown::Write).unwrap();
        let mut r = String::new();
        l.read_to_string(&mut r).unwrap();
        r
    }

    #[test]
    fn so_atende_quem_tem_a_senha_e_nunca_uma_pagina() {
        let usar: Usar = Arc::new(|nome, a| if a["certo"] == true { Ok(format!("usou {nome}")) } else { Err("falta algo".into()) });
        let s = Servidor::abrir(NOME, "", 0, "abc".into(), vec![json!({ "name": "ver" })], usar).unwrap();
        let chamar = |nome: &str, certo: bool| {
            json!({ "id": 1, "method": "tools/call", "params": { "name": nome, "arguments": { "certo": certo } } }).to_string()
        };
        let com = "Authorization: Bearer abc\r\n";
        assert!(pedir(&s, com, &chamar("ver", true)).contains("usou ver"));
        assert!(pedir(&s, com, &chamar("ver", false)).contains(r#""isError":true"#));
        assert!(pedir(&s, com, &chamar("apagar", true)).contains("não existe"));
        for ruim in ["", "Authorization: Bearer abd\r\n", "Authorization: Bearer abc\r\nOrigin: https://site.com\r\n"] {
            let r = pedir(&s, ruim, &chamar("ver", true));
            assert!(r.starts_with("HTTP/1.1 403") && !r.contains("usou"), "{r}");
        }
        assert!(pedir(&s, com, r#"{"method":"notifications/initialized"}"#).starts_with("HTTP/1.1 202"));
        assert!(pedir(&s, com, r#"{"id":1,"method":"server/discover"}"#).contains("-32601"));
        assert!(pedir(&s, com, "lixo").starts_with("HTTP/1.1 400"));
        assert!(pedir(&s, "Content-Length: 99999999\r\n", "").is_empty());
        let endereco = s.endereco;
        drop(s);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect_timeout(&endereco, Duration::from_millis(300)).is_err());
    }
}
