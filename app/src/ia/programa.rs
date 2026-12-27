//! Chamar um programa de IA instalado pela pessoa, e esperar o que ele responde.

use std::env;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

pub const SEM_JANELA: u32 = 0x0800_0000;
pub const JANELA_PROPRIA: u32 = 0x0000_0010;

pub struct Saida {
    pub certo: bool,
    pub texto: String,
    pub erro: String,
}

/// Procura no PATH e depois em `outras`, para onde os instaladores vão sem avisar o PATH.
pub fn achar(nome: &str, outras: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let do_path = env::var_os("PATH").map(|p| env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    do_path
        .into_iter()
        // Um caminho relativo no PATH acharia programas na pasta atual.
        .filter(|p| p.is_absolute())
        .chain(outras)
        .flat_map(|p| [p.join(format!("{nome}.exe")), p.join(format!("{nome}.cmd"))])
        .find(|p| p.is_file())
}

/// Também os programas que ele abriu: senão, a leitura da saída não termina.
pub fn matar(pid: u32) {
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(SEM_JANELA).output();
}

/// `None` se ele não terminou a tempo.
pub fn esperar(mut filho: Child, entrada: &str, limite: Duration) -> Result<Option<Saida>, String> {
    let ler = |mut de: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = vec![];
            let _ = de.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let texto = ler(Box::new(filho.stdout.take().ok_or("sem saída")?));
    let erro = ler(Box::new(filho.stderr.take().ok_or("sem saída")?));
    // Se ele fechar antes de ler, o motivo vem na saída.
    let _ = filho.stdin.take().ok_or("sem entrada")?.write_all(entrada.as_bytes());

    let comeco = Instant::now();
    let certo = loop {
        if let Some(fim) = filho.try_wait().map_err(|e| format!("não foi possível acompanhar o programa da IA: {e}"))? {
            break fim.success();
        }
        if comeco.elapsed() > limite {
            matar(filho.id());
            let _ = filho.kill();
            let _ = filho.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(Some(Saida { certo, texto: texto.join().unwrap_or_default(), erro: erro.join().unwrap_or_default() }))
}
