//! Protótipo da janela do WhatsApp: abre, lê a conversa que está na tela e lista o que leu. Não tem função de envio.
//!
//!   cargo run --example janela_whatsapp              página falsa
//!   cargo run --example janela_whatsapp -- real      WhatsApp Web. O login é da pessoa, com um número secundário.
//!   cargo run --example janela_whatsapp -- real estrutura
//!                                                   Mostra como a página é feita, sem textos, nomes nem números.

use std::time::{Duration, Instant};

use anyhow::Context;
use crm::canais::leitura::{self, LEITOR, Tela, Vistas};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DENY, ICoreWebView2_24,
};
use webview2_com::{NotificationReceivedEventHandler, PermissionRequestedEventHandler, take_pwstr};
use windows_core::{Interface, PWSTR};
use wry::{MemoryUsageLevel, NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const WHATSAPP: &str = "https://web.whatsapp.com/";
const FALSA: &str = include_str!("../testes/whatsapp.html");
const ESTRUTURA: &str = include_str!("estrutura.js");
const LISTA: &str = "<!doctype html><meta charset=utf-8><style>body{font:14px 'Segoe UI';margin:12px}p{margin:0 0 6px;white-space:pre-wrap}</style><div id=l></div>";
const INTERVALO: Duration = Duration::from_secs(2);

enum Aviso {
    Leitura(String),
    Notificacao { titulo: String, texto: String },
    Identificacao(String),
    Estrutura(String),
}

fn main() -> anyhow::Result<()> {
    let real = std::env::args().any(|a| a == "real");
    let estrutura = std::env::args().any(|a| a == "estrutura");
    let pasta = crm::caminhos::pasta_alternativa().context("falta a pasta de dados")?.join("prototipo-whatsapp");
    let laco = EventLoopBuilder::<Aviso>::with_user_event().build();
    let proxy = laco.create_proxy();

    let janela = WindowBuilder::new()
        .with_title(if real { "WhatsApp (protótipo)" } else { "WhatsApp falso (protótipo)" })
        .with_inner_size(LogicalSize::new(1000.0, 700.0))
        .with_position(LogicalPosition::new(20.0, 40.0))
        .build(&laco)?;
    let ao_lado = WindowBuilder::new()
        .with_title("O que foi lido")
        .with_inner_size(LogicalSize::new(420.0, 700.0))
        .with_position(LogicalPosition::new(1040.0, 40.0))
        .build(&laco)?;

    let mut contexto = WebContext::new(Some(pasta.join(if real { "whatsapp" } else { "whatsapp-falso" })));
    let mut argumentos = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection".to_owned();
    if let Ok(porta) = std::env::var("CRM_PORTA_DEPURACAO") {
        argumentos += &format!(" --remote-debugging-port={porta}");
    }
    // Sem `with_ipc_handler`: a página não consegue chamar o app.
    let base = WebViewBuilder::new_with_web_context(&mut contexto)
        .with_additional_browser_args(argumentos)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny);
    let pagina = if real {
        base.with_navigation_handler(|e| e.starts_with(WHATSAPP)).with_url(WHATSAPP)
    } else {
        base.with_html(FALSA)
    }
    .build(&janela)?;
    ouvir_notificacoes(&pagina, &laco.create_proxy())?;

    let mut contexto_lista = WebContext::new(Some(pasta.join("lista")));
    let lista = WebViewBuilder::new_with_web_context(&mut contexto_lista).with_html(LISTA).build(&ao_lado)?;
    let mostrar = move |linha: String| {
        println!("{linha}");
        let _ = lista.evaluate_script(&format!(
            "{{const p=document.createElement('p');p.textContent={};document.getElementById('l').append(p);p.scrollIntoView()}}",
            serde_json::Value::String(linha)
        ));
    };

    let mut vistas = Vistas::default();
    let mut ultima = String::new();
    laco.run(move |evento, _, fluxo| {
        let _ = (&contexto, &contexto_lista, &ao_lado);
        match evento {
            Event::NewEvents(StartCause::Init | StartCause::ResumeTimeReached { .. }) => {
                *fluxo = ControlFlow::WaitUntil(Instant::now() + INTERVALO);
                let p = proxy.clone();
                let _ = pagina.evaluate_script_with_callback(LEITOR, move |r| {
                    let _ = p.send_event(Aviso::Leitura(r));
                });
                let p = proxy.clone();
                if ultima.is_empty() {
                    let _ = pagina.evaluate_script_with_callback("navigator.userAgent", move |r| {
                        let _ = p.send_event(Aviso::Identificacao(r));
                    });
                }
            }
            Event::UserEvent(Aviso::Identificacao(quem)) => mostrar(format!("navegador: {quem}")),
            Event::UserEvent(Aviso::Estrutura(json)) => mostrar(serde_json::from_str(&json).unwrap_or(json)),
            Event::UserEvent(Aviso::Notificacao { titulo, texto }) if estrutura => {
                mostrar(format!("NOTIFICAÇÃO: título {} | texto {}", forma(&titulo), forma(&texto)));
            }
            Event::UserEvent(Aviso::Notificacao { titulo, texto }) => mostrar(format!("NOTIFICAÇÃO: {titulo} | {texto}")),
            Event::UserEvent(Aviso::Leitura(resposta)) => {
                let (estado, novas) = match leitura::entender(&resposta) {
                    Some(Tela::Conversa { nome, idioma, mensagens }) => {
                        let telefone = leitura::numero_do_topo(&nome).map(|t| if estrutura { forma(&t) } else { t });
                        let nome = if estrutura { forma(&nome) } else { nome };
                        let hoje = chrono::Local::now().date_naive();
                        let linhas = vistas.novas(mensagens).into_iter().map(|m| {
                            let quando = m.momento(idioma.as_deref(), hoje).map_or(m.hora.clone().unwrap_or_default(), |q| q.to_string());
                            let texto = if estrutura { format!("{} letras", m.texto.chars().count()) } else { m.texto };
                            format!("  {} {quando} {:?}: {}", m.lado.map_or("não sei".into(), |l| format!("{l:?}")), m.tipo, texto)
                        });
                        (format!("conversa: {nome} (telefone no topo: {telefone:?})"), linhas.collect())
                    }
                    Some(outra) => (format!("tela: {outra:?}"), Vec::new()),
                    // Vazia: a página ainda não carregou.
                    None if resposta.is_empty() => return,
                    None => (format!("leitura não reconhecida: {}", resposta.chars().take(200).collect::<String>()), Vec::new()),
                };
                if estado != ultima {
                    if estrutura && estado.starts_with("conversa") {
                        let p = proxy.clone();
                        let _ = pagina.evaluate_script_with_callback(ESTRUTURA, move |r| {
                            let _ = p.send_event(Aviso::Estrutura(r));
                        });
                    }
                    mostrar(estado.clone());
                    ultima = estado;
                }
                novas.into_iter().for_each(&mostrar);
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *fluxo = ControlFlow::Exit,
            // Minimizar serve para medir a memória reduzida e ver se as mensagens continuam chegando.
            Event::WindowEvent { event: WindowEvent::Resized(t), window_id, .. } if window_id == janela.id() => {
                let nivel = if t.width == 0 { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal };
                let _ = pagina.set_memory_usage_level(nivel);
            }
            _ => {}
        }
    })
}

/// "Ana 62" vira "aaa 99": mostra o formato sem mostrar o conteúdo.
fn forma(texto: &str) -> String {
    texto.chars().take(40).map(|c| if c.is_numeric() { '9' } else if c.is_alphabetic() { 'a' } else { c }).collect()
}

/// O app recebe o aviso no lugar do WebView2. Só a permissão de avisos é dada, e só ao WhatsApp.
fn ouvir_notificacoes(pagina: &WebView, proxy: &EventLoopProxy<Aviso>) -> anyhow::Result<()> {
    let proxy = proxy.clone();
    let mut marca = 0;
    // SAFETY: chamadas COM do WebView2, na thread que criou a página.
    unsafe {
        let nucleo = pagina.controller().CoreWebView2()?;
        let permissao = PermissionRequestedEventHandler::create(Box::new(|_, pedido| {
            let Some(pedido) = pedido else { return Ok(()) };
            let mut tipo = COREWEBVIEW2_PERMISSION_KIND::default();
            pedido.PermissionKind(&mut tipo)?;
            let mut endereco = PWSTR::null();
            pedido.Uri(&mut endereco)?;
            let pode = tipo == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS && take_pwstr(endereco).starts_with(WHATSAPP);
            pedido.SetState(if pode { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })
        }));
        nucleo.add_PermissionRequested(&permissao, &mut marca)?;
        let aviso = NotificationReceivedEventHandler::create(Box::new(move |_, recebido| {
            let Some(recebido) = recebido else { return Ok(()) };
            let n = recebido.Notification()?;
            let (mut titulo, mut texto) = (PWSTR::null(), PWSTR::null());
            n.Title(&mut titulo)?;
            n.Body(&mut texto)?;
            recebido.SetHandled(true)?;
            let _ = proxy.send_event(Aviso::Notificacao { titulo: take_pwstr(titulo), texto: take_pwstr(texto) });
            Ok(())
        }));
        nucleo.cast::<ICoreWebView2_24>()?.add_NotificationReceived(&aviso, &mut marca)?;
    }
    Ok(())
}
