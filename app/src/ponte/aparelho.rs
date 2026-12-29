//! O WhatsApp automático: a conexão, o que chega por ela e quando cada mensagem sai.
//! Tudo passa por aqui, na thread de dados. Assim, um envio nunca acontece antes de uma resposta que já chegou.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use chrono::NaiveDateTime;
use serde::Serialize;
use serde_json::Value;

use super::{Ponte, evento_mudou, resposta};
use crate::busca::Novidade;
use crate::canais::aparelho::{Aconteceu, Desfecho, Envio, Linha, Ordem, Recebida};
use crate::canais::leitura::Tipo;
use crate::crm::arquivos::{self, Arquivo};
use crate::crm::envio::{self, Ajustes};
use crate::crm::{bloqueios, conversa, empresas, fila, numeros, responder, saindo, sozinho};
use crate::crm::sozinho::Modo;
use crate::preferencias::Preferencias;

/// De quanto em quanto tempo o app vê se está na hora da próxima.
const CONFERIR: Duration = Duration::from_secs(10);
/// Se o WhatsApp não disser que já entregou o que estava guardado, o app espera isto antes de enviar.
const GUARDADAS: Duration = Duration::from_secs(20);
const RELIGAR: Duration = Duration::from_secs(60);
/// A cada tentativa que não entra, a espera dobra, até isto.
const RELIGAR_MAXIMO: Duration = Duration::from_secs(30 * 60);
pub const BLOQUEADO_ATE: &str = "whatsappBloqueadoAte";
/// Depois de tantas falhas seguidas, para e avisa.
const FALHAS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
enum Conexao {
    #[default]
    Desligado,
    Conectando,
    EsperandoQr,
    QrVenceu,
    Conectado,
    SemConexao,
}

#[derive(Debug, Clone)]
enum Assunto {
    Fila(i64),
    /// O código em `respostas_saindo`.
    Resposta(i64),
}

struct Pendente {
    assunto: Assunto,
    empresa: i64,
    canal: Option<i64>,
    texto: String,
    arquivo: Option<Arquivo>,
    /// O pedido da interface que espera o resultado.
    pedido: Option<u64>,
    /// A mensagem do cliente a que a IA responde sozinha.
    por_ia: Option<i64>,
}

/// Quem mandou responder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Quem {
    /// O pedido da interface.
    Pessoa(u64),
    Ia,
}

#[derive(Default)]
pub(super) struct Aparelho {
    linha: Option<Box<dyn Linha>>,
    caixa: Option<mpsc::Receiver<Aconteceu>>,
    conexao: Conexao,
    qr: Option<String>,
    numero: Option<String>,
    aviso: Option<String>,
    /// Há um login que já valeu: dá para voltar sem QR code.
    dentro: bool,
    /// A pessoa pediu para conectar. Sem isto, o app não mostra QR code.
    pareando: bool,
    /// A partir de quando pode enviar.
    em_dia: Option<Instant>,
    saindo: HashMap<u64, Pendente>,
    codigo: u64,
    tentou_em: Option<NaiveDateTime>,
    falhas: u32,
    religar_em: Option<Instant>,
    /// O que o cliente recebeu ou leu antes de o app registrar o envio.
    recibos: Vec<(Vec<String>, bool, chrono::DateTime<chrono::Utc>)>,
    /// Quantas vezes seguidas a conexão terminou sem entrar.
    tentativas: u32,
}

/// O que sai para a janela.
#[derive(Debug, PartialEq, Eq)]
pub enum Saida {
    Json(String),
    /// Um cliente respondeu.
    Respondeu(String),
    /// Está na hora de uma tarefa.
    Tarefa { titulo: String, texto: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NaTela {
    conexao: Conexao,
    qr: Option<String>,
    numero: Option<String>,
    /// O que a pessoa precisa saber sobre a conexão.
    aviso: Option<String>,
    ajustes: Ajustes,
    ligado: bool,
    /// Por que o envio parou sozinho.
    travado: Option<String>,
    /// O que o envio está fazendo, numa frase.
    agora: Option<String>,
    /// As mensagens não estão funcionando. Só quando o envio automático não está ligado: ligado, ele mesmo para.
    alerta: Option<String>,
    /// Quem parou foi o freio: dá para enviar uma por uma.
    freio: bool,
    /// Quantas podem sair sozinhas hoje.
    limite_de_hoje: u32,
    modo: super::sozinho::ModoNaTela,
}

impl Aparelho {
    fn conectado(&self) -> bool {
        self.conexao == Conexao::Conectado
    }

    fn em_dia(&self) -> bool {
        self.conectado() && self.em_dia.is_some_and(|t| Instant::now() >= t)
    }
}

impl Ponte {
    /// Chamar ao abrir o app e ao trocar de dados: volta à conta, se há um login guardado.
    pub(super) fn comecar_aparelho(&mut self) -> Result<()> {
        self.banco.escrever(|c| {
            bloqueios::reaplicar_uma_vez(c)?;
            saindo::conferir_interrompidas(c)?;
            fila::conferir_interrompidas(c)
        })?;
        let tem_login = self.caminhos.aparelho.join("sessao.db").exists();
        let falta = self.falta_do_bloqueio()?;
        self.aparelho = Aparelho { codigo: self.aparelho.codigo, dentro: tem_login, religar_em: tem_login.then(|| Instant::now() + falta), ..Aparelho::default() };
        if tem_login {
            self.aparelho.conexao = if falta.is_zero() { Conexao::Conectando } else { Conexao::SemConexao };
        }
        Ok(())
    }

    fn falta_do_bloqueio(&self) -> Result<Duration> {
        let ate = self.banco.ler_configuracao::<i64>(BLOQUEADO_ATE)?.unwrap_or_default();
        Ok(Duration::from_secs(u64::try_from(ate - chrono::Utc::now().timestamp()).unwrap_or_default()))
    }

    fn marcar_bloqueio(&self, por: Option<Duration>) {
        let ate = por.map_or(0, |p| chrono::Utc::now().timestamp().saturating_add_unsigned(p.as_secs()));
        if let Err(erro) = self.banco.gravar_configuracao(BLOQUEADO_ATE, &ate) {
            tracing::error!(erro = %format!("{erro:#}"), "o prazo do bloqueio não foi guardado");
        }
    }

    /// A espera cresce a cada vez que não entra, e nunca é menor que a de um bloqueio.
    fn religar_depois(&mut self) {
        let x = &mut self.aparelho;
        x.tentativas = x.tentativas.saturating_add(1);
        let espera = RELIGAR.saturating_mul(1 << (x.tentativas - 1).min(10)).min(RELIGAR_MAXIMO);
        let espera = espera.max(self.falta_do_bloqueio().unwrap_or_default());
        self.aparelho.religar_em = Some(Instant::now() + espera);
    }

    fn ligar_aparelho(&mut self) -> Result<()> {
        self.fechar_aparelho();
        let (envia, recebe) = mpsc::channel();
        let acordar = std::sync::Arc::clone(&self.enviar);
        let envia = std::sync::Mutex::new(envia);
        let linha = self.telefonia.ligar(&self.caminhos.aparelho, std::sync::Arc::new(move |a| {
            let _ = envia.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(a);
            acordar(Novidade::Aparelho);
        }))?;
        self.aparelho.linha = Some(linha);
        self.aparelho.caixa = Some(recebe);
        self.aparelho.conexao = Conexao::Conectando;
        self.aparelho.religar_em = None;
        Ok(())
    }

    /// Fecha a conexão e guarda o que ela ainda trouxe. O login continua valendo.
    fn fechar_aparelho(&mut self) {
        if let Some(mut linha) = self.aparelho.linha.take() {
            linha.fechar();
            self.esvaziar_caixa();
        }
        self.aparelho.caixa = None;
        self.esquecer_downloads();
        // Sem a conexão, ninguém mais dirá se estas saíram.
        for codigo in self.aparelho.saindo.keys().copied().collect::<Vec<_>>() {
            self.resultado(codigo, Desfecho::Duvida("a conexão fechou no meio do envio".into()));
        }
        self.aparelho.em_dia = None;
        self.aparelho.qr = None;
        if self.aparelho.conexao != Conexao::Desligado {
            self.aparelho.conexao = Conexao::SemConexao;
        }
    }

    /// Antes de fechar o app ou trocar de dados. Um QR code que ninguém leu não deixa rastro.
    pub fn encerrar_aparelho(&mut self) {
        if self.aparelho.pareando { self.esquecer_login() } else { self.fechar_aparelho() }
    }

    /// Fecha e apaga o login. Também serve para um QR code que ninguém leu.
    fn esquecer_login(&mut self) {
        self.fechar_aparelho();
        let pasta = &self.caminhos.aparelho;
        if pasta.exists() && let Err(erro) = apagar(pasta) {
            tracing::error!(%erro, "o login do WhatsApp não foi apagado");
        }
        self.aparelho.conexao = Conexao::Desligado;
        self.aparelho.numero = None;
        self.aparelho.dentro = false;
        self.aparelho.pareando = false;
        self.aparelho.religar_em = None;
        self.aparelho.tentativas = 0;
        self.marcar_bloqueio(None);
    }

    /// Falso se não há conexão.
    pub(super) fn pedir_ao_aparelho(&self, ordem: Ordem) -> bool {
        self.aparelho.linha.as_ref().map(|l| l.pedir(ordem)).is_some()
    }

    pub(super) fn aparelho_conectado(&self) -> bool {
        self.aparelho.conectado()
    }

    pub(super) fn aparelho_dentro(&self) -> bool {
        self.aparelho.dentro
    }

    /// Já registrou o que chegou, e nada está saindo.
    pub(super) fn aparelho_livre(&self) -> bool {
        self.aparelho.em_dia() && self.aparelho.saindo.is_empty()
    }

    pub(super) fn conectar_aparelho(&mut self) -> Result<()> {
        ensure!(!self.aparelho.conectado(), "o WhatsApp já está conectado");
        if self.aparelho.dentro {
            // Já entrou uma vez: só abre a conexão de novo.
            return self.ligar_aparelho();
        }
        self.esquecer_login();
        self.aparelho.aviso = None;
        self.aparelho.pareando = true;
        self.ligar_aparelho()
    }

    pub(super) fn desconectar_aparelho(&mut self) -> Result<()> {
        let mut e = envio::Situacao::ler(&self.banco)?;
        e.ligado = false;
        e.gravar(&self.banco)?;
        Modo::desligar(&self.banco)?;
        match &self.aparelho.linha {
            // A resposta vem depois, com o app já fora da conta.
            Some(linha) if self.aparelho.dentro => {
                linha.pedir(Ordem::Sair);
                self.aparelho.conexao = Conexao::Conectando;
            }
            _ => {
                let fica = self.aparelho.dentro;
                self.esquecer_login();
                self.aparelho.aviso = fica.then(|| "O app estava sem conexão. Remova o Sondar também no celular, em Aparelhos conectados".into());
            }
        }
        Ok(())
    }

    /// Sai da conta e espera. Usado ao apagar os dados do teste, que levam o login junto.
    pub(super) fn despedir_aparelho(&mut self) {
        if let Some(linha) = &self.aparelho.linha && self.aparelho.dentro {
            linha.pedir(Ordem::Sair);
            let fim = Instant::now() + Duration::from_secs(12);
            while let Some(caixa) = &self.aparelho.caixa && Instant::now() < fim {
                match caixa.recv_timeout(Duration::from_millis(200)) {
                    Ok(Aconteceu::Saiu(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }
            }
        }
        self.esquecer_login();
    }

    pub(super) fn ligar_envio(&mut self, ligar: bool) -> Result<()> {
        if ligar {
            ensure!(self.aparelho.dentro, "conecte o WhatsApp antes de ligar o envio");
            self.aparelho.falhas = 0;
        }
        // Quem leu o motivo e decidiu, liga sem parar de novo pelas mesmas empresas.
        if envio::Situacao::ler(&self.banco)?.freio || (ligar && self.freio()?.is_some()) {
            envio::soltar_freio(&self.banco)?;
        }
        envio::Situacao { ligado: ligar, ..envio::Situacao::default() }.gravar(&self.banco)
    }

    /// Quando `tocar` precisa ser chamado de novo, mesmo que nada aconteça.
    pub fn acordar_em(&self) -> Option<Duration> {
        let aparelho = match self.aparelho.religar_em {
            Some(t) => Some(t.saturating_duration_since(Instant::now())),
            None => self.aparelho.conectado().then_some(CONFERIR),
        };
        aparelho.into_iter().chain(self.lembretes.acordar_em()).chain(self.regras.acordar_em()).min()
    }

    /// Registra o que chegou, envia a próxima e avisa das tarefas, se for a hora.
    pub fn tocar(&mut self, agora: NaiveDateTime) -> Vec<Saida> {
        self.esvaziar_caixa();
        if self.aparelho.religar_em.is_some_and(|t| Instant::now() >= t) && let Err(erro) = self.ligar_aparelho() {
            tracing::error!(erro = %format!("{erro:#}"), "a conexão com o WhatsApp não abriu");
            self.religar_depois();
        }
        // Quem escreveu vem antes de quem ainda vai receber a primeira mensagem.
        match self.cuidar_das_respostas(agora) {
            Ok(false) => {}
            Ok(true) => self.saidas.push(Saida::Json(evento_mudou())),
            Err(erro) => tracing::error!(erro = %format!("{erro:#}"), "o modo automático não conseguiu cuidar das respostas"),
        }
        match self.enviar_proxima(agora) {
            Ok(false) => {}
            Ok(true) => self.saidas.push(Saida::Json(evento_mudou())),
            Err(erro) => {
                tracing::error!(erro = %format!("{erro:#}"), "a próxima mensagem não pôde ser enviada");
                self.travar_envio(&format!("{erro:#}"));
                self.saidas.push(Saida::Json(evento_mudou()));
            }
        }
        self.cuidar_dos_audios();
        if let Err(erro) = self.avisar_tarefas(agora) {
            tracing::error!(erro = %format!("{erro:#}"), "as tarefas com hora não foram conferidas");
        }
        if let Err(erro) = self.conferir_regras(agora.date()) {
            tracing::error!(erro = %format!("{erro:#}"), "as regras do funil não foram conferidas");
        }
        if let Err(erro) = self.conferir_versao(chrono::Utc::now().timestamp()) {
            tracing::error!(erro = %format!("{erro:#}"), "a versão nova não foi conferida");
        }
        match self.repetir_buscas() {
            Ok(false) => {}
            Ok(true) => self.saidas.push(Saida::Json(evento_mudou())),
            Err(erro) => tracing::error!(erro = %format!("{erro:#}"), "as buscas acompanhadas não foram conferidas"),
        }
        std::mem::take(&mut self.saidas)
    }

    fn esvaziar_caixa(&mut self) {
        let mut mudou = false;
        while let Some(a) = self.aparelho.caixa.as_ref().and_then(|c| c.try_recv().ok()) {
            mudou |= self.aconteceu(a);
        }
        if mudou {
            self.saidas.push(Saida::Json(evento_mudou()));
        }
    }

    /// Verdadeiro se a tela precisa mudar.
    fn aconteceu(&mut self, a: Aconteceu) -> bool {
        let x = &mut self.aparelho;
        match a {
            Aconteceu::Qr(desenho) => {
                if !x.pareando {
                    // O login guardado não vale mais.
                    self.esquecer_login();
                    self.aparelho.aviso = Some("O login do WhatsApp venceu. Conecte de novo com o QR code".into());
                    return true;
                }
                x.qr = Some(desenho);
                x.conexao = Conexao::EsperandoQr;
            }
            Aconteceu::QrVenceu | Aconteceu::NaoPareou => {
                self.esquecer_login();
                self.aparelho.conexao = Conexao::QrVenceu;
                if a == Aconteceu::NaoPareou {
                    self.aparelho.aviso = Some("O celular não conseguiu conectar o Sondar. Tente de novo".into());
                }
            }
            Aconteceu::Conectou { numero } => {
                x.conexao = Conexao::Conectado;
                x.numero = Some(numero.unwrap_or_default());
                x.dentro = true;
                x.qr = None;
                x.aviso = None;
                x.pareando = false;
                x.tentativas = 0;
                x.em_dia = Some(Instant::now() + GUARDADAS);
                self.marcar_bloqueio(None);
            }
            Aconteceu::EmDia => {
                // As últimas que chegaram ainda podem estar a caminho daqui.
                x.em_dia = Some(Instant::now() + Duration::from_secs(3));
                return false;
            }
            Aconteceu::Caiu => {
                // Enquanto a pessoa lê o QR code, a conexão cai e volta sozinha.
                if !x.pareando {
                    x.conexao = Conexao::SemConexao;
                }
                x.em_dia = None;
            }
            Aconteceu::Saiu(motivo) => {
                self.esquecer_login();
                self.aparelho.aviso = motivo.clone();
                if let Some(m) = motivo {
                    self.travar_envio(&m);
                }
            }
            Aconteceu::Restringiu(motivo) => self.restringir(&motivo),
            Aconteceu::Bloqueou { por, motivo } => {
                self.marcar_bloqueio(Some(por));
                self.restringir(&motivo);
            }
            Aconteceu::Atrapalhou(motivo) => self.travar_envio(&motivo),
            Aconteceu::Terminou => {
                if x.linha.is_none() {
                    return false;
                }
                self.fechar_aparelho();
                if self.aparelho.pareando {
                    self.esquecer_login();
                    self.aparelho.conexao = Conexao::QrVenceu;
                } else {
                    self.religar_depois();
                }
            }
            Aconteceu::Resultado { codigo, desfecho } => self.resultado(codigo, desfecho),
            Aconteceu::Chegou(r) => return self.chegou(&r),
            Aconteceu::Recibo { codigos, lida, em } => return self.recibo(codigos, lida, em),
            Aconteceu::Baixou { evento, bytes } => return self.baixou(evento, bytes),
        }
        true
    }

    /// O recibo pode chegar antes de o app registrar o envio. Aí ele espera o resultado.
    fn recibo(&mut self, codigos: Vec<String>, lida: bool, em: chrono::DateTime<chrono::Utc>) -> bool {
        let quantos = codigos.len();
        match self.banco.escrever(|c| conversa::recibo(c, &codigos, lida, em)) {
            Ok(faltam) => {
                let mudou = faltam.len() < quantos;
                if !faltam.is_empty() && !self.aparelho.saindo.is_empty() {
                    self.aparelho.recibos.push((faltam, lida, em));
                }
                mudou
            }
            Err(erro) => {
                tracing::error!(erro = %format!("{erro:#}"), "um recibo não foi registrado");
                false
            }
        }
    }

    fn chegou(&mut self, r: &Recebida) -> bool {
        let hoje = chrono::Local::now().date_naive();
        let ligado = Modo::ler(&self.banco).is_ok_and(|m| m.ligado);
        let feito = self.banco.escrever(|c| {
            let Some(x) = conversa::do_aparelho(c, r, hoje, self.teste.as_deref())? else {
                return Ok((self.teste.is_none() && numeros::chegou(c, r)?, None));
            };
            // Quem escreve pelo celular cuida da conversa.
            if ligado && r.minha && x.mudou && sozinho::a_mao(c, &r.codigo)? {
                sozinho::assumir(c, x.empresa, true)?;
            }
            Ok((x.mudou, if x.de_gente { Some((x.empresa, empresas::dados(c, x.empresa)?.nome, x.assumiu)) } else { None }))
        });
        match feito {
            Ok((mudou, nome)) => {
                let nome = nome.filter(|(e, ..)| r.tipo == Tipo::Ligacao || !self.a_ia_cuida(*e, chrono::Local::now().naive_local()));
                self.saidas.extend(nome.map(|(_, n, assumiu)| match r.tipo {
                    Tipo::Ligacao => Saida::Tarefa { titulo: format!("{n} ligou no WhatsApp"), texto: "Ninguém atendeu. A ligação perdida está em Hoje.".into() },
                    _ if assumiu => Saida::Tarefa { titulo: format!("{n}: uma pessoa assumiu a conversa"), texto: "Antes era um robô. A resposta está em Hoje.".into() },
                    _ => Saida::Respondeu(n),
                }));
                mudou
            }
            Err(erro) => {
                tracing::error!(erro = %format!("{erro:#}"), "uma mensagem recebida não foi registrada");
                // Sem saber o que chegou, o app não continua falando com as empresas.
                self.travar_envio("Uma mensagem recebida não pôde ser registrada. Confira as conversas no celular");
                true
            }
        }
    }

    fn travar_envio(&mut self, motivo: &str) {
        match envio::Situacao::ler(&self.banco) {
            // Quem não ligou o envio não precisa saber que ele parou. O primeiro motivo é o que vale.
            Ok(e) if !e.ligado => {}
            _ => self.guardar_parada(motivo),
        }
    }

    /// O WhatsApp limitou a conta. Vale também para o envio à mão, mesmo com o automático desligado.
    fn restringir(&mut self, motivo: &str) {
        // Só volta a responder sozinho quando a pessoa ligar de novo.
        if Modo::ler(&self.banco).is_ok_and(|m| m.ligado) && let Err(erro) = Modo::desligar(&self.banco) {
            tracing::error!(erro = %format!("{erro:#}"), "o modo automático não foi desligado");
        }
        match envio::Situacao::ler(&self.banco) {
            Ok(e) if !e.ligado && e.travado.is_some() => {}
            _ => self.guardar_parada(motivo),
        }
    }

    fn guardar_parada(&mut self, motivo: &str) {
        tracing::warn!("o envio parou");
        if let Err(erro) = envio::Situacao::travar(&self.banco, motivo) {
            tracing::error!(erro = %format!("{erro:#}"), "a parada do envio não foi guardada");
            self.aparelho.em_dia = None;
        }
    }

    // ---------------------------------------------------------------- envio

    /// No teste, tudo vai para o número da pessoa. É o único lugar que manda mensagem.
    fn mandar(&mut self, p: Pendente, numero: String) -> Result<()> {
        let x = &mut self.aparelho;
        let linha = x.linha.as_ref().filter(|_| x.conexao == Conexao::Conectado).context("o WhatsApp não está conectado")?;
        let numero = match &self.teste {
            Some(t) => {
                self.banco.gravar_configuracao("empresaNoTeste", &p.empresa)?;
                t.clone()
            }
            None => numero,
        };
        x.codigo += 1;
        linha.pedir(Ordem::Enviar(Envio { codigo: x.codigo, numero, texto: p.texto.clone(), arquivo: p.arquivo.clone() }));
        x.saindo.insert(x.codigo, p);
        Ok(())
    }

    fn mandar_da_fila(&mut self, id: i64, texto: &str, pedido: Option<u64>) -> Result<()> {
        ensure!(self.aparelho.conectado(), "o WhatsApp não está conectado");
        let limite = Preferencias::ler(&self.banco)?.limite_diario;
        let hoje = chrono::Local::now().date_naive();
        // Gravado antes de sair: se o app fechar agora, a pessoa confere, e nada vai duas vezes.
        let (empresa, fone, texto) = self.banco.escrever(|c| fila::mandar(c, id, texto, hoje, limite))?;
        let foi = self.mandar(Pendente { assunto: Assunto::Fila(id), empresa, canal: None, texto, arquivo: None, pedido, por_ia: None }, fone);
        if foi.is_err() {
            self.banco.escrever(|c| fila::nao_saiu(c, id))?;
        }
        foi
    }

    /// Conversa nova com a conta restrita só piora. Responder a quem já escreveu continua valendo.
    fn conferir_travado(&self) -> Result<()> {
        // O freio para só o automático: quem envia uma por uma leu cada mensagem.
        match envio::Situacao::ler(&self.banco)? {
            envio::Situacao { travado: Some(motivo), freio: false, .. } => anyhow::bail!("o envio está parado: {motivo}"),
            _ => Ok(()),
        }
    }

    pub(super) fn enviar_da_fila(&mut self, pedido: u64, id: i64, texto: &str) -> Result<()> {
        self.conferir_travado()?;
        self.mandar_da_fila(id, texto, Some(pedido))
    }

    pub(super) fn enviar_resposta(&mut self, quem: Quem, evento: i64, texto: &str, arquivo: Option<Arquivo>) -> Result<()> {
        let d = responder::destino(self.banco.conexao(), evento, texto, arquivo.is_some())?;
        if arquivo.is_some() {
            arquivos::conferir_legenda(&d.texto)?;
        }
        ensure!(self.aparelho.conectado(), "o WhatsApp não está conectado");
        // Gravada antes de sair, como as da campanha.
        let registro = arquivo.as_ref().map_or_else(|| d.texto.clone(), |a| arquivos::no_historico(a, &d.texto));
        let id = self.banco.escrever(|c| saindo::comecar(c, d.empresa, d.canal, &registro, quem == Quem::Ia))?;
        let (pedido, por_ia) = match quem {
            Quem::Pessoa(pedido) => (Some(pedido), None),
            Quem::Ia => (None, Some(evento)),
        };
        let foi = self.mandar(Pendente { assunto: Assunto::Resposta(id), empresa: d.empresa, canal: Some(d.canal), texto: d.texto, arquivo, pedido, por_ia }, d.fone);
        if foi.is_err() {
            self.banco.escrever(|c| saindo::acabou(c, id))?;
        }
        foi
    }

    /// A mensagem está nas mãos do WhatsApp: até ele responder, ninguém mexe nela.
    pub(super) fn conferir_saindo(&self, id: i64) -> Result<()> {
        let saindo = self.aparelho.saindo.values().any(|p| matches!(p.assunto, Assunto::Fila(f) if f == id));
        ensure!(!saindo, "esta mensagem está saindo agora. Espere um instante");
        Ok(())
    }

    /// Verdadeiro se mandou alguma, ou se o freio parou o envio.
    fn enviar_proxima(&mut self, agora: NaiveDateTime) -> Result<bool> {
        if !self.aparelho.em_dia() || !self.aparelho.saindo.is_empty() || !envio::Situacao::ler(&self.banco)?.ligado {
            return Ok(false);
        }
        let a = Ajustes::ler(&self.banco)?;
        let p = Preferencias::ler(&self.banco)?;
        if self.quando(&a, p.limite_diario, agora)?.is_none_or(|t| t > agora) {
            return Ok(false);
        }
        let da_ia = self.escreve_campanhas(&a, &p)?;
        let Some(i) = envio::escolher(self.banco.conexao(), agora.date(), a.aprovar, da_ia, &p.nome_negocio)?.item else { return Ok(false) };
        if let Some(motivo) = self.freio()? {
            tracing::warn!("o envio parou pelo freio");
            envio::Situacao { travado: Some(motivo), freio: true, ..envio::Situacao::default() }.gravar(&self.banco)?;
            return Ok(true);
        }
        if da_ia && !i.aprovada && i.origem == fila::Origem::Campanha && !self.sozinho.sem_escrita.contains(&i.id) {
            if self.escrevendo.contains(&i.id) {
                return Ok(false);
            }
            // Ela sai quando a IA terminar, no próximo passo.
            match self.gerar(None, i.id) {
                Ok(()) => return Ok(false),
                Err(erro) => {
                    tracing::warn!(erro = %format!("{erro:#}"), "a IA não pôde escrever a mensagem da campanha");
                    self.sozinho.sem_escrita.insert(i.id);
                }
            }
        }
        self.aparelho.tentou_em = Some(agora);
        self.mandar_da_fila(i.id, &i.texto, None)?;
        Ok(true)
    }

    /// A pessoa deixou a IA escrever e enviar as campanhas sem ler.
    fn escreve_campanhas(&self, a: &Ajustes, p: &Preferencias) -> Result<bool> {
        let m = Modo::ler(&self.banco)?;
        Ok(m.ligado && m.campanhas && !a.aprovar && p.escrever_com_ia)
    }

    /// No teste, ninguém além da pessoa recebe: não há o que medir.
    fn freio(&self) -> Result<Option<String>> {
        if self.teste.is_some() { Ok(None) } else { envio::freio(&self.banco) }
    }

    fn quando(&self, a: &Ajustes, limite: u32, agora: NaiveDateTime) -> Result<Option<NaiveDateTime>> {
        let c = self.banco.conexao();
        let cheio = envio::feitas(c, agora.date())? >= a.limite_de_hoje(c, agora.date(), limite)?;
        // No teste, feriado também serve.
        Ok(a.proximo(agora, envio::ultima(c)?.max(self.aparelho.tentou_em), cheio, self.teste.is_some()))
    }

    fn resultado(&mut self, codigo: u64, desfecho: Desfecho) {
        let Some(p) = self.aparelho.saindo.remove(&codigo) else { return };
        let certo = matches!(desfecho, Desfecho::Saiu { .. });
        let r = self.concluir_envio(&p, &desfecho);
        for (codigos, lida, em) in std::mem::take(&mut self.aparelho.recibos) {
            self.recibo(codigos, lida, em);
        }
        if let Err(erro) = &r {
            tracing::error!(erro = %format!("{erro:#}"), "o resultado de um envio não foi guardado");
            // Saiu, mas a fila não sabe: continuar poderia mandar de novo.
            if certo {
                self.travar_envio("O app não conseguiu registrar um envio");
            }
        }
        if let Some(evento) = p.por_ia.filter(|_| !certo) {
            let motivo = match &desfecho {
                Desfecho::SemWhatsapp => "esse número não tem WhatsApp".to_owned(),
                Desfecho::Duvida(_) => "o app não sabe se a resposta saiu. Confira no WhatsApp".into(),
                Desfecho::Recusada(c) => format!("o WhatsApp recusou a mensagem, código {c}"),
                Desfecho::NaoSaiu(m) => format!("a mensagem não saiu: {m}"),
                Desfecho::Saiu { .. } => String::new(),
            };
            self.resposta_nao_saiu(evento, p.empresa, &motivo);
        }
        if let Some(pedido) = p.pedido {
            let dito = r.and_then(|()| match desfecho {
                Desfecho::Saiu { .. } => Ok(Value::Null),
                Desfecho::SemWhatsapp => Err(anyhow::anyhow!("esse número não tem WhatsApp")),
                Desfecho::NaoSaiu(m) => Err(anyhow::anyhow!("a mensagem não saiu: {m}")),
                Desfecho::Duvida(_) => Err(anyhow::anyhow!("o app não sabe se a mensagem saiu. Confira no WhatsApp antes de enviar de novo")),
                Desfecho::Recusada(c) => Err(anyhow::anyhow!("o WhatsApp recusou a mensagem, código {c}")),
            });
            self.saidas.push(Saida::Json(resposta(pedido, dito)));
        }
    }

    fn concluir_envio(&mut self, p: &Pendente, d: &Desfecho) -> Result<()> {
        let hoje = chrono::Local::now().date_naive();
        let no_teste = self.teste.is_some();
        let id = match p.assunto {
            Assunto::Fila(id) => id,
            Assunto::Resposta(id) => {
                if let Desfecho::Recusada(c) = d {
                    self.restringir(&format!("O WhatsApp recusou uma mensagem, código {c}"));
                }
                return self.banco.escrever(|c| match d {
                    Desfecho::Saiu { mensagem, lid } => {
                        conversa::enviada_pelo_app(c, p.empresa, p.canal, mensagem, &p.texto, p.arquivo.as_ref())?;
                        if p.por_ia.is_some() {
                            sozinho::marcar(c, mensagem)?;
                        }
                        lid.iter().try_for_each(|l| conversa::ligar_lid(c, l, p.empresa))?;
                        saindo::acabou(c, id)
                    }
                    Desfecho::Duvida(_) => saindo::em_duvida(c, id),
                    _ => saindo::acabou(c, id),
                });
            }
        };
        match d {
            Desfecho::Saiu { mensagem, lid } => {
                self.aparelho.falhas = 0;
                self.banco.escrever(|c| {
                    // A empresa pode ter sido bloqueada, ou saído da campanha, enquanto a mensagem ia.
                    let evento = match c.query_row("SELECT estado FROM fila WHERE id = ?1", [id], |l| l.get::<_, String>(0)).as_deref() {
                        Ok("aberto") => {
                            fila::enviei(c, id, hoje)?;
                            c.query_row("SELECT evento_id FROM fila WHERE id = ?1", [id], |l| l.get(0))?
                        }
                        _ => {
                            conversa::enviada_pelo_app(c, p.empresa, p.canal, mensagem, &p.texto, None)?;
                            let evento = c.query_row("SELECT evento_id FROM lidas WHERE codigo = ?1", [mensagem], |l| l.get(0))?;
                            return fila::saiu_depois_de_tirada(c, id, evento);
                        }
                    };
                    conversa::ja_conhecida(c, mensagem, p.empresa, evento)?;
                    lid.iter().try_for_each(|l| conversa::ligar_lid(c, l, p.empresa))
                })?;
            }
            Desfecho::SemWhatsapp if no_teste => {
                self.travar_envio("O número do teste não tem WhatsApp");
                self.banco.escrever(|c| fila::nao_saiu(c, id))?;
            }
            Desfecho::SemWhatsapp => _ = self.banco.escrever(|c| fila::sem_whatsapp(c, id))?,
            Desfecho::NaoSaiu(m) => {
                self.falhou(m);
                self.banco.escrever(|c| fila::nao_saiu(c, id))?;
            }
            Desfecho::Duvida(m) => {
                self.falhou(m);
                self.banco.escrever(|c| fila::em_duvida(c, id))?;
            }
            Desfecho::Recusada(codigo) => {
                self.restringir(&format!("O WhatsApp recusou uma mensagem, código {codigo}. A conta pode estar restrita"));
                self.banco.escrever(|c| fila::nao_saiu(c, id))?;
            }
        }
        Ok(())
    }

    fn falhou(&mut self, motivo: &str) {
        tracing::warn!("um envio falhou");
        self.aparelho.falhas += 1;
        if self.aparelho.falhas >= FALHAS {
            self.travar_envio(&format!("{FALHAS} envios seguidos falharam. O último: {motivo}"));
        }
    }

    // ---------------------------------------------------------------- tela

    pub(super) fn aparelho_na_tela(&self, agora: NaiveDateTime) -> Result<NaTela> {
        let x = &self.aparelho;
        let e = envio::Situacao::ler(&self.banco)?;
        let ajustes = Ajustes::ler(&self.banco)?;
        let mut alerta = if e.ligado || e.travado.is_some() { None } else { self.freio()? };
        // Sem a conexão, o app só sabe das respostas que a pessoa registrou.
        if let Some(a) = alerta.as_mut().filter(|_| !x.dentro) {
            a.push_str(". Se alguém respondeu por fora, registre na ficha");
        }
        let limite_de_hoje = ajustes.limite_de_hoje(self.banco.conexao(), agora.date(), Preferencias::ler(&self.banco)?.limite_diario)?;
        let frase = if e.ligado { Some(self.o_que_faz(&ajustes, agora)?) } else { None };
        Ok(NaTela {
            conexao: x.conexao,
            qr: x.qr.clone(),
            numero: x.numero.clone().filter(|n| !n.is_empty()),
            aviso: x.aviso.clone(),
            ajustes,
            ligado: e.ligado,
            travado: e.travado,
            agora: frase,
            alerta,
            freio: e.freio,
            limite_de_hoje,
            modo: self.modo_na_tela(agora)?,
        })
    }

    fn o_que_faz(&self, a: &Ajustes, agora: NaiveDateTime) -> Result<String> {
        if !self.aparelho.conectado() {
            return Ok("Esperando a conexão com o WhatsApp".into());
        }
        if let Some(p) = self.aparelho.saindo.values().next() {
            return Ok(format!("Enviando para {}", empresas::dados(self.banco.conexao(), p.empresa).map_or_else(|_| "a empresa".into(), |d| d.nome)));
        }
        let p = Preferencias::ler(&self.banco)?;
        let limite = a.limite_de_hoje(self.banco.conexao(), agora.date(), p.limite_diario)?;
        let quando = self.quando(a, p.limite_diario, agora)?;
        let volta = quando.map_or_else(|| "outro dia".into(), |t| envio::dizer(t, agora));
        if envio::feitas(self.banco.conexao(), agora.date())? >= limite {
            return Ok(if limite == 1 { format!("A de hoje já saiu. Volta {volta}") } else { format!("As {limite} de hoje já saíram. Volta {volta}") });
        }
        let e = envio::escolher(self.banco.conexao(), agora.date(), a.aprovar, self.escreve_campanhas(a, &p)?, &p.nome_negocio)?;
        Ok(match (e.item, e.esperando, quando) {
            (None, 0, _) => "Nenhuma mensagem para enviar hoje".into(),
            (None, 1, _) => "1 mensagem espera você".into(),
            (None, n, _) => format!("{n} mensagens esperam você"),
            (Some(_), _, Some(t)) if t <= agora => "A próxima sai em instantes".into(),
            _ => format!("A próxima sai {volta}"),
        })
    }
}

/// O Windows pode levar um instante para soltar os arquivos.
fn apagar(pasta: &std::path::Path) -> std::io::Result<()> {
    let mut r = std::fs::remove_dir_all(pasta);
    for _ in 0..10 {
        if r.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        r = std::fs::remove_dir_all(pasta);
    }
    r
}

#[cfg(test)]
#[path = "aparelho_testes.rs"]
mod testes;
