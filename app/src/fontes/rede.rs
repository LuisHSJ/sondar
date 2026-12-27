//! A saída para a internet. Só http e https, e nunca para dentro da rede da pessoa.

use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, ensure};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Error, ResponseExt};

use super::{Falha, LIMITE_PAGINA, Rede, Resposta};

/// Uma página da Receita com mil empresas passa de 2 MB.
const LIMITE_CORPO: u64 = 12 * 1024 * 1024;

pub struct Internet {
    agente: Agent,
}

impl Internet {
    pub fn nova() -> Self {
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let config = Agent::config_builder()
            .tls_config(tls)
            // Diz quem é, sem fingir ser um navegador.
            .user_agent(concat!("MeuCRM/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .max_redirects(6)
            .build();
        Self { agente: Agent::with_parts(config, DefaultConnector::default(), SoPublicos::default()) }
    }
}

impl Rede for Internet {
    fn pegar(&self, endereco: &str, limite: Duration) -> Result<Resposta, Falha> {
        self.pegar_ate(endereco, limite, LIMITE_CORPO)
    }

    fn pegar_pagina(&self, endereco: &str, limite: Duration) -> Result<Resposta, Falha> {
        self.pegar_ate(endereco, limite, LIMITE_PAGINA as u64)
    }

    fn baixar(&self, endereco: &str, arquivo: &Path, maior: u64, andar: &mut dyn FnMut(u64, u64) -> bool) -> anyhow::Result<()> {
        // Sem prazo para o todo: em uma internet lenta, o arquivo pode levar muitos minutos. Cada leitura tem o seu.
        let r = self
            .agente
            .get(endereco)
            .config()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .call()
            .map_err(|e| falha(&e))?;
        ensure!(r.status().as_u16() == 200, "o servidor respondeu com o erro {}", r.status().as_u16());
        let total = r.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0);
        ensure!(total <= maior, "o arquivo é maior do que devia");
        let mut corpo = r.into_body().into_with_config().limit(u64::MAX).reader();
        let mut saida = std::fs::File::create(arquivo).context("não foi possível gravar. Confira o espaço no disco")?;
        let (mut pedaco, mut veio) = (vec![0; 256 * 1024], 0);
        loop {
            let n = corpo.read(&mut pedaco).context("a internet caiu no meio")?;
            if n == 0 {
                break;
            }
            veio += n as u64;
            ensure!(veio <= maior, "o arquivo é maior do que devia");
            saida.write_all(&pedaco[..n]).context("não foi possível gravar. Confira o espaço no disco")?;
            ensure!(andar(veio, total), "o download foi cancelado");
        }
        ensure!(total == 0 || veio == total, "o arquivo veio pela metade");
        Ok(())
    }
}

impl Internet {
    fn pegar_ate(&self, endereco: &str, limite: Duration, tamanho: u64) -> Result<Resposta, Falha> {
        let mut r = self
            .agente
            .get(endereco)
            .header("Accept-Language", "pt-BR,pt;q=0.9")
            .config()
            .timeout_global(Some(limite))
            .build()
            .call()
            .map_err(|e| falha(&e))?;
        let cabecalho = |nome| r.headers().get(nome).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let (tipo, esperar) = (cabecalho("content-type").unwrap_or_default(), cabecalho("retry-after").and_then(|v| segundos(&v)));
        let (status, final_) = (r.status().as_u16(), r.get_uri().to_string());
        let mut corpo = Vec::new();
        // O que passar do limite é ignorado: para um site, o começo basta.
        r.body_mut().with_config().limit(u64::MAX).reader().take(tamanho).read_to_end(&mut corpo).map_err(|e| falha(&Error::from(e)))?;
        Ok(Resposta { status, endereco: final_, corpo, tipo, esperar })
    }
}

/// O serviço diz quanto esperar em segundos ou com a hora em que volta.
fn segundos(espera: &str) -> Option<u64> {
    espera.trim().parse().ok().or_else(|| {
        let volta = chrono::DateTime::parse_from_rfc2822(espera.trim()).ok()?;
        Some((volta.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_seconds().max(0).unsigned_abs())
    })
}

fn falha(e: &Error) -> Falha {
    match e {
        Error::HostNotFound => Falha::NaoExiste,
        Error::Timeout(_) => Falha::Demorou,
        Error::NativeTls(_) | Error::Tls(_) => Falha::Certificado,
        // A resolução do nome falha com um erro de sistema sem tipo próprio.
        Error::Io(e) if matches!(e.raw_os_error(), Some(11001 | 11004)) => Falha::NaoExiste,
        Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => Falha::Demorou,
        Error::Io(e) if e.get_ref().is_some_and(|x| x.is::<native_tls::Error>()) => Falha::Certificado,
        Error::Io(_) | Error::ConnectionFailed => Falha::Conexao,
        outro => Falha::Outra(outro.to_string()),
    }
}

/// O endereço de um site vem de fora. Sem isto, ele poderia apontar para o roteador ou outro aparelho da casa.
#[derive(Debug, Default)]
struct SoPublicos(DefaultResolver);

impl Resolver for SoPublicos {
    fn resolve(&self, uri: &Uri, config: &Config, limite: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let todos = self.0.resolve(uri, config, limite)?;
        let mut publicos = self.empty();
        for e in todos.iter().filter(|e| publico(e.ip())) {
            publicos.push(*e);
        }
        // O endereço existe, só que aqui ele leva para dentro da rede: é o que faz um bloqueio de sites da empresa ou do provedor.
        if publicos.is_empty() { Err(Error::ConnectionFailed) } else { Ok(publicos) }
    }
}

fn publico(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_broadcast()
                || v.is_documentation()
                || v.is_multicast()
                || a == 0
                || a >= 240
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b)))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => publico(IpAddr::V4(v4)),
            // Só o bloco 2000::/3 é da internet pública. O 2002::/16 embute um endereço IPv4.
            None => (v.segments()[0] & 0xe000) == 0x2000 && v.segments()[0] != 0x2002,
        },
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn entende_a_espera_em_segundos_ou_com_a_hora() {
        assert_eq!(segundos("120"), Some(120));
        let daqui_a_pouco = (chrono::Utc::now() + chrono::TimeDelta::seconds(100)).to_rfc2822();
        assert!((95..=100).contains(&segundos(&daqui_a_pouco).unwrap()));
        assert_eq!(segundos("Wed, 21 Oct 2015 07:28:00 GMT"), Some(0));
        assert_eq!(segundos("depois"), None);
    }

    #[test]
    fn nao_alcanca_a_rede_da_pessoa() {
        for ip in ["127.0.0.1", "192.168.0.1", "10.1.1.1", "172.16.0.1", "169.254.169.254", "0.0.0.0", "100.64.0.1", "::1", "fe80::1", "fd00::1", "::ffff:192.168.0.1", "2002:c0a8:1::1"] {
            assert!(!publico(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "200.160.2.3", "2606:4700::1111"] {
            assert!(publico(ip.parse().unwrap()), "{ip}");
        }
        let r = Internet::nova().pegar("http://127.0.0.1:9/", Duration::from_secs(3));
        assert_eq!(r.unwrap_err(), Falha::Conexao, "um site bloqueado daqui não é um site que não existe");
    }
}
