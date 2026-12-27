//! A conversa aberta com a IA: o motor, as ferramentas e a resposta que está chegando. O que ela pode ver e propor está em `crm::assistente`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use anyhow::{Result, ensure};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};

use crate::banco::Banco;
use crate::busca::{Enviar, Novidade};
use crate::crm::{assistente, escrita};
use crate::ia::servidor::{NOME, Servidor, Usar};
use crate::ia::{Abertura, Conversa, Fala, Motor};
use crate::preferencias::Preferencias;

const MAXIMO_LETRAS: usize = 4_000;
const ESPERA: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Assistente {
    vez: u64,
    aberta: Option<Aberta>,
    agora: Agora,
}

struct Aberta {
    conversa: Box<dyn Conversa>,
    _servidor: Servidor,
    /// O motor não muda de modelo nem de regras no meio.
    modelo: crate::ia::Modelo,
    regras: String,
    usos: Arc<AtomicU32>,
}

/// A resposta que está sendo escrita. Vazia fora disso.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Agora {
    pub respondendo: bool,
    pub texto: String,
    pub passo: Option<&'static str>,
}

impl Assistente {
    pub fn agora(&self) -> &Agora {
        &self.agora
    }

    fn evento(&self) -> String {
        json!({ "evento": "assistente", "agora": self.agora }).to_string()
    }

    /// Larga o motor. O que ele ainda disser não conta mais.
    pub fn fechar(&mut self) {
        self.vez += 1;
        self.aberta = None;
        self.agora = Agora::default();
    }

    pub fn dizer(
        &mut self,
        banco: &Banco,
        motor: &dyn Motor,
        enviar: &Enviar,
        escrito: &str,
        (tela, empresa): (&str, Option<i64>),
        p: &Preferencias,
        hoje: NaiveDate,
    ) -> Result<()> {
        let escrito = escrito.trim();
        ensure!(p.assistente_com_ia, "o assistente está desligado. Ligue em Configurações");
        ensure!(!self.agora.respondendo, "o assistente ainda está respondendo");
        ensure!(!escrito.is_empty(), "escreva uma mensagem");
        ensure!(escrito.chars().count() <= MAXIMO_LETRAS, "a mensagem passou de 4.000 letras. Divida em partes");
        escrita::conferir_limite(banco.conexao(), p, hoje)?;

        let regras = assistente::regras(&p.nome_negocio);
        let serve = self.aberta.as_ref().is_some_and(|a| a.conversa.aberta() && a.modelo == p.modelo_ia && a.regras == regras);
        if !serve {
            self.fechar();
            self.aberta = Some(self.abrir(banco, motor, enviar, p, regras)?);
        }
        let texto = banco.escrever(|c| {
            assistente::perguntar(c, escrito)?;
            assistente::montar(c, escrito, tela, empresa, !serve, hoje)
        })?;
        self.agora = Agora { respondendo: true, ..Agora::default() };
        let Some(aberta) = &mut self.aberta else { return Ok(()) };
        aberta.usos.store(0, Ordering::Relaxed);
        if let Err(erro) = aberta.conversa.dizer(&texto) {
            self.terminar(banco, Some(&erro))?;
        }
        Ok(())
    }

    fn abrir(&self, banco: &Banco, motor: &dyn Motor, enviar: &Enviar, p: &Preferencias, regras: String) -> Result<Aberta> {
        let vez = self.vez;
        let usos = Arc::new(AtomicU32::new(0));
        let (contar, para_o_banco) = (Arc::clone(&usos), Arc::clone(enviar));
        let usar: Usar = Arc::new(move |nome, argumentos| {
            if contar.fetch_add(1, Ordering::Relaxed) >= assistente::MAXIMO_USOS {
                return Err("você já usou ferramentas demais nesta resposta. Responda com o que tem".into());
            }
            let (responder, resposta) = mpsc::channel();
            para_o_banco(Novidade::Ferramenta { vez, nome: nome.to_owned(), argumentos, responder });
            resposta.recv_timeout(ESPERA).unwrap_or_else(|_| Err("o app está ocupado. Tente de novo".into()))
        });
        // O sorteio do SQLite usa o do Windows.
        let senha: String = banco.conexao().query_row("SELECT lower(hex(randomblob(32)))", [], |l| l.get(0))?;
        let servidor = Servidor::abrir(NOME, "", 0, senha.clone(), assistente::ferramentas(), Arc::clone(&usar))?;
        let abertura = Abertura { modelo: p.modelo_ia, regras: regras.clone(), url: servidor.url(), senha, ferramentas: assistente::ferramentas(), usar };
        let falar = Arc::clone(enviar);
        let conversa = motor.conversar(&abertura, Arc::new(move |fala| falar(Novidade::Fala { vez, fala }))).map_err(anyhow::Error::msg)?;
        Ok(Aberta { conversa, _servidor: servidor, modelo: p.modelo_ia, regras, usos })
    }

    /// Devolve o aviso para a interface, se algo mudou.
    pub fn ouvir(&mut self, banco: &Banco, vez: u64, fala: Fala) -> Option<String> {
        // O gasto conta mesmo se a pessoa já parou.
        if let Fala::Fim { uso: Some(uso), .. } = &fala
            && let Err(erro) = banco.escrever(|c| escrita::anotar_uso(c, "assistente", std::slice::from_ref(uso)))
        {
            tracing::error!(erro = %format!("{erro:#}"), "o gasto da IA não foi anotado");
        }
        if vez != self.vez || !self.agora.respondendo {
            return None;
        }
        match fala {
            Fala::Bloco => {
                self.agora.passo = None;
                if !self.agora.texto.is_empty() {
                    self.agora.texto.push_str("\n\n");
                }
            }
            Fala::Texto(t) => self.agora.texto.push_str(&t),
            Fala::Usou(nome) => self.agora.passo = Some(assistente::passo(&nome)),
            Fala::Fim { erro, .. } => {
                if let Err(erro) = self.terminar(banco, erro.as_deref()) {
                    tracing::error!(erro = %format!("{erro:#}"), "a resposta do assistente não foi guardada");
                }
            }
        }
        Some(self.evento())
    }

    fn terminar(&mut self, banco: &Banco, erro: Option<&str>) -> Result<()> {
        let texto = std::mem::take(&mut self.agora).texto;
        banco.escrever(|c| assistente::responder(c, &texto, erro))
    }

    /// O que já chegou fica na conversa.
    pub fn parar(&mut self, banco: &Banco) -> Result<()> {
        if self.agora.respondendo {
            self.terminar(banco, Some("Você parou a resposta"))?;
        }
        self.fechar();
        Ok(())
    }

    pub fn ferramenta(&self, banco: &Banco, vez: u64, nome: &str, argumentos: &Value, p: &Preferencias, hoje: NaiveDate) -> Result<String, String> {
        if vez != self.vez || !self.agora.respondendo || !p.assistente_com_ia {
            return Err("a pessoa parou esta conversa".into());
        }
        assistente::usar(banco, nome, argumentos, p, hoje).map_err(|e| format!("{e:#}"))
    }
}
