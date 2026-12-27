//! O atalho que funciona em qualquer programa: copia o que está selecionado e entrega ao app.

use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_C, VK_CONTROL, VK_F8, VK_LWIN, VK_MENU, VK_R, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT};

use crate::preferencias::Atalho;

const TEXTO: u32 = 13; // CF_UNICODETEXT
/// Acima disto, o que estava copiado não é guardado, e o atalho não mexe na área de transferência.
const LIMITE: usize = 64 * 1024 * 1024;

pub type AoCapturar = Arc<dyn Fn(String) + Send + Sync>;

/// Enquanto existir, o atalho está valendo.
pub struct Escuta {
    thread: u32,
    fim: Option<JoinHandle<()>>,
}

impl Escuta {
    pub fn iniciar(atalho: Atalho, ao_capturar: AoCapturar) -> Result<Option<Self>> {
        let (teclas, tecla) = match atalho {
            Atalho::Desligado => return Ok(None),
            Atalho::CtrlAltR => (MOD_CONTROL | MOD_ALT, VK_R),
            Atalho::CtrlAltC => (MOD_CONTROL | MOD_ALT, VK_C),
            Atalho::CtrlShiftF8 => (MOD_CONTROL | MOD_SHIFT, VK_F8),
        };
        let (envia, recebe) = mpsc::channel();
        let fim = std::thread::Builder::new().name("atalho".into()).spawn(move || escutar(teclas, tecla, &ao_capturar, &envia))?;
        match recebe.recv().context("o atalho não foi ligado")? {
            Some(thread) => Ok(Some(Self { thread, fim: Some(fim) })),
            None => bail!("esse atalho já é usado por outro programa. Escolha outro"),
        }
    }
}

impl Drop for Escuta {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(fim) = self.fim.take() {
            let _ = fim.join();
        }
    }
}

fn escutar(teclas: HOT_KEY_MODIFIERS, tecla: VIRTUAL_KEY, ao_capturar: &AoCapturar, pronto: &mpsc::Sender<Option<u32>>) {
    // SAFETY: só chamadas do Windows, com valores desta thread.
    unsafe {
        if RegisterHotKey(None, 1, teclas | MOD_NOREPEAT, u32::from(tecla.0)).is_err() {
            let _ = pronto.send(None);
            return;
        }
        let _ = pronto.send(Some(GetCurrentThreadId()));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_HOTKEY {
                ao_capturar(copiar_selecao(tecla).unwrap_or_default());
            }
        }
        let _ = UnregisterHotKey(None, 1);
    }
}

fn esperar(limite: Duration, pronto: impl Fn() -> bool) -> bool {
    let fim = Instant::now() + limite;
    while !pronto() {
        if Instant::now() > fim {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    true
}

/// `None` se nada estava selecionado. O que estava copiado antes volta para a área de transferência.
fn copiar_selecao(tecla: VIRTUAL_KEY) -> Option<String> {
    // Num terminal, Ctrl+C pode interromper o que está rodando.
    if em_terminal() {
        return None;
    }
    // Com Ctrl e Alt ainda apertados, o Ctrl+C viraria outro atalho.
    let solta = |t: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(t.0)) } >= 0;
    if !esperar(Duration::from_secs(2), || [tecla, VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN].into_iter().all(solta)) {
        return None;
    }
    let antes = guardar()?;
    let vez = unsafe { GetClipboardSequenceNumber() };
    let teclas = [(VK_CONTROL, false), (VK_C, false), (VK_C, true), (VK_CONTROL, true)].map(|(t, sobe)| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: t, dwFlags: if sobe { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
        },
    });
    if unsafe { SendInput(&teclas, size_of::<INPUT>() as i32) } != teclas.len() as u32 {
        return None;
    }
    if !esperar(Duration::from_millis(800), || unsafe { GetClipboardSequenceNumber() } != vez) {
        return None;
    }
    // Alguns programas escrevem em várias partes.
    std::thread::sleep(Duration::from_millis(60));
    let texto = ler_texto();
    devolver(&antes);
    texto
}

fn em_terminal() -> bool {
    let mut nome = [0u16; 64];
    let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut nome) };
    let nome = String::from_utf16_lossy(&nome[..usize::try_from(n).unwrap_or(0)]);
    ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&nome.as_str())
}

/// Outro programa pode estar usando a área de transferência neste instante.
fn com_area<T>(acao: impl FnOnce() -> Option<T>) -> Option<T> {
    if !esperar(Duration::from_millis(200), || unsafe { OpenClipboard(None) }.is_ok()) {
        return None;
    }
    let r = acao();
    unsafe {
        let _ = CloseClipboard();
    }
    r
}

/// Os bytes de um formato. Só serve para os que ficam em memória comum.
unsafe fn ler(formato: u32) -> Option<Vec<u8>> {
    unsafe {
        let bloco = HGLOBAL(GetClipboardData(formato).ok()?.0);
        let inicio = GlobalLock(bloco).cast::<u8>();
        if inicio.is_null() {
            return None;
        }
        // SAFETY: o bloco é do Windows, está preso e tem este tamanho.
        let bytes = std::slice::from_raw_parts(inicio, GlobalSize(bloco)).to_vec();
        let _ = GlobalUnlock(bloco);
        Some(bytes)
    }
}

fn ler_texto() -> Option<String> {
    let bytes = com_area(|| unsafe { ler(TEXTO) })?;
    let letras: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|l| *l != 0).collect();
    Some(String::from_utf16_lossy(&letras))
}

/// Tudo que estava copiado, em todos os formatos. `None` se não dá para devolver depois.
fn guardar() -> Option<Vec<(u32, Vec<u8>)>> {
    com_area(|| unsafe {
        let (mut formato, mut total, mut tudo) = (0, 0, vec![]);
        loop {
            formato = EnumClipboardFormats(formato);
            if formato == 0 {
                return Some(tudo);
            }
            // Desenhos do Windows não são memória comum. Uma imagem vem também como CF_DIB, que é.
            if matches!(formato, 2 | 3 | 9 | 14 | 0x80..=0x8F | 0x200..=0x3FF) {
                continue;
            }
            // A mesma imagem em dois formatos: devolver os dois desloca a imagem que o Windows monta a partir deles.
            if matches!(formato, 8 | 17) && tudo.iter().any(|(f, _)| matches!(f, 8 | 17)) {
                continue;
            }
            // Um programa pode anunciar um formato e não entregar.
            let Some(bytes) = ler(formato) else { continue };
            total += bytes.len();
            if total > LIMITE {
                return None;
            }
            tudo.push((formato, bytes));
        }
    })
}

fn devolver(antes: &[(u32, Vec<u8>)]) {
    com_area(|| unsafe {
        EmptyClipboard().ok()?;
        for (formato, bytes) in antes {
            let bloco = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).ok()?;
            let inicio = GlobalLock(bloco).cast::<u8>();
            if inicio.is_null() {
                continue;
            }
            // SAFETY: o bloco acabou de ser pedido com este tamanho.
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), inicio, bytes.len());
            let _ = GlobalUnlock(bloco);
            // A partir daqui o bloco é do Windows.
            let _ = SetClipboardData(*formato, Some(HANDLE(bloco.0)));
        }
        Some(())
    });
}
