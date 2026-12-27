//! Pastas, endereços e janelas de escolha do Windows.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOLDERID_Downloads, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::crm::recebidos;
use crate::instancia::texto_largo;
use crate::ponte::{Escolha, Escolheu, Sistema};

/// `janela` recebe o identificador depois que ela é criada. As escolhas abrem presas a ela.
pub struct DoWindows {
    pub janela: Arc<AtomicIsize>,
}

impl Sistema for DoWindows {
    fn abrir_pasta(&self, pasta: &Path) -> Result<()> {
        if !pasta.is_dir() {
            bail!("a pasta {} ainda não existe", pasta.display());
        }
        executar(w!("explore"), pasta.to_str().context("o caminho da pasta tem caracteres inválidos")?)
    }

    fn abrir_endereco(&self, endereco: &str) -> Result<()> {
        // Segunda barreira: o endereço já foi conferido ao salvar.
        if !["https://", "http://", "tel:+", "mailto:"].iter().any(|p| endereco.to_lowercase().starts_with(p)) {
            bail!("não há um endereço para abrir");
        }
        executar(w!("open"), endereco)
    }

    fn guardar(&self, nome: &str, bytes: &[u8]) -> Result<PathBuf> {
        // Outra pasta de dados é um teste: ele não mexe nos Downloads de ninguém.
        let pasta = match crate::caminhos::pasta_alternativa() {
            Some(p) => p.join("downloads"),
            None => downloads()?,
        };
        std::fs::create_dir_all(&pasta).context("não foi possível usar a pasta Downloads")?;
        recebidos::gravar(&pasta, nome, bytes)
    }

    fn abrir_arquivo(&self, caminho: &Path) -> Result<()> {
        // Segunda barreira.
        if !recebidos::pode_abrir(caminho) {
            bail!("o app não abre esse tipo de arquivo");
        }
        executar(w!("open"), caminho.to_str().context("o caminho do arquivo tem caracteres inválidos")?)
    }

    fn mostrar_na_pasta(&self, caminho: &Path) -> Result<()> {
        self.abrir_pasta(caminho.parent().context("o arquivo não está em nenhuma pasta")?)
    }

    fn escolher(&self, o_que: Escolha, pronto: Escolheu) -> Result<()> {
        let janela = self.janela.load(Ordering::Relaxed);
        // Numa thread só dela: enquanto fica aberta, o app continua guardando o que chega e pode ser fechado.
        std::thread::Builder::new()
            .name("escolha".into())
            .spawn(move || pronto(unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(Into::into).and_then(|()| {
                    let resultado = mostrar_escolha(o_que, HWND(janela as *mut _));
                    CoUninitialize();
                    resultado
                })
            }))
            .context("não foi possível abrir a janela de escolha")?;
        Ok(())
    }
}

fn downloads() -> Result<PathBuf> {
    unsafe {
        let nome = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).context("o Windows não informou a pasta Downloads")?;
        let caminho = nome.to_string();
        CoTaskMemFree(Some(nome.0.cast()));
        Ok(PathBuf::from(caminho?))
    }
}

unsafe fn mostrar_escolha(o_que: Escolha, janela: HWND) -> Result<Option<PathBuf>> {
    unsafe {
        let dialogo: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let base = dialogo.GetOptions()? | FOS_FORCEFILESYSTEM;
        match o_que {
            Escolha::Pasta => {
                dialogo.SetOptions(base | FOS_PICKFOLDERS)?;
                dialogo.SetTitle(w!("Onde guardar as cópias"))?;
            }
            Escolha::Copia => {
                dialogo.SetOptions(base | FOS_FILEMUSTEXIST)?;
                dialogo.SetTitle(w!("Escolha a cópia para restaurar"))?;
                dialogo.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Cópia do CRM"), pszSpec: w!("*.db") }])?;
            }
        }
        if let Err(erro) = dialogo.Show(Some(janela)) {
            return if erro.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(erro.into()) };
        }
        let nome = dialogo.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let caminho = nome.to_string();
        CoTaskMemFree(Some(nome.0.cast()));
        Ok(Some(PathBuf::from(caminho?)))
    }
}

fn executar(verbo: PCWSTR, alvo: &str) -> Result<()> {
    let largo = texto_largo(alvo);
    let codigo = unsafe { ShellExecuteW(None, verbo, PCWSTR(largo.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // O Windows devolve um número maior que 32 quando dá certo.
    if codigo.0 as usize <= 32 {
        bail!("o Windows não abriu {alvo}");
    }
    Ok(())
}
