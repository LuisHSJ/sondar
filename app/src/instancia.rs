//! Uma janela por vez. Abrir de novo mostra a que já está aberta; `--sair` pede para fechar.
//! Adaptado do Entrelinhas (MIT, veja NOTICE).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use anyhow::Result;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::PCWSTR;

use crate::nome::ID;

#[derive(Debug, Clone, Copy)]
pub enum Pedido {
    Mostrar,
    Sair,
}

pub fn texto_largo(texto: &str) -> Vec<u16> {
    OsStr::new(texto).encode_wide().chain(Some(0)).collect()
}

/// O app instalado usa os nomes simples, que o instalador procura. Outra pasta de dados ganha
/// nomes próprios, para uma cópia de teste não bloquear nem fechar a instalada.
fn sufixo(pasta: Option<&str>) -> String {
    let Some(pasta) = pasta.map(str::trim).filter(|p| !p.is_empty()) else { return String::new() };
    let chave = pasta.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    // FNV-1a: a mesma pasta dá o mesmo nome em qualquer processo.
    let hash = chave.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("-{hash:016x}")
}

fn nome(parte: &str) -> String {
    let pasta = crate::caminhos::pasta_alternativa();
    format!("Local\\{ID}{parte}{}", sufixo(pasta.as_deref().and_then(|p| p.to_str())))
}

/// Enquanto existir, nenhuma outra cópia abre a mesma pasta de dados.
pub struct Trava(HANDLE);

impl Trava {
    /// `None` se o app já está aberto.
    pub fn obter() -> Result<Option<Self>> {
        Self::com_nome(&nome("Aberto"))
    }

    fn com_nome(nome: &str) -> Result<Option<Self>> {
        let largo = texto_largo(nome);
        let trava = Self(unsafe { CreateMutexW(None, false, PCWSTR(largo.as_ptr())) }?);
        let ja_aberto = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        Ok((!ja_aberto).then_some(trava))
    }
}

impl Drop for Trava {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn evento_de(pedido: Pedido) -> String {
    nome(match pedido {
        Pedido::Mostrar => "Mostrar",
        Pedido::Sair => "Sair",
    })
}

/// Avisa o app aberto. Falso se nenhum está ouvindo.
pub fn pedir(pedido: Pedido) -> bool {
    // A pessoa acabou de abrir este processo, então ele pode ceder a vez de vir para a frente.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    sinalizar(&evento_de(pedido))
}

fn sinalizar(evento: &str) -> bool {
    let largo = texto_largo(evento);
    let Ok(handle) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(largo.as_ptr())) }) else { return false };
    unsafe {
        let enviado = SetEvent(handle).is_ok();
        let _ = CloseHandle(handle);
        enviado
    }
}

/// Chama `ao_pedir` a cada pedido recebido, até o app fechar.
pub fn ouvir(pedido: Pedido, ao_pedir: impl Fn() + Send + 'static) -> Result<()> {
    ouvir_evento(&evento_de(pedido), ao_pedir)
}

fn ouvir_evento(evento: &str, ao_pedir: impl Fn() + Send + 'static) -> Result<()> {
    let largo = texto_largo(evento);
    // Criado antes da thread: quando esta função volta, os pedidos já são recebidos.
    let handle = unsafe { CreateEventW(None, false, false, PCWSTR(largo.as_ptr())) }?;
    let endereco = handle.0 as usize;
    std::thread::Builder::new().name("pedidos".into()).spawn(move || {
        let handle = HANDLE(endereco as *mut _);
        while unsafe { WaitForSingleObject(handle, INFINITE) }.0 == 0 {
            ao_pedir();
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn unico(parte: &str) -> String {
        format!("Local\\CrmTeste{parte}{}", std::process::id())
    }

    #[test]
    fn so_o_primeiro_obtem_a_trava() {
        let nome = unico("Trava");
        let primeira = Trava::com_nome(&nome).unwrap();
        assert!(primeira.is_some());
        assert!(Trava::com_nome(&nome).unwrap().is_none());
        drop(primeira);
        assert!(Trava::com_nome(&nome).unwrap().is_some());
    }

    #[test]
    fn a_mesma_pasta_tem_sempre_o_mesmo_nome() {
        assert_eq!(sufixo(None), "");
        assert_eq!(sufixo(Some("  ")), "");
        assert_eq!(sufixo(Some(r"C:\dados\teste")), sufixo(Some("c:/dados/teste/")));
        assert_ne!(sufixo(Some(r"C:\dados\teste")), sufixo(Some(r"C:\dados\outra")));
    }

    #[test]
    fn todo_pedido_chega() {
        let nome = unico("Evento");
        assert!(!sinalizar(&nome));
        let (envia, recebe) = std::sync::mpsc::channel();
        ouvir_evento(&nome, move || envia.send(()).unwrap()).unwrap();
        for _ in 0..2 {
            assert!(sinalizar(&nome));
            recebe.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        }
    }
}
