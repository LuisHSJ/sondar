//! As ruas do mapa. O app baixa, guarda no computador e entrega à janela, que continua sem acesso à internet.
//!
//! O serviço recebe o endereço de internet da pessoa e o pedaço do mapa que ela olha. Nada das empresas vai para ele.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};

use crate::fontes::Rede;

/// O único lugar do código que sabe de onde vêm as ruas. Trocar de serviço é trocar estes dois.
const CATALOGO: &str = "https://tiles.openfreemap.org/planet";
const SERVIDOR: &str = "https://tiles.openfreemap.org/";

const JUNTOS: usize = 4;
const LIMITE: Duration = Duration::from_secs(15);
/// Um pedaço de uma cidade grande tem menos de 1 MB.
const MAIOR: usize = 4 * 1024 * 1024;
/// O detalhe máximo do serviço.
const FUNDO: u32 = 14;
const VALE: Duration = Duration::from_secs(60 * 24 * 60 * 60);
const TETO: u64 = 200 * 1024 * 1024;
const DEPOIS_DE_LIMPAR: u64 = 150 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Falta {
    /// O endereço não é de um pedaço do mapa.
    Invalido,
    /// A pessoa não ligou o mapa.
    Desligado,
    SemRede,
}

pub type Pronto = Box<dyn FnOnce(Result<Vec<u8>, Falta>) + Send>;

pub struct Ruas {
    dentro: Arc<Dentro>,
    fila: mpsc::Sender<(Pedaco, Pronto)>,
}

struct Dentro {
    pasta: PathBuf,
    rede: Arc<dyn Rede>,
    ligado: AtomicBool,
    /// Muda a cada edição do mapa, umas quatro vezes por mês.
    modelo: Mutex<Option<String>>,
    /// Quanto há na pasta. Só é contado quando chega o primeiro pedaço novo.
    ocupado: Mutex<Option<u64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pedaco {
    z: u32,
    x: u32,
    y: u32,
}

impl Pedaco {
    /// "13/2974/4478". Só números dentro da faixa: nada que a janela diga vira endereço.
    fn ler(caminho: &str) -> Option<Self> {
        let mut n = caminho.split('/').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse::<u32>().ok()).flatten());
        let p = Self { z: n.next()??, x: n.next()??, y: n.next()?? };
        (n.next().is_none() && p.z <= FUNDO && p.x < 1 << p.z && p.y < 1 << p.z).then_some(p)
    }
}

impl Ruas {
    pub fn novas(pasta: PathBuf, rede: Arc<dyn Rede>, ligado: bool) -> Result<Self> {
        let dentro = Arc::new(Dentro { pasta, rede, ligado: AtomicBool::new(ligado), modelo: Mutex::default(), ocupado: Mutex::default() });
        let (fila, recebe) = mpsc::channel::<(Pedaco, Pronto)>();
        let recebe = Arc::new(Mutex::new(recebe));
        for _ in 0..JUNTOS {
            let (dentro, recebe) = (Arc::clone(&dentro), Arc::clone(&recebe));
            std::thread::Builder::new()
                .name("ruas".into())
                .spawn(move || {
                    loop {
                        let proximo = recebe.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok((pedaco, pronto)) = proximo else { return };
                        pronto(dentro.pegar(pedaco));
                    }
                })
                .context("não foi possível preparar o mapa")?;
        }
        Ok(Self { dentro, fila })
    }

    pub fn ligar(&self, sim: bool) {
        self.dentro.ligado.store(sim, Ordering::Relaxed);
    }

    /// Volta na hora. A resposta vem de outra thread.
    pub fn pedir(&self, caminho: &str, pronto: Pronto) {
        match Pedaco::ler(caminho) {
            None => pronto(Err(Falta::Invalido)),
            Some(_) if !self.dentro.ligado.load(Ordering::Relaxed) => pronto(Err(Falta::Desligado)),
            Some(p) => {
                if let Err(mpsc::SendError((_, pronto))) = self.fila.send((p, pronto)) {
                    pronto(Err(Falta::SemRede));
                }
            }
        }
    }
}

/// A pasta mostra que cidades a pessoa olhou: some quando ela desliga o mapa.
pub fn apagar(pasta: &Path) -> Result<()> {
    match std::fs::remove_dir_all(pasta) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("não foi possível apagar as ruas guardadas"),
        _ => Ok(()),
    }
}

impl Dentro {
    fn pegar(&self, p: Pedaco) -> Result<Vec<u8>, Falta> {
        let arquivo = self.pasta.join(format!("{}-{}-{}.pbf", p.z, p.x, p.y));
        let guardado = std::fs::read(&arquivo).ok();
        let novo = std::fs::metadata(&arquivo).and_then(|m| m.modified()).is_ok_and(|em| em.elapsed().is_ok_and(|t| t < VALE));
        if let Some(bytes) = guardado.as_ref().filter(|_| novo) {
            return Ok(bytes.clone());
        }
        match self.baixar(p) {
            Ok(bytes) => {
                // Sem conseguir guardar, o mapa aparece do mesmo jeito.
                if self.ligado.load(Ordering::Relaxed) && let Err(erro) = self.guardar(&arquivo, &bytes) {
                    tracing::warn!(erro = %format!("{erro:#}"), "um pedaço do mapa não foi guardado");
                }
                Ok(bytes)
            }
            Err(erro) => {
                tracing::warn!(erro = %format!("{erro:#}"), "um pedaço do mapa não veio");
                // Rua de meses atrás ainda serve.
                guardado.ok_or(Falta::SemRede)
            }
        }
    }

    fn baixar(&self, p: Pedaco) -> Result<Vec<u8>> {
        let modelo = self.modelo()?;
        let endereco = modelo.replace("{z}", &p.z.to_string()).replace("{x}", &p.x.to_string()).replace("{y}", &p.y.to_string());
        let r = self.rede.pegar(&endereco, LIMITE)?;
        if r.status != 200 {
            // A edição pode ter saído do ar: a próxima tentativa pergunta qual é a atual.
            *self.modelo.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
        ensure!(r.status == 200, "o servidor do mapa respondeu com o erro {}", r.status);
        ensure!(r.corpo.len() <= MAIOR && !r.corpo.starts_with(b"<"), "o servidor do mapa mandou outra coisa");
        Ok(r.corpo)
    }

    fn modelo(&self) -> Result<String> {
        // Quem chega junto espera: a pergunta é feita uma vez só.
        let mut modelo = self.modelo.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(m) = &*modelo {
            return Ok(m.clone());
        }
        let r = self.rede.pegar(CATALOGO, LIMITE)?;
        ensure!(r.status == 200, "o servidor do mapa respondeu com o erro {}", r.status);
        let catalogo: serde_json::Value = serde_json::from_slice(&r.corpo).context("o servidor do mapa mandou outra coisa")?;
        let m = catalogo["tiles"][0].as_str().unwrap_or_default();
        ensure!(m.starts_with(SERVIDOR) && ["{z}", "{x}", "{y}"].iter().all(|p| m.contains(p)), "o servidor do mapa mudou de endereço");
        Ok(modelo.insert(m.to_owned()).clone())
    }

    fn guardar(&self, arquivo: &Path, bytes: &[u8]) -> Result<()> {
        let mut ocupado = self.ocupado.lock().unwrap_or_else(PoisonError::into_inner);
        std::fs::create_dir_all(&self.pasta)?;
        // Escrito inteiro antes de valer: um arquivo pela metade viraria um buraco no mapa.
        let parcial = arquivo.with_extension("parcial");
        std::fs::write(&parcial, bytes)?;
        std::fs::rename(&parcial, arquivo)?;
        let total = match *ocupado {
            Some(antes) => antes + bytes.len() as u64,
            None => arquivos(&self.pasta)?.iter().map(|a| a.1).sum(),
        };
        *ocupado = Some(if total > TETO { limpar(&self.pasta, DEPOIS_DE_LIMPAR)? } else { total });
        Ok(())
    }
}

fn arquivos(pasta: &Path) -> Result<Vec<(SystemTime, u64, PathBuf)>> {
    let mut todos = vec![];
    for a in std::fs::read_dir(pasta)? {
        let a = a?;
        let m = a.metadata()?;
        todos.push((m.modified()?, m.len(), a.path()));
    }
    Ok(todos)
}

/// Apaga os mais antigos até caber. Devolve quanto ficou.
fn limpar(pasta: &Path, cabe: u64) -> Result<u64> {
    let mut todos = arquivos(pasta)?;
    todos.sort();
    let mut total: u64 = todos.iter().map(|a| a.1).sum();
    for (_, tamanho, caminho) in todos {
        if total <= cabe {
            break;
        }
        std::fs::remove_file(caminho)?;
        total -= tamanho;
    }
    Ok(total)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::fontes::apoio::{RedeFalsa, resposta};
    use crate::fontes::{Falha, Resposta};

    const MODELO: &str = r#"{"tiles":["https://tiles.openfreemap.org/planet/2026_pt/{z}/{x}/{y}.pbf"]}"#;

    fn servico(e: &str) -> Result<Resposta, Falha> {
        Ok(resposta(200, e, if e == CATALOGO { MODELO } else { "ruas" }))
    }

    fn montar(pasta: &Path, ligado: bool, tratar: impl Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync + 'static) -> (Ruas, Arc<RedeFalsa>) {
        let rede = Arc::new(RedeFalsa::nova(tratar));
        (Ruas::novas(pasta.join("mapa"), Arc::clone(&rede) as Arc<dyn Rede>, ligado).unwrap(), rede)
    }

    fn pegar(r: &Ruas, caminho: &str) -> Result<Vec<u8>, Falta> {
        let (envia, recebe) = mpsc::channel();
        r.pedir(caminho, Box::new(move |x| envia.send(x).unwrap()));
        recebe.recv_timeout(Duration::from_secs(10)).unwrap()
    }

    fn pedidos(rede: &RedeFalsa) -> usize {
        rede.pedidos.lock().unwrap().len()
    }

    #[test]
    fn so_aceita_pedacos_que_existem() {
        assert_eq!(Pedaco::ler("13/2974/4478"), Some(Pedaco { z: 13, x: 2974, y: 4478 }));
        for ruim in ["", "13", "13/1", "13/1/1/1", "15/1/1", "2/4/0", "2/0/4", "-1/0/0", "+1/0/0", "1/0/..", "1/0/0?x=1", "1//0", "99999999999/0/0", "https://a.b/1/0/0"] {
            assert_eq!(Pedaco::ler(ruim), None, "{ruim}");
        }
        let d = tempfile::tempdir().unwrap();
        let (r, rede) = montar(d.path(), true, |e, _| servico(e));
        assert_eq!(pegar(&r, "15/1/1"), Err(Falta::Invalido));
        assert_eq!(pedidos(&rede), 0);
    }

    #[test]
    fn baixa_uma_vez_e_desligado_nao_sai_do_computador() {
        let d = tempfile::tempdir().unwrap();
        let (r, rede) = montar(d.path(), false, |e, _| servico(e));
        assert_eq!(pegar(&r, "1/0/0"), Err(Falta::Desligado));
        assert_eq!(pedidos(&rede), 0);
        r.ligar(true);
        assert_eq!(pegar(&r, "1/0/0").unwrap(), b"ruas");
        assert_eq!(pegar(&r, "1/0/0").unwrap(), b"ruas");
        assert_eq!(pegar(&r, "1/0/1").unwrap(), b"ruas");
        assert_eq!(pedidos(&rede), 3, "o catálogo uma vez e cada pedaço uma vez");
        apagar(&d.path().join("mapa")).unwrap();
        apagar(&d.path().join("mapa")).unwrap();
        assert!(!d.path().join("mapa").exists());
    }

    #[test]
    fn sem_internet_usa_o_que_ja_viu() {
        let d = tempfile::tempdir().unwrap();
        let (r, _) = montar(d.path(), true, |e, _| servico(e));
        pegar(&r, "1/0/0").unwrap();
        // Já passou do prazo, e a internet caiu.
        let velho = SystemTime::now() - VALE - Duration::from_secs(60);
        std::fs::File::options().write(true).open(d.path().join("mapa/1-0-0.pbf")).unwrap().set_modified(velho).unwrap();
        let (r, _) = montar(d.path(), true, |_, _| Err(Falha::NaoExiste));
        assert_eq!(pegar(&r, "1/0/0").unwrap(), b"ruas");
        assert_eq!(pegar(&r, "1/1/1"), Err(Falta::SemRede));
    }

    #[test]
    fn nao_segue_para_outro_servidor_nem_guarda_pagina_de_erro() {
        let d = tempfile::tempdir().unwrap();
        let (r, _) = montar(d.path(), true, |e, _| Ok(resposta(200, e, r#"{"tiles":["https://outro.example/{z}/{x}/{y}"]}"#)));
        assert_eq!(pegar(&r, "1/0/0"), Err(Falta::SemRede));
        let (r, _) = montar(d.path(), true, |e, _| if e == CATALOGO { servico(e) } else { Ok(resposta(404, e, "não achei")) });
        assert_eq!(pegar(&r, "1/0/0"), Err(Falta::SemRede));
        assert!(!d.path().join("mapa").exists());
    }

    #[test]
    fn apaga_os_mais_antigos_quando_enche() {
        let d = tempfile::tempdir().unwrap();
        for (i, nome) in ["velho", "medio", "novo"].iter().enumerate() {
            let p = d.path().join(nome);
            std::fs::write(&p, [0; 10]).unwrap();
            std::fs::File::options().write(true).open(p).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1000 + i as u64)).unwrap();
        }
        assert_eq!(limpar(d.path(), 20).unwrap(), 20);
        assert!(!d.path().join("velho").exists() && d.path().join("novo").exists());
    }
}
