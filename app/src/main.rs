#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use anyhow::{Result, bail};
use crm::banco::{Perdido, eh_futura, preparar_volta};
use crm::caminhos::Caminhos;
use crm::instancia::{self, Pedido, Trava};
use crm::{nome, registro, ui, voz};

fn main() -> ExitCode {
    // O desinstalador usa isto para fechar o app sem matar o processo.
    if std::env::args().any(|a| a == "--sair") {
        return if instancia::pedir(Pedido::Sair) { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // O próprio app se chama assim para passar um áudio para texto.
    let mut argumentos = std::env::args_os().skip(1);
    if argumentos.next().is_some_and(|a| a == voz::PEDIDO) {
        return argumentos.next().map_or(ExitCode::FAILURE, |modelo| voz::no_processo(modelo.as_ref()));
    }
    match abrir() {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            let detalhe = format!("{erro:#}");
            tracing::error!(erro = %detalhe, "o app não abriu");
            ui::mostrar_erro(&format!("O {} não conseguiu abrir.\n\n{}", nome::NOME, explicar(&detalhe)));
            ExitCode::FAILURE
        }
    }
}

fn abrir() -> Result<()> {
    let Some(_trava) = Trava::obter()? else {
        instancia::pedir(Pedido::Mostrar);
        return Ok(());
    };
    let caminhos = Caminhos::do_usuario()?;
    caminhos.criar()?;
    registro::iniciar(&caminhos.registros);
    tracing::info!(versao = env!("CARGO_PKG_VERSION"), "abrindo");
    match ui::rodar(caminhos.clone()) {
        // Só o banco de verdade: o do modo de teste não tem cópias.
        Err(erro) if erro.downcast_ref::<Perdido>().is_some_and(|p| p.banco() == caminhos.banco) => {
            tracing::error!(erro = %format!("{erro:#}"), "o banco se perdeu");
            if voltar_a_uma_copia(&caminhos, erro)? { ui::rodar(caminhos) } else { Ok(()) }
        }
        outro => outro,
    }
}

/// Oferece a cópia boa mais nova. Falso se a pessoa não quis: nada muda, e o app fecha.
fn voltar_a_uma_copia(caminhos: &Caminhos, erro: anyhow::Error) -> Result<bool> {
    let sumiu = matches!(erro.downcast_ref(), Some(Perdido::Sumiu(_)));
    let pasta = caminhos.copias.display();
    let Some(volta) = preparar_volta(caminhos) else {
        if sumiu {
            bail!("{erro:#}. Nenhuma das cópias em {pasta} pôde ser lida. Para começar do zero, leve os arquivos dessa pasta para outro lugar e abra de novo");
        }
        return Err(erro.context("não há uma cópia de segurança boa para voltar"));
    };
    let quando = chrono::DateTime::parse_from_rfc3339(&volta.copia.criada_em)?.format("%d/%m/%Y, às %H:%M");
    let texto = format!(
        "{}\n\nA cópia de segurança boa mais nova é de {quando}{}. O que foi feito depois dela não volta.\n\nVoltar a essa cópia?\n\n{}\n\nSe responder Não, nada muda e o app fecha. As cópias continuam em:\n{pasta}",
        if sumiu { "O arquivo com os seus dados sumiu ou está vazio." } else { "O arquivo com os seus dados está danificado e não abre." },
        if eh_futura(&volta.copia) { " (o relógio do computador podia estar errado)" } else { "" },
        if sumiu { "Depois, dá para escolher outra em Configurações." } else { "O arquivo danificado fica guardado com outro nome. Depois, dá para escolher outra cópia em Configurações." },
    );
    if !ui::perguntar(&texto) {
        tracing::info!("a pessoa não quis voltar à cópia");
        return Ok(false);
    }
    tracing::info!(copia = volta.copia.arquivo, "voltando à cópia");
    volta.usar(caminhos)?;
    Ok(true)
}

fn explicar(detalhe: &str) -> String {
    let mut texto = format!("Motivo: {detalhe}");
    if detalhe.to_lowercase().contains("webview") {
        texto.push_str("\n\nInstale ou repare o Microsoft Edge WebView2 Runtime pelo site da Microsoft e abra de novo.");
    }
    if let Ok(c) = Caminhos::do_usuario() {
        texto.push_str(&format!("\n\nMais detalhes em:\n{}", c.registros.join(registro::ARQUIVO).display()));
    }
    texto
}
