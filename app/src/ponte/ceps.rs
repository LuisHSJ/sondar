//! O download dos endereços de uma cidade no IBGE, para pôr no mapa quem só está na Receita.

use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::ensure;

use super::*;
use crate::crm::ceps;
use crate::fontes::Parada;
use crate::fontes::ceps::{self as ibge, Cep};
use crate::fontes::lugares::Cidade;

#[derive(Default)]
pub(super) struct Ceps {
    vez: u64,
    andando: Option<Andando>,
    /// Por que a última tentativa não deu certo, e em que cidade.
    erro: Option<(u32, String)>,
}

struct Andando {
    cidade: u32,
    parar: Arc<Parada>,
    /// Quanto veio e o tamanho todo.
    bytes: Arc<[AtomicU64; 2]>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Situacao {
    /// "falta", "baixando" ou "pronto". No Brasil inteiro não há o que baixar: valem os das cidades que já vieram.
    estado: &'static str,
    baixados: u64,
    /// Zero enquanto o IBGE não diz.
    bytes: u64,
    erro: Option<String>,
}

impl Ponte {
    pub(super) fn situacao_dos_ceps(&self, busca: i64) -> Result<Situacao> {
        let c = self.banco.conexao();
        let alvo = buscas::alvo(c, busca)?.1;
        let cidade = alvo.codigo;
        let andando = self.ceps.andando.as_ref().filter(|a| a.cidade == cidade);
        let bytes = |i: usize| andando.map_or(0, |a| a.bytes[i].load(Ordering::Relaxed));
        Ok(Situacao {
            estado: if andando.is_some() { "baixando" } else if alvo.pais_inteiro() || ceps::tem(c, cidade)? { "pronto" } else { "falta" },
            baixados: bytes(0),
            bytes: bytes(1),
            erro: self.ceps.erro.as_ref().filter(|e| e.0 == cidade).map(|e| e.1.clone()),
        })
    }

    pub(super) fn baixar_ceps(&mut self, busca: i64) -> Result<()> {
        ensure!(self.ceps.andando.is_none(), "o app já está baixando os endereços de uma cidade. Espere terminar");
        let cidade = buscas::alvo(self.banco.conexao(), busca)?.1;
        ensure!(!cidade.pais_inteiro(), "os endereços são baixados uma cidade por vez. Busque pela cidade para ver as empresas pelo CEP");
        self.ceps.vez += 1;
        let (parar, bytes) = (Arc::new(Parada::default()), Arc::new([AtomicU64::new(0), AtomicU64::new(0)]));
        self.ceps.andando = Some(Andando { cidade: cidade.codigo, parar: Arc::clone(&parar), bytes: Arc::clone(&bytes) });
        self.ceps.erro = None;
        // Cada download tem o seu arquivo: o que foi cancelado pode ainda estar fechando o dele.
        let parcial = self.reais.raiz.join(format!("{PARCIAL}{}", self.ceps.vez));
        let (rede, enviar, vez) = (Arc::clone(&self.rede), Arc::clone(&self.enviar), self.ceps.vez);
        let r = std::thread::Builder::new().name("ceps".into()).spawn(move || {
            let trabalho = || ibge::baixar(&*rede, &cidade, &parcial, &parar, |veio, total| {
                bytes[0].store(veio, Ordering::Relaxed);
                bytes[1].store(total, Ordering::Relaxed);
            });
            let r = catch_unwind(AssertUnwindSafe(trabalho)).unwrap_or_else(|_| Err(anyhow::anyhow!("a leitura falhou de forma inesperada")));
            if let Err(erro) = &r && !parar.pedida() {
                tracing::warn!(erro = %format!("{erro:#}"), "os endereços do IBGE não vieram");
            }
            enviar(Novidade::Ceps { vez, cidade, resultado: r.map_err(|e| format!("{e:#}")) });
        });
        if r.is_err() {
            self.ceps.andando = None;
        }
        r.map(|_| ()).context("não foi possível começar o download")
    }

    pub(super) fn parar_ceps(&mut self) {
        if let Some(a) = self.ceps.andando.take() {
            a.parar.pedir();
        }
    }

    pub(super) fn chegaram_ceps(&mut self, vez: u64, cidade: &Cidade, resultado: Result<Vec<Cep>, String>) -> Option<String> {
        // Cancelado, ou de antes de os dados serem trocados.
        if vez != self.ceps.vez || self.ceps.andando.take().is_none() {
            return None;
        }
        let r = resultado.and_then(|todos| {
            self.banco.escrever(|c| ceps::guardar(c, cidade.codigo, &todos)).map_err(|e| format!("{e:#}"))?;
            tracing::info!(quantos = todos.len(), "CEPs da cidade guardados");
            Ok(())
        });
        self.ceps.erro = r.err().map(|e| (cidade.codigo, e));
        Some(evento_mudou())
    }
}

const PARCIAL: &str = "enderecos-ibge.parcial";

/// O que sobrou se o app foi fechado no meio.
pub(super) fn limpar(raiz: &Path) {
    let Ok(pasta) = std::fs::read_dir(raiz) else { return };
    for a in pasta.flatten().filter(|a| a.file_name().to_string_lossy().starts_with(PARCIAL)) {
        let _ = std::fs::remove_file(a.path());
    }
}

#[cfg(test)]
mod testes {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::super::testes::ponte;
    use super::*;
    use crate::fontes::apoio::RedeFalsa;
    use crate::fontes::ceps::testes::{pacote, servidor};

    fn preparar(p: &mut Ponte, zip: Vec<u8>) -> Receiver<Novidade> {
        let (envia, recebe) = channel();
        p.enviar = Arc::new(move |n| { let _ = envia.send(n); });
        p.rede = Arc::new(RedeFalsa::nova(move |e, _| Ok(servidor(e, zip.clone()))));
        p.banco.conexao().execute("INSERT OR IGNORE INTO buscas (id, chave, ramo, cidade, em, andamento) VALUES (1, 'x', '{\"nome\":\"x\",\"termo\":\"x\",\"cnaes\":[]}',
            '{\"codigo\":3507506,\"nome\":\"Botucatu\",\"uf\":\"SP\",\"lat\":-22.88,\"lon\":-48.44}', '2026-12-26', '{}')", []).unwrap();
        recebe
    }

    fn estado(p: &Ponte) -> (&'static str, bool) {
        let s = p.situacao_dos_ceps(1).unwrap();
        (s.estado, s.erro.is_some())
    }

    #[test]
    fn baixa_guarda_e_o_cancelado_nao_entra() {
        let (_d, mut p) = ponte();
        let espera = Duration::from_secs(10);
        let recebe = preparar(&mut p, b"defeito".to_vec());
        p.baixar_ceps(1).unwrap();
        assert!(p.baixar_ceps(1).is_err(), "um de cada vez");
        assert!(p.receber(recebe.recv_timeout(espera).unwrap()).unwrap().contains("mudou"));
        assert_eq!(estado(&p), ("falta", true));

        let recebe = preparar(&mut p, pacote("35;18602060;A;-22.88;-48.44\n"));
        p.baixar_ceps(1).unwrap();
        assert_eq!(estado(&p), ("baixando", false));
        p.parar_ceps();
        assert_eq!(estado(&p), ("falta", false));
        p.baixar_ceps(1).unwrap();
        // O primeiro que chega é o cancelado, e a ordem não importa.
        let avisos = [recebe.recv_timeout(espera).unwrap(), recebe.recv_timeout(espera).unwrap()].map(|n| p.receber(n).is_some());
        assert_eq!(avisos.iter().filter(|a| **a).count(), 1);
        assert_eq!(estado(&p), ("pronto", false));
        assert!(!std::fs::read_dir(&p.reais.raiz).unwrap().flatten().any(|a| a.file_name().to_string_lossy().starts_with(PARCIAL)));
    }

    #[test]
    fn no_brasil_inteiro_nao_ha_o_que_baixar() {
        let (_d, mut p) = ponte();
        let _recebe = preparar(&mut p, vec![]);
        let brasil = serde_json::to_string(&Cidade::brasil()).unwrap();
        p.banco.conexao().execute("UPDATE buscas SET cidade = ?1 WHERE id = 1", [brasil]).unwrap();
        assert_eq!(estado(&p), ("pronto", false));
        assert!(p.baixar_ceps(1).is_err());
    }

    #[test]
    fn o_que_sobrou_de_um_fechamento_some() {
        let d = tempfile::tempdir().unwrap();
        for nome in ["enderecos-ibge.parcial3", "crm.db"] {
            std::fs::write(d.path().join(nome), "x").unwrap();
        }
        limpar(d.path());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().flatten().map(|a| a.file_name()).collect::<Vec<_>>(), ["crm.db"]);
    }
}
