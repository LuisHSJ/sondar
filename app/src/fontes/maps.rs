//! Google Maps pela consulta direta, sem navegador e sem chave.
//!
//! O formato é interno do Google e pode mudar sem aviso. Se mudar, ou se o Google recusar, a busca para e diz por quê:
//! não troca de endereço nem tenta passar por outra pessoa. A ideia vem do modo rápido do gosom/google-maps-scraper.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use serde_json::Value;

use super::lugares::{self, Cidade};
use super::{Destino, Falha, Fim, Parada, Posicao, Rede, Registro, classificar, decodificar, na_consulta, receita};
use crate::crm::texto::{self, normalizar};

const POR_PAGINA: usize = 20;
/// Páginas por ponto da cidade.
const PAGINAS: usize = 5;
/// Consultas por busca. Com a pausa, dá cerca de um minuto e meio.
pub const POR_BUSCA: u32 = 40;
const PAUSA: Duration = Duration::from_millis(1500);
/// Distância entre os pontos, em graus. Perto de 4 km.
const PASSO: f64 = 0.036;
/// Quantas empresas novas um ponto precisa dar para valer olhar em volta dele.
const VALE_A_PENA: usize = 3;

/// O fim de uma busca que usou todas as consultas dela. Repetir faria as mesmas consultas, nos mesmos lugares.
pub const TETO: &str = "o Google Maps mostrou só uma parte: o app olha até um limite de lugares por busca. Para achar mais, tente outro nome para o ramo";

/// O mesmo, na busca pelo Brasil inteiro.
pub const TETO_NO_PAIS: &str = "no Brasil inteiro, o Google Maps mostra só uma parte: o app olha o centro das capitais. Para ver mais, busque pela cidade";

/// O aviso de que faltaram empresas, se a mensagem começa por um deles.
pub fn parcial(mensagem: &str) -> Option<&'static str> {
    [TETO, TETO_NO_PAIS].into_iter().find(|t| mensagem.starts_with(t))
}

pub struct Progresso {
    pub consultas: u32,
    /// O ponto da cidade que foi consultado.
    pub area: Posicao,
    pub empresas: Vec<Registro>,
}

/// Começa no centro e vai se espalhando enquanto aparecem empresas novas da cidade.
pub fn buscar(rede: &dyn Rede, termo: &str, cidade: &Cidade, orcamento: u32, parar: &Parada, mut receber: impl FnMut(Progresso)) -> Fim {
    if cidade.pais_inteiro() {
        return nas_capitais(rede, termo, orcamento, parar, receber);
    }
    let mut vistos: HashSet<String> = HashSet::new();
    let mut pontos = VecDeque::from([(0_i32, 0_i32)]);
    let mut marcados = HashSet::from([(0, 0)]);
    let mut consultas = Consultas { rede, termo, orcamento, feitas: 0, parar, teto: TETO };
    while let Some((x, y)) = pontos.pop_front() {
        let lat = cidade.lat + f64::from(y) * PASSO;
        let lon = cidade.lon + f64::from(x) * PASSO / cidade.lat.to_radians().cos().max(0.2);
        let mut novas_do_ponto = 0;
        for pagina in 0..PAGINAS {
            let lugares = match consultas.fazer(lat, lon, pagina, !vistos.is_empty()) {
                Ok(l) => l,
                Err(fim) => return fim,
            };
            let recebidas = lugares.len();
            let novas: Vec<Registro> = lugares
                .into_iter()
                .filter(|l| l.cidade == normalizar(&cidade.nome) && vistos.insert(l.registro.maps_id.clone().unwrap_or_default()))
                .map(|l| l.registro)
                .collect();
            let quantas = novas.len();
            novas_do_ponto += quantas;
            receber(Progresso { consultas: consultas.feitas, area: Posicao { lat, lon }, empresas: novas });
            if recebidas < POR_PAGINA || quantas == 0 {
                break;
            }
        }
        if novas_do_ponto >= VALE_A_PENA {
            for vizinho in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if marcados.insert(vizinho) {
                    pontos.push_back(vizinho);
                }
            }
        }
    }
    Fim::Completa
}

/// Sem cidade: a primeira página de cada capital e depois as seguintes, para nenhum estado ficar de fora.
fn nas_capitais(rede: &dyn Rede, termo: &str, orcamento: u32, parar: &Parada, mut receber: impl FnMut(Progresso)) -> Fim {
    let mut vistos: HashSet<String> = HashSet::new();
    let mut capitais: Vec<&Cidade> = lugares::capitais().collect();
    let mut consultas = Consultas { rede, termo, orcamento, feitas: 0, parar, teto: TETO_NO_PAIS };
    for pagina in 0..PAGINAS {
        let mut com_mais = vec![];
        for capital in capitais {
            let achados = match consultas.fazer(capital.lat, capital.lon, pagina, !vistos.is_empty()) {
                Ok(l) => l,
                Err(fim) => return fim,
            };
            let cheia = achados.len() >= POR_PAGINA;
            let novas: Vec<Registro> = achados
                .into_iter()
                .filter_map(|l| {
                    // A cidade vizinha também serve. A que não existe no Brasil, não.
                    let dela = lugares::pelo_nome(&l.cidade, l.uf.as_deref().unwrap_or(&capital.uf))?;
                    vistos.insert(l.registro.maps_id.clone().unwrap_or_default()).then(|| Registro { cidade: Some(dela.clone()), ..l.registro })
                })
                .collect();
            if cheia && !novas.is_empty() {
                com_mais.push(capital);
            }
            receber(Progresso { consultas: consultas.feitas, area: Posicao { lat: capital.lat, lon: capital.lon }, empresas: novas });
        }
        capitais = com_mais;
    }
    // Mesmo sem gastar tudo, o resto do país não foi olhado.
    Fim::Teto(TETO_NO_PAIS.into())
}

/// As consultas de uma busca, com a pausa entre elas e os limites.
struct Consultas<'a> {
    rede: &'a dyn Rede,
    termo: &'a str,
    /// O que sobrou da hora.
    orcamento: u32,
    feitas: u32,
    parar: &'a Parada,
    /// O que dizer quando a busca usa todas as consultas dela.
    teto: &'static str,
}

impl Consultas<'_> {
    fn fazer(&mut self, lat: f64, lon: f64, pagina: usize, ja_leu: bool) -> Result<Vec<Lugar>, Fim> {
        if self.orcamento == 0 {
            return Err(Fim::Falhou("o limite de consultas por hora ao Google foi atingido. Tente de novo mais tarde".into()));
        }
        if self.feitas >= POR_BUSCA {
            return Err(Fim::Teto(self.teto.into()));
        }
        if self.feitas >= self.orcamento {
            return Err(Fim::Limite("pode haver mais empresas: a busca parou no limite de consultas por hora ao Google. Busque de novo daqui a uma hora".into()));
        }
        if self.feitas > 0 {
            self.rede.esperar(PAUSA, self.parar);
        }
        if self.parar.pedida() {
            return Err(Fim::Parada);
        }
        let lugares = consultar(self.rede, self.termo, lat, lon, pagina * POR_PAGINA, ja_leu).map_err(Fim::Falhou)?;
        self.feitas += 1;
        Ok(lugares)
    }
}

struct Lugar {
    cidade: String,
    uf: Option<String>,
    registro: Registro,
}

fn consultar(rede: &dyn Rede, termo: &str, lat: f64, lon: f64, inicio: usize, ja_leu: bool) -> Result<Vec<Lugar>, String> {
    let pb = format!(
        "!4m12!1m3!1d3826.902183192154!2d{lon:.4}!3d{lat:.4}!2m3!1f0!2f0!3f0!3m2!1i600!2i800!4f14.0!7i{POR_PAGINA}!8i{inicio}\
         !10b1!12m22!1m3!18b1!30b1!34e1!2m3!5m1!6e2!20e3!4b0!10b1!12b1!13b1!16b1!17m1!3e1!20m3!5e2!6b1!14b1!46m1!1b0\
         !96b1!19m4!2m3!1i360!2i120!4i8"
    );
    let endereco = format!("https://maps.google.com/search?tbm=map&authuser=0&hl=pt-BR&q={}&pb={}", na_consulta(termo), na_consulta(&pb));
    let mut tentou = false;
    let r = loop {
        match rede.pegar(&endereco, Duration::from_secs(20)) {
            Ok(r) => break r,
            Err(Falha::Demorou | Falha::Conexao) if !tentou => tentou = true,
            Err(Falha::NaoExiste | Falha::Conexao) => return Err("não foi possível falar com o Google. Confira a internet".into()),
            Err(e) => return Err(format!("a consulta ao Google falhou: {e}")),
        }
    };
    if matches!(r.status, 403 | 429) || r.endereco.contains("/sorry/") || r.endereco.contains("consent.google") {
        return Err("o Google recusou a consulta. O app parou de consultar e não vai insistir. Tente de novo em algumas horas".into());
    }
    if r.status != 200 {
        return Err(format!("o Google respondeu com o erro {}", r.status));
    }
    ler(&r.corpo, ja_leu).ok_or_else(|| "o Google mudou o formato da resposta. Essa fonte só volta com uma atualização do app".into())
}

/// `None` quando o formato não é o esperado. Lista vazia é resposta válida. `ja_leu`: esta busca já entendeu outra resposta.
fn ler(corpo: &[u8], ja_leu: bool) -> Option<Vec<Lugar>> {
    // A primeira linha é uma trava do Google contra leitura por outros sites.
    let inicio = corpo.iter().position(|b| *b == b'\n')? + 1;
    let tudo: Value = serde_json::from_slice(&corpo[inicio..]).ok()?;
    let caixa = tudo.get(0)?.as_array()?;
    let itens = match caixa.get(1) {
        None | Some(Value::Null) => return Some(vec![]),
        Some(v) => v.as_array()?,
    };
    let candidatos: Vec<&Value> = itens.iter().filter_map(|i| i.get(14)).filter(|e| e.is_array()).collect();
    let lugares: Vec<Lugar> = candidatos.iter().filter_map(|e| lugar(e)).collect();
    // Veio lista, mas nada nela faz sentido: o formato mudou. O primeiro item é só o resumo da consulta, e sozinho quer dizer que não há nada.
    if lugares.is_empty() && (!candidatos.is_empty() || (itens.len() > 1 && !ja_leu)) {
        return None;
    }
    Some(lugares)
}

fn lugar(e: &Value) -> Option<Lugar> {
    let em = |caminho: &[usize]| caminho.iter().try_fold(e, |v, i| v.get(i)).filter(|v| !v.is_null());
    let texto_em = |caminho: &[usize]| em(caminho).and_then(Value::as_str).and_then(texto::limpo);
    let nome = texto_em(&[11])?;
    let maps_id = texto_em(&[78])?;
    let partes: Vec<&str> = em(&[2]).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let cidade = texto_em(&[183, 1, 3])
        .or_else(|| partes.iter().find_map(|p| p.rsplit_once(" - ").filter(|(_, uf)| uf.len() == 2).map(|(c, _)| c.to_owned())))
        .unwrap_or_default();
    let uf = partes.iter().rev().find_map(|p| p.rsplit_once(" - ").map(|(_, uf)| uf).filter(|uf| uf.len() == 2 && uf.bytes().all(|b| b.is_ascii_uppercase()))).map(str::to_owned);
    let mut r = Registro {
        nome,
        maps_id: Some(maps_id),
        atividade: texto_em(&[13, 0]),
        // As últimas partes são a cidade e o CEP, que ficam em campos próprios.
        endereco: texto::limpo(&partes.iter().take_while(|p| !p.starts_with(&cidade) || cidade.is_empty()).copied().collect::<Vec<_>>().join(", ")),
        cep: texto_em(&[183, 1, 4]).and_then(|c| receita::cep(&c)).or_else(|| partes.iter().find_map(|p| receita::cep(p))),
        posicao: em(&[9, 2]).and_then(Value::as_f64).zip(em(&[9, 3]).and_then(Value::as_f64)).map(|(lat, lon)| Posicao { lat, lon }).filter(no_brasil),
        telefones: texto_em(&[178, 0, 0]).and_then(|t| texto::telefone(&t).ok()?).into_iter().collect(),
        nota_google: em(&[4, 7]).and_then(Value::as_f64),
        avaliacoes: em(&[4, 8]).and_then(Value::as_i64),
        ..Registro::default()
    };
    match texto_em(&[7, 0]).map(|s| endereco_real(&s)).and_then(|s| classificar(&s)) {
        Some(Destino::Site(s)) => r.site = Some(s),
        Some(Destino::Rede(s)) => r.rede = Some(s),
        Some(Destino::WhatsApp(n)) if !r.telefones.contains(&n) => r.telefones.push(n),
        _ => {}
    }
    Some(Lugar { cidade: normalizar(&cidade), uf, registro: r })
}

/// Se o Google trocar os campos de lugar, um número qualquer não vira um ponto no mar.
fn no_brasil(p: &Posicao) -> bool {
    (-34.0..=6.0).contains(&p.lat) && (-74.5..=-28.0).contains(&p.lon)
}

/// O Google embrulha o endereço: "/url?q=https%3A//site.com&opi=...".
fn endereco_real(s: &str) -> String {
    match s.strip_prefix("/url?q=").or_else(|| s.split_once("google.com/url?q=").map(|(_, r)| r)) {
        Some(resto) => decodificar(resto.split('&').next().unwrap_or(resto)),
        None => s.to_owned(),
    }
}

/// Abre a ficha da empresa no Google Maps.
pub fn link(nome: &str, maps_id: &str) -> String {
    format!("https://www.google.com/maps/search/?api=1&query={}&query_place_id={}", na_consulta(nome), na_consulta(maps_id))
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{RedeFalsa, resposta};
    use super::super::{Resposta, lugares};
    use super::*;

    const PAGINA: &str = include_str!("../../testes/maps.txt");

    fn rodar(tratar: impl Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync + 'static) -> (Fim, Vec<Registro>, usize) {
        let rede = RedeFalsa::nova(tratar);
        let mut todas = vec![];
        let fim = buscar(&rede, "clínica", &lugares::achar("Goiânia, GO").unwrap(), 100, &Parada::default(), |p| todas.extend(p.empresas));
        (fim, todas, rede.pedidos.into_inner().unwrap().len())
    }

    #[test]
    fn le_uma_resposta_e_descarta_a_cidade_vizinha() {
        let (fim, r, consultas) = rodar(|e, _| Ok(resposta(200, e, PAGINA)));
        assert_eq!((fim, consultas), (Fim::Completa, 1), "poucas empresas: não vale olhar em volta");
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].nome.as_str(), r[0].cep.as_deref()), ("Clínica Exemplo | Implantes", Some("74371002")));
        assert_eq!((r[0].nota_google, r[0].avaliacoes), (Some(4.8), Some(57)));
        assert_eq!(r[0].endereco.as_deref(), Some("Av. das Flores, 182"));
        assert_eq!(r[1].telefones, ["5562988880000"]);
        assert_eq!(r[0].posicao, Some(Posicao { lat: -16.69, lon: -49.26 }));
        assert!(!no_brasil(&Posicao { lat: 48.8, lon: 2.3 }));
        assert_eq!(r[1].site.as_deref(), Some("https://sorriso.example.com.br/?a=1"));
    }

    /// 20 empresas diferentes por consulta, todas da cidade.
    fn sem_fim(e: &str) -> Resposta {
        let marca: String = e.chars().filter(char::is_ascii_digit).collect();
        let itens: Vec<Value> = (0..20)
            .map(|i| {
                let mut v = vec![Value::Null; 184];
                v[11] = "Loja".into();
                v[78] = format!("{marca}-{i}").into();
                v[2] = serde_json::json!(["Rua 1", "Goiânia - GO"]);
                let mut fora = vec![Value::Null; 14];
                fora.push(v.into());
                fora.into()
            })
            .collect();
        resposta(200, e, &format!("x\n{}", serde_json::json!([["q", itens]])))
    }

    #[test]
    fn respeita_o_limite_de_consultas() {
        let (fim, r, consultas) = rodar(|e, _| Ok(sem_fim(e)));
        assert!(matches!(fim, Fim::Teto(_)));
        assert_eq!((consultas, r.len()), (40, 800));
        let rede = RedeFalsa::nova(|e, _| Ok(sem_fim(e)));
        let fim = buscar(&rede, "clínica", &lugares::achar("Goiânia, GO").unwrap(), 3, &Parada::default(), |_| {});
        assert!(matches!(fim, Fim::Limite(m) if m.contains("hora")), "o que sobrou da hora");
    }

    #[test]
    fn no_brasil_inteiro_passa_por_todas_as_capitais() {
        let pelo_pais = |orcamento, tratar: fn(&str) -> Resposta| {
            let rede = RedeFalsa::nova(move |e, _| Ok(tratar(e)));
            let (mut todas, mut areas) = (vec![], vec![]);
            let fim = buscar(&rede, "clínica", &Cidade::brasil(), orcamento, &Parada::default(), |p| {
                todas.extend(p.empresas);
                areas.push(p.area);
            });
            (fim, todas, areas)
        };
        let (fim, r, areas) = pelo_pais(100, |e| resposta(200, e, PAGINA));
        assert_eq!((fim, areas.len()), (Fim::Teto(TETO_NO_PAIS.into()), 27));
        // A cidade vizinha entra, com o nome dela, e ninguém se repete.
        let mut cidades: Vec<_> = r.iter().map(|r| r.cidade.as_ref().unwrap().rotulo()).collect();
        cidades.sort();
        cidades.dedup();
        assert!(r.len() == 3 && cidades.len() == 2 && cidades.contains(&"Goiânia, GO".to_owned()), "{cidades:?}");

        // Todas cheias: a segunda volta começa de novo pela maior, e o limite por busca é o mesmo.
        let (fim, r, areas) = pelo_pais(100, sem_fim);
        assert_eq!((fim, areas.len(), r.len()), (Fim::Teto(TETO_NO_PAIS.into()), 40, 800));
        assert!(areas[0] == areas[27] && areas[0] != areas[1]);
        assert!(matches!(pelo_pais(3, sem_fim).0, Fim::Limite(_)));
        assert!(matches!(pelo_pais(0, sem_fim).0, Fim::Falhou(_)));
    }

    #[test]
    fn para_na_primeira_recusa_e_avisa_quando_o_formato_muda() {
        let (fim, _, consultas) = rodar(|_, _| Ok(resposta(429, "https://www.google.com/sorry/index", "")));
        assert!(matches!(fim, Fim::Falhou(m) if m.contains("recusou")));
        assert_eq!(consultas, 1);
        for ruim in ["<html>captcha</html>", "x\n{\"outra\":1}", "x\n[[\"q\",[[0,0,0,0,0,0,0,0,0,0,0,0,0,0,[1]]]]]"] {
            let (fim, ..) = rodar(move |e, _| Ok(resposta(200, e, ruim)));
            assert!(matches!(fim, Fim::Falhou(m) if m.contains("formato")), "{ruim}");
        }
        assert_eq!(rodar(|e, _| Ok(resposta(200, e, "x\n[[\"q\",null]]"))).0, Fim::Completa);
    }

    #[test]
    fn itens_em_outra_posicao_sao_formato_mudado_e_nao_busca_vazia() {
        let itens: Vec<Value> = (0..20).map(|i| serde_json::json!([null, {"empresa": i}])).collect();
        let corpo = format!("x\n{}", serde_json::json!([["q", itens]]));
        let mudou = corpo.clone();
        let (fim, ..) = rodar(move |e, _| Ok(resposta(200, e, &mudou)));
        assert!(matches!(fim, Fim::Falhou(m) if m.contains("formato")));
        // Só o resumo da consulta: não há empresas mesmo.
        assert_eq!(rodar(|e, _| Ok(resposta(200, e, "x\n[[\"q\",[[null,null]]]]"))).0, Fim::Completa);
        // Depois de já ter lido empresas, uma página estranha no fim não joga fora o que veio.
        let (fim, r, _) = rodar(move |e, _| Ok(if e.contains("%218i0%21") { sem_fim(e) } else { resposta(200, e, &corpo) }));
        assert!(matches!(fim, Fim::Teto(_)) && !r.is_empty());
    }
}
