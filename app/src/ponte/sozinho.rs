//! O modo automático na prática: escolhe a conversa, pede a resposta à IA e envia só o que passou em todas as conferências.
//! Roda na thread de dados, como o envio: o que chegou no WhatsApp é registrado antes de qualquer resposta sair.

use std::collections::HashSet;

use anyhow::{Result, ensure};
use chrono::{Duration, NaiveDateTime};
use serde::Serialize;

use super::aparelho::Quem;
use super::{Ponte, Saida, evento_mudou};
use crate::busca::Novidade;
use crate::crm::envio::{self, Ajustes};
use crate::crm::responder::{self, Sugestao};
use crate::crm::sozinho::{self, Espera, Modo, Passo};
use crate::crm::{agora, arquivos, bloqueios, empresas};
use crate::ia::Uso;
use crate::preferencias::Preferencias;

/// Depois de uma falha da IA.
const DE_NOVO: Duration = Duration::minutes(1);

#[derive(Default)]
pub(super) struct Sozinho {
    /// A mensagem que a IA está lendo, e de quem é. Uma por vez.
    pensando: Option<(i64, String)>,
    pub(super) depois: Option<NaiveDateTime>,
    /// Mensagens de campanha que a IA não conseguiu escrever: sai o texto da campanha.
    pub(super) sem_escrita: HashSet<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModoNaTela {
    #[serde(flatten)]
    modo: Modo,
    /// O que a IA está fazendo, numa frase. Só quando ligado.
    agora: Option<String>,
    hoje: u32,
}

impl Ponte {
    pub(super) fn ligar_modo(&mut self, ligar: bool) -> Result<()> {
        if !ligar {
            return Modo::desligar(&self.banco);
        }
        ensure!(self.aparelho_dentro(), "conecte o WhatsApp antes de ligar o modo automático");
        ensure!(Preferencias::ler(&self.banco)?.responder_com_ia, "ligue antes as respostas com IA, em Configurações");
        Modo { ligado: true, desde: Some(agora()), ..Modo::ler(&self.banco)? }.gravar(&self.banco)
    }

    /// Ligar e desligar tem o próprio pedido: aqui só mudam os limites.
    pub(super) fn ajustar_modo(&mut self, novo: Modo) -> Result<()> {
        ensure!(!novo.campanhas || Preferencias::ler(&self.banco)?.escrever_com_ia, "ligue antes a escrita com IA, em Configurações");
        let atual = Modo::ler(&self.banco)?;
        Modo { ligado: atual.ligado, desde: atual.desde, ..novo }.gravar(&self.banco)
    }

    /// Por que a IA não pode responder agora. `Err` só se os dados não puderem ser lidos.
    fn impedido(&self, m: &Modo, agora: NaiveDateTime) -> Result<Option<String>> {
        if !self.aparelho_conectado() {
            return Ok(Some("Esperando a conexão com o WhatsApp".into()));
        }
        if !Preferencias::ler(&self.banco)?.responder_com_ia {
            return Ok(Some("Parado: as respostas com IA estão desligadas".into()));
        }
        // O freio é sobre as campanhas. Quem escreveu continua merecendo resposta.
        if matches!(envio::Situacao::ler(&self.banco)?, envio::Situacao { travado: Some(_), freio: false, .. }) {
            return Ok(Some("Parado, porque o envio parou por um problema".into()));
        }
        if m.a_qualquer_hora {
            return Ok(None);
        }
        Ok(match Ajustes::ler(&self.banco)?.aberto(agora) {
            Some(t) if t <= agora => None,
            Some(t) => Some(format!("Fora do horário. Volta a responder {}", envio::dizer(t, agora))),
            None => Some("Fora do horário".into()),
        })
    }

    /// A IA vai responder a esta empresa: a pessoa não precisa ser avisada da mensagem.
    pub(super) fn a_ia_cuida(&self, empresa: i64, agora: NaiveDateTime) -> bool {
        let ver = || -> Result<bool> {
            let m = Modo::ler(&self.banco)?;
            let c = self.banco.conexao();
            Ok(m.ligado && self.impedido(&m, agora)?.is_none() && sozinho::feitas(c, None, agora)? < m.por_dia && sozinho::esperando(c, &m, agora)?.iter().any(|e| e.empresa == empresa))
        };
        ver().unwrap_or_default()
    }

    pub(super) fn modo_na_tela(&self, agora: NaiveDateTime) -> Result<ModoNaTela> {
        let modo = Modo::ler(&self.banco)?;
        let hoje = sozinho::feitas(self.banco.conexao(), None, agora)?;
        let frase = if !modo.ligado {
            None
        } else if let Some(motivo) = self.impedido(&modo, agora)? {
            Some(motivo)
        } else if let Some((_, nome)) = &self.sozinho.pensando {
            Some(format!("Escrevendo para {nome}"))
        } else if hoje >= modo.por_dia {
            Some("Chegou ao limite de respostas de hoje. Volta amanhã".into())
        } else {
            Some(match sozinho::esperando(self.banco.conexao(), &modo, agora)?.len() {
                0 => "Esperando os clientes escreverem".into(),
                1 => "1 conversa para responder".into(),
                n => format!("{n} conversas para responder"),
            })
        };
        Ok(ModoNaTela { modo, agora: frase, hoje })
    }

    /// Cuida de uma conversa por vez. Verdadeiro se algo mudou na tela.
    pub(super) fn cuidar_das_respostas(&mut self, agora: NaiveDateTime) -> Result<bool> {
        let m = Modo::ler(&self.banco)?;
        if !m.ligado || self.sozinho.pensando.is_some() || !self.aparelho_livre() || self.sozinho.depois.is_some_and(|t| agora < t) || self.impedido(&m, agora)?.is_some() {
            return Ok(false);
        }
        let Some((e, passo)) = sozinho::proxima(self.banco.conexao(), &m, agora)? else { return Ok(false) };
        // A pessoa pediu uma sugestão para esta mesma mensagem, e está olhando para ela.
        if self.respondendo.contains(&e.evento) {
            return Ok(false);
        }
        match passo {
            Passo::Passar(motivo) => self.passar(&e, &motivo)?,
            Passo::Despedir => self.despedir(&e, sozinho::DESPEDIDA)?,
            Passo::Responder => {
                let dados = self.dados;
                let evento = e.evento;
                match self.pensar(evento, &[], true, move |gasto, resultado| Novidade::Respondida { dados, evento, gasto, resultado }) {
                    Ok(()) => self.sozinho.pensando = Some((evento, e.nome)),
                    Err(erro) => self.passar(&e, &format!("{erro:#}"))?,
                }
            }
        }
        Ok(true)
    }

    fn passar(&mut self, e: &Espera, motivo: &str) -> Result<()> {
        self.banco.escrever(|c| sozinho::passar(c, e.evento, motivo))?;
        self.saidas.push(Saida::Tarefa { titulo: format!("{} precisa de você", e.nome), texto: format!("A IA não respondeu: {motivo}.") });
        Ok(())
    }

    /// Bloqueia antes de enviar: mesmo que a despedida não saia, ela não recebe mais nada.
    fn despedir(&mut self, e: &Espera, texto: &str) -> Result<()> {
        if let Err(erro) = self.enviar_resposta(Quem::Ia, e.evento, texto, None) {
            tracing::warn!(erro = %format!("{erro:#}"), "a despedida não saiu");
        }
        self.banco.escrever(|c| bloqueios::bloquear(c, e.empresa))?;
        self.saidas.push(Saida::Tarefa { titulo: format!("{} pediu para parar", e.nome), texto: "O app se despediu e não escreve mais para ela.".into() });
        Ok(())
    }

    /// A IA terminou. Só sai se a conversa continua como estava quando ela leu.
    pub(super) fn respondida(&mut self, evento: i64, resultado: Result<Sugestao, String>, agora: NaiveDateTime) -> Result<()> {
        self.sozinho.pensando = None;
        let m = Modo::ler(&self.banco)?;
        let Some(e) = sozinho::esperando(self.banco.conexao(), &m, agora)?.into_iter().find(|e| e.evento == evento) else { return Ok(()) };
        if self.impedido(&m, agora)?.is_some() {
            return Ok(());
        }
        let s = match resultado {
            Ok(s) => s,
            Err(erro) => {
                tracing::warn!("a IA não conseguiu responder");
                self.sozinho.depois = Some(agora + DE_NOVO);
                if self.banco.escrever(|c| sozinho::falhou(c, evento))? {
                    self.passar(&e, &erro)?;
                }
                return Ok(());
            }
        };
        if s.esperar {
            if !sozinho::so_agradece(self.banco.conexao(), e.empresa)? {
                return self.passar(&e, "ela achou que a mensagem não pedia resposta. Confira");
            }
            return self.banco.escrever(|c| crate::crm::eventos::encerrar(c, evento));
        }
        if s.parar {
            let serve = s.duvidas.is_empty() && !s.texto.is_empty();
            return self.despedir(&e, if serve { &s.texto } else { sozinho::DESPEDIDA });
        }
        // Guardada antes: se não sair, a pessoa continua daqui.
        self.banco.escrever(|c| responder::guardar(c, evento, &s))?;
        if let Some(d) = s.duvidas.first() {
            return self.passar(&e, &format!("falta você decidir. {}", d.pergunta.trim_end_matches('.')));
        }
        if sozinho::repetida(self.banco.conexao(), e.empresa, &s.texto)? {
            return self.passar(&e, "ela ia repetir uma mensagem que já foi enviada");
        }
        let foi = s.material.map(|id| arquivos::do_material(self.banco.conexao(), id)).transpose().and_then(|a| self.enviar_resposta(Quem::Ia, evento, &s.texto, a));
        match foi {
            Ok(()) => Ok(()),
            Err(erro) => self.passar(&e, &format!("{erro:#}")),
        }
    }

    /// O WhatsApp não confirmou uma resposta da IA. Quem não recebe mais nada não precisa da pessoa.
    pub(super) fn resposta_nao_saiu(&mut self, evento: i64, empresa: i64, motivo: &str) {
        let r = bloqueios::conferir_empresa(self.banco.conexao(), empresa).is_ok().then(|| -> Result<()> {
            let nome = empresas::dados(self.banco.conexao(), empresa)?.nome;
            self.banco.escrever(|c| sozinho::passar(c, evento, motivo))?;
            self.saidas.push(Saida::Tarefa { titulo: format!("{nome} precisa de você"), texto: format!("A resposta da IA não foi confirmada: {motivo}.") });
            Ok(())
        });
        if let Some(Err(erro)) = r {
            tracing::error!(erro = %format!("{erro:#}"), "uma resposta que não saiu não foi passada para a pessoa");
        }
    }

    /// O resultado de `pensar`, já conferido com os dados de agora.
    pub(super) fn chegou_resposta(&mut self, dados: u64, evento: i64, gasto: &[Uso], resultado: Result<Sugestao, String>) -> Option<String> {
        self.anotar_gasto("resposta", gasto);
        if dados != self.dados {
            return None;
        }
        self.respondendo.remove(&evento);
        if let Err(erro) = self.respondida(evento, resultado, chrono::Local::now().naive_local()) {
            tracing::error!(erro = %format!("{erro:#}"), "a resposta da IA não foi tratada");
        }
        Some(evento_mudou())
    }
}
