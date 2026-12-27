//! Um WhatsApp de mentira, para testar sem conta nenhuma. Não existe na versão instalada.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use anyhow::Result;
use chrono::Utc;

use super::{Aconteceu, Avisar, Desfecho, Linha, Midia, Ordem, Recebida, Telefonia, Tipo};

/// Guarda o que o app pediu. Quem testa decide o que acontece.
#[derive(Default, Clone)]
pub struct Falso {
    pub pedidas: Arc<Mutex<Vec<Ordem>>>,
    /// Com isto, cada envio já termina assim.
    pub desfecho: Arc<Mutex<Option<Desfecho>>>,
    avisar: Arc<Mutex<Option<Avisar>>>,
}

struct LinhaFalsa(Falso);

impl Falso {
    pub fn acontecer(&self, a: Aconteceu) {
        let avisar = self.avisar.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(avisar) = avisar {
            avisar(a);
        }
    }

    pub fn aberto(&self) -> bool {
        self.avisar.lock().unwrap_or_else(PoisonError::into_inner).is_some()
    }
}

impl Telefonia for Falso {
    fn ligar(&self, pasta: &Path, avisar: Avisar) -> Result<Box<dyn Linha>> {
        std::fs::create_dir_all(pasta)?;
        *self.avisar.lock().unwrap_or_else(PoisonError::into_inner) = Some(avisar);
        Ok(Box::new(LinhaFalsa(self.clone())))
    }
}

impl Linha for LinhaFalsa {
    fn pedir(&self, ordem: Ordem) {
        let pronto = match &ordem {
            Ordem::Enviar(e) => self.0.desfecho.lock().unwrap_or_else(PoisonError::into_inner).clone().map(|desfecho| Aconteceu::Resultado { codigo: e.codigo, desfecho }),
            Ordem::Baixar { .. } => None,
            Ordem::Sair => Some(Aconteceu::Saiu(None)),
        };
        self.0.pedidas.lock().unwrap_or_else(PoisonError::into_inner).push(ordem);
        if let Some(a) = pronto {
            self.0.acontecer(a);
        }
    }

    fn fechar(&mut self) {
        *self.0.avisar.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Para o app aberto: lê o que deve acontecer em `comandos.txt`, uma linha por vez, e escreve em `pedidos.txt` o que o app mandou. O último arquivo fica em `enviado.bin`.
/// Comandos: `ler`, `vencer`, `cair`, `voltar`, `sair`, `restringir`, `recusar`, `calar`, `aceitar`, `sem`,
/// `chega <número> <texto>`, `minha <número> <texto>`, `audio <número>`, com o som em `audio.ogg`, `foto <número> <legenda>`, com a foto em `foto.jpg`,
/// `naoabriu <número>`, que o próximo `abriu <número> <texto>` troca pelo texto, `ligou <número>`, `entregue` e `lida`, da última que saiu,
/// e `documento <número> <nome>`, com o conteúdo em `documento.bin`.
pub struct DePasta(pub PathBuf);

struct LinhaDePasta {
    ordens: Option<mpsc::Sender<Ordem>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

const DESENHO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="240" height="240"><path fill="#fff" d="M0 0h24v24H0z"/><path d="M2 2h7v7H2zM15 2h7v7h-7zM2 15h7v7H2zM11 4h2v2h-2zM12 11h3v3h-3zM17 16h4v2h-4zM13 19h2v3h-2z"/></svg>"##;

impl Telefonia for DePasta {
    fn ligar(&self, pasta: &Path, avisar: Avisar) -> Result<Box<dyn Linha>> {
        let (dentro, pasta) = (self.0.clone(), pasta.to_path_buf());
        std::fs::create_dir_all(&dentro)?;
        std::fs::create_dir_all(&pasta)?;
        let (ordens, recebe) = mpsc::channel();
        let thread = std::thread::spawn(move || viver(&dentro, &pasta, &recebe, &avisar));
        Ok(Box::new(LinhaDePasta { ordens: Some(ordens), thread: Some(thread) }))
    }
}

fn viver(dentro: &Path, sessao: &Path, ordens: &mpsc::Receiver<Ordem>, avisar: &Avisar) {
    let conectar = || {
        avisar(Aconteceu::Conectou { numero: Some("5562900000000".into()) });
        avisar(Aconteceu::EmDia);
    };
    let entrou = sessao.join("sessao.db");
    if entrou.exists() {
        conectar();
    } else {
        avisar(Aconteceu::Qr(DESENHO.into()));
    }
    let comandos = dentro.join("comandos.txt");
    let linhas = || std::fs::read_to_string(&comandos).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();
    let (mut lidas, mut n, mut modo) = (linhas().len(), 0, "aceitar".to_owned());
    let (mut ultima, mut fechada) = (String::new(), String::new());
    loop {
        match ordens.recv_timeout(Duration::from_millis(150)) {
            Ok(Ordem::Enviar(e)) => {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dentro.join("pedidos.txt")) {
                    let arquivo = e.arquivo.as_ref().map(|a| format!("|{}|{}|{} bytes", a.nome, a.tipo, a.bytes.len())).unwrap_or_default();
                    let _ = writeln!(f, "{}|{}|{}{arquivo}", chrono::Local::now().format("%H:%M:%S"), e.numero, e.texto.replace('\n', " / "));
                }
                if let Some(a) = &e.arquivo {
                    let _ = std::fs::write(dentro.join("enviado.bin"), a.bytes.as_slice());
                }
                n += 1;
                let desfecho = match modo.as_str() {
                    "recusar" => Desfecho::Recusada("463".into()),
                    "calar" => Desfecho::Duvida("o WhatsApp não confirmou o envio".into()),
                    "sem" => Desfecho::SemWhatsapp,
                    _ => Desfecho::Saiu { mensagem: format!("FALSA{}-{n}", Utc::now().timestamp_millis()), lid: None },
                };
                if let Desfecho::Saiu { mensagem, .. } = &desfecho {
                    ultima.clone_from(mensagem);
                }
                std::thread::sleep(Duration::from_millis(400));
                avisar(Aconteceu::Resultado { codigo: e.codigo, desfecho });
            }
            Ok(Ordem::Baixar { evento, tipo, .. }) => {
                std::thread::sleep(Duration::from_millis(400));
                let nome = match tipo { Tipo::Audio => "audio.ogg", Tipo::Imagem => "foto.jpg", _ => "documento.bin" };
                avisar(Aconteceu::Baixou { evento, bytes: std::fs::read(dentro.join(nome)).map_err(|e| e.to_string()) });
            }
            Ok(Ordem::Sair) => return avisar(Aconteceu::Saiu(None)),
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        for linha in linhas().into_iter().skip(std::mem::replace(&mut lidas, linhas().len())) {
            let (comando, resto) = linha.split_once(' ').unwrap_or((&linha, ""));
            match comando {
                "ler" => {
                    let _ = std::fs::write(&entrou, "falso");
                    conectar();
                }
                "vencer" => avisar(Aconteceu::QrVenceu),
                "cair" => avisar(Aconteceu::Caiu),
                "voltar" => conectar(),
                "sair" => return avisar(Aconteceu::Saiu(Some("O Sondar foi desconectado da conta, pelo celular ou pelo WhatsApp".into()))),
                "restringir" => avisar(Aconteceu::Restringiu("O WhatsApp restringiu a conta para conversas novas".into())),
                "bloquear" => avisar(Aconteceu::Bloqueou { por: std::time::Duration::from_secs(24 * 3600), motivo: "O WhatsApp bloqueou a conta por 24 horas".into() }),
                "entregue" | "lida" => avisar(Aconteceu::Recibo { codigos: vec![ultima.clone()], lida: comando == "lida", em: Utc::now() }),
                "naoabriu" | "abriu" | "ligou" => {
                    let (numero, texto) = resto.split_once(' ').unwrap_or((resto, ""));
                    if comando != "abriu" {
                        n += 1;
                        fechada = format!("FECHADA{}-{n}", Utc::now().timestamp_millis());
                    }
                    let tipo = match comando { "abriu" => Tipo::Texto, "ligou" => Tipo::Ligacao, _ => Tipo::NaoAbriu };
                    avisar(Aconteceu::Chegou(Recebida { codigo: fechada.clone(), numero: Some(numero.into()), lid: None, minha: false, em: Utc::now(), tipo, texto: texto.into(), midia: None }));
                }
                "chega" | "minha" | "audio" | "foto" | "documento" | "contato" | "video" => {
                    let (numero, texto) = resto.split_once(' ').unwrap_or((resto, if comando == "chega" { "oi" } else { "" }));
                    let tipo = match comando { "audio" => Tipo::Audio, "foto" => Tipo::Imagem, "documento" => Tipo::Documento, "contato" => Tipo::Contato, "video" => Tipo::Video, _ => Tipo::Texto };
                    n += 1;
                    avisar(Aconteceu::Chegou(Recebida {
                        codigo: format!("CHEGOU{}-{n}", Utc::now().timestamp_millis()),
                        numero: Some(numero.into()),
                        lid: None,
                        minha: comando == "minha",
                        em: Utc::now(),
                        tipo,
                        texto: if tipo == Tipo::Documento { String::new() } else { texto.replace("\\n", "\n") },
                        midia: matches!(tipo, Tipo::Audio | Tipo::Imagem | Tipo::Documento).then(|| Midia { chave: b"chave".to_vec(), nome: Some(texto.into()), tamanho: 1000, miniatura: None }),
                    }));
                }
                _ => modo = comando.to_owned(),
            }
        }
    }
}

impl Linha for LinhaDePasta {
    fn pedir(&self, ordem: Ordem) {
        if let Some(o) = &self.ordens {
            let _ = o.send(ordem);
        }
    }

    fn fechar(&mut self) {
        drop(self.ordens.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for LinhaDePasta {
    fn drop(&mut self) {
        self.fechar();
    }
}
