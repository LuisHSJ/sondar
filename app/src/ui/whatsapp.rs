//! O WhatsApp Web numa janela do app. O app abre a conversa com o texto pronto e lê o que está na tela.
//! Nada aqui clica, digita ou envia: quem envia é a pessoa.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Icon, Window, WindowBuilder, WindowId};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    COREWEBVIEW2_PERMISSION_STATE_DENY, ICoreWebView2_24,
};
use webview2_com::{NotificationReceivedEventHandler, PermissionRequestedEventHandler, take_pwstr};
use windows_core::{Interface, PWSTR};
use wry::{MemoryUsageLevel, NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

use super::Aviso;
use super::bandeja::icone_rgba;
use crate::canais::leitura::LEITOR;

const WHATSAPP: &str = "https://web.whatsapp.com/";
/// Escondida, só chega mensagem na conversa que ficou aberta. O aviso de resposta não depende disto.
const VISIVEL: Duration = Duration::from_secs(2);
const ESCONDIDA: Duration = Duration::from_secs(15);

pub struct JanelaWhatsapp {
    // A ordem importa: a página fecha antes da janela que a contém.
    pagina: WebView,
    janela: Window,
    _contexto: WebContext,
    base: String,
    proxima: Instant,
}

/// Só na versão de desenvolvimento: `CRM_WHATSAPP_FALSO` troca o WhatsApp por uma página de teste neste computador.
fn endereco_base() -> String {
    std::env::var("CRM_WHATSAPP_FALSO").ok().filter(|e| cfg!(debug_assertions) && e.starts_with("http://127.0.0.1:")).unwrap_or_else(|| WHATSAPP.into())
}

fn argumentos() -> String {
    let base = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";
    // A janela principal já usa a porta pedida.
    match std::env::var("CRM_PORTA_DEPURACAO").ok().and_then(|p| p.parse::<u16>().ok()) {
        Some(porta) if cfg!(debug_assertions) => format!("{base} --remote-debugging-port={}", porta + 1),
        _ => base.to_owned(),
    }
}

impl JanelaWhatsapp {
    /// `caminho` vazio abre a lista de conversas.
    pub fn criar(laco: &EventLoopWindowTarget<Aviso>, proxy: &EventLoopProxy<Aviso>, pasta: &Path, caminho: &str) -> Result<Self> {
        let (rgba, l, a) = icone_rgba()?;
        let janela = WindowBuilder::new()
            .with_title("WhatsApp")
            .with_window_icon(Some(Icon::from_rgba(rgba, l, a)?))
            .with_inner_size(LogicalSize::new(1000.0, 720.0))
            .with_min_inner_size(LogicalSize::new(640.0, 480.0))
            .build(laco)
            .context("o Windows não criou a janela")?;
        let base = endereco_base();
        let permitido = base.clone();
        let mut contexto = WebContext::new(Some(pasta.to_path_buf()));
        // Sem `with_ipc_handler`: a página não consegue chamar o app.
        let pagina = WebViewBuilder::new_with_web_context(&mut contexto)
            .with_additional_browser_args(argumentos())
            .with_navigation_handler(move |e| e.starts_with(&permitido))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_url(format!("{base}{caminho}"))
            .build(&janela)
            .context("o WebView2 não iniciou")?;
        ouvir_notificacoes(&pagina, &base, proxy.clone()).context("os avisos do WhatsApp não foram ligados")?;
        Ok(Self { pagina, janela, _contexto: contexto, base, proxima: Instant::now() + VISIVEL })
    }

    pub fn id(&self) -> WindowId {
        self.janela.id()
    }

    pub fn abrir(&self, caminho: &str) -> Result<()> {
        Ok(self.pagina.load_url(&format!("{}{caminho}", self.base))?)
    }

    pub fn mostrar(&mut self) {
        let _ = self.pagina.set_memory_usage_level(MemoryUsageLevel::Normal);
        self.janela.set_visible(true);
        self.janela.set_minimized(false);
        self.janela.set_focus();
        let _ = self.pagina.focus();
        self.proxima = Instant::now() + VISIVEL;
    }

    /// Continua recebendo mensagens, com menos memória.
    pub fn esconder(&self) {
        self.janela.set_visible(false);
        let _ = self.pagina.set_memory_usage_level(MemoryUsageLevel::Low);
    }

    /// Lê a tela, se já está na hora. Devolve quando ler de novo.
    pub fn ler(&mut self, proxy: &EventLoopProxy<Aviso>) -> Instant {
        if Instant::now() >= self.proxima {
            let a_vista = self.janela.is_visible() && !self.janela.is_minimized();
            self.proxima = Instant::now() + if a_vista { VISIVEL } else { ESCONDIDA };
            let proxy = proxy.clone();
            let _ = self.pagina.evaluate_script_with_callback(LEITOR, move |r| {
                let _ = proxy.send_event(Aviso::Lida(r));
            });
        }
        self.proxima
    }
}

/// O app recebe o aviso no lugar do WebView2. Só a permissão de avisos é dada, e só ao WhatsApp.
fn ouvir_notificacoes(pagina: &WebView, base: &str, proxy: EventLoopProxy<Aviso>) -> Result<()> {
    let base = base.to_owned();
    let mut marca = 0;
    // SAFETY: chamadas COM do WebView2, na thread que criou a página.
    unsafe {
        let nucleo = pagina.controller().CoreWebView2()?;
        let permissao = PermissionRequestedEventHandler::create(Box::new(move |_, pedido| {
            let Some(pedido) = pedido else { return Ok(()) };
            let mut tipo = COREWEBVIEW2_PERMISSION_KIND::default();
            pedido.PermissionKind(&mut tipo)?;
            let mut endereco = PWSTR::null();
            pedido.Uri(&mut endereco)?;
            let pode = tipo == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS && take_pwstr(endereco).starts_with(&base);
            pedido.SetState(if pode { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })
        }));
        nucleo.add_PermissionRequested(&permissao, &mut marca)?;
        let aviso = NotificationReceivedEventHandler::create(Box::new(move |_, recebido| {
            let Some(recebido) = recebido else { return Ok(()) };
            let mut titulo = PWSTR::null();
            recebido.Notification()?.Title(&mut titulo)?;
            recebido.SetHandled(true)?;
            // O texto da mensagem nem é lido: só importa de quem é.
            let _ = proxy.send_event(Aviso::Notificada(take_pwstr(titulo)));
            Ok(())
        }));
        nucleo.cast::<ICoreWebView2_24>()?.add_NotificationReceived(&aviso, &mut marca)?;
    }
    Ok(())
}
