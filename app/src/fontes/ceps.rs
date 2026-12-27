//! Onde fica cada CEP de uma cidade, pelos endereços que o IBGE publicou do Censo 2022.
//!
//! O IBGE fica sabendo a cidade. Nada das empresas vai para ele.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};

use super::lugares::Cidade;
use super::{Parada, Posicao, Rede};

const PASTA: &str = "https://ftp.ibge.gov.br/Cadastro_Nacional_de_Enderecos_para_Fins_Estatisticos/Censo_Demografico_2022/Arquivos_CNEFE/CSV/Municipio";
/// São Paulo, a maior, tem 186 MB.
const MAIOR: u64 = 400 * 1024 * 1024;
const MAIOR_ABERTO: u64 = 4 * 1024 * 1024 * 1024;
/// Um CEP mais espalhado que isto não diz onde a empresa fica: é o da cidade inteira ou o de uma área rural.
const ESPALHADO: f64 = 1_000.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Cep {
    pub cep: String,
    pub posicao: Posicao,
    pub enderecos: u32,
}

/// `andar` recebe quanto já veio e o tamanho todo. O arquivo grande só existe enquanto é lido.
pub fn baixar(rede: &dyn Rede, cidade: &Cidade, parcial: &Path, parar: &Parada, mut andar: impl FnMut(u64, u64)) -> Result<Vec<Cep>> {
    let pasta = format!("{PASTA}/{}_{}/", cidade.codigo / 100_000, cidade.uf);
    let r = rede.pegar(&pasta, Duration::from_secs(30)).context("o site do IBGE não respondeu")?;
    ensure!(r.status == 200, "o site do IBGE respondeu com o erro {}", r.status);
    let lista = String::from_utf8_lossy(&r.corpo);
    let nome = na_lista(&lista, cidade.codigo).context("o IBGE não tem os endereços dessa cidade")?;
    let _apagar = Apagar(parcial);
    rede.baixar(&format!("{pasta}{nome}"), parcial, MAIOR, &mut |veio, total| {
        andar(veio, total);
        !parar.pedida()
    })
    .context("o arquivo do IBGE não veio inteiro")?;
    let ceps = ler(parcial, parar)?;
    ensure!(!ceps.is_empty(), "o arquivo do IBGE mudou, e o app não conseguiu ler");
    Ok(ceps)
}

struct Apagar<'a>(&'a Path);

impl Drop for Apagar<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}

/// "3507506_BOTUCATU.zip". O nome segue regras próprias em algumas cidades, então vale o que está na lista.
fn na_lista(pagina: &str, codigo: u32) -> Option<&str> {
    let comeco = format!("{codigo}_");
    pagina.split("href=\"").skip(1).filter_map(|p| p.split('"').next()).find(|n| n.starts_with(&comeco) && n.ends_with(".zip") && !n.contains('/'))
}

fn ler(arquivo: &Path, parar: &Parada) -> Result<Vec<Cep>> {
    let mut pacote = zip::ZipArchive::new(BufReader::new(File::open(arquivo)?)).context("o arquivo do IBGE veio com defeito")?;
    let dentro = pacote.by_index(0)?.take(MAIOR_ABERTO);
    // Sem aspas: uma solta no nome de uma rua engoliria as linhas seguintes.
    let mut linhas = csv::ReaderBuilder::new().delimiter(b';').quoting(false).flexible(true).from_reader(BufReader::with_capacity(256 * 1024, dentro));
    let titulos = linhas.byte_headers()?.clone();
    let coluna = |nome: &str| titulos.iter().position(|t| t == nome.as_bytes()).context("o arquivo do IBGE mudou, e o app não conseguiu ler");
    let (cep, lat, lon) = (coluna("CEP")?, coluna("LATITUDE")?, coluna("LONGITUDE")?);
    // Em milionésimos de grau: São Paulo tem milhões de endereços.
    let mut pontos: HashMap<u32, Vec<(i32, i32)>> = HashMap::new();
    let mut l = csv::ByteRecord::new();
    let mut n = 0_u32;
    while linhas.read_byte_record(&mut l)? {
        n = n.wrapping_add(1);
        ensure!(n % 65_536 != 0 || !parar.pedida(), "a leitura foi cancelada");
        let texto = |i: usize| l.get(i).and_then(|b| std::str::from_utf8(b).ok());
        let grau = |i: usize, ate: f64| texto(i)?.parse::<f64>().ok().filter(|v| v.abs() <= ate && *v != 0.0).map(|v| (v * 1e6).round() as i32);
        if let (Some(k), Some(a), Some(o)) = (texto(cep).filter(|k| k.len() == 8).and_then(|k| k.parse().ok()), grau(lat, 90.0), grau(lon, 180.0)) {
            pontos.entry(k).or_default().push((a, o));
        }
    }
    Ok(pontos.into_iter().filter_map(|(k, p)| meio(k, &p)).collect())
}

/// O meio dos endereços do CEP. Nada, se eles ficam longe demais uns dos outros.
fn meio(cep: u32, pontos: &[(i32, i32)]) -> Option<Cep> {
    let mediana = |mut v: Vec<i32>| {
        v.sort_unstable();
        f64::from(v[v.len() / 2]) / 1e6
    };
    let (lat, lon) = (mediana(pontos.iter().map(|p| p.0).collect()), mediana(pontos.iter().map(|p| p.1).collect()));
    let metros = |(a, o): &(i32, i32)| ((f64::from(*a) / 1e6 - lat) * 111_000.0).hypot((f64::from(*o) / 1e6 - lon) * 111_000.0 * lat.to_radians().cos());
    let mut longe: Vec<f64> = pontos.iter().map(metros).collect();
    longe.sort_unstable_by(f64::total_cmp);
    // Um em cada dez pode estar com o CEP errado.
    let quase_todos = longe[(longe.len() - 1) * 9 / 10];
    // Os que terminam em 000 são da cidade inteira: poriam todas as empresas no mesmo lugar.
    (cep % 1000 != 0 && quase_todos <= ESPALHADO).then(|| Cep { cep: format!("{cep:08}"), posicao: Posicao { lat, lon }, enderecos: u32::try_from(pontos.len()).unwrap_or(u32::MAX) })
}

#[cfg(test)]
pub mod testes {
    use std::io::Write;

    use super::*;
    use crate::fontes::apoio::{RedeFalsa, resposta};
    use crate::fontes::{Resposta, lugares};

    pub const LISTA: &str = r#"<a href="?C=N;O=D">Name</a> <a href="3507407_BORACEIA.zip">3507407_..&gt;</a> <a href="3507506_BOTUCATU.zip">3507506_BOTUC..&gt;</a>"#;

    pub fn pacote(linhas: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file("3507506_BOTUCATU.csv", zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(format!("COD_UF;CEP;NOM_SEGLOGR;LATITUDE;LONGITUDE\n{linhas}").as_bytes()).unwrap();
        z.finish().unwrap().into_inner()
    }

    pub fn servidor(e: &str, zip: Vec<u8>) -> Resposta {
        let mut r = resposta(200, e, LISTA);
        if e.ends_with(".zip") {
            r.corpo = zip;
        }
        r
    }

    #[test]
    fn acha_o_meio_e_deixa_de_fora_o_cep_que_nao_diz_o_lugar() {
        let d = tempfile::tempdir().unwrap();
        let parcial = d.path().join("parcial");
        let linhas = "35;18602060;RUA \"A;-22.880000;-48.440000\n35;18602060;B;-22.880100;-48.440100\n35;18602060;C;-22.880200;-48.440200\n\
            35;18600000;CIDADE;-22.88;-48.44\n35;18619899;SITIO;-22.88;-48.44\n35;18619899;SITIO;-22.99;-48.33\n35;18619899;SITIO;-22.70;-48.60\n35;;SEM CEP;-22.88;-48.44\n35;18602061;SEM LUGAR;;\n";
        let rede = RedeFalsa::nova(move |e, _| Ok(servidor(e, pacote(linhas))));
        let cidade = lugares::achar("Botucatu, SP").unwrap();
        let mut veio = 0;
        let r = baixar(&rede, &cidade, &parcial, &Parada::default(), |n, _| veio = n).unwrap();
        assert_eq!(r, [Cep { cep: "18602060".into(), posicao: Posicao { lat: -22.8801, lon: -48.4401 }, enderecos: 3 }]);
        assert!(veio > 0 && !parcial.exists(), "o arquivo grande não fica");
        assert!(rede.pedidos.lock().unwrap()[1].ends_with("/35_SP/3507506_BOTUCATU.zip"));
    }

    #[test]
    fn nao_aceita_outro_arquivo_nem_deixa_resto() {
        let d = tempfile::tempdir().unwrap();
        let parcial = d.path().join("parcial");
        let cidade = lugares::achar("Botucatu, SP").unwrap();
        let rede = RedeFalsa::nova(|e, _| Ok(servidor(e, b"<html>manutencao</html>".to_vec())));
        assert!(baixar(&rede, &cidade, &parcial, &Parada::default(), |_, _| {}).is_err());
        assert!(!parcial.exists());
        let parar = Parada::default();
        parar.pedir();
        let rede = RedeFalsa::nova(|e, _| Ok(servidor(e, pacote("35;18602060;A;-22.88;-48.44\n"))));
        assert!(baixar(&rede, &cidade, &parcial, &parar, |_, _| {}).is_err());
        assert_eq!(na_lista(r#"<a href="../3507506_X.zip"><a href="3507506_a/b.zip">"#, 3_507_506), None);
    }

    /// Com um arquivo de verdade: `CEP_REAL=arquivo.zip cargo test --release ceps_de_verdade -- --ignored --nocapture`.
    #[test]
    #[ignore = "precisa de um arquivo do IBGE"]
    fn ceps_de_verdade() {
        let antes = std::time::Instant::now();
        let r = ler(Path::new(&std::env::var("CEP_REAL").unwrap()), &Parada::default()).unwrap();
        println!("{} ceps em {:?}", r.len(), antes.elapsed());
    }
}
