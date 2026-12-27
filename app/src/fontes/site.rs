//! Visita a página inicial do site de uma empresa e anota só o que dá para verificar.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{Destino, Falha, LIMITE_PAGINA, Parada, Rede, Resposta, numero_whatsapp};
use crate::crm::texto;

const LIMITE: Duration = Duration::from_secs(15);
const LENTO: f64 = 5.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Situacao {
    NoAr,
    /// O endereço não existe, ou o servidor respondeu com erro, nas duas tentativas. Demora e falha de conexão nunca valem:
    /// podem ser da rede da pessoa.
    ForaDoAr,
    /// O endereço existe, mas mostra a página de quem vende ou guarda domínios.
    Estacionado,
    /// O site recusou a visita ou a resposta não permite concluir nada.
    NaoVerificado,
}

/// `None` em um campo quer dizer "não deu para saber".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Analise {
    pub situacao: Situacao,
    pub detalhe: Option<String>,
    pub seguro: Option<bool>,
    pub celular: Option<bool>,
    pub lento: Option<bool>,
    pub contato: Option<bool>,
    /// De quem é o código de anúncios da página. Ausente não quer dizer que não anuncia: ele pode carregar depois.
    #[serde(default)]
    pub anuncios: Option<String>,
    pub em: String,
}

/// O que a página mostra para falar com a empresa.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Achados {
    pub telefones: Vec<String>,
    pub emails: Vec<String>,
    pub rede: Option<String>,
    /// O endereço leva a uma rede social ou a um guia, que fica em `rede`.
    pub sem_site_proprio: bool,
}

/// Por que um site não abriu.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Duvida {
    #[error("o endereço não existe")]
    NaoExiste,
    #[error("o servidor respondeu com o erro {0}")]
    Erro(u16),
    /// Não diz nada sobre o site: o problema pode ser do caminho até ele.
    #[error("{0}")]
    Caminho(Falha),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Visita {
    Pronta(Analise, Achados),
    /// Não abriu. Só depois de uma segunda tentativa dá para concluir algo.
    Talvez(Duvida),
}

/// O que duas tentativas permitem dizer. `internet_boa` só é chamada quando a resposta depende dela.
pub fn concluir(antes: &Duvida, agora: &Duvida, internet_boa: impl FnOnce() -> bool) -> Analise {
    match (antes, agora) {
        (Duvida::NaoExiste, Duvida::NaoExiste) if internet_boa() => fora_do_ar("o endereço não existe"),
        (Duvida::Erro(_), Duvida::Erro(n)) => fora_do_ar(&format!("o servidor respondeu com o erro {n} nas duas visitas")),
        (Duvida::NaoExiste, Duvida::NaoExiste) => nao_verificado("não consegui verificar o site: a internet daqui falhou"),
        (_, agora) => nao_verificado(&format!("não consegui verificar o site: {agora}")),
    }
}

/// A internet daqui funciona agora? Pergunta a endereços que não dependem de nenhuma empresa.
pub fn internet_boa(rede: &dyn Rede) -> bool {
    ["https://minhareceita.org/", "https://registro.br/"].iter().any(|e| rede.pegar_pagina(e, LIMITE).is_ok())
}

pub fn visitar(rede: &dyn Rede, site: &str, parar: &Parada) -> Visita {
    let caminho = site.split_once("://").map_or(site, |(_, c)| c);
    let (com, sem) = (format!("https://{caminho}"), format!("http://{caminho}"));
    let relogio = Instant::now();
    let primeira = rede.pegar_pagina(&com, LIMITE);
    let segundos = relogio.elapsed().as_secs_f64();
    match primeira {
        Ok(r) => julgar(&r, site, Some(segundos), None),
        Err(erro) if parar.pedida() => Visita::Talvez(Duvida::Caminho(erro)),
        // Sem HTTPS, ou com o certificado ruim, ainda pode abrir do jeito antigo.
        Err(erro) => {
            let relogio = Instant::now();
            match rede.pegar_pagina(&sem, LIMITE) {
                // Se o servidor respondeu, vale a resposta dele. Com o certificado ruim, o site está no ar de qualquer jeito.
                Ok(r) if r.status < 400 || erro != Falha::Certificado => {
                    let aviso = (erro == Falha::Certificado).then(|| "o certificado de segurança é inválido".to_owned());
                    julgar(&r, site, Some(relogio.elapsed().as_secs_f64()), Some(aviso))
                }
                _ if erro == Falha::Certificado => Visita::Pronta(
                    Analise { seguro: Some(false), detalhe: Some("o certificado de segurança é inválido".into()), ..vazia(Situacao::NoAr) },
                    Achados::default(),
                ),
                // O servidor respondeu, e o app é que não entendeu: não dá para dizer que o site não abre.
                _ if matches!(erro, Falha::Outra(_)) => Visita::Pronta(nao_verificado("o endereço leva a uma página que o app não conseguiu ler"), Achados::default()),
                Err(Falha::NaoExiste) if erro == Falha::NaoExiste => Visita::Talvez(Duvida::NaoExiste),
                _ => Visita::Talvez(Duvida::Caminho(erro)),
            }
        }
    }
}

fn vazia(situacao: Situacao) -> Analise {
    Analise { situacao, detalhe: None, seguro: None, celular: None, lento: None, contato: None, anuncios: None, em: crate::crm::agora() }
}

pub fn fora_do_ar(motivo: &str) -> Analise {
    Analise { detalhe: Some(motivo.to_owned()), ..vazia(Situacao::ForaDoAr) }
}

pub fn nao_verificado(motivo: &str) -> Analise {
    Analise { detalhe: Some(motivo.to_owned()), ..vazia(Situacao::NaoVerificado) }
}

/// `sem_https` vem preenchido quando só abriu sem HTTPS, com o motivo se houver.
fn julgar(r: &Resposta, site: &str, segundos: Option<f64>, sem_https: Option<Option<String>>) -> Visita {
    // O Instagram e outros recusam a visita, mas o endereço já disse aonde leva.
    if let Some(Destino::Rede(final_)) = super::classificar(&r.endereco)
        && !matches!(r.status, 404 | 410 | 500..)
    {
        // Sem conta aberta, a rede social mostra a página de entrar: aí vale o endereço de antes, que leva ao perfil.
        let rede = if final_.contains("/login") || final_.contains("/accounts/") { site.to_owned() } else { final_ };
        let achados = Achados { rede: Some(rede), sem_site_proprio: true, ..Achados::default() };
        return Visita::Pronta(nao_verificado("o endereço leva a uma rede social ou a um guia, e não a um site próprio"), achados);
    }
    match r.status {
        200..=299 => {}
        // Só aquela página acabou: o resto do site pode estar no ar.
        404 | 410 if tem_caminho(site) => {
            return Visita::Pronta(nao_verificado(&format!("a página que está no perfil não existe mais (erro {})", r.status)), Achados::default());
        }
        404 | 410 | 500..=502 | 504 => return Visita::Talvez(Duvida::Erro(r.status)),
        s => return Visita::Pronta(nao_verificado(&format!("o site não aceitou a visita (erro {s})")), Achados::default()),
    }
    if let Some(Destino::WhatsApp(numero)) = super::classificar(&r.endereco) {
        let contato = Achados { telefones: vec![numero], ..Achados::default() };
        return Visita::Pronta(nao_verificado("o endereço leva ao WhatsApp, e não a um site"), contato);
    }
    let codificacao = r.tipo.split_once("charset=").and_then(|(_, c)| encoding_rs::Encoding::for_label(c.trim_matches('"').trim().as_bytes()));
    let html = match (codificacao, std::str::from_utf8(&r.corpo)) {
        (Some(c), _) => c.decode(&r.corpo).0.into_owned(),
        (None, Ok(t)) => t.to_owned(),
        // O corte no limite pode ter caído no meio de uma letra.
        (None, Err(e)) if e.error_len().is_none() => String::from_utf8_lossy(&r.corpo[..e.valid_up_to()]).into_owned(),
        (None, Err(_)) => encoding_rs::WINDOWS_1252.decode(&r.corpo).0.into_owned(),
    };
    let minusculo = html.to_ascii_lowercase();
    if !minusculo.contains("<html") && !minusculo.contains("<body") {
        return Visita::Pronta(nao_verificado("o endereço não abre uma página"), Achados::default());
    }
    let visivel = texto_visivel(&minusculo);
    if estacionado(&r.endereco, &minusculo, &visivel) {
        // Os contatos da página são do vendedor do domínio, e não da empresa.
        let detalhe = Some("o endereço mostra uma página de domínio parado ou à venda".to_owned());
        return Visita::Pronta(Analise { detalhe, ..vazia(Situacao::Estacionado) }, Achados::default());
    }
    let achados = contatos(&html, &minusculo);
    // Página montada por programa no navegador, ou grande demais: o que falta aqui pode existir na tela.
    let incompleta = visivel.chars().count() < 400 || r.corpo.len() >= LIMITE_PAGINA;
    let tem_contato = !achados.telefones.is_empty()
        || ["wa.me/", "whatsapp.com/", "whatsapp://", "href=\"tel:", "href='tel:", "<form", "mailto:"].iter().any(|m| minusculo.contains(m));
    let tem_celular = etiquetas(&minusculo, "<meta").any(|m| m.contains("viewport") && m.contains("width"));
    let https = r.endereco.starts_with("https://") && sem_https.is_none();
    Visita::Pronta(
        Analise {
            detalhe: sem_https.flatten(),
            seguro: Some(https),
            celular: if tem_celular { Some(true) } else { (!incompleta).then_some(false) },
            lento: segundos.map(|s| s > LENTO),
            contato: if tem_contato { Some(true) } else { (!incompleta).then_some(false) },
            anuncios: anuncios(&minusculo),
            ..vazia(Situacao::NoAr)
        },
        achados,
    )
}

fn tem_caminho(site: &str) -> bool {
    let sem = site.split_once("://").map_or(site, |(_, r)| r);
    sem.split_once(['/', '?', '#']).is_some_and(|(_, c)| !c.is_empty())
}

/// Servidores para onde os domínios parados costumam ser levados.
const DE_DOMINIOS: [&str; 8] =
    ["sedo.com", "sedoparking.com", "dan.com", "afternic.com", "hugedomains.com", "parkingcrew.net", "bodis.com", "buydomains.com"];
/// O que só aparece no código das páginas de domínio parado.
const CODIGO_PARADO: [&str; 7] = [
    "sedoparking.com", "parkingcrew.net", "bodis.com/", "parklogic.com", "wsimg.com/parking-lander", "location.href=\"/lander\"", "hugedomains.com/domain_profile",
];
const FRASES_PARADO: [&str; 8] = [
    "dominio esta a venda", "compre este dominio", "dominio estacionado", "domain is for sale", "domain may be for sale", "buy this domain",
    "domain is parked", "parked free courtesy",
];
/// Uma página de verdade pode falar de domínios. A de um domínio parado quase não tem texto.
const POUCO_TEXTO: usize = 1_500;

fn estacionado(endereco: &str, minusculo: &str, visivel: &str) -> bool {
    let servidor = super::servidor(endereco);
    if DE_DOMINIOS.iter().any(|d| servidor == *d || servidor.strip_suffix(d).is_some_and(|s| s.ends_with('.'))) {
        return true;
    }
    if visivel.chars().count() > POUCO_TEXTO {
        return false;
    }
    let mut texto = visivel.to_owned();
    for (de, para) in [("&iacute;", "i"), ("&aacute;", "a"), ("&agrave;", "a"), ("&nbsp;", " ")] {
        texto = texto.replace(de, para);
    }
    let texto = texto::normalizar(&texto);
    CODIGO_PARADO.iter().any(|m| minusculo.contains(m)) || FRASES_PARADO.iter().any(|f| texto.contains(f))
}

fn anuncios(minusculo: &str) -> Option<String> {
    let meta = minusculo.contains("connect.facebook.net") && minusculo.contains("fbevents.js") || minusculo.contains("facebook.com/tr?id=");
    let conta_google = minusculo.match_indices("aw-").any(|(i, _)| {
        minusculo[..i].ends_with(['"', '\'', '=']) && minusculo[i + 3..].bytes().take_while(u8::is_ascii_digit).count() >= 8
    });
    let google = conta_google || minusculo.contains("googleadservices.com/pagead/conversion") || minusculo.contains("/pagead/viewthroughconversion");
    match (meta, google) {
        (true, true) => Some("da Meta e do Google".into()),
        (true, false) => Some("da Meta".into()),
        (false, true) => Some("do Google".into()),
        (false, false) => None,
    }
}

fn etiquetas<'a>(html: &'a str, nome: &'a str) -> impl Iterator<Item = &'a str> {
    // Com um máximo, para uma página cheia de etiquetas sem fim não obrigar a ler tudo de novo em cada uma.
    const MAIOR: usize = 1_000;
    html.match_indices(nome).map(|(i, _)| {
        let resto = &html.as_bytes()[i..];
        let fim = resto[..resto.len().min(MAIOR)].iter().position(|b| *b == b'>').unwrap_or(0);
        &html[i..i + fim]
    })
}

fn texto_visivel(html: &str) -> String {
    let mut saida = String::new();
    let mut resto = html;
    // As que não fecham daqui até o fim. Procurar de novo o que não existe faria o tempo crescer com o quadrado da página.
    let mut sem_fim = [false; 4];
    while let Some(i) = resto.find('<') {
        saida.push_str(&resto[..i]);
        resto = &resto[i..];
        let fim = ["script", "style", "noscript", "svg"]
            .iter()
            .position(|t| resto[1..].starts_with(t))
            .filter(|i| !sem_fim[*i])
            .and_then(|i| {
                let fim = resto.find(["</script", "</style", "</noscript", "</svg"][i]);
                sem_fim[i] = fim.is_none();
                fim
            })
            .unwrap_or(0);
        resto = &resto[fim..];
        resto = resto.find('>').map_or("", |f| &resto[f + 1..]);
        saida.push(' ');
    }
    saida.push_str(resto);
    saida.split_whitespace().collect::<Vec<_>>().join(" ")
}

const MAXIMO: usize = 3;

fn contatos(html: &str, minusculo: &str) -> Achados {
    let mut a = Achados::default();
    // `to_ascii_lowercase` não muda o tamanho: as posições valem nos dois textos.
    for (i, _) in minusculo.match_indices("href=") {
        let resto = &html[i + 5..];
        let Some(aspas) = resto.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
        let Some(link) = resto[1..].split(aspas).next() else { continue };
        let l = link.trim().to_ascii_lowercase();
        if l.contains("wa.me/") || l.contains("whatsapp.com/") || l.starts_with("whatsapp:") {
            guardar(&mut a.telefones, numero_whatsapp(link));
        } else if let Some(t) = l.strip_prefix("tel:") {
            guardar(&mut a.telefones, texto::telefone(&super::decodificar(t)).ok().flatten());
        } else if let Some(e) = l.strip_prefix("mailto:") {
            guardar(&mut a.emails, texto::email(super::decodificar(e).split('?').next().unwrap_or("")).ok().flatten());
        } else if a.rede.is_none() && super::servidor(&l) == "instagram.com" {
            // Só o perfil: link de uma foto não serve.
            let perfil = l.split_once("instagram.com/").map(|(_, p)| p.split(['/', '?', '#']).next().unwrap_or(""));
            if let Some(p) = perfil.filter(|p| !p.is_empty() && !["p", "reel", "explore", "accounts"].contains(p)) {
                a.rede = texto::site(&format!("https://www.instagram.com/{p}/")).ok().flatten();
            }
        }
    }
    a
}

fn guardar(lista: &mut Vec<String>, novo: Option<String>) {
    if let Some(n) = novo
        && lista.len() < MAXIMO
        && !lista.contains(&n)
    {
        lista.push(n);
    }
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{RedeFalsa, resposta};
    use super::*;

    fn visitar(rede: &dyn Rede, site: &str) -> Visita {
        super::visitar(rede, site, &Parada::default())
    }

    const TEXTO: &str = "Atendemos toda a família com hora marcada e estacionamento próprio. ";

    fn pagina(cabeca: &str, corpo: &str) -> String {
        format!("<!doctype html><HTML><head>{cabeca}<style>a{{}}</style></head><body><p>{}</p>{corpo}</body></HTML>", TEXTO.repeat(8))
    }

    fn analise(v: Visita) -> (Analise, Achados) {
        match v {
            Visita::Pronta(a, c) => (a, c),
            Visita::Talvez(m) => panic!("{m}"),
        }
    }

    #[test]
    fn site_bom_e_seus_contatos() {
        let html = pagina(
            "<META name=viewport content='width=device-width'>",
            "<a href=\"https://wa.me/5562999990000?text=Ol%C3%A1\">Zap</a><a href='tel:+55 (62) 3092-0000'>x</a>
             <a href=\"mailto:Oi@Loja.com.br?subject=a\">e</a><a href=\"https://www.instagram.com/p/123\">f</a><a href=\"https://instagram.com/loja?x=1\">i</a>",
        );
        let rede = RedeFalsa::nova(move |e, _| Ok(resposta(200, e, &html)));
        let (a, c) = analise(visitar(&rede, "http://loja.com.br"));
        assert_eq!((a.situacao, a.seguro, a.celular, a.contato), (Situacao::NoAr, Some(true), Some(true), Some(true)));
        assert_eq!(c.telefones, ["5562999990000", "556230920000"]);
        assert_eq!(c.emails, ["oi@loja.com.br"]);
        assert_eq!(c.rede.as_deref(), Some("https://www.instagram.com/loja/"));
    }

    #[test]
    fn aponta_os_problemas_verificados() {
        let html = pagina("", "");
        let rede = RedeFalsa::nova(move |e, _| if e.starts_with("https") { Err(Falha::Certificado) } else { Ok(resposta(200, e, &html)) });
        let (a, _) = analise(visitar(&rede, "https://loja.com.br"));
        assert_eq!((a.seguro, a.celular, a.contato), (Some(false), Some(false), Some(false)));
        assert!(a.detalhe.unwrap().contains("certificado"));
    }

    #[test]
    fn reconhece_dominio_parado() {
        let ver = |final_: &'static str, html: String| analise(visitar(&RedeFalsa::nova(move |_, _| Ok(resposta(200, final_, &html))), "https://loja.com.br"));
        let curta = |t: &str| format!("<html><head><meta name=viewport content='width=device-width'></head><body>{t}<a href='mailto:venda@corretor.com'>x</a></body></html>");
        for (onde, html) in [
            ("https://www.hugedomains.com/x", curta("Loja")),
            ("https://loja.com.br/", curta("ESTE DOMÍNIO ESTÁ À VENDA!")),
            ("https://loja.com.br/", curta("O dom&iacute;nio est&aacute; &agrave; venda")),
            ("https://loja.com.br/", curta("Loja.com.br: this domain is for sale")),
            ("https://loja.com.br/", "<html><body><script>window.onload=function(){window.location.href=\"/lander\"}</script></body></html>".into()),
        ] {
            let (a, c) = ver(onde, html);
            assert_eq!((a.situacao, a.seguro), (Situacao::Estacionado, None), "{onde}");
            assert_eq!(c, Achados::default());
        }
        // Falar de domínios em uma página de verdade, ou ter um endereço parecido, não é estar parado.
        let longa = pagina("", &format!("<p>{}</p>", "Avisamos quando um domínio está à venda. ".repeat(40)));
        assert_eq!(ver("https://loja.com.br/", longa).0.situacao, Situacao::NoAr);
        assert_eq!(ver("https://jordan.com/", curta("Casa à venda")).0.situacao, Situacao::NoAr);
    }

    #[test]
    fn link_que_leva_ao_whatsapp_nao_e_site_fora_do_ar() {
        let quebrado = RedeFalsa::nova(|_, _| Err(Falha::Outra("location header is malformed".into())));
        assert_eq!(analise(visitar(&quebrado, "https://bit.ly/x")).0.situacao, Situacao::NaoVerificado);
        let zap = RedeFalsa::nova(|_, _| Ok(resposta(200, "https://api.whatsapp.com/send?phone=5562999990000", "<html><body>WhatsApp</body></html>")));
        let (a, c) = analise(visitar(&zap, "https://bit.ly/x"));
        assert_eq!((a.situacao, c.telefones), (Situacao::NaoVerificado, vec!["5562999990000".to_owned()]));
    }

    #[test]
    fn ve_o_codigo_de_anuncios() {
        let ver = |cabeca: &str| {
            let html = pagina(cabeca, "");
            analise(visitar(&RedeFalsa::nova(move |e, _| Ok(resposta(200, e, &html))), "https://a.com")).0.anuncios
        };
        let meta = "<script>f('https://connect.facebook.net/en_US/fbevents.js')</script>";
        let google = "<script>gtag('config', 'AW-123456789');</script>";
        assert_eq!(ver(meta).as_deref(), Some("da Meta"));
        assert_eq!(ver(google).as_deref(), Some("do Google"));
        assert_eq!(ver(&format!("{meta}{google}")).as_deref(), Some("da Meta e do Google"));
        // Só medir visitas, ou ter o botão de curtir, não é anunciar.
        assert_eq!(ver("<script>gtag('config', 'G-ABC123');x('https://connect.facebook.net/pt_BR/sdk.js');y='claw-123456789'</script>"), None);
        let antiga = r#"{"situacao":"noAr","detalhe":null,"seguro":true,"celular":true,"lento":false,"contato":true,"em":"x"}"#;
        assert_eq!(serde_json::from_str::<Analise>(antiga).unwrap().anuncios, None);
    }

    #[test]
    fn nao_afirma_o_que_nao_viu() {
        let programa = "<html><body><div id=root></div><script>var a = 'muito código aqui, que não aparece para ninguém'</script></body></html>";
        let (a, _) = analise(visitar(&RedeFalsa::nova(move |e, _| Ok(resposta(200, e, programa))), "https://a.com"));
        assert_eq!((a.seguro, a.celular, a.contato), (Some(true), None, None));
        let (a, _) = analise(visitar(&RedeFalsa::nova(|e, _| Ok(resposta(403, e, "<html>"))), "https://a.com"));
        assert_eq!(a.situacao, Situacao::NaoVerificado);
        assert!(matches!(visitar(&RedeFalsa::nova(|_, _| Err(Falha::NaoExiste)), "https://a.com"), Visita::Talvez(Duvida::NaoExiste)));
        assert!(matches!(visitar(&RedeFalsa::nova(|e, _| Ok(resposta(404, e, ""))), "https://a.com/"), Visita::Talvez(Duvida::Erro(404))));
        let (a, _) = analise(visitar(&RedeFalsa::nova(|e, _| Ok(resposta(404, e, ""))), "https://a.com/loja-antiga"));
        assert_eq!(a.situacao, Situacao::NaoVerificado, "o resto do site pode estar no ar");
    }

    #[test]
    fn so_diz_que_caiu_com_prova_repetida() {
        let caiu = |antes, agora, internet| concluir(&antes, &agora, || internet).situacao == Situacao::ForaDoAr;
        let caminho = |f| Duvida::Caminho(f);
        assert!(caiu(Duvida::NaoExiste, Duvida::NaoExiste, true) && caiu(Duvida::Erro(500), Duvida::Erro(502), false));
        assert!(!caiu(Duvida::NaoExiste, Duvida::NaoExiste, false), "a internet daqui caiu");
        for (antes, agora) in [
            (caminho(Falha::Demorou), caminho(Falha::Demorou)), (caminho(Falha::Conexao), caminho(Falha::Conexao)), (Duvida::Erro(500), caminho(Falha::Demorou)),
            (caminho(Falha::Demorou), Duvida::Erro(500)), (caminho(Falha::Conexao), Duvida::NaoExiste), (Duvida::Erro(500), Duvida::NaoExiste),
        ] {
            assert!(!caiu(antes.clone(), agora.clone(), true), "{antes:?} {agora:?}");
        }
    }

    #[test]
    fn dominio_que_leva_a_rede_social_ou_guia_nao_e_site_proprio() {
        let ver = |status, final_: &'static str| {
            let html = pagina("<meta name=viewport content='width=device-width'>", "");
            analise(visitar(&RedeFalsa::nova(move |_, _| Ok(resposta(status, final_, &html))), "https://clinica.com.br"))
        };
        for (status, final_, fica) in [
            (200, "https://www.instagram.com/clinica/", "https://www.instagram.com/clinica/"),
            (429, "https://www.instagram.com/clinica/", "https://www.instagram.com/clinica/"),
            (200, "https://www.instagram.com/accounts/login/?next=%2Fclinica%2F", "https://clinica.com.br"),
            (200, "https://www.solutudo.com.br/empresas/x", "https://www.solutudo.com.br/empresas/x"),
        ] {
            let (a, c) = ver(status, final_);
            assert_eq!((a.situacao, c.sem_site_proprio, c.rede.as_deref()), (Situacao::NaoVerificado, true, Some(fica)));
        }
    }

    #[test]
    fn recusa_em_http_nao_e_site_fora_do_ar() {
        let rede = RedeFalsa::nova(|e, _| if e.starts_with("https") { Err(Falha::Conexao) } else { Ok(resposta(403, e, "<html>")) });
        assert_eq!(analise(visitar(&rede, "http://loja.com.br")).0.situacao, Situacao::NaoVerificado);
    }

    #[test]
    fn pagina_feita_para_demorar_nao_prende_a_busca() {
        for pedaco in ["<svg>", "<script>", "<meta", "<", "href=\"", "href=' ", "aw-"] {
            let html = format!("<html>{}", pedaco.repeat(3 * 1024 * 1024 / pedaco.len()));
            let rede = RedeFalsa::nova(move |e, _| Ok(resposta(200, e, &html)));
            let relogio = Instant::now();
            visitar(&rede, "http://loja.com.br");
            // Sem otimização, e com os outros testes rodando junto. Antes, só o começo da página levava minutos.
            assert!(relogio.elapsed() < Duration::from_secs(20), "{pedaco}: {:?}", relogio.elapsed());
        }
    }

    #[test]
    fn pagina_cortada_no_limite_nao_vira_afirmacao_do_que_falta() {
        // O "é" de dois bytes fica no meio do corte.
        let html = format!("<html><body>a{}<a href='tel:6230920000'>x</a></body></html>", "é".repeat(LIMITE_PAGINA / 2));
        let (a, _) = analise(visitar(&RedeFalsa::nova(move |e, _| Ok(Resposta { tipo: "text/html".into(), ..resposta(200, e, &html) })), "https://a.com"));
        assert_eq!((a.situacao, a.celular, a.contato), (Situacao::NoAr, None, None));
    }

    #[test]
    fn parar_no_meio_da_visita_nao_pede_outra_pagina() {
        let rede = RedeFalsa::nova(|_, _| Err(Falha::Demorou));
        let parar = Parada::default();
        parar.pedir();
        assert!(matches!(super::visitar(&rede, "https://a.com", &parar), Visita::Talvez(_)));
        assert_eq!(rede.pedidos.into_inner().unwrap().len(), 1);
    }
}
