//! O WhatsApp de verdade, com a biblioteca whatsapp-rust. Os registros não levam telefone nem texto de mensagem.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use tokio::sync::{mpsc as canal, oneshot};
use whatsapp_rust::download::DownloadLimits;
use whatsapp_rust::media::{DocumentOptions, ImageOptions, document_message, image_message};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::download::MediaType;
use whatsapp_rust::wacore::proto_helpers::MessageBuilderExt;
use whatsapp_rust::wacore::stanza::call::elsewhere_outcome;
use whatsapp_rust::wacore::store::DevicePropsOverride;
use whatsapp_rust::wacore::types::call::CallAction;
use whatsapp_rust::wacore::types::events::UnavailableType;
use whatsapp_rust::wacore::types::presence::ReceiptType;
use whatsapp_rust::wacore::types::wire_enums::DecryptFailMode;
use whatsapp_rust::wacore_binary::JidExt as _;
use whatsapp_rust::{PresencePolicy, SendOptions, SendRequest, UploadOptions};

use super::{Aconteceu, Avisar, Desfecho, Envio, Linha, Midia, Ordem, Recebida, Telefonia, Tipo, botoes};
use crate::crm::arquivos::{self, Arquivo};
use crate::crm::recebidos;

const CONFIRMACAO: Duration = Duration::from_secs(30);
const DESPEDIDA: Duration = Duration::from_secs(10);
const FECHAR: Duration = Duration::from_secs(12);
const DOWNLOAD: Duration = Duration::from_secs(90);
const PREPARAR: Duration = Duration::from_secs(60);
/// 16 MB numa internet de 1 mega por segundo.
const SUBIR: Duration = Duration::from_secs(180);
/// O WhatsApp aceita até 16 MB de áudio. Cifrado, ele vem um pouco maior.
const MAIOR: u64 = 16 * 1024 * 1024;
/// A biblioteca aninha muitas chamadas, e a pilha comum do Windows é pequena.
const PILHA: usize = 8 * 1024 * 1024;

pub struct PorQr;

struct Ligada {
    ordens: Option<canal::UnboundedSender<Ordem>>,
    fim: mpsc::Receiver<()>,
}

/// Quem espera a confirmação de cada mensagem. Com erro, vem o código.
type Esperas = Arc<Mutex<HashMap<String, oneshot::Sender<Option<String>>>>>;
/// As ligações que estão tocando agora: de quem é cada uma.
type Tocando = Arc<Mutex<HashMap<String, Jid>>>;

impl Telefonia for PorQr {
    fn ligar(&self, pasta: &Path, avisar: Avisar) -> Result<Box<dyn Linha>> {
        std::fs::create_dir_all(pasta).context("não foi possível criar a pasta do login")?;
        let sessao = pasta.join("sessao.db");
        let (ordens, recebe) = canal::unbounded_channel();
        let (acabou, fim) = mpsc::channel();
        std::thread::Builder::new().name("aparelho".into()).stack_size(PILHA).spawn(move || {
            let _acabou = acabou;
            let feito = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_stack_size(PILHA)
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|rt| {
                    let r = rt.block_on(viver(sessao, recebe, avisar.clone()));
                    rt.shutdown_timeout(Duration::from_secs(3));
                    r
                });
            if let Err(erro) = feito {
                tracing::error!(erro = %format!("{erro:#}"), "a conexão com o WhatsApp não abriu");
            }
            avisar(Aconteceu::Terminou);
        })?;
        Ok(Box::new(Ligada { ordens: Some(ordens), fim }))
    }
}

impl Linha for Ligada {
    fn pedir(&self, ordem: Ordem) {
        if let Some(o) = &self.ordens {
            let _ = o.send(ordem);
        }
    }

    fn fechar(&mut self) {
        if self.ordens.take().is_some() && self.fim.recv_timeout(FECHAR) == Err(mpsc::RecvTimeoutError::Timeout) {
            tracing::warn!("a conexão com o WhatsApp demorou para fechar");
        }
    }
}

impl Drop for Ligada {
    fn drop(&mut self) {
        self.fechar();
    }
}

async fn viver(sessao: PathBuf, mut ordens: canal::UnboundedReceiver<Ordem>, avisar: Avisar) -> Result<()> {
    let esperas = Esperas::default();
    let (para, de, tocando) = (avisar.clone(), Arc::clone(&esperas), Tocando::default());
    let robo = Bot::builder()
        .with_backend(SqliteStore::open(sessao.to_str().context("o caminho da pasta tem caracteres inválidos")?).await?)
        // Aparece com o nome verdadeiro em Aparelhos conectados.
        .with_device_props(DevicePropsOverride::new().with_os(crate::nome::NOME))
        // Sem isto o celular pararia de avisar das mensagens novas.
        .with_presence_policy(PresencePolicy::Manual)
        .skip_history_sync()
        .on_event(move |e, c| evento(para.clone(), Arc::clone(&de), Arc::clone(&tocando), e, c))
        .build()
        .await?;
    let c = robo.client();
    let mut rodando = tokio::spawn(robo.run());
    loop {
        tokio::select! {
            fim = &mut rodando => {
                tracing::info!(fim = ?fim.ok(), "a conexão com o WhatsApp terminou");
                return Ok(());
            }
            ordem = ordens.recv() => match ordem {
                Some(Ordem::Enviar(e)) => {
                    let (c, esperas, avisar) = (Arc::clone(&c), Arc::clone(&esperas), avisar.clone());
                    tokio::spawn(async move {
                        let codigo = e.codigo;
                        let desfecho = enviar(&c, &esperas, e).await;
                        avisar(Aconteceu::Resultado { codigo, desfecho });
                    });
                }
                Some(Ordem::Baixar { evento, tipo, chave }) => {
                    let (c, avisar) = (Arc::clone(&c), avisar.clone());
                    tokio::spawn(async move {
                        let bytes = tokio::time::timeout(DOWNLOAD, baixar(&c, tipo, &chave)).await.unwrap_or_else(|_| Err(anyhow!("demorou demais")));
                        avisar(Aconteceu::Baixou { evento, bytes: bytes.map_err(|e| format!("{e:#}")) });
                    });
                }
                Some(Ordem::Sair) => {
                    let certo = tokio::time::timeout(DESPEDIDA, c.logout()).await.is_ok_and(|r| matches!(r.deregistration, DeregistrationOutcome::Confirmed));
                    avisar(Aconteceu::Saiu((!certo).then(|| "Não deu para confirmar com o WhatsApp. Remova o Sondar também no celular, em Aparelhos conectados".into())));
                    break;
                }
                None => {
                    let _ = tokio::time::timeout(DESPEDIDA, c.shutdown()).await;
                    break;
                }
            }
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), rodando).await;
    Ok(())
}

async fn baixar(c: &Client, tipo: Tipo, chave: &[u8]) -> Result<Vec<u8>> {
    // O caminho vem de quem mandou, e é posto depois do endereço do WhatsApp. Sem a barra, levaria a outro lugar.
    macro_rules! baixar {
        ($mensagem:ty, $maior:expr) => {{
            let m = <$mensagem>::decode_from_slice(chave).map_err(|_| anyhow!("a chave do arquivo está estragada"))?;
            anyhow::ensure!(m.direct_path.as_deref().is_some_and(|p| p.starts_with('/')) && m.media_key.is_some(), "o arquivo veio sem o caminho para baixar");
            c.download(&m, DownloadLimits::new($maior + 1024, $maior)).await.map_err(|e| anyhow!("{e}"))
        }};
    }
    match tipo {
        Tipo::Audio => baixar!(wa::message::AudioMessage, MAIOR),
        Tipo::Imagem => baixar!(wa::message::ImageMessage, MAIOR),
        Tipo::Documento => baixar!(wa::message::DocumentMessage, recebidos::MAIOR_DOCUMENTO),
        _ => Err(anyhow!("essa mensagem não tem arquivo")),
    }
}

/// Põe o arquivo no servidor do WhatsApp, cifrado, e monta a mensagem. Quem recebe ainda não vê nada.
async fn com_arquivo(c: &Client, a: Arquivo, legenda: String) -> Result<wa::Message> {
    let tipo = if a.foto() { MediaType::Image } else { MediaType::Document };
    let subiu = c.upload(a.bytes.to_vec(), tipo, UploadOptions::new()).await.map_err(|e| {
        tracing::warn!(erro = ?e, "um arquivo não subiu");
        anyhow!("o arquivo não chegou ao WhatsApp. Confira a internet e tente de novo")
    })?;
    let legenda = Some(legenda).filter(|l| !l.is_empty());
    if !a.foto() {
        let mut o = DocumentOptions::default();
        (o.mimetype, o.title, o.file_name, o.caption) = (Some(a.tipo), Some(a.nome.clone()), Some(a.nome), legenda);
        return Ok(document_message(subiu, o));
    }
    let mut o = ImageOptions::default();
    (o.mimetype, o.jpeg_thumbnail, o.caption) = (Some(a.tipo), a.miniatura, legenda);
    let mut m = image_message(subiu, o);
    if let (Some((largura, altura)), Some(i)) = (arquivos::medidas(&a.bytes), m.image_message.as_option_mut()) {
        (i.width, i.height) = (Some(largura), Some(altura));
    }
    Ok(m)
}

async fn enviar(c: &Client, esperas: &Esperas, e: Envio) -> Desfecho {
    // Até aqui nada saiu: qualquer falha pode ser tentada de novo.
    let limite = PREPARAR + if e.arquivo.is_some() { SUBIR } else { Duration::ZERO };
    let pronta = async {
        let achados = c.contacts().is_on_whatsapp(&[Jid::pn(e.numero.as_str())]).await.map_err(|e| anyhow!("{e}"))?;
        let r = achados.into_iter().next().context("o WhatsApp não respondeu sobre esse número")?;
        if !r.is_registered {
            return Ok(None);
        }
        // O WhatsApp devolve a forma certa, com ou sem o nono dígito.
        let jid = if r.jid.is_pn() { r.jid.to_non_ad() } else { r.pn_jid.clone().unwrap_or_else(|| Jid::pn(e.numero.as_str())) };
        let mensagem = match e.arquivo {
            Some(a) => com_arquivo(c, a, e.texto).await?,
            None => wa::Message::text(e.texto),
        };
        anyhow::Ok(Some((jid, r.lid.as_ref().map(|l| l.user.to_string()), mensagem)))
    };
    let (jid, lid, mensagem) = match tokio::time::timeout(limite, pronta).await {
        Ok(Ok(Some(p))) => p,
        Ok(Ok(None)) => return Desfecho::SemWhatsapp,
        Ok(Err(erro)) => return Desfecho::NaoSaiu(format!("{erro:#}")),
        Err(_) => return Desfecho::NaoSaiu("o WhatsApp demorou para responder".into()),
    };
    let id = c.generate_message_id();
    let codigo = id.to_string();
    let (confirma, espera) = oneshot::channel();
    trancar(esperas).insert(codigo.clone(), confirma);
    let pedido = SendRequest::new(&jid, mensagem).with_options(SendOptions::default().with_message_id(id));
    let desfecho = match tokio::time::timeout(CONFIRMACAO, c.send(pedido)).await {
        Err(_) => Desfecho::Duvida("o WhatsApp demorou para responder".into()),
        Ok(Err(erro)) => Desfecho::Duvida(erro.to_string()),
        Ok(Ok(_)) => match tokio::time::timeout(CONFIRMACAO, espera).await {
            Ok(Ok(None)) => Desfecho::Saiu { mensagem: codigo.clone(), lid },
            Ok(Ok(Some(erro))) => Desfecho::Recusada(erro),
            _ => Desfecho::Duvida("o WhatsApp não confirmou o envio".into()),
        },
    };
    trancar(esperas).remove(&codigo);
    desfecho
}

fn trancar<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn evento(avisar: Avisar, esperas: Esperas, tocando: Tocando, e: Arc<Event>, c: Arc<Client>) {
    match &*e {
        Event::PairingQrCode(q) => match qrcode::QrCode::new(q.code.as_bytes()) {
            Ok(q) => avisar(Aconteceu::Qr(q.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).build())),
            Err(erro) => tracing::error!(%erro, "o QR code não pôde ser desenhado"),
        },
        Event::PairingQrCodesExhausted(_) => avisar(Aconteceu::QrVenceu),
        Event::PairError(_) => avisar(Aconteceu::NaoPareou),
        Event::Connected(_) => {
            tracing::info!("WhatsApp conectado");
            avisar(Aconteceu::Conectou { numero: c.pn().map(|j| j.user.to_string()) });
            // A conta pode já ter chegado restrita.
            match c.mex().fetch_reachout_timelock().await {
                Ok(t) if t.is_active == Some(true) => avisar(Aconteceu::Restringiu("A conta está restrita para conversas novas".into())),
                Ok(_) => {}
                Err(erro) => tracing::warn!(%erro, "não deu para consultar restrições da conta"),
            }
        }
        Event::OfflineSyncCompleted(_) => avisar(Aconteceu::EmDia),
        Event::Disconnected(d) => {
            tracing::info!(motivo = %d.reason, "a conexão com o WhatsApp caiu");
            avisar(Aconteceu::Caiu);
        }
        Event::LoggedOut(l) => {
            tracing::warn!(motivo = ?l.reason, "o aparelho saiu da conta");
            avisar(Aconteceu::Saiu(Some(match l.reason {
                whatsapp_rust::types::events::ConnectFailureReason::AccountLocked => "O WhatsApp bloqueou a conta. Abra o WhatsApp no celular para ver o que fazer",
                _ => "O Sondar foi desconectado da conta, pelo celular ou pelo WhatsApp",
            }.into())));
        }
        Event::StreamReplaced(_) => avisar(Aconteceu::Atrapalhou("Este login foi usado em outro lugar ao mesmo tempo".into())),
        Event::TemporaryBan(b) => {
            tracing::warn!(codigo = ?b.code, "bloqueio temporário");
            avisar(Aconteceu::Bloqueou { por: b.expire, motivo: format!("O WhatsApp bloqueou a conta por {}", duracao(b.expire)) });
        }
        // Só "não ativa" libera: sem essa certeza, para.
        Event::ReachoutTimelockUpdate(r) if r.state.is_active == Some(false) => {}
        Event::ReachoutTimelockUpdate(_) => avisar(Aconteceu::Restringiu("O WhatsApp restringiu a conta para conversas novas".into())),
        Event::ConnectFailure(f) => tracing::warn!(motivo = ?f.reason, "o WhatsApp recusou a conexão"),
        Event::ClientOutdated(_) => avisar(Aconteceu::Atrapalhou("O WhatsApp mudou e pede uma versão mais nova do Sondar".into())),
        Event::ServerAck(a) if a.class.as_deref() == Some("message") => {
            if let Some(espera) = trancar(&esperas).remove(&a.id) {
                let _ = espera.send(a.error.clone());
            } else if let Some(codigo) = &a.error {
                avisar(Aconteceu::Restringiu(format!("O WhatsApp recusou uma mensagem, código {codigo}")));
            }
        }
        Event::Messages(lote) => {
            for m in lote {
                if let Some(r) = recebida(&c, m).await {
                    avisar(Aconteceu::Chegou(r));
                }
            }
        }
        // A biblioteca pede a mensagem de novo. Se ela vier, entra no lugar deste aviso.
        Event::UndecryptableMessage(u) => {
            tracing::warn!("chegou uma mensagem que não deu para abrir");
            if merece_aviso(u.info.source.is_from_me, u.decrypt_fail_mode, u.unavailable_type) && let Some(r) = sem_abrir(&c, &u.info).await {
                avisar(Aconteceu::Chegou(r));
            }
        }
        Event::Receipt(r) if !r.source.is_group && !r.source.is_from_me => {
            if let Some(lida) = leitura(&r.r#type) {
                let codigos = r.message_ids.iter().map(ToString::to_string).collect();
                avisar(Aconteceu::Recibo { codigos, lida, em: hora(&r.timestamp) });
            }
        }
        Event::IncomingCall(l) => {
            let id = l.action.call_id();
            match &l.action {
                CallAction::Offer { .. } if l.group.is_none() => _ = trancar(&tocando).insert(id.to_owned(), l.from.clone()),
                CallAction::Terminate { reason, .. } => {
                    let de = trancar(&tocando).remove(id);
                    if let Some(de) = de.filter(|_| elsewhere_outcome(reason.as_deref()).is_none()) {
                        ligou(&c, &avisar, &de, id, l.timestamp.as_ref().map_or_else(chrono::Utc::now, hora)).await;
                    }
                }
                _ => {}
            }
        }
        // Tocou com o app fechado, ou já veio terminada.
        Event::MissedCall(l) => ligou(&c, &avisar, &l.from, &l.call_id, hora(&l.timestamp)).await,
        // Atendida ou recusada no celular.
        Event::CallEndedElsewhere(l) => _ = trancar(&tocando).remove(&l.call_id),
        _ => {}
    }
}

fn duracao(d: Duration) -> String {
    match d.as_secs() / 60 {
        m if m < 60 => format!("{} minutos", m.max(1)),
        m => format!("{} horas", m.div_ceil(60)),
    }
}

fn hora(t: &whatsapp_rust::Timestamp) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp_millis(t.as_millis()).unwrap_or_else(chrono::Utc::now)
}

/// Se o recibo diz que a mensagem foi lida, ou só entregue. `None`: não diz nada disso.
fn leitura(t: &ReceiptType) -> Option<bool> {
    match t {
        ReceiptType::Delivered => Some(false),
        ReceiptType::Read | ReceiptType::Played => Some(true),
        _ => None,
    }
}

/// O WhatsApp esconde as falhas do que não é mensagem, como uma reação ou uma edição. A que a própria pessoa mandou não é resposta de ninguém.
fn merece_aviso(minha: bool, falha: DecryptFailMode, tipo: UnavailableType) -> bool {
    !minha && falha == DecryptFailMode::Show && tipo != UnavailableType::Bot
}

/// O telefone, quando se sabe, e o código interno.
async fn quem(c: &Client, jids: &[Option<&Jid>]) -> Option<(Option<String>, Option<String>)> {
    let achar = |lid: bool| jids.iter().flatten().find(|j| if lid { j.is_lid() } else { j.is_pn() }).map(|j| j.user.to_string());
    let (mut numero, lid) = (achar(false), achar(true));
    if numero.is_none() && let Some(l) = &lid {
        numero = c.get_lid_pn_entry(&Jid::lid(l.as_str())).await.ok().flatten().map(|e| e.phone_number.to_string());
    }
    (numero.is_some() || lid.is_some()).then_some((numero, lid))
}

async fn sem_abrir(c: &Client, info: &MessageInfo) -> Option<Recebida> {
    let s = &info.source;
    if s.is_group || s.chat.is_status_broadcast() {
        return None;
    }
    let (numero, lid) = quem(c, &[Some(&s.sender), s.sender_alt.as_ref()]).await?;
    Some(Recebida { codigo: info.id.to_string(), numero, lid, minha: false, em: hora(&info.timestamp), tipo: Tipo::NaoAbriu, texto: String::new(), midia: None })
}

async fn ligou(c: &Client, avisar: &Avisar, de: &Jid, id: &str, em: chrono::DateTime<chrono::Utc>) {
    if let Some((numero, lid)) = quem(c, &[Some(de)]).await {
        avisar(Aconteceu::Chegou(Recebida { codigo: format!("ligacao:{id}"), numero, lid, minha: false, em, tipo: Tipo::Ligacao, texto: String::new(), midia: None }));
    }
}

/// `None`: grupo, status, canal, ou algo que não é mensagem de gente, como uma reação.
async fn recebida(c: &Client, m: &InboundMessage) -> Option<Recebida> {
    let s = &m.info.source;
    if s.is_group {
        return None;
    }
    // Na mensagem escrita pelo celular, a conversa é com quem recebe.
    let outros = if s.is_from_me { [Some(&s.chat), s.recipient_alt.as_ref()] } else { [Some(&s.sender), s.sender_alt.as_ref()] };
    let (numero, lid) = quem(c, &outros).await?;
    let (tipo, texto, midia) = conteudo(&m.message)?;
    Some(Recebida { codigo: m.info.id.to_string(), numero, lid, minha: s.is_from_me, em: hora(&m.info.timestamp), tipo, texto, midia })
}

/// Só o que uma pessoa manda para dizer algo. Edição, reação, enquete e avisos do próprio WhatsApp ficam de fora.
fn conteudo(m: &wa::Message) -> Option<(Tipo, String, Option<Midia>)> {
    let base = m.get_base_message();
    let junto = |partes: &[Option<&String>]| partes.iter().flatten().map(|p| p.trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
    Some(if let Some(a) = base.audio_message.as_option() {
        (Tipo::Audio, String::new(), Some(Midia { chave: a.encode_to_vec(), ..Midia::default() }))
    } else if let Some(i) = base.image_message.as_option() {
        let midia = Midia { chave: i.encode_to_vec(), nome: None, tamanho: i.file_length.unwrap_or_default(), miniatura: i.jpeg_thumbnail.clone() };
        // Quem manda para ver uma vez não quer que fique guardada.
        (Tipo::Imagem, i.caption.clone().unwrap_or_default(), Some(midia).filter(|_| !m.is_view_once()))
    } else if let Some(d) = base.document_message.as_option() {
        let nome = d.file_name.clone().or_else(|| d.title.clone());
        let midia = Midia { chave: d.encode_to_vec(), nome: nome.clone(), tamanho: d.file_length.unwrap_or_default(), miniatura: d.jpeg_thumbnail.clone() };
        // O WhatsApp às vezes repete o nome na legenda.
        (Tipo::Documento, d.caption.clone().filter(|l| Some(l) != nome.as_ref()).unwrap_or_default(), Some(midia))
    } else if let Some(v) = base.video_message.as_option().or_else(|| base.ptv_message.as_option()) {
        (Tipo::Video, v.caption.clone().unwrap_or_default(), None)
    } else if let Some(k) = base.contact_message.as_option() {
        (Tipo::Contato, contato(k), None)
    } else if let Some(k) = base.contacts_array_message.as_option() {
        (Tipo::Contato, k.contacts.iter().map(contato).collect::<Vec<_>>().join("; "), None)
    } else if base.sticker_message.is_set() {
        (Tipo::Figurinha, String::new(), None)
    } else if let Some(l) = base.location_message.as_option() {
        (Tipo::Localizacao, junto(&[l.name.as_ref(), l.address.as_ref()]), None)
    } else if let Some(l) = base.live_location_message.as_option() {
        (Tipo::Localizacao, junto(&[l.caption.as_ref()]), None)
    } else if let Some(r) = base.template_button_reply_message.as_option() {
        (Tipo::Texto, r.selected_display_text.clone()?, None)
    } else if let Some(r) = base.list_response_message.as_option() {
        (Tipo::Texto, r.title.clone()?, None)
    } else if let Some(wa::message::buttons_response_message::Response::SelectedDisplayText(t)) = base.buttons_response_message.as_option().and_then(|r| r.response.as_ref()) {
        (Tipo::Texto, t.clone(), None)
    } else if let Some(r) = base.interactive_response_message.as_option() {
        (Tipo::Texto, r.body.as_option()?.text.clone()?, None)
    } else if let Some(t) = botoes::texto(base) {
        (Tipo::Texto, t, None)
    } else {
        (Tipo::Texto, m.text_content()?.to_owned(), None)
    })
}

/// "Fulano, +55 62 98888-0000": quem indica um contato quer que a pessoa fale com ele.
fn contato(k: &wa::message::ContactMessage) -> String {
    let fones = k.vcard.iter().flat_map(|v| v.lines()).filter(|l| l.to_uppercase().contains("TEL")).filter_map(|l| l.rsplit_once(':').map(|(_, f)| f.trim().to_owned()));
    let mut partes: Vec<String> = k.display_name.iter().cloned().collect();
    partes.extend(fones.take(3));
    partes.join(", ")
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A biblioteca não deixa montar estas mensagens campo a campo.
    fn com<T: Default>(mudar: impl FnOnce(&mut T)) -> T {
        let mut t = T::default();
        mudar(&mut t);
        t
    }

    #[test]
    fn resposta_com_video_contato_figurinha_ou_lugar_tambem_chega() {
        let c = |mudar: &dyn Fn(&mut wa::Message)| conteudo(&com(|m| mudar(m))).map(|(t, x, _)| (t, x));
        let ana = || com(|k: &mut wa::message::ContactMessage| {
            k.display_name = Some("Ana".into());
            k.vcard = Some("BEGIN:VCARD\nFN:Ana\nTEL;type=CELL;waid=5562988880000:+55 62 98888-0000\nEND:VCARD".into());
        });
        let contato = "Ana, +55 62 98888-0000".to_owned();
        assert_eq!(c(&|m| m.contact_message = ana().into()), Some((Tipo::Contato, contato.clone())));
        assert_eq!(c(&|m| m.contacts_array_message = com(|k: &mut wa::message::ContactsArrayMessage| k.contacts = vec![ana(), ana()]).into()), Some((Tipo::Contato, format!("{contato}; {contato}"))));
        assert_eq!(c(&|m| m.video_message = com(|v: &mut wa::message::VideoMessage| v.caption = Some("A loja".into())).into()), Some((Tipo::Video, "A loja".into())));
        assert_eq!(c(&|m| m.sticker_message = wa::message::StickerMessage::default().into()), Some((Tipo::Figurinha, String::new())));
        let lugar = || com(|l: &mut wa::message::LocationMessage| (l.name, l.address) = (Some("Padaria".into()), Some("Rua 1".into())));
        assert_eq!(c(&|m| m.location_message = lugar().into()), Some((Tipo::Localizacao, "Padaria, Rua 1".into())));
        assert_eq!(c(&|m| *m = wa::Message::text("Oi")), Some((Tipo::Texto, "Oi".into())));
        // O que ninguém escreveu não vira resposta.
        assert_eq!(c(&|m| m.reaction_message = wa::message::ReactionMessage::default().into()), None);
        assert_eq!(c(&|m| m.protocol_message = wa::message::ProtocolMessage::default().into()), None);
        assert_eq!(c(&|_| {}), None);
    }

    #[test]
    fn menu_com_botoes_ou_lista_chega_com_as_opcoes() {
        use wa::message::{buttons_message::{Button, button::ButtonText}, interactive_message::{Body, InteractiveMessage as Forma, NativeFlowMessage, native_flow_message::NativeFlowButton}, list_message::{Row, Section},
            template_message::HydratedFourRowTemplate, ButtonsMessage, InteractiveMessage, ListMessage, TemplateMessage};
        let c = |mudar: &dyn Fn(&mut wa::Message)| conteudo(&com(|m| mudar(m))).map(|(t, x, _)| (t, x));
        let menu = Some((Tipo::Texto, "Como posso ajudar?\n▸ Comprar\n▸ Falar com atendente".to_owned()));
        let nomes = ["Comprar", "Falar com atendente"];
        assert_eq!(c(&|m| m.buttons_message = com(|b: &mut ButtonsMessage| {
            b.content_text = Some("Como posso ajudar?".into());
            b.buttons = nomes.map(|n| com(|x: &mut Button| x.button_text = com(|t: &mut ButtonText| t.display_text = Some(n.into())).into())).into();
        }).into()), menu);
        assert_eq!(c(&|m| m.list_message = com(|l: &mut ListMessage| {
            l.description = Some("Como posso ajudar?".into());
            l.button_text = Some("Ver opções".into());
            l.sections = vec![com(|s: &mut Section| s.rows = nomes.map(|n| com(|r: &mut Row| r.title = Some(n.into()))).into())];
        }).into()), menu);
        let interativa = |botoes: Vec<(&str, String)>| com(|i: &mut InteractiveMessage| {
            i.body = com(|b: &mut Body| b.text = Some("Como posso ajudar?".into())).into();
            i.interactive_message = Some(Forma::NativeFlowMessage(Box::new(com(|n: &mut NativeFlowMessage| {
                n.buttons = botoes.into_iter().map(|(nome, json)| com(|b: &mut NativeFlowButton| (b.name, b.button_params_json) = (Some(nome.into()), Some(json)))).collect();
            }))));
        });
        assert_eq!(c(&|m| m.interactive_message = interativa(nomes.map(|n| ("quick_reply", format!(r#"{{"display_text":"{n}","id":"x"}}"#))).into()).into()), menu);
        let lista = r#"{"title":"Ver opções","sections":[{"title":"Setores","rows":[{"title":"Comprar","id":"1"},{"title":"Falar com atendente","id":"2"}]}]}"#;
        assert_eq!(c(&|m| m.interactive_message = interativa(vec![("single_select", lista.into())]).into()), menu);
        // Um link não é uma opção, e JSON quebrado não derruba nada.
        assert_eq!(c(&|m| m.interactive_message = interativa(vec![("cta_url", r#"{"display_text":"Ver o site","url":"https://exemplo.com"}"#.into()), ("quick_reply", "{".into())]).into()),
            Some((Tipo::Texto, "Como posso ajudar?\nVer o site".into())));
        assert_eq!(c(&|m| m.template_message = com(|t: &mut TemplateMessage| t.hydrated_template = com(|h: &mut HydratedFourRowTemplate| h.hydrated_content_text = Some("Olá".into())).into()).into()), Some((Tipo::Texto, "Olá".into())));
        assert_eq!(c(&|m| m.buttons_message = ButtonsMessage::default().into()), None);
    }

    #[test]
    fn so_o_que_interessa_vira_aviso_ou_recibo() {
        use DecryptFailMode::*;
        use UnavailableType::*;
        // Mensagem que falhou e foto de ver uma vez, que só abre no celular.
        assert!(merece_aviso(false, Show, Unknown) && merece_aviso(false, Show, ViewOnce));
        assert!(!merece_aviso(true, Show, Unknown) && !merece_aviso(false, Hide, Unknown) && !merece_aviso(false, Show, Bot));
        assert_eq!([ReceiptType::Delivered, ReceiptType::Read, ReceiptType::Played, ReceiptType::Retry, ReceiptType::ReadSelf].map(|t| leitura(&t)), [Some(false), Some(true), Some(true), None, None]);
    }

    /// Fala com o WhatsApp de verdade, sem entrar em conta nenhuma: `cargo test qr_de_verdade -- --ignored --nocapture`
    #[test]
    #[ignore = "usa a internet"]
    fn qr_de_verdade_e_os_arquivos_ficam_livres() {
        let d = tempfile::tempdir().unwrap();
        let pasta = d.path().join("aparelho");
        let (envia, recebe) = mpsc::channel();
        let envia = Mutex::new(envia);
        let mut linha = PorQr.ligar(&pasta, Arc::new(move |a| { let _ = trancar(&envia).send(a); })).unwrap();
        let primeiro = recebe.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(&primeiro, Aconteceu::Qr(s) if s.contains("<svg")), "{primeiro:?}");
        let inicio = std::time::Instant::now();
        linha.fechar();
        println!("fechou em {:?}", inicio.elapsed());
        std::fs::rename(&pasta, d.path().join("outra")).unwrap();
    }
}
