//! Cadastro de CNPJ da Receita, pela Minha Receita (minhareceita.org). A BrasilAPI fica de reserva para um CNPJ só.

use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::lugares::{self, Cidade};
use super::{Falha, Fim, Parada, Rede, Registro, Resposta, ramos};
use crate::crm::texto;

const BASE: &str = "https://minhareceita.org";
const LIMITE: Duration = Duration::from_secs(60);
const POR_PAGINA: usize = 1000;
/// Lê até 15 mil cadastros, contando os fechados. Mais que isso não caberia num dia de trabalho.
const PAGINAS: usize = 15;
/// Uma busca grande entra na fila deles. Depois disso, desiste.
const ESPERA_NA_FILA: u64 = 300;

#[derive(Debug, Deserialize)]
struct Pagina {
    data: Vec<Cadastro>,
    cursor: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct Cadastro {
    cnpj: String,
    #[serde(default)]
    razao_social: String,
    nome_fantasia: Option<String>,
    situacao_cadastral: Option<i64>,
    descricao_situacao_cadastral: Option<String>,
    data_inicio_atividade: Option<String>,
    porte: Option<String>,
    #[serde(default)]
    opcao_pelo_mei: Option<bool>,
    cnae_fiscal: Option<i64>,
    descricao_tipo_de_logradouro: Option<String>,
    logradouro: Option<String>,
    numero: Option<String>,
    complemento: Option<String>,
    bairro: Option<String>,
    codigo_municipio_ibge: Option<Value>,
    cep: Option<Value>,
    ddd_telefone_1: Option<String>,
    ddd_telefone_2: Option<String>,
    email: Option<String>,
    qsa: Option<Vec<Socio>>,
}

#[derive(Debug, Deserialize)]
struct Socio {
    nome_socio: Option<String>,
    qualificacao_socio: Option<String>,
}

/// O que a Receita diz de um CNPJ hoje.
#[derive(Debug, Clone, PartialEq)]
pub struct Conferencia {
    pub situacao: String,
    pub ativa: bool,
    pub registro: Registro,
}

/// Lê a cidade inteira, ou o que couber do Brasil inteiro, página por página. `receber` ganha só as ativas.
pub fn buscar(rede: &dyn Rede, cnaes: &[String], cidade: &Cidade, parar: &Parada, mut receber: impl FnMut(Vec<Registro>)) -> Fim {
    let onde = if cidade.pais_inteiro() { String::new() } else { format!("municipio={}&", cidade.codigo) };
    let base = format!("{BASE}/?{onde}cnae_fiscal={}&limit={POR_PAGINA}", cnaes.join(","));
    let mut cursor: Option<String> = None;
    let mut recomecos = 0;
    let mut lidas = 0;
    while lidas < PAGINAS {
        let endereco = cursor.as_ref().map_or_else(|| base.clone(), |c| format!("{base}&cursor={}", super::na_consulta(c)));
        let r = match com_fila(rede, &endereco, parar) {
            Ok(Some(r)) => r,
            Ok(None) => return Fim::Parada,
            Err(e) => return Fim::Falhou(e),
        };
        match r.status {
            200 => {}
            // Os dados deles mudaram no meio da leitura: o cursor antigo não serve mais.
            409 if recomecos < 2 => {
                recomecos += 1;
                cursor = None;
                lidas = 0;
                continue;
            }
            s => return Fim::Falhou(format!("a consulta à Receita respondeu com o erro {s}")),
        }
        let pagina: Pagina = match serde_json::from_slice(&r.corpo) {
            Ok(p) => p,
            Err(_) => return Fim::Falhou("a resposta da Receita veio num formato que o app não conhece".into()),
        };
        lidas += 1;
        let cheia = pagina.data.len() >= POR_PAGINA;
        receber(pagina.data.into_iter().filter(|c| c.situacao_cadastral == Some(2)).filter_map(|c| {
            if !cidade.pais_inteiro() {
                return registro(c);
            }
            // Quem está no exterior não tem cidade daqui.
            let codigo = c.codigo_municipio_ibge.as_ref()?.as_u64()?;
            let dela = lugares::pelo_codigo(u32::try_from(codigo).ok()?)?;
            Some(Registro { cidade: Some(dela.clone()), ..registro(c)? })
        }).collect());
        cursor = pagina.cursor.and_then(|c| match c {
            Value::String(s) if !s.is_empty() => Some(s),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        });
        if !cheia || cursor.is_none() {
            return Fim::Completa;
        }
    }
    if cidade.pais_inteiro() {
        return Fim::Teto(format!("o Brasil tem mais de {} cadastros nesse ramo. O app leu essa parte, de vários estados. Para ver tudo de um lugar, busque pela cidade", PAGINAS * POR_PAGINA));
    }
    Fim::Teto(format!("a cidade tem mais de {} cadastros nesse ramo. O app leu essa parte", PAGINAS * POR_PAGINA))
}

/// `None` se a pessoa mandou parar.
fn com_fila(rede: &dyn Rede, endereco: &str, parar: &Parada) -> Result<Option<Resposta>, String> {
    let mut alvo = endereco.to_owned();
    let (mut esperado, mut tentativas) = (0, 0);
    loop {
        if parar.pedida() {
            return Ok(None);
        }
        let espera = match rede.pegar(&alvo, LIMITE) {
            Ok(r) if r.status == 202 => {
                #[derive(Deserialize)]
                struct Fila {
                    job: String,
                }
                if let Ok(f) = serde_json::from_slice::<Fila>(&r.corpo) {
                    alvo = format!("{BASE}/?job={}", super::na_consulta(&f.job));
                }
                r.esperar.unwrap_or(3).max(1)
            }
            Ok(r) if matches!(r.status, 429 | 500..=599) && tentativas < 3 => {
                tentativas += 1;
                r.esperar.unwrap_or(5 * tentativas).max(1)
            }
            Ok(r) => return Ok(Some(r)),
            Err(Falha::Demorou | Falha::Conexao) if tentativas < 2 => {
                tentativas += 1;
                3
            }
            Err(Falha::NaoExiste | Falha::Conexao) => return Err("não foi possível falar com a Receita. Confira a internet".into()),
            Err(e) => return Err(format!("a consulta à Receita falhou: {e}")),
        };
        // O tempo que o serviço pede é respeitado inteiro. Se não couber, o app desiste em vez de insistir antes.
        esperado = espera.saturating_add(esperado);
        if esperado > ESPERA_NA_FILA {
            return Err("a consulta à Receita está cheia agora e pediu para esperar mais. Tente mais tarde".into());
        }
        rede.esperar(Duration::from_secs(espera), parar);
    }
}

/// Um CNPJ só, com a situação de hoje.
pub fn conferir(rede: &dyn Rede, cnpj: &str) -> Result<Conferencia, String> {
    let mut motivo = "a Receita não respondeu. Tente mais tarde".to_owned();
    for base in [format!("{BASE}/{cnpj}"), format!("https://brasilapi.com.br/api/cnpj/v1/{cnpj}")] {
        match rede.pegar(&base, Duration::from_secs(20)) {
            Ok(r) if r.status == 200 => {
                if let Ok(c) = serde_json::from_slice::<Cadastro>(&r.corpo) {
                    let situacao = c.descricao_situacao_cadastral.clone().unwrap_or_default().to_lowercase();
                    let ativa = c.situacao_cadastral == Some(2);
                    if let Some(registro) = registro(c) {
                        return Ok(Conferencia { situacao, ativa, registro });
                    }
                }
            }
            Ok(r) if r.status == 404 => motivo = "a Receita não tem esse CNPJ, ou ele é novo demais".into(),
            _ => {}
        }
    }
    Err(motivo)
}

fn registro(c: Cadastro) -> Option<Registro> {
    let cnpj = texto::cnpj(&c.cnpj).ok()??;
    let razao = sem_documento(&c.razao_social);
    let fantasia = c.nome_fantasia.as_deref().map(sem_documento).and_then(|f| texto::limpo(&f)).filter(|f| texto::normalizar(f).len() > 1);
    let nome = titulo(fantasia.as_deref().unwrap_or(&razao));
    if nome.is_empty() {
        return None;
    }
    let rua = [c.descricao_tipo_de_logradouro, c.logradouro].iter().flatten().filter_map(|t| texto::limpo(t)).collect::<Vec<_>>().join(" ");
    let endereco = [Some(rua), c.numero, c.complemento, c.bairro]
        .into_iter()
        .flatten()
        .filter_map(|t| texto::limpo(&t))
        .map(|t| titulo(&t.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join(", ");
    let mut telefones: Vec<String> =
        [c.ddd_telefone_1, c.ddd_telefone_2].iter().flatten().filter_map(|t| telefone(t)).collect();
    telefones.dedup();
    let atividade = c.cnae_fiscal.and_then(|n| ramos::descricao(&format!("{n:07}"))).map(str::to_owned);
    let mei = c.opcao_pelo_mei == Some(true);
    // Quem decide vem primeiro.
    let mut socios: Vec<(bool, String)> = c
        .qsa
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let decide = s.qualificacao_socio.is_some_and(|q| q.to_lowercase().contains("admin"));
            Some((!decide, titulo(&texto::limpo(&s.nome_socio?)?)))
        })
        .collect();
    socios.sort_by_key(|(depois, _)| *depois);
    let mut socios: Vec<String> = socios.into_iter().map(|(_, n)| n).collect();
    // No MEI não há sócio: a razão social é o nome da pessoa.
    if mei && socios.is_empty() {
        socios.push(titulo(&razao));
    }
    Some(Registro {
        nome,
        razao_social: texto::limpo(&titulo(&razao)),
        cnpj: Some(cnpj),
        atividade,
        endereco: texto::limpo(&endereco),
        cep: c.cep.and_then(|v| cep(&v.as_str().map_or_else(|| v.to_string(), str::to_owned))),
        telefones,
        emails: c.email.and_then(|e| texto::email(&e).ok()?).into_iter().collect(),
        abertura: c.data_inicio_atividade.filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()),
        porte: if mei { Some("MEI".into()) } else { c.porte.as_deref().and_then(texto::limpo).filter(|p| p != "DEMAIS").map(|p| titulo(&p)) },
        socios,
        ..Registro::default()
    })
}

/// Cadastro antigo traz o celular sem o 9 na frente. Fixo começa de 2 a 5.
fn telefone(t: &str) -> Option<String> {
    let t = texto::telefone(t).ok()??;
    match t.as_bytes() {
        [_, _, _, _, b'6'..=b'9', ..] if t.len() == 12 => Some(format!("{}9{}", &t[..4], &t[4..])),
        _ => Some(t),
    }
}

pub fn cep(t: &str) -> Option<String> {
    let d: String = t.chars().filter(char::is_ascii_digit).collect();
    (d.len() == 8 && d != "00000000").then_some(d)
}

/// A razão social do MEI traz o começo do CNPJ antes do nome ou o CPF depois. O CPF não é guardado.
fn sem_documento(razao: &str) -> String {
    // Inteiro, ou com parte escondida: "***13641***".
    let numero = |p: &&str| {
        let algarismos = p.chars().filter(char::is_ascii_digit).count();
        !p.chars().any(char::is_alphabetic) && (algarismos >= 8 || algarismos > 0 && p.contains("**"))
    };
    let palavras: Vec<&str> = razao.split_whitespace().filter(|p| !numero(p)).collect();
    palavras.join(" ")
}

/// "CENTRO DE ODONTOLOGIA S/C LTDA" vira "Centro de Odontologia S/C Ltda".
fn titulo(t: &str) -> String {
    const LIGACAO: [&str; 8] = ["de", "da", "do", "das", "dos", "e", "em", "a"];
    const SIGLA: [&str; 12] = ["ME", "MEI", "EPP", "SA", "S/A", "S.A", "S/S", "S/C", "II", "III", "IV", "QD"];
    t.split_whitespace()
        .enumerate()
        .map(|(i, p)| {
            let minuscula = p.to_lowercase();
            if SIGLA.contains(&p.to_uppercase().as_str()) {
                return p.to_uppercase();
            }
            if i > 0 && LIGACAO.contains(&minuscula.as_str()) {
                return minuscula;
            }
            let mut letras = minuscula.chars();
            letras.next().into_iter().flat_map(char::to_uppercase).chain(letras).collect()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{RedeFalsa, resposta};
    use super::super::lugares;
    use super::*;

    pub const PAGINA: &str = include_str!("../../testes/receita.json");

    fn ler(tratar: impl Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync + 'static) -> (Fim, Vec<Registro>, Vec<String>) {
        let rede = RedeFalsa::nova(tratar);
        let mut todos = vec![];
        let fim = buscar(&rede, &["8630504".into()], &lugares::achar("Goiânia, GO").unwrap(), &Parada::default(), |r| todos.extend(r));
        (fim, todos, rede.pedidos.into_inner().unwrap())
    }

    #[test]
    fn le_uma_resposta_gravada_e_deixa_as_fechadas_de_fora() {
        let (fim, r, pedidos) = ler(|e, _| Ok(resposta(200, e, PAGINA)));
        assert_eq!(fim, Fim::Completa);
        assert_eq!(pedidos, ["https://minhareceita.org/?municipio=5208707&cnae_fiscal=8630504&limit=1000"]);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].nome, "Clínica Exemplo");
        assert_eq!(r[0].socios, ["Ana de Lima", "Beto Souza"], "administrador primeiro");
        assert_eq!(r[0].telefones, ["556230920000", "5562999990000"]);
        assert_eq!(r[0].cep.as_deref(), Some("74371002"));
        assert_eq!(r[0].endereco.as_deref(), Some("Avenida das Flores, 182, Sala 5, Setor Sul"));
        // MEI: sem CPF, com a pessoa como responsável.
        assert_eq!(sem_documento("ANA DE LIMA ***13641***"), "ANA DE LIMA");
        assert_eq!((r[1].nome.as_str(), r[1].porte.as_deref()), ("Carla Dias", Some("MEI")));
        assert_eq!(r[1].socios, ["Carla Dias"]);
    }

    #[test]
    fn no_brasil_inteiro_cada_empresa_vem_com_a_cidade_dela() {
        let mut pagina: Value = serde_json::from_str(PAGINA).unwrap();
        pagina["data"][0]["codigo_municipio_ibge"] = 5_201_405.into();
        pagina["data"][1]["codigo_municipio_ibge"] = Value::Null;
        let rede = RedeFalsa::nova(move |e, _| Ok(resposta(200, e, &pagina.to_string())));
        let mut todos = vec![];
        let fim = buscar(&rede, &["8630504".into()], &Cidade::brasil(), &Parada::default(), |r| todos.extend(r));
        assert_eq!(rede.pedidos.into_inner().unwrap(), ["https://minhareceita.org/?cnae_fiscal=8630504&limit=1000"]);
        let cidades: Vec<_> = todos.iter().map(|r| r.cidade.as_ref().unwrap().rotulo()).collect();
        assert_eq!((fim, cidades), (Fim::Completa, vec!["Aparecida de Goiânia, GO".to_owned()]), "sem cidade conhecida, fica de fora");
    }

    #[test]
    fn espera_a_fila_e_recomeca_quando_os_dados_mudam() {
        let (fim, r, pedidos) = ler(|e, vez| {
            Ok(match (e.contains("job="), vez) {
                (false, 0) => resposta(202, e, r#"{"job":"a b"}"#),
                (true, 0) => resposta(202, e, r#"{"job":"a b"}"#),
                (true, 1) => resposta(409, e, "{}"),
                _ => resposta(200, e, PAGINA),
            })
        });
        assert_eq!((fim, r.len()), (Fim::Completa, 2));
        assert_eq!(pedidos[1], "https://minhareceita.org/?job=a%20b");
    }

    #[test]
    fn espera_o_tempo_inteiro_que_o_servico_pede() {
        struct Medida(RedeFalsa, std::sync::Mutex<Vec<u64>>);
        impl Rede for Medida {
            fn pegar(&self, e: &str, l: Duration) -> Result<Resposta, Falha> {
                self.0.pegar(e, l)
            }
            fn esperar(&self, t: Duration, _: &Parada) {
                self.1.lock().unwrap().push(t.as_secs());
            }
        }
        let ler = |pedido: u64| {
            let falsa = RedeFalsa::nova(move |e, vez| Ok(if vez == 0 { Resposta { esperar: Some(pedido), ..resposta(429, e, "") } } else { resposta(200, e, PAGINA) }));
            let rede = Medida(falsa, std::sync::Mutex::default());
            let fim = buscar(&rede, &["8630504".into()], &lugares::achar("Goiânia, GO").unwrap(), &Parada::default(), |_| {});
            (fim, rede.1.into_inner().unwrap(), rede.0.pedidos.into_inner().unwrap().len())
        };
        assert_eq!(ler(180), (Fim::Completa, vec![180], 2));
        let (fim, esperas, pedidos) = ler(3600);
        assert!(matches!(fim, Fim::Falhou(m) if m.contains("mais tarde")));
        assert_eq!((esperas.len(), pedidos), (0, 1), "não insiste antes da hora");
    }

    #[test]
    fn falha_com_uma_frase_clara() {
        assert!(matches!(ler(|_, _| Err(Falha::NaoExiste)).0, Fim::Falhou(m) if m.contains("internet")));
        assert!(matches!(ler(|e, _| Ok(resposta(200, e, "<html>"))).0, Fim::Falhou(m) if m.contains("formato")));
        assert!(matches!(ler(|e, _| Ok(resposta(503, e, ""))).0, Fim::Falhou(m) if m.contains("503")));
    }

    #[test]
    fn confere_um_cnpj_e_usa_a_reserva() {
        let um = serde_json::from_str::<Value>(PAGINA).unwrap()["data"][2].to_string();
        let rede = RedeFalsa::nova(move |e, _| if e.contains("brasilapi") { Ok(resposta(200, e, &um)) } else { Err(Falha::Demorou) });
        let c = conferir(&rede, "11222333000181").unwrap();
        assert_eq!((c.situacao.as_str(), c.ativa), ("baixada", false));
        let nenhuma = RedeFalsa::nova(|e, _| Ok(resposta(404, e, "")));
        assert!(conferir(&nenhuma, "11222333000181").unwrap_err().contains("não tem"));
    }
}
