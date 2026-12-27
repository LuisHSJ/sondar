//! Registro de funcionamento em `registros/app.log`. Nunca recebe conteúdo de conversas ou contatos.

use std::fs::{self, File, OpenOptions};
use std::path::Path;
use std::sync::Mutex;

use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

pub const ARQUIVO: &str = "app.log";
const LIMITE: u64 = 2 * 1024 * 1024;

pub fn iniciar(pasta: &Path) {
    let Some(arquivo) = abrir(pasta) else { return };
    let saida = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Mutex::new(arquivo));
    // A biblioteca do WhatsApp pode pôr telefones no que escreve. O que importa dela, o app escreve com as próprias palavras.
    let quem = Targets::new().with_target("crm", Level::INFO).with_target("meu_crm", Level::INFO);
    let _ = tracing_subscriber::registry().with(saida).with(quem).try_init();
    // Só o lugar: a mensagem da falha pode trazer um pedaço do texto que estava sendo lido.
    std::panic::set_hook(Box::new(|info| match info.location() {
        Some(l) => tracing::error!("falha inesperada em {}:{}", l.file(), l.line()),
        None => tracing::error!("falha inesperada"),
    }));
}

fn abrir(pasta: &Path) -> Option<File> {
    let caminho = pasta.join(ARQUIVO);
    if fs::metadata(&caminho).is_ok_and(|m| m.len() > LIMITE) {
        let _ = fs::rename(&caminho, pasta.join("app.anterior.log"));
    }
    OpenOptions::new().create(true).append(true).open(caminho).ok()
}
