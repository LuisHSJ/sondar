//! O app como aparelho conectado à conta do WhatsApp, por QR code. Aqui não se decide o que enviar, nem para quem.

mod botoes;
#[cfg(any(test, debug_assertions))]
pub mod falso;
mod real;

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, Utc};

use super::leitura::Tipo;
use crate::crm::arquivos::Arquivo;
pub use real::PorQr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envio {
    /// Volta no resultado, para saber de qual envio é.
    pub codigo: u64,
    /// Só dígitos, com o 55.
    pub numero: String,
    /// Com um arquivo, é a legenda dele, que pode ficar vazia.
    pub texto: String,
    pub arquivo: Option<Arquivo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ordem {
    Enviar(Envio),
    /// O áudio, a foto ou o documento de uma mensagem. `chave` é a que veio em `Midia`.
    Baixar { evento: i64, tipo: Tipo, chave: Vec<u8> },
    /// Tira o app da lista de aparelhos conectados.
    Sair,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Desfecho {
    /// O WhatsApp aceitou. `lid`: o código interno de quem recebe, que às vezes vem no lugar do telefone.
    Saiu { mensagem: String, lid: Option<String> },
    SemWhatsapp,
    /// Falhou antes de enviar. Dá para tentar de novo.
    NaoSaiu(String),
    /// Pode ter saído. Tentar de novo arriscaria mandar duas vezes.
    Duvida(String),
    /// O WhatsApp recusou.
    Recusada(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recebida {
    pub codigo: String,
    /// Com quem é a conversa. Um dos dois sempre vem.
    pub numero: Option<String>,
    pub lid: Option<String>,
    /// A própria pessoa escreveu, pelo celular.
    pub minha: bool,
    pub em: DateTime<Utc>,
    pub tipo: Tipo,
    pub texto: String,
    pub midia: Option<Midia>,
}

/// O que veio junto da mensagem. Tudo aqui foi escrito por quem mandou.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Midia {
    /// O que é preciso para baixar.
    pub chave: Vec<u8>,
    pub nome: Option<String>,
    pub tamanho: u64,
    pub miniatura: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aconteceu {
    /// O desenho do QR code, em SVG.
    Qr(String),
    QrVenceu,
    NaoPareou,
    Conectou { numero: Option<String> },
    /// O que chegou com o app fechado já foi entregue.
    EmDia,
    Caiu,
    /// O app não está mais na conta. O texto diz por quê, se não foi a pessoa que pediu.
    Saiu(Option<String>),
    /// O WhatsApp limitou a conta.
    Restringiu(String),
    /// Bloqueio com hora para acabar. Tentar entrar antes disso só piora.
    Bloqueou { por: std::time::Duration, motivo: String },
    /// A conta está bem, mas o envio automático não deve continuar.
    Atrapalhou(String),
    /// A conexão terminou e não volta sozinha.
    Terminou,
    Resultado { codigo: u64, desfecho: Desfecho },
    Chegou(Recebida),
    /// O celular do cliente recebeu estas mensagens. `lida`: ele também abriu a conversa.
    Recibo { codigos: Vec<String>, lida: bool, em: DateTime<Utc> },
    /// O que foi pedido com `Ordem::Baixar`.
    Baixou { evento: i64, bytes: Result<Vec<u8>, String> },
}

pub type Avisar = Arc<dyn Fn(Aconteceu) + Send + Sync>;

pub trait Telefonia: Send + Sync {
    /// Começa a conectar e volta logo. Sem um login em `pasta`, vem um QR code.
    fn ligar(&self, pasta: &Path, avisar: Avisar) -> Result<Box<dyn Linha>>;
}

/// Uma conexão aberta. Quando sai da memória, a conexão fecha e o login continua valendo.
pub trait Linha: Send {
    fn pedir(&self, ordem: Ordem);
    /// Espera a conexão fechar de verdade, até um limite. Depois disso, os arquivos do login estão livres.
    fn fechar(&mut self);
}
