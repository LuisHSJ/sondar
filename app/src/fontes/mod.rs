//! De onde vêm as empresas. Cada fonte só busca e lê: nada daqui conhece o banco nem a tela.

pub mod ceps;
pub mod lugares;
pub mod maps;
pub mod ramos;
pub mod receita;
pub mod rede;
pub mod site;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fonte {
    Receita,
    Maps,
    Site,
}

/// Um ponto no mapa, em graus.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Posicao {
    pub lat: f64,
    pub lon: f64,
}

/// Uma empresa como a fonte a descreve, já limpa. Vazio quer dizer que a fonte não informou.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Registro {
    pub nome: String,
    pub razao_social: Option<String>,
    pub cnpj: Option<String>,
    pub maps_id: Option<String>,
    pub atividade: Option<String>,
    pub endereco: Option<String>,
    pub cep: Option<String>,
    pub posicao: Option<Posicao>,
    /// Só na busca pelo Brasil inteiro. Nas outras, é a cidade da busca.
    pub cidade: Option<lugares::Cidade>,
    pub telefones: Vec<String>,
    pub emails: Vec<String>,
    pub nota_google: Option<f64>,
    pub avaliacoes: Option<i64>,
    pub site: Option<String>,
    /// Instagram, Linktree e parecidos, ou a página da empresa em um guia.
    pub rede: Option<String>,
    /// AAAA-MM-DD.
    pub abertura: Option<String>,
    pub porte: Option<String>,
    pub socios: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Resposta {
    pub status: u16,
    /// Depois dos redirecionamentos.
    pub endereco: String,
    pub corpo: Vec<u8>,
    pub tipo: String,
    /// Quantos segundos o servidor pediu para esperar.
    pub esperar: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Falha {
    #[error("o endereço não existe")]
    NaoExiste,
    #[error("o certificado de segurança do site é inválido")]
    Certificado,
    #[error("sem resposta a tempo")]
    Demorou,
    #[error("a conexão falhou")]
    Conexao,
    #[error("{0}")]
    Outra(String),
}

/// Quanto se lê do site de uma empresa. Uma página de verdade é bem menor.
pub const LIMITE_PAGINA: usize = 2 * 1024 * 1024;

/// Uma consulta à internet. Nos testes, as respostas são gravadas.
pub trait Rede: Send + Sync {
    fn pegar(&self, endereco: &str, limite: Duration) -> Result<Resposta, Falha>;
    /// O mesmo, para o site de uma empresa: só o começo da página, até `LIMITE_PAGINA`.
    fn pegar_pagina(&self, endereco: &str, limite: Duration) -> Result<Resposta, Falha> {
        let mut r = self.pegar(endereco, limite)?;
        r.corpo.truncate(LIMITE_PAGINA);
        Ok(r)
    }
    /// Um arquivo grande, direto para o disco. `andar` recebe quanto já veio e o tamanho todo, e devolve falso para parar.
    fn baixar(&self, endereco: &str, arquivo: &Path, maior: u64, andar: &mut dyn FnMut(u64, u64) -> bool) -> anyhow::Result<()> {
        let r = self.pegar(endereco, Duration::from_secs(60))?;
        let n = r.corpo.len() as u64;
        anyhow::ensure!(r.status == 200 && n <= maior && andar(n, n), "o arquivo não veio");
        Ok(std::fs::write(arquivo, r.corpo)?)
    }
    fn esperar(&self, tempo: Duration, parar: &Parada) {
        parar.esperar(tempo);
    }
}

/// O pedido de parar, visto por todas as threads de uma busca.
#[derive(Debug, Default)]
pub struct Parada(AtomicBool);

impl Parada {
    pub fn pedir(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn pedida(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn esperar(&self, tempo: Duration) {
        let fim = Instant::now() + tempo;
        while !self.pedida() && Instant::now() < fim {
            std::thread::sleep(Duration::from_millis(100).min(fim.saturating_duration_since(Instant::now())));
        }
    }
}

/// Como uma fonte terminou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fim {
    Completa,
    /// Terminou antes de ver tudo, por um limite nosso.
    Limite(String),
    /// Foi até onde o app vai. Buscar de novo daria no mesmo.
    Teto(String),
    Parada,
    Falhou(String),
}

/// Codifica um valor para a parte da consulta de um endereço.
pub fn na_consulta(valor: &str) -> String {
    valor
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decodificar(valor: &str) -> String {
    let b = valor.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hexa = |c: u8| char::from(c).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hexa), b.get(i + 2).copied().and_then(hexa)) {
            (b'%', Some(a), Some(c)) => {
                saida.push((a * 16 + c) as u8);
                i += 3;
            }
            (c, ..) => {
                saida.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&saida).into_owned()
}

/// Separa o endereço que a fonte deu em site próprio, rede social ou telefone do WhatsApp.
pub enum Destino {
    Site(String),
    Rede(String),
    WhatsApp(String),
}

/// Guias e aplicativos em que a empresa tem só uma página: o endereço não é o site dela.
const GUIAS: [&str; 27] = [
    "ifood.com.br", "doctoralia.com.br", "booksy.com", "solutudo.com.br", "guiamais.com.br", "telelistas.net", "apontador.com.br",
    "listamais.com.br", "guiafacil.com", "cylex.com.br", "hotfrog.com.br", "infobel.com", "kekanto.com.br", "yelp.com", "yelp.com.br",
    "foursquare.com", "tripadvisor.com", "tripadvisor.com.br", "econodata.com.br", "cnpj.biz", "empresascnpj.com", "boaconsulta.com",
    "getninjas.com.br", "habitissimo.com.br", "trinks.com", "aiqfome.com", "rappi.com.br",
];

const REDES: [&str; 23] = [
    "instagram.com", "facebook.com", "fb.com", "fb.me", "linktr.ee", "linktree.com", "bio.link", "beacons.ai", "linkbio.co",
    "linklist.bio", "campsite.bio", "bio.site", "tiktok.com", "youtube.com", "youtu.be", "linkedin.com", "twitter.com", "x.com",
    "t.me", "threads.net", "goo.gl", "google.com", "g.page",
];

pub fn servidor(endereco: &str) -> String {
    let resto = endereco.split_once("://").map_or(endereco, |(_, r)| r);
    let s = resto.split(['/', '?', '#', ':']).next().unwrap_or("").to_lowercase();
    s.strip_prefix("www.").unwrap_or(&s).to_owned()
}

fn esta_em(servidor: &str, lista: &[&str]) -> bool {
    lista.iter().any(|d| servidor.strip_suffix(d).is_some_and(|s| s.is_empty() || s.ends_with('.')))
}

/// Um endereço que não é site próprio: é guia ou aplicativo, e não rede social?
pub fn em_guia(endereco: &str) -> bool {
    esta_em(&servidor(endereco), &GUIAS)
}

pub fn classificar(endereco: &str) -> Option<Destino> {
    let completo = crate::crm::texto::site(endereco).ok()??;
    let s = servidor(&completo);
    let da = |d: &str| s == d || s.ends_with(&format!(".{d}"));
    if da("wa.me") || da("whatsapp.com") || da("wa.link") {
        return numero_whatsapp(&completo).map(Destino::WhatsApp);
    }
    // sites.google.com é um site de verdade.
    if s != "sites.google.com" && (esta_em(&s, &REDES) || esta_em(&s, &GUIAS)) {
        // Depois do "?" vem só rastreamento de quem compartilhou.
        let limpo = if da("instagram.com") { completo.split('?').next().unwrap_or_default().to_owned() } else { completo };
        return Some(Destino::Rede(limpo));
    }
    Some(Destino::Site(completo))
}

/// O telefone de um link como wa.me/5562999991234 ou api.whatsapp.com/send?phone=...
pub fn numero_whatsapp(link: &str) -> Option<String> {
    let l = decodificar(link).replace("&amp;", "&");
    let depois = l.split_once("phone=").or_else(|| l.split_once("wa.me/")).map(|(_, d)| d)?;
    let numero: String = depois.chars().take_while(|c| c.is_ascii_digit() || "+ -()".contains(*c)).collect();
    crate::crm::texto::telefone(&numero).ok()?
}

#[cfg(test)]
pub mod apoio {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;

    type Tratar = Box<dyn Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync>;

    /// Responde com o que o teste mandar. O número é quantas vezes esse endereço já foi pedido.
    pub struct RedeFalsa {
        pub tratar: Tratar,
        pub pedidos: Mutex<Vec<String>>,
        vezes: Mutex<HashMap<String, usize>>,
    }

    impl RedeFalsa {
        pub fn nova(tratar: impl Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync + 'static) -> Self {
            Self { tratar: Box::new(tratar), pedidos: Mutex::default(), vezes: Mutex::default() }
        }
    }

    impl Rede for RedeFalsa {
        fn pegar(&self, endereco: &str, _: Duration) -> Result<Resposta, Falha> {
            self.pedidos.lock().unwrap().push(endereco.to_owned());
            let vez = {
                let mut v = self.vezes.lock().unwrap();
                let n = v.entry(endereco.to_owned()).or_default();
                *n += 1;
                *n - 1
            };
            (self.tratar)(endereco, vez)
        }
        fn esperar(&self, _: Duration, _: &Parada) {}
    }

    pub fn resposta(status: u16, endereco: &str, corpo: &str) -> Resposta {
        Resposta { status, endereco: endereco.into(), corpo: corpo.into(), tipo: "text/html; charset=utf-8".into(), esperar: None }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn rede_social_e_whatsapp_nao_contam_como_site() {
        let tipo = |e: &str| match classificar(e) {
            Some(Destino::Site(s)) => format!("site {s}"),
            Some(Destino::Rede(_)) => "rede".into(),
            Some(Destino::WhatsApp(n)) => n,
            None => "nada".into(),
        };
        assert_eq!(tipo("https://www.instagram.com/loja/"), "rede");
        assert_eq!(tipo("http://m.facebook.com/x"), "rede");
        for guia in ["https://www.solutudo.com.br/empresas/go/goiania/loja-1", "https://goiania.guiamais.com.br/x", "https://www.ifood.com.br/delivery/x"] {
            assert!(tipo(guia) == "rede" && em_guia(guia), "{guia}");
        }
        assert!(!em_guia("https://www.instagram.com/loja/") && !em_guia("https://meusolutudo.com.br"));
        assert_eq!(tipo("https://wa.me/5562999991234?text=oi"), "5562999991234");
        assert_eq!(tipo("https://api.whatsapp.com/send?phone=55%2062%2099999-1234&text=1"), "5562999991234");
        assert_eq!(tipo("https://sites.google.com/view/loja"), "site https://sites.google.com/view/loja");
        assert_eq!(tipo("https://meuinstagram.com.br"), "site https://meuinstagram.com.br");
        assert_eq!(tipo("javascript:alert(1)"), "nada");
        assert_eq!(decodificar(&na_consulta("clínica & cia%")), "clínica & cia%");
        assert_eq!(decodificar("100%"), "100%");
    }
}
