//! Os áudios, as fotos e os documentos das conversas: baixar do WhatsApp, passar áudio para texto neste computador e abrir.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Serialize;

use super::{Ponte, Saida, em_segundo_plano, evento_aviso, evento_mudou};
use crate::busca::Novidade;
use crate::canais::aparelho::Ordem;
use crate::canais::leitura::Tipo;
use crate::crm::{audios, recebidos};
use crate::voz::modelo;

const DE_NOVO: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Andamento {
    bytes: AtomicU64,
    parar: AtomicBool,
}

#[derive(Default)]
pub(super) struct Audios {
    baixando: HashSet<i64>,
    /// Depois de uma falha, o app espera um pouco.
    baixar_em: Option<Instant>,
    transcrevendo: bool,
    modelo: Option<Arc<Andamento>>,
    /// Por que o modelo não foi baixado.
    erro: Option<String>,
}

#[cfg(test)]
impl Audios {
    pub(super) fn sem_espera(&mut self) {
        self.baixar_em = None;
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Situacao {
    /// "falta", "baixando" ou "pronto".
    estado: &'static str,
    baixados: u64,
    bytes: u64,
    /// Baixado por este app. Falso com "pronto": é o do Entrelinhas.
    nosso: bool,
    erro: Option<String>,
}

impl Ponte {
    /// Ao fechar a conexão, ninguém mais traz o que foi pedido.
    pub(super) fn esquecer_downloads(&mut self) {
        self.audios.baixando.clear();
    }

    pub(super) fn limpar_arquivos(&self) -> Result<()> {
        self.banco.escrever(|c| {
            audios::limpar(c)?;
            recebidos::limpar(c)
        })
    }

    /// Ao trocar de dados. O modelo é o mesmo para todos.
    pub(super) fn recomecar_audios(&mut self) {
        self.audios.baixando.clear();
        self.audios.transcrevendo = false;
    }

    /// Pede o que falta baixar e passa o próximo para texto.
    pub(super) fn cuidar_dos_audios(&mut self) {
        if let Err(erro) = self.baixar_arquivos().and_then(|()| self.transcrever_proximo()) {
            tracing::error!(erro = %format!("{erro:#}"), "um áudio não pôde ser tratado");
        }
    }

    fn baixar_arquivos(&mut self) -> Result<()> {
        if !self.aparelho_conectado() || self.audios.baixar_em.is_some_and(|t| Instant::now() < t) {
            return Ok(());
        }
        let c = self.banco.conexao();
        let sons = audios::por_baixar(c)?.into_iter().map(|(evento, chave)| (evento, Tipo::Audio, chave));
        for (evento, tipo, chave) in recebidos::por_baixar(c)?.into_iter().chain(sons) {
            if !self.audios.baixando.contains(&evento) && self.pedir_ao_aparelho(Ordem::Baixar { evento, tipo, chave }) {
                self.audios.baixando.insert(evento);
            }
        }
        Ok(())
    }

    pub(super) fn baixou(&mut self, evento: i64, bytes: Result<Vec<u8>, String>) -> bool {
        self.audios.baixando.remove(&evento);
        if let Err(erro) = &bytes {
            tracing::warn!(%erro, "um arquivo da conversa não foi baixado");
            self.audios.baixar_em = Some(Instant::now() + DE_NOVO);
        }
        let r = self.banco.escrever(|c| Ok(match (recebidos::conhece(c, evento)?, &bytes) {
            (true, Ok(b)) => recebidos::baixou(c, evento, b)?,
            (true, Err(_)) => { recebidos::nao_baixou(c, evento)?; None }
            (false, Ok(b)) => { audios::baixou(c, evento, b)?; None }
            (false, Err(_)) => { audios::nao_baixou(c, evento)?; None }
        }));
        match (r, bytes) {
            (Ok(Some(nome)), Ok(bytes)) => {
                let dito = self.guardar_e_abrir(&nome, &bytes).unwrap_or_else(|e| format!("{e:#}."));
                self.saidas.push(Saida::Json(evento_aviso(&dito)));
            }
            (Err(erro), _) => tracing::error!(erro = %format!("{erro:#}"), "um arquivo da conversa não foi guardado"),
            _ => {}
        }
        true
    }

    /// Devolve o que dizer à pessoa.
    fn guardar_e_abrir(&self, nome: &str, bytes: &[u8]) -> Result<String> {
        let caminho = self.sistema.guardar(nome, bytes)?;
        let nome = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !recebidos::pode_abrir(&caminho) {
            self.sistema.mostrar_na_pasta(&caminho)?;
            return Ok(format!("{nome} está na pasta Downloads. O app não abre esse tipo de arquivo: só abra se confiar em quem mandou."));
        }
        self.sistema.abrir_arquivo(&caminho).with_context(|| format!("{nome} está na pasta Downloads, mas não abriu"))?;
        Ok(format!("{nome} está na pasta Downloads."))
    }

    /// O aviso para a pessoa, se já abriu. Sem ele, o arquivo ainda vem do WhatsApp.
    pub(super) fn abrir_recebido(&mut self, evento: i64) -> Result<Option<String>> {
        let conectado = self.aparelho_conectado();
        let Some((nome, bytes)) = self.banco.escrever(|c| recebidos::pedir(c, evento, conectado))? else {
            self.audios.baixar_em = None;
            return Ok(None);
        };
        self.guardar_e_abrir(&nome, &bytes).map(Some)
    }

    pub(super) fn ver_foto(&self, evento: i64) -> Result<String> {
        let (tipo, foto) = recebidos::ver(self.banco.conexao(), evento)?;
        Ok(format!("data:{tipo};base64,{}", BASE64_STANDARD.encode(foto)))
    }

    /// Um por vez: cada um usa o processador inteiro e meio giga de memória.
    fn transcrever_proximo(&mut self) -> Result<()> {
        if self.audios.transcrevendo || !audios::esperando(self.banco.conexao())? {
            return Ok(());
        }
        let Some(modelo) = self.voz.achar(&self.reais.modelos) else { return Ok(()) };
        let Some((evento, som)) = self.banco.escrever(audios::comecar)? else {
            self.saidas.push(Saida::Json(evento_mudou()));
            return Ok(());
        };
        let (voz, enviar, dados) = (Arc::clone(&self.voz), Arc::clone(&self.enviar), self.dados);
        em_segundo_plano("voz", move || {
            let resultado = catch_unwind(AssertUnwindSafe(|| voz.transcrever(&modelo, &som))).unwrap_or_else(|_| Err("a transcrição falhou de forma inesperada".into()));
            enviar(Novidade::Transcrita { dados, evento, resultado });
        })?;
        self.audios.transcrevendo = true;
        Ok(())
    }

    pub(super) fn transcrita(&mut self, dados: u64, evento: i64, resultado: Result<String, String>) -> Option<String> {
        if dados != self.dados {
            return None;
        }
        self.audios.transcrevendo = false;
        let r = self.banco.escrever(|c| {
            audios::transcrito(c, evento, resultado)?;
            audios::limpar(c)
        });
        if let Err(erro) = r {
            tracing::error!(erro = %format!("{erro:#}"), "o texto de um áudio não foi guardado");
        }
        Some(evento_mudou())
    }

    pub(super) fn ouvir(&self, evento: i64) -> Result<String> {
        let (tipo, som) = audios::ouvir(self.banco.conexao(), evento)?;
        Ok(format!("data:{tipo};base64,{}", BASE64_STANDARD.encode(som)))
    }

    pub(super) fn juntar_audio(&self, empresa: i64, dados: &str) -> Result<()> {
        ensure!(dados.len() <= audios::MAIOR / 3 * 4 + 8, "o áudio tem mais de 16 MB");
        let som = BASE64_STANDARD.decode(dados).context("o arquivo não chegou inteiro. Tente de novo")?;
        self.banco.escrever(|c| audios::juntar(c, empresa, &som))
    }

    pub(super) fn situacao_da_voz(&self) -> Situacao {
        let andamento = self.audios.modelo.as_ref();
        Situacao {
            estado: if andamento.is_some() { "baixando" } else if self.voz.achar(&self.reais.modelos).is_some() { "pronto" } else { "falta" },
            baixados: andamento.map_or(0, |a| a.bytes.load(Ordering::Relaxed)),
            bytes: modelo::BYTES,
            nosso: modelo::baixado(&self.reais.modelos),
            erro: self.audios.erro.clone(),
        }
    }

    pub(super) fn baixar_modelo(&mut self) -> Result<()> {
        ensure!(self.audios.modelo.is_none(), "o download já começou");
        let andamento = Arc::new(Andamento::default());
        let (voz, enviar, pasta, a) = (Arc::clone(&self.voz), Arc::clone(&self.enviar), self.reais.modelos.clone(), Arc::clone(&andamento));
        em_segundo_plano("modelo", move || {
            let baixar = || voz.baixar(&pasta, &mut |n| {
                a.bytes.store(n, Ordering::Relaxed);
                !a.parar.load(Ordering::Relaxed)
            });
            let r = catch_unwind(AssertUnwindSafe(baixar)).unwrap_or_else(|_| Err(anyhow::anyhow!("o download falhou de forma inesperada")));
            // Quem cancelou não quer o arquivo pela metade.
            let erro = if a.parar.load(Ordering::Relaxed) && r.is_err() {
                let _ = modelo::remover(&pasta);
                None
            } else {
                r.err().map(|e| {
                    tracing::warn!(erro = %format!("{e:#}"), "o modelo da transcrição não foi baixado");
                    e.to_string()
                })
            };
            enviar(Novidade::Modelo { erro });
        })?;
        self.audios.modelo = Some(andamento);
        self.audios.erro = None;
        Ok(())
    }

    pub(super) fn parar_modelo(&self) {
        if let Some(a) = &self.audios.modelo {
            a.parar.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn acabou_modelo(&mut self, erro: Option<String>) -> Option<String> {
        self.audios.modelo = None;
        self.audios.erro = erro;
        Some(evento_mudou())
    }

    pub(super) fn remover_modelo(&self) -> Result<()> {
        ensure!(self.audios.modelo.is_none(), "o download está em andamento");
        ensure!(!self.audios.transcrevendo, "há um áudio virando texto agora. Tente de novo daqui a pouco");
        modelo::remover(&self.reais.modelos)
    }
}
