//! O transcribe.cpp (transcribe.dll), que roda o modelo no processador. Só o processo de transcrição chega aqui.
//! As estruturas vêm do Entrelinhas, reduzidas ao que o app usa.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::{align_of, size_of, transmute_copy, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use anyhow::{Context, Result, bail, ensure};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW};
use windows::core::{HSTRING, PCSTR};

use super::som::TAXA;

const CERTO: c_int = 0;
/// O texto parou antes do fim do áudio, ou começou a se repetir.
const CORTADO: [c_int; 2] = [18, 19];
/// O processador com as instruções mais rápidas que ele tiver e, se não der, o comum.
const PROCESSADOR: [c_int; 2] = [4, 1];
/// Sem "ééé" nem palavra repetida.
const LIMPO: c_int = 2;
/// Trechos assim cabem folgados no que o modelo escreve de uma vez.
const TRECHO: usize = 30 * TAXA;
const MENOR: usize = TAXA;

#[repr(C)]
struct Carga {
    tamanho: u64,
    onde: c_int,
    aparelho: *mut c_void,
    sem_mapa: bool,
    so_dados: bool,
}

#[repr(C)]
struct Sessao {
    tamanho: u64,
    threads: c_int,
    kv: c_int,
    contexto: i32,
}

#[repr(C)]
struct Rodada {
    tamanho: u64,
    tarefa: c_int,
    tempos: c_int,
    pontuacao: c_int,
    numeros: c_int,
    vozes: c_int,
    lingua: *const c_char,
    lingua_destino: *const c_char,
    marcas: bool,
    familia: *const c_void,
    rascunhos: i32,
    vocabulario: *const *const c_char,
    n_vocabulario: i32,
    pedido: *const c_char,
    prefixo: *const c_char,
    estilo: c_int,
}

struct Api {
    dizer: unsafe extern "C" fn(c_int) -> *const c_char,
    tamanho: unsafe extern "C" fn(c_int) -> usize,
    alinhamento: unsafe extern "C" fn(c_int) -> usize,
    preparar: unsafe extern "C" fn(*const c_char) -> c_int,
    carga: unsafe extern "C" fn(*mut Carga),
    sessao: unsafe extern "C" fn(*mut Sessao),
    rodada: unsafe extern "C" fn(*mut Rodada),
    carregar: unsafe extern "C" fn(*const c_char, *const Carga, *mut *mut c_void) -> c_int,
    soltar_modelo: unsafe extern "C" fn(*mut c_void),
    abrir: unsafe extern "C" fn(*mut c_void, *const Sessao, *mut *mut c_void) -> c_int,
    soltar_sessao: unsafe extern "C" fn(*mut c_void),
    rodar: unsafe extern "C" fn(*mut c_void, *const f32, c_int, *const Rodada) -> c_int,
    texto: unsafe extern "C" fn(*const c_void) -> *const c_char,
}

pub struct Modelo {
    api: Api,
    modelo: *mut c_void,
    sessao: *mut c_void,
}

/// Ao lado do programa. No desenvolvimento, `scripts/voz.ps1` põe em `app/voz`.
fn pasta() -> Result<PathBuf> {
    let instalada = std::env::current_exe()?.parent().map(|p| p.join("voz"));
    let daqui = cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("voz"));
    instalada.into_iter().chain(daqui).find(|p| p.join("transcribe.dll").is_file()).context("falta a parte do app que lê áudios. Instale de novo")
}

/// # Safety
/// `T` tem de ser a assinatura da função na versão 0.6.0.
unsafe fn funcao<T: Copy>(m: HMODULE, nome: &CStr) -> Result<T> {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    // SAFETY: o módulo fica carregado até o processo terminar, e o nome acaba em zero.
    let f = unsafe { GetProcAddress(m, PCSTR::from_raw(nome.as_ptr().cast())) }.with_context(|| format!("a transcribe.dll não tem {nome:?}"))?;
    // SAFETY: os dois lados são ponteiros de função do mesmo tamanho.
    Ok(unsafe { transmute_copy(&f) })
}

fn ligar() -> Result<Api> {
    let pasta = pasta()?;
    let caminho = HSTRING::from(pasta.join("transcribe.dll").as_os_str());
    // SAFETY: caminho completo. As outras DLLs só são procuradas na mesma pasta e nas do Windows.
    let m = unsafe { LoadLibraryExW(&caminho, None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) }.context("a transcribe.dll não abriu")?;
    // SAFETY: as assinaturas são as de transcribe.h 0.6.0, e o tamanho das estruturas é conferido abaixo.
    let api = unsafe {
        Api {
            dizer: funcao(m, c"transcribe_status_string")?,
            tamanho: funcao(m, c"transcribe_abi_struct_size")?,
            alinhamento: funcao(m, c"transcribe_abi_struct_align")?,
            preparar: funcao(m, c"transcribe_init_backends")?,
            carga: funcao(m, c"transcribe_model_load_params_init")?,
            sessao: funcao(m, c"transcribe_session_params_init")?,
            rodada: funcao(m, c"transcribe_run_params_init")?,
            carregar: funcao(m, c"transcribe_model_load_file")?,
            soltar_modelo: funcao(m, c"transcribe_model_free")?,
            abrir: funcao(m, c"transcribe_session_init")?,
            soltar_sessao: funcao(m, c"transcribe_session_free")?,
            rodar: funcao(m, c"transcribe_run")?,
            texto: funcao(m, c"transcribe_full_text")?,
        }
    };
    for (qual, tamanho, alinhamento) in
        [(0, size_of::<Carga>(), align_of::<Carga>()), (1, size_of::<Sessao>(), align_of::<Sessao>()), (2, size_of::<Rodada>(), align_of::<Rodada>())]
    {
        // SAFETY: as duas só leem uma tabela fixa.
        let (t, a) = unsafe { ((api.tamanho)(qual), (api.alinhamento)(qual)) };
        ensure!((t, a) == (tamanho, alinhamento), "a transcribe.dll é de outra versão");
    }
    let onde = CString::new(pasta.to_str().context("o caminho do app tem caracteres inválidos")?)?;
    // SAFETY: o texto acaba em zero e vive até o fim da chamada.
    let r = unsafe { (api.preparar)(onde.as_ptr()) };
    ensure!(r == CERTO, "a transcrição não iniciou ({})", api.motivo(r));
    Ok(api)
}

/// # Safety
/// `p` é nulo ou aponta para um texto que acaba em zero.
unsafe fn copiar(p: *const c_char) -> String {
    // SAFETY: garantido por quem chama.
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().trim().to_owned() }
}

impl Api {
    fn motivo(&self, codigo: c_int) -> String {
        // SAFETY: devolve um texto fixo, ou nulo.
        unsafe { copiar((self.dizer)(codigo)) }
    }
}

impl Modelo {
    pub fn abrir(arquivo: &Path) -> Result<Self> {
        let mut m = Self { api: ligar()?, modelo: null_mut(), sessao: null_mut() };
        let arquivo = CString::new(arquivo.to_str().context("o caminho do modelo tem caracteres inválidos")?)?;
        let mut r = CERTO;
        for onde in PROCESSADOR {
            // SAFETY: estruturas zeradas e preenchidas pela própria biblioteca. Os ponteiros vivem durante as chamadas,
            // e o que ela devolve é solto em `drop`.
            unsafe {
                let mut carga = zeroed();
                (m.api.carga)(&mut carga);
                carga.onde = onde;
                r = (m.api.carregar)(arquivo.as_ptr(), &carga, &mut m.modelo);
                if r != CERTO || m.modelo.is_null() {
                    m.soltar();
                    continue;
                }
                let mut sessao = zeroed();
                (m.api.sessao)(&mut sessao);
                r = (m.api.abrir)(m.modelo, &sessao, &mut m.sessao);
            }
            if r == CERTO && !m.sessao.is_null() {
                return Ok(m);
            }
            m.soltar();
        }
        bail!("o modelo não abriu ({})", m.api.motivo(r))
    }

    fn soltar(&mut self) {
        // SAFETY: cada ponteiro é solto uma vez, a sessão antes do modelo.
        unsafe {
            if !self.sessao.is_null() {
                (self.api.soltar_sessao)(self.sessao);
            }
            if !self.modelo.is_null() {
                (self.api.soltar_modelo)(self.modelo);
            }
        }
        (self.sessao, self.modelo) = (null_mut(), null_mut());
    }

    /// Vazio quando não há fala.
    pub fn transcrever(&mut self, som: &[f32]) -> Result<String> {
        let mut partes = vec![];
        for trecho in dividir(som, TRECHO) {
            self.trecho(trecho, &mut partes)?;
        }
        partes.retain(|p| !p.is_empty());
        Ok(partes.join(" "))
    }

    fn trecho(&mut self, som: &[f32], partes: &mut Vec<String>) -> Result<()> {
        // Em silêncio, o modelo pode inventar uma frase.
        if som.iter().all(|a| a.abs() < 0.003) {
            return Ok(());
        }
        let mut som = std::borrow::Cow::Borrowed(som);
        if som.len() < MENOR {
            som.to_mut().resize(MENOR, 0.0);
        }
        // SAFETY: a sessão está aberta, e o som, a língua e os ajustes vivem durante a chamada. O texto é copiado na hora.
        let (r, texto) = unsafe {
            let mut rodada = zeroed();
            (self.api.rodada)(&mut rodada);
            rodada.lingua = c"pt".as_ptr();
            rodada.estilo = LIMPO;
            let r = (self.api.rodar)(self.sessao, som.as_ptr(), c_int::try_from(som.len())?, &rodada);
            (r, if r == CERTO || CORTADO.contains(&r) { copiar((self.api.texto)(self.sessao)) } else { String::new() })
        };
        if CORTADO.contains(&r) && som.len() >= 4 * MENOR {
            for metade in dividir(&som, som.len() / 2 + MENOR) {
                self.trecho(metade, partes)?;
            }
            return Ok(());
        }
        ensure!(r == CERTO, "a transcrição falhou ({})", self.api.motivo(r));
        partes.push(texto);
        Ok(())
    }
}

impl Drop for Modelo {
    fn drop(&mut self) {
        self.soltar();
    }
}

/// Corta no ponto mais quieto do último terço de cada trecho, para não partir uma palavra.
fn dividir(mut som: &[f32], maior: usize) -> Vec<&[f32]> {
    const JANELA: usize = TAXA / 20;
    let mut partes = vec![];
    while som.len() > maior {
        let inicio = maior * 2 / 3;
        let quieto = som[inicio..maior].chunks_exact(JANELA).map(|j| j.iter().map(|a| a * a).sum::<f32>()).enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
        let (parte, resto) = som.split_at(quieto.map_or(maior, |(i, _)| inicio + i * JANELA + JANELA / 2));
        partes.push(parte);
        som = resto;
    }
    partes.push(som);
    partes
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn corta_no_silencio_sem_perder_nada() {
        let mut som = vec![0.5; 70 * TAXA];
        som[25 * TAXA..25 * TAXA + TAXA / 2].fill(0.0);
        let partes = dividir(&som, TRECHO);
        assert!((25 * TAXA..=25 * TAXA + TAXA / 2).contains(&partes[0].len()), "{}", partes[0].len());
        assert!(partes.iter().all(|p| p.len() <= TRECHO));
        assert_eq!(partes.concat(), som);
        assert_eq!(dividir(&[], TRECHO).len(), 1);
    }
}
