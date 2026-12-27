//! O arquivo do modelo que escuta: onde está e como baixar. O endereço, o tamanho e a soma são fixos.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

const ARQUIVO: &str = "cohere-transcribe-2.0-nano-Q8_0.gguf";
pub const BYTES: u64 = 527_797_280;
const SOMA: &str = "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89";
const ENDERECO: &str = "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf";

fn nosso(pasta: &Path) -> PathBuf {
    pasta.join(ARQUIVO)
}

fn inteiro(arquivo: &Path) -> bool {
    fs::metadata(arquivo).is_ok_and(|m| m.is_file() && m.len() == BYTES)
}

/// O que o app baixou ou, sem ele, o mesmo arquivo que o Entrelinhas já tem neste computador.
pub fn achar(pasta: &Path) -> Option<PathBuf> {
    let do_entrelinhas = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Entrelinhas/models/cohere-transcribe-2-nano-q8").join(ARQUIVO));
    [Some(nosso(pasta)), do_entrelinhas].into_iter().flatten().find(|a| inteiro(a))
}

/// O arquivo é do app, e não do Entrelinhas.
pub fn baixado(pasta: &Path) -> bool {
    inteiro(&nosso(pasta))
}

pub fn remover(pasta: &Path) -> Result<()> {
    if pasta.exists() {
        fs::remove_dir_all(pasta).context("não foi possível apagar o arquivo. Ele pode estar em uso, tente de novo")?;
    }
    Ok(())
}

/// Continua de onde parou. `andar` recebe quantos bytes já vieram e devolve falso para parar.
pub fn baixar(pasta: &Path, andar: impl FnMut(u64) -> bool) -> Result<()> {
    let agente = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // Se a rede some sem avisar, a leitura não espera para sempre. O download continua de onde parou.
        .timeout_per_read(Some(Duration::from_secs(30)))
        .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build())
        .build()
        .new_agent();
    let pedir = |de: u64| -> Result<(bool, Box<dyn Read>)> {
        let mut p = agente.get(ENDERECO);
        if de > 0 {
            p = p.header("Range", format!("bytes={de}-"));
        }
        let r = p.call().context("não foi possível baixar. Confira a internet e tente de novo")?;
        Ok((r.status().as_u16() == 206, Box::new(r.into_body().into_reader())))
    };
    receber(pasta, BYTES, SOMA, pedir, andar)
}

fn receber(pasta: &Path, bytes: u64, soma: &str, pedir: impl Fn(u64) -> Result<(bool, Box<dyn Read>)>, mut andar: impl FnMut(u64) -> bool) -> Result<()> {
    fs::create_dir_all(pasta).context("não foi possível criar a pasta do modelo")?;
    let parcial = pasta.join(format!("{ARQUIVO}.parcial"));
    let mut tem = fs::metadata(&parcial).map_or(0, |m| m.len());
    if tem > bytes {
        fs::remove_file(&parcial)?;
        tem = 0;
    }
    if tem < bytes {
        let (continua, mut corpo) = pedir(tem)?;
        if !continua {
            tem = 0;
        }
        let mut arquivo = if continua { OpenOptions::new().append(true).open(&parcial) } else { File::create(&parcial) }?;
        let (mut pedaco, mut avisado) = (vec![0; 256 * 1024], Instant::now());
        andar(tem);
        loop {
            let n = corpo.read(&mut pedaco).context("a internet caiu no meio. Tente de novo: o app continua de onde parou")?;
            if n == 0 {
                break;
            }
            tem += n as u64;
            ensure!(tem <= bytes, "o arquivo veio maior do que devia");
            arquivo.write_all(&pedaco[..n]).context("não foi possível gravar. Confira o espaço no disco")?;
            if avisado.elapsed() > Duration::from_millis(500) {
                avisado = Instant::now();
                if !andar(tem) {
                    bail!("o download foi cancelado");
                }
            }
        }
        arquivo.sync_all()?;
        ensure!(tem == bytes, "o arquivo veio pela metade. Tente de novo: o app continua de onde parou");
    }
    let mut conta = Sha256::new();
    let mut arquivo = File::open(&parcial)?;
    let mut pedaco = vec![0; 1024 * 1024];
    loop {
        let n = arquivo.read(&mut pedaco)?;
        if n == 0 {
            break;
        }
        conta.update(&pedaco[..n]);
    }
    drop(arquivo);
    let achada: String = conta.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if achada != soma {
        fs::remove_file(&parcial)?;
        bail!("o arquivo veio diferente do original e foi apagado. Tente de novo");
    }
    fs::rename(&parcial, nosso(pasta))?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use std::cell::RefCell;
    use std::io::Cursor;

    use super::*;

    const TUDO: &[u8] = b"um modelo de mentira";

    fn soma(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn continua_de_onde_parou_e_confere_a_soma() {
        let d = tempfile::tempdir().unwrap();
        let pedidos = RefCell::new(vec![]);
        let servidor = |de: u64| -> Result<(bool, Box<dyn Read>)> {
            pedidos.borrow_mut().push(de);
            // Na primeira vez, a internet cai no meio.
            let ate = if pedidos.borrow().len() == 1 { 8 } else { TUDO.len() };
            Ok((de > 0, Box::new(Cursor::new(TUDO[de as usize..ate].to_vec()))))
        };
        let n = TUDO.len() as u64;
        assert!(receber(d.path(), n, &soma(TUDO), servidor, |_| true).unwrap_err().to_string().contains("pela metade"));
        receber(d.path(), n, &soma(TUDO), servidor, |_| true).unwrap();
        assert_eq!(*pedidos.borrow(), [0, 8]);
        assert_eq!(fs::read(nosso(d.path())).unwrap(), TUDO);
    }

    #[test]
    fn um_arquivo_trocado_nao_fica() {
        let d = tempfile::tempdir().unwrap();
        // O servidor ignorou o pedido de continuar: começa do zero.
        fs::write(d.path().join(format!("{ARQUIVO}.parcial")), b"lixo").unwrap();
        let r = receber(d.path(), TUDO.len() as u64, &soma(b"outro"), |_| Ok((false, Box::new(Cursor::new(TUDO)))), |_| true);
        assert!(r.unwrap_err().to_string().contains("diferente"));
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }
}
