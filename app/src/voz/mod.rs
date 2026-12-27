//! O áudio do cliente vira texto aqui mesmo, no computador: nada do áudio sai dele.
//! A transcrição roda em outro processo, o próprio programa com `--transcrever`. Se um arquivo malfeito derrubar o motor,
//! o app continua, e a memória do modelo volta assim que o texto fica pronto.

pub mod modelo;
mod motor;
mod som;

use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject};
use windows::core::Owned;

pub const PEDIDO: &str = "--transcrever";
const SEM_JANELA: u32 = 0x0800_0000;
/// Para o resto do computador não ficar lento.
const SEM_PRESSA: u32 = 0x0000_4000;
const LIMITE: Duration = Duration::from_secs(10 * 60);

/// Onde o modelo está e o que ele faz. Nos testes, é de mentira.
pub trait Voz: Send + Sync {
    fn achar(&self, pasta: &Path) -> Option<PathBuf>;
    /// Demora minutos. `andar` recebe quantos bytes já vieram e devolve falso para parar.
    fn baixar(&self, pasta: &Path, andar: &mut dyn FnMut(u64) -> bool) -> Result<()>;
    /// Demora segundos. Vazio quando não há fala.
    fn transcrever(&self, modelo: &Path, som: &[u8]) -> Result<String, String>;
}

pub struct NoComputador;

impl Voz for NoComputador {
    fn achar(&self, pasta: &Path) -> Option<PathBuf> {
        modelo::achar(pasta)
    }

    fn baixar(&self, pasta: &Path, andar: &mut dyn FnMut(u64) -> bool) -> Result<()> {
        modelo::baixar(pasta, andar)
    }

    fn transcrever(&self, modelo: &Path, som: &[u8]) -> Result<String, String> {
        chamar(modelo, som).unwrap_or_else(|e| {
            tracing::error!(erro = %format!("{e:#}"), "a transcrição não rodou");
            Err("a transcrição não rodou".into())
        })
    }
}

/// Morre junto com o app: senão, o programa ficaria em uso, e a atualização não poderia trocar o arquivo.
fn prender(filho: &std::process::Child) -> Result<Owned<HANDLE>> {
    // SAFETY: o grupo é fechado quando sai da memória. A estrutura vive durante a chamada, e o tamanho é o dela.
    unsafe {
        let grupo = Owned::new(CreateJobObjectW(None, None)?);
        let mut regra = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        regra.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(*grupo, JobObjectExtendedLimitInformation, (&raw const regra).cast(), size_of_val(&regra) as u32)?;
        AssignProcessToJobObject(*grupo, HANDLE(filho.as_raw_handle()))?;
        Ok(grupo)
    }
}

/// Conta só o tempo com o computador ligado: dormir no meio não é demora.
#[derive(Default)]
struct Acordado(Duration);

impl Acordado {
    /// O tempo desde a última olhada. Um salto grande é o computador que dormiu.
    fn passou(&mut self, tempo: Duration) -> Duration {
        self.0 += tempo.min(Duration::from_secs(2));
        self.0
    }
}

fn chamar(modelo: &Path, som: &[u8]) -> Result<Result<String, String>> {
    let mut filho = Command::new(std::env::current_exe()?)
        .arg(PEDIDO)
        .arg(modelo)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(SEM_JANELA | SEM_PRESSA)
        .spawn()?;
    let _grupo = prender(&filho)?;
    let mut saida = filho.stdout.take().context("sem saída")?;
    let leitura = std::thread::spawn(move || {
        let mut texto = String::new();
        let _ = saida.read_to_string(&mut texto);
        texto
    });
    // Se ele cair antes de ler, a saída vem vazia.
    let _ = filho.stdin.take().context("sem entrada")?.write_all(som);
    let (mut olhada, mut acordado) = (Instant::now(), Acordado::default());
    while filho.try_wait()?.is_none() {
        let agora = Instant::now();
        if acordado.passou(agora - std::mem::replace(&mut olhada, agora)) > LIMITE {
            let _ = filho.kill();
            let _ = filho.wait();
            return Ok(Err("a transcrição demorou demais".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let texto = leitura.join().unwrap_or_default();
    Ok(serde_json::from_str(&texto).context("o processo da transcrição caiu")?)
}

/// O outro lado: o áudio entra, sai o texto em JSON.
pub fn no_processo(modelo: &Path) -> ExitCode {
    let ouvir = || -> Result<String> {
        let mut som = vec![];
        std::io::stdin().read_to_end(&mut som)?;
        let som = som::abrir(som)?;
        motor::Modelo::abrir(modelo)?.transcrever(&som)
    };
    let resposta: Result<String, String> = ouvir().map_err(|e| format!("{e:#}"));
    let certo = serde_json::to_string(&resposta).is_ok_and(|t| std::io::stdout().write_all(t.as_bytes()).is_ok());
    if certo { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dormir_no_meio_nao_conta_como_demora() {
        let mut a = Acordado::default();
        assert!(a.passou(Duration::from_secs(8 * 60 * 60)) < LIMITE);
        for _ in 0..12_100 {
            a.passou(Duration::from_millis(50));
        }
        assert!(a.passou(Duration::ZERO) > LIMITE, "acordado, o limite continua valendo");
    }
}
