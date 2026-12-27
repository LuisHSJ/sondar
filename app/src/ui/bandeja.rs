//! O ícone perto do relógio.

use std::sync::Arc;

use anyhow::{Context, Result};
use tao::event_loop::EventLoopProxy;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{NIF_INFO, NIIF_INFO, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};

use super::Aviso;
use crate::nome::NOME;

const ICONE: &[u8] = include_bytes!("../../assets/icone.png");

pub struct Bandeja {
    icone: TrayIcon,
}

impl Bandeja {
    pub fn criar(proxy: EventLoopProxy<Aviso>) -> Result<Self> {
        let abrir = MenuItem::new(format!("Abrir o {NOME}"), true, None);
        let sair = MenuItem::new("Sair", true, None);
        let menu = Menu::with_items(&[&abrir, &PredefinedMenuItem::separator(), &sair])?;

        let (id_abrir, id_sair) = (abrir.id().clone(), sair.id().clone());
        let do_menu = proxy.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let aviso = if e.id == id_abrir {
                Aviso::Mostrar
            } else if e.id == id_sair {
                Aviso::Sair
            } else {
                return;
            };
            let _ = do_menu.send_event(aviso);
        })));
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = proxy.send_event(Aviso::Mostrar);
            }
        }));

        let (rgba, largura, altura) = icone_rgba()?;
        let icone = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(NOME)
            .with_icon(Icon::from_rgba(rgba, largura, altura)?)
            .build()
            .context("o Windows não aceitou o ícone da bandeja")?;
        Ok(Self { icone })
    }

    /// Um aviso do Windows junto do ícone.
    pub fn avisar(&self, titulo: &str, texto: &str) {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(self.icone.window_handle().cast()),
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        copiar(titulo, &mut d.szInfoTitle);
        copiar(texto, &mut d.szInfo);
        // A biblioteca não diz o número do ícone, que é um dos primeiros. Os outros o Windows recusa.
        let foi = (1..=8).any(|n| {
            d.uID = n;
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) }.as_bool()
        });
        if !foi {
            tracing::warn!("o Windows não mostrou o aviso");
        }
    }
}

/// Corta o que não couber, deixando o zero do fim.
fn copiar(texto: &str, destino: &mut [u16]) {
    let cabe = destino.len() - 1;
    for (d, l) in destino[..cabe].iter_mut().zip(texto.encode_utf16()) {
        *d = l;
    }
}

pub fn icone_rgba() -> Result<(Vec<u8>, u32, u32)> {
    let imagem = image::load_from_memory(ICONE)?.into_rgba8();
    let (largura, altura) = imagem.dimensions();
    Ok((imagem.into_raw(), largura, altura))
}
