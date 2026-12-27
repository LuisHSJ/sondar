//! A janela principal, com a interface dentro do WebView2.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context, Result};
use include_dir::{Dir, include_dir};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::EventLoop;
use tao::platform::windows::WindowExtWindows;
use tao::window::{Icon, Theme as TemaJanela, UserAttentionType, Window, WindowBuilder, WindowId};
use wry::http::{Response, StatusCode, header};
use wry::{
    MemoryUsageLevel, NewWindowResponse, Theme as TemaPagina, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use super::Aviso;
use super::bandeja::icone_rgba;
use crate::caminhos::Caminhos;
use crate::nome::NOME;
use crate::preferencias::{Janela as Posicao, Preferencias, TamanhoTexto, Tema};
use crate::ruas::{Falta, Ruas};

static INTERFACE: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../interface/dist");
const ORIGEM: &str = "https://crm.localhost/";

/// A página não acessa a internet: tudo que ela usa vem de dentro do app. O `connect-src` é para as ruas do mapa, que o app entrega.
const POLITICA: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; media-src data:; connect-src 'self'; \
                        font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// O primeiro grupo é o que o wry usa quando nada é dito. O resto cala os serviços do próprio navegador.
const ARGUMENTOS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                          --disable-background-networking --disable-component-update --disable-domain-reliability --no-pings";

type AoReceber = Rc<RefCell<Option<Box<dyn Fn(String)>>>>;

pub struct Janela {
    // A ordem importa: a página fecha antes da janela que a contém.
    pagina: WebView,
    janela: Window,
    _contexto: WebContext,
    ultima: Posicao,
    ao_receber: AoReceber,
}

impl Janela {
    pub fn criar(
        laco: &EventLoop<Aviso>,
        caminhos: &Caminhos,
        preferencias: &Preferencias,
        posicao: Option<Posicao>,
        ruas: Arc<Ruas>,
        ao_receber: impl Fn(String) + 'static,
    ) -> Result<Self> {
        let tema = preferencias.tema;
        let (rgba, l, a) = icone_rgba()?;
        let janela = WindowBuilder::new()
            .with_title(NOME)
            .with_window_icon(Some(Icon::from_rgba(rgba, l, a)?))
            .with_inner_size(LogicalSize::new(1120.0, 740.0))
            .with_min_inner_size(LogicalSize::new(760.0, 520.0))
            .with_theme(tema_janela(tema))
            .with_visible(false)
            .build(laco)
            .context("o Windows não criou a janela")?;
        restaurar(&janela, posicao);

        let ao_receber: AoReceber = Rc::new(RefCell::new(Some(Box::new(ao_receber))));
        let recebe = Rc::clone(&ao_receber);
        let mut contexto = WebContext::new(Some(caminhos.navegador.clone()));
        let pagina = WebViewBuilder::new_with_web_context(&mut contexto)
            .with_https_scheme(true)
            .with_asynchronous_custom_protocol("crm".into(), move |_, pedido, responder| match pedido.uri().path().strip_prefix("/mapa/") {
                Some(pedaco) => ruas.pedir(pedaco, Box::new(move |r| responder.respond(rua(r)))),
                None => responder.respond(servir(pedido.uri().path())),
            })
            .with_additional_browser_args(argumentos())
            .with_theme(tema_pagina(tema))
            .with_background_color(fundo(janela.theme()))
            .with_devtools(cfg!(debug_assertions))
            .with_default_context_menus(cfg!(debug_assertions))
            .with_browser_accelerator_keys(cfg!(debug_assertions))
            .with_navigation_handler(|endereco| endereco.starts_with(ORIGEM))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(move |pedido| {
                if pedido.uri().to_string().starts_with(ORIGEM)
                    && let Some(f) = recebe.borrow().as_ref()
                {
                    f(pedido.into_body());
                }
            })
            .with_url(ORIGEM)
            .build(&janela)
            .context("o WebView2 não iniciou")?;

        let maximizada = janela.is_maximized();
        let mut nova = Self {
            pagina,
            _contexto: contexto,
            ultima: Posicao { x: 0, y: 0, largura: 0, altura: 0, maximizada },
            janela,
            ao_receber,
        };
        // Maximizada, o tamanho atual é o da tela. O tamanho normal é o que estava guardado.
        match posicao.filter(|_| maximizada) {
            Some(p) => nova.ultima = p,
            None => nova.anotar_posicao(),
        }
        nova.aplicar_tamanho(preferencias.tamanho_texto);
        nova.mostrar();
        Ok(nova)
    }

    pub fn id(&self) -> WindowId {
        self.janela.id()
    }

    pub fn identificador(&self) -> isize {
        self.janela.hwnd()
    }

    pub fn mostrar(&self) {
        let _ = self.pagina.set_memory_usage_level(MemoryUsageLevel::Normal);
        self.janela.set_visible(true);
        self.janela.set_minimized(false);
        self.janela.set_focus();
        let _ = self.pagina.focus();
    }

    pub fn esconder(&self) {
        self.janela.set_visible(false);
        let _ = self.pagina.set_memory_usage_level(MemoryUsageLevel::Low);
    }

    pub fn responder(&self, json: &str) {
        if let Err(erro) = self.pagina.evaluate_script(&format!("window.__receberDoApp?.({json})")) {
            tracing::error!(%erro, "a resposta não chegou à interface");
        }
    }

    /// Chama a atenção na barra de tarefas, se a pessoa está em outro programa.
    pub fn piscar(&self) {
        if !self.janela.is_focused() {
            self.janela.request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    pub fn aplicar_tema(&self, tema: Tema) {
        self.janela.set_theme(tema_janela(tema));
        if let Err(erro) = self.pagina.set_theme(tema_pagina(tema)) {
            tracing::warn!(%erro, "tema não aplicado");
        }
        let _ = self.pagina.set_background_color(fundo(self.janela.theme()));
    }

    pub fn aplicar_tamanho(&self, tamanho: TamanhoTexto) {
        if let Err(erro) = self.pagina.zoom(tamanho.escala()) {
            tracing::warn!(%erro, "tamanho do texto não aplicado");
        }
    }

    /// Guarda o tamanho normal. Minimizada ou maximizada, a medida não serve para reabrir.
    pub fn anotar_posicao(&mut self) {
        self.ultima.maximizada = self.janela.is_maximized();
        if self.ultima.maximizada || self.janela.is_minimized() {
            return;
        }
        if let Ok(p) = self.janela.outer_position() {
            let t = self.janela.inner_size();
            if t.width > 0 && t.height > 0 {
                self.ultima = Posicao { x: p.x, y: p.y, largura: t.width, altura: t.height, maximizada: false };
            }
        }
    }

    pub fn posicao(&self) -> Posicao {
        self.ultima
    }

    /// Depois disto a página não manda mais pedidos, e a thread de dados pode terminar.
    pub fn soltar_ponte(&self) {
        self.ao_receber.borrow_mut().take();
    }
}

fn restaurar(janela: &Window, posicao: Option<Posicao>) {
    let monitores: Vec<_> = janela
        .available_monitors()
        .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
        .collect();
    let Some(p) = posicao.filter(|p| p.cabe_em(&monitores)) else { return };
    janela.set_outer_position(PhysicalPosition::new(p.x, p.y));
    janela.set_inner_size(PhysicalSize::new(p.largura, p.altura));
    if p.maximizada {
        janela.set_maximized(true);
    }
}

/// Só na versão de desenvolvimento: `CRM_PORTA_DEPURACAO` deixa os testes conduzirem a página.
fn argumentos() -> String {
    match std::env::var("CRM_PORTA_DEPURACAO") {
        Ok(porta) if cfg!(debug_assertions) => format!("{ARGUMENTOS} --remote-debugging-port={porta}"),
        _ => ARGUMENTOS.to_owned(),
    }
}

fn tema_janela(tema: Tema) -> Option<TemaJanela> {
    match tema {
        Tema::Sistema => None,
        Tema::Claro => Some(TemaJanela::Light),
        Tema::Escuro => Some(TemaJanela::Dark),
    }
}

fn tema_pagina(tema: Tema) -> TemaPagina {
    match tema {
        Tema::Sistema => TemaPagina::Auto,
        Tema::Claro => TemaPagina::Light,
        Tema::Escuro => TemaPagina::Dark,
    }
}

/// A mesma cor de fundo da interface (`--fundo` em estilo.css), para não piscar ao abrir.
fn fundo(tema: TemaJanela) -> (u8, u8, u8, u8) {
    match tema {
        TemaJanela::Dark => (0x1f, 0x1f, 0x1f, 0xff),
        _ => (0xfa, 0xfa, 0xfa, 0xff),
    }
}

fn servir(caminho: &str) -> Response<Cow<'static, [u8]>> {
    let nome = match caminho.trim_start_matches('/') {
        "" => "index.html",
        outro => outro,
    };
    let (estado, tipo, corpo): (_, _, &'static [u8]) = match INTERFACE.get_file(nome) {
        Some(arquivo) => (StatusCode::OK, tipo_de(nome), arquivo.contents()),
        None => (StatusCode::NOT_FOUND, "text/plain; charset=utf-8", b""),
    };
    montar(estado, tipo, Cow::Borrowed(corpo))
}

fn rua(resultado: Result<Vec<u8>, Falta>) -> Response<Cow<'static, [u8]>> {
    match resultado {
        Ok(bytes) => montar(StatusCode::OK, "application/octet-stream", Cow::Owned(bytes)),
        Err(falta) => montar(
            match falta {
                Falta::Invalido => StatusCode::NOT_FOUND,
                Falta::Desligado => StatusCode::FORBIDDEN,
                Falta::SemRede => StatusCode::BAD_GATEWAY,
            },
            "text/plain; charset=utf-8",
            Cow::Borrowed(b""),
        ),
    }
}

fn montar(estado: StatusCode, tipo: &'static str, corpo: Cow<'static, [u8]>) -> Response<Cow<'static, [u8]>> {
    let mut resposta = Response::new(corpo);
    *resposta.status_mut() = estado;
    let h = resposta.headers_mut();
    h.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(tipo));
    h.insert(header::CONTENT_SECURITY_POLICY, header::HeaderValue::from_static(POLITICA));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, header::HeaderValue::from_static("nosniff"));
    // Sem isto o WebView2 poderia mostrar a interface da versão anterior depois de atualizar.
    h.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    resposta
}

fn tipo_de(nome: &str) -> &'static str {
    match nome.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn serve_a_interface_com_a_politica_de_seguranca() {
        let r = servir("/");
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(r.headers().contains_key(header::CONTENT_SECURITY_POLICY));
        let html = String::from_utf8(r.body().to_vec()).unwrap();
        assert!(html.contains("id=\"raiz\""));
        assert_eq!(servir("/nao-existe.js").status(), StatusCode::NOT_FOUND);
        assert_eq!(servir("/../Cargo.toml").status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn tudo_que_a_pagina_pede_esta_no_app_com_tipo_conhecido() {
        let html = String::from_utf8(servir("/").body().to_vec()).unwrap();
        let pedidos: Vec<_> = html
            .split(['"', '\''])
            .filter(|s| s.starts_with("./") || (s.starts_with('/') && s.len() > 1))
            .map(|s| s.trim_start_matches("./").trim_start_matches('/'))
            .collect();
        assert!(!pedidos.is_empty());
        for p in pedidos {
            assert_eq!(servir(p).status(), StatusCode::OK, "{p}");
            assert_ne!(tipo_de(p), "application/octet-stream", "{p}");
        }
    }
}
