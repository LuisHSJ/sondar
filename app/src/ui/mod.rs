//! Janela, bandeja e o laço de eventos. O banco fica numa thread própria: a janela nunca espera por ele.

mod atalho;
mod bandeja;
mod janela;
mod sistema;
mod whatsapp;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW};
use windows::core::PCWSTR;

use crate::busca::{Enviar, Novidade};
use crate::canais::aparelho::{self, Telefonia};
use crate::caminhos::Caminhos;
use crate::{copias, teste};
use crate::fontes::Rede;
use crate::fontes::rede::Internet;
use crate::ia::claude::ClaudeCode;
use crate::instancia::{self, Pedido, texto_largo};
use crate::ruas::Ruas;
use crate::ponte::{Efeito, Ponte, Saida, evento_aviso, evento_captura, evento_mudou};
use crate::preferencias::{Janela as Posicao, Preferencias};
use crate::voz::NoComputador;
use bandeja::Bandeja;
use janela::Janela;
use atalho::Escuta;
use sistema::DoWindows;
use whatsapp::JanelaWhatsapp;

/// Tudo que chega ao laço da janela vindo de outras threads.
#[derive(Debug)]
pub enum Aviso {
    Mostrar,
    Sair,
    Responder(String),
    Aplicar(Preferencias),
    FecharWhatsapp,
    /// Os dados são outros: a conversa aberta conta de novo, mesmo sem mudar na tela.
    LerDeNovo,
    /// O texto selecionado quando a pessoa apertou o atalho.
    Capturado(String),
    /// Abre a conversa neste caminho do WhatsApp Web. Vazio: só mostra a janela.
    Whatsapp(String),
    /// O que o leitor viu na janela do WhatsApp.
    Lida(String),
    /// O WhatsApp avisou que chegou mensagem de quem tem este nome.
    Notificada(String),
    /// Um cliente mandou mensagem.
    Respondeu {
        empresa: String,
        /// A mensagem já está no app. Senão, a pessoa precisa abrir a conversa.
        registrada: bool,
    },
    /// Está na hora de uma tarefa.
    Lembrar { titulo: String, texto: String },
}

enum Tarefa {
    Atender(String),
    GuardarPosicao(Posicao),
    Guardar(Novidade),
    Lida(String),
    Notificada(String),
    /// Uma busca em andamento mantém o canal aberto: o fim precisa ser dito.
    Fim,
}

/// De quanto em quanto tempo sem pedidos o app vê se já fez a cópia do dia.
const ESPERA_COPIA: Duration = Duration::from_secs(30 * 60);

pub fn rodar(caminhos: Caminhos) -> Result<()> {
    let (banco, ..) = teste::abrir(&caminhos)?;
    let mut preferencias = Preferencias::ler(&banco)?;
    // Posição ilegível não impede o app de abrir: a janela volta ao centro.
    let posicao = Posicao::ler(&banco).unwrap_or_else(|erro| {
        tracing::warn!(%erro, "posição da janela ignorada");
        None
    });

    drop(banco);

    let laco = EventLoopBuilder::<Aviso>::with_user_event().build();
    let identificador = Arc::new(AtomicIsize::new(0));
    let sistema = Box::new(DoWindows { janela: Arc::clone(&identificador) });
    let rede: Arc<dyn Rede> = Arc::new(Internet::nova());
    let ruas = Arc::new(Ruas::novas(caminhos.mapa.clone(), Arc::clone(&rede), preferencias.ver_mapa)?);
    let (tarefas, trabalhador) = iniciar_trabalhador(
        |enviar| Ponte::nova(caminhos.clone(), sistema, rede, Arc::new(ClaudeCode), telefonia(), Arc::new(NoComputador), enviar),
        laco.create_proxy(),
    )?;

    for (pedido, aviso) in [(Pedido::Mostrar, (|| Aviso::Mostrar) as fn() -> Aviso), (Pedido::Sair, || Aviso::Sair)] {
        let proxy = laco.create_proxy();
        instancia::ouvir(pedido, move || {
            let _ = proxy.send_event(aviso());
        })?;
    }

    let para_ponte = tarefas.clone();
    let mut janela = Janela::criar(&laco, &caminhos, &preferencias, posicao, Arc::clone(&ruas), move |corpo| {
        let _ = para_ponte.send(Tarefa::Atender(corpo));
    })?;

    let pasta_whatsapp = caminhos.whatsapp.clone();
    identificador.store(janela.identificador(), Ordering::Relaxed);

    let proxy = laco.create_proxy();
    let mut bandeja: Option<Bandeja> = None;
    let mut fim = Some((tarefas, trabalhador));
    let ligar_atalho = |p: &Preferencias, proxy: &EventLoopProxy<Aviso>| {
        let proxy = proxy.clone();
        Escuta::iniciar(p.atalho, Arc::new(move |texto| {
            let _ = proxy.send_event(Aviso::Capturado(texto));
        }))
    };
    // A página ainda não abriu: o aviso espera o primeiro pedido dela.
    let (mut escuta, mut pendente) = match ligar_atalho(&preferencias, &proxy) {
        Ok(e) => (e, None),
        Err(erro) => (None, Some(evento_aviso(&format!("O atalho de registrar conversas não funciona: {erro:#}, em Configurações.")))),
    };
    let mut whatsapp: Option<JanelaWhatsapp> = None;
    let mut ultima_leitura = String::new();

    laco.run(move |evento, alvo, fluxo| {
        *fluxo = whatsapp.as_mut().map(|w| w.ler(&proxy)).map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        match evento {
            Event::NewEvents(StartCause::Init) => match Bandeja::criar(proxy.clone()) {
                Ok(b) => bandeja = Some(b),
                // Sem o ícone, fechar a janela fecha o app: senão não haveria como voltar.
                Err(erro) => tracing::error!(erro = %format!("{erro:#}"), "ícone da bandeja não criado"),
            },
            Event::UserEvent(Aviso::Mostrar) => janela.mostrar(),
            Event::UserEvent(Aviso::Sair) => *fluxo = ControlFlow::Exit,
            Event::UserEvent(Aviso::Responder(json)) => {
                janela.responder(&json);
                if let Some(aviso) = pendente.take() {
                    janela.responder(&aviso);
                }
            }
            Event::UserEvent(Aviso::Aplicar(novas)) => {
                janela.aplicar_tema(novas.tema);
                janela.aplicar_tamanho(novas.tamanho_texto);
                ruas.ligar(novas.ver_mapa);
                if novas.atalho != preferencias.atalho {
                    // O antigo sai antes, para o novo poder usar a mesma combinação.
                    drop(escuta.take());
                    match ligar_atalho(&novas, &proxy) {
                        Ok(e) => escuta = e,
                        Err(erro) => janela.responder(&evento_aviso(&format!("O atalho não foi ligado: {erro:#}."))),
                    }
                }
                if !novas.janela_whatsapp {
                    whatsapp = None;
                }
                preferencias = novas;
            }
            Event::UserEvent(Aviso::FecharWhatsapp) => {
                whatsapp = None;
                ultima_leitura.clear();
            }
            Event::UserEvent(Aviso::LerDeNovo) => ultima_leitura.clear(),
            Event::UserEvent(Aviso::Capturado(texto)) => {
                janela.mostrar();
                janela.responder(&evento_captura(&texto));
            }
            Event::UserEvent(Aviso::Whatsapp(caminho)) => {
                let aberta = match &mut whatsapp {
                    Some(w) => {
                        let foi = if caminho.is_empty() { Ok(()) } else { w.abrir(&caminho) };
                        w.mostrar();
                        foi
                    }
                    None => JanelaWhatsapp::criar(alvo, &proxy, &pasta_whatsapp, &caminho).map(|w| whatsapp = Some(w)),
                };
                if let Err(erro) = aberta {
                    tracing::error!(erro = %format!("{erro:#}"), "a janela do WhatsApp não abriu");
                    janela.responder(&evento_aviso(&format!("A janela do WhatsApp não abriu: {erro:#}. Dá para desligar essa janela em Configurações.")));
                }
            }
            Event::UserEvent(Aviso::Lida(leitura)) => {
                // Na maior parte do tempo nada mudou na tela.
                if leitura != ultima_leitura && let Some((tarefas, _)) = &fim {
                    ultima_leitura.clone_from(&leitura);
                    let _ = tarefas.send(Tarefa::Lida(leitura));
                }
            }
            Event::UserEvent(Aviso::Notificada(nome)) => {
                if let Some((tarefas, _)) = &fim {
                    let _ = tarefas.send(Tarefa::Notificada(nome));
                }
            }
            Event::UserEvent(Aviso::Respondeu { empresa, registrada }) => {
                janela.piscar();
                if let Some(b) = &bandeja {
                    b.avisar(&format!("{empresa} mandou mensagem"), if registrada { "A mensagem já está no app." } else { "Abra a conversa para o app registrar." });
                }
            }
            Event::UserEvent(Aviso::Lembrar { titulo, texto }) => {
                janela.piscar();
                if let Some(b) = &bandeja {
                    b.avisar(&titulo, &texto);
                }
            }
            Event::WindowEvent { event, window_id, .. } if window_id != janela.id() => {
                if let (WindowEvent::CloseRequested, Some(w)) = (event, whatsapp.as_ref().filter(|w| w.id() == window_id)) {
                    w.esconder();
                }
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested if preferencias.manter_na_bandeja && bandeja.is_some() => {
                    janela.esconder();
                    if let Some((tarefas, _)) = &fim {
                        let _ = tarefas.send(Tarefa::GuardarPosicao(janela.posicao()));
                    }
                }
                WindowEvent::CloseRequested => *fluxo = ControlFlow::Exit,
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => janela.anotar_posicao(),
                _ => {}
            },
            Event::LoopDestroyed => {
                // Espera o que já foi pedido terminar de ser gravado antes de fechar.
                drop(escuta.take());
                whatsapp = None;
                if let Some((tarefas, trabalhador)) = fim.take() {
                    let _ = tarefas.send(Tarefa::GuardarPosicao(janela.posicao()));
                    janela.soltar_ponte();
                    let _ = tarefas.send(Tarefa::Fim);
                    let _ = trabalhador.join();
                }
                tracing::info!("fechado");
            }
            _ => {}
        }
    })
}

fn iniciar_trabalhador(
    montar: impl FnOnce(Enviar) -> Result<Ponte>,
    proxy: EventLoopProxy<Aviso>,
) -> Result<(mpsc::Sender<Tarefa>, JoinHandle<()>)> {
    let (envia, recebe) = mpsc::channel::<Tarefa>();
    let da_busca = envia.clone();
    let mut ponte = montar(Arc::new(move |novidade| {
        let _ = da_busca.send(Tarefa::Guardar(novidade));
    }))?;
    let thread = std::thread::Builder::new()
        .name("dados".into())
        .spawn(move || {
            // A primeira conferência espera o app terminar de abrir.
            let mut conferir_em = Instant::now() + Duration::from_secs(30);
            loop {
                let ate_conferir = conferir_em.saturating_duration_since(Instant::now());
                let espera = ponte.acordar_em().map_or(ate_conferir, |a| a.min(ate_conferir));
                let tarefa = match recebe.recv_timeout(espera) {
                    Ok(Tarefa::Fim) => break,
                    Ok(tarefa) => Some(tarefa),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                // Uma falha num pedido não pode derrubar os próximos.
                let resultado = catch_unwind(AssertUnwindSafe(|| {
                    if let Some(tarefa) = tarefa {
                        cuidar(&mut ponte, &proxy, tarefa);
                    }
                    for saida in ponte.tocar(chrono::Local::now().naive_local()) {
                        let _ = proxy.send_event(match saida {
                            Saida::Json(json) => Aviso::Responder(json),
                            Saida::Respondeu(empresa) => Aviso::Respondeu { empresa, registrada: true },
                            Saida::Tarefa { titulo, texto } => Aviso::Lembrar { titulo, texto },
                        });
                    }
                    if Instant::now() >= conferir_em {
                        conferir_em = Instant::now() + ESPERA_COPIA;
                        if ponte.teste.is_none() {
                            let feita = copias::diaria(&ponte.banco, &ponte.caminhos);
                            if let Err(erro) = &feita {
                                tracing::error!(erro = %format!("{erro:#}"), "a cópia do dia falhou");
                            }
                            // Para o aviso de Hoje aparecer ou sumir.
                            if !matches!(feita, Ok(None)) {
                                let _ = proxy.send_event(Aviso::Responder(evento_mudou()));
                            }
                        }
                    }
                }));
                if resultado.is_err() {
                    tracing::error!("um pedido falhou de forma inesperada");
                }
            }
            ponte.encerrar_aparelho();
        })
        .context("não foi possível iniciar a thread de dados")?;
    Ok((envia, thread))
}

/// Só na versão de desenvolvimento: `CRM_APARELHO_FALSO` é a pasta de um WhatsApp de mentira.
fn telefonia() -> Arc<dyn Telefonia> {
    #[cfg(debug_assertions)]
    if let Some(pasta) = std::env::var_os("CRM_APARELHO_FALSO") {
        return Arc::new(aparelho::falso::DePasta(pasta.into()));
    }
    Arc::new(aparelho::PorQr)
}

fn cuidar(ponte: &mut Ponte, proxy: &EventLoopProxy<Aviso>, tarefa: Tarefa) {
    match tarefa {
        Tarefa::Fim => {}
        Tarefa::Guardar(Novidade::Escolhida { pedido, o_que, resultado }) => {
            let (json, efeito) = ponte.escolhida(pedido, o_que, resultado);
            responder(proxy, Some(json), efeito);
        }
        Tarefa::Guardar(novidade) => {
            if let Some(json) = ponte.receber(novidade) {
                let _ = proxy.send_event(Aviso::Responder(json));
            }
        }
        Tarefa::Atender(corpo) => {
            let (resposta, efeito) = ponte.atender(&corpo);
            responder(proxy, resposta, efeito);
        }
        Tarefa::Lida(leitura) => {
            if let Some(json) = ponte.lida(&leitura) {
                let _ = proxy.send_event(Aviso::Responder(json));
            }
        }
        Tarefa::Notificada(nome) => {
            if let Some((empresa, json)) = ponte.notificada(&nome) {
                let _ = proxy.send_event(Aviso::Responder(json));
                let _ = proxy.send_event(Aviso::Respondeu { empresa, registrada: false });
            }
        }
        Tarefa::GuardarPosicao(posicao) => {
            if let Err(erro) = posicao.gravar(&ponte.banco) {
                tracing::warn!(%erro, "posição da janela não foi guardada");
            }
        }
    }
}

fn responder(proxy: &EventLoopProxy<Aviso>, resposta: Option<String>, efeito: Option<Efeito>) {
    if let Some(efeito) = efeito {
        let _ = proxy.send_event(match efeito {
            Efeito::AplicarPreferencias(p) => Aviso::Aplicar(p),
            Efeito::TrocarDados(p) => {
                let _ = proxy.send_event(Aviso::FecharWhatsapp);
                Aviso::Aplicar(p)
            }
            Efeito::Restaurados(p) => {
                let _ = proxy.send_event(Aviso::LerDeNovo);
                Aviso::Aplicar(p)
            }
            Efeito::Whatsapp(caminho) => Aviso::Whatsapp(caminho),
        });
    }
    if let Some(json) = resposta {
        let _ = proxy.send_event(Aviso::Responder(json));
    }
}

pub fn mostrar_erro(texto: &str) {
    caixa(texto, MB_OK | MB_ICONERROR);
}

/// Verdadeiro se a pessoa respondeu "Sim".
pub fn perguntar(texto: &str) -> bool {
    caixa(texto, MB_YESNO | MB_ICONWARNING) == IDYES
}

fn caixa(texto: &str, estilo: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (titulo, texto) = (texto_largo(crate::nome::NOME), texto_largo(texto));
    unsafe { MessageBoxW(None, PCWSTR(texto.as_ptr()), PCWSTR(titulo.as_ptr()), estilo | MB_SETFOREGROUND) }
}
