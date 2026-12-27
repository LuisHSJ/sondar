//! A nota de prioridade, de 0 a 100, por regras e sem IA. Cada ponto tem um motivo, e o que falta aparece como "não sei".
//!
//! A pessoa diz quanto cada critério conta. Os de partida são os de quem vende site.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::fontes::em_guia;
use crate::fontes::site::{Analise, Situacao};

/// Quanto cada critério importa: -1 tira pontos, 0 não conta, 1 pouco, 2 normal, 3 muito.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pesos {
    pub sem_site: i8,
    pub so_rede: i8,
    pub site_ruim: i8,
    pub site_bom: i8,
    pub bem_avaliada: i8,
    /// Zero nestes dois não apaga o pouco que elas ganham em `bem_avaliada`.
    pub poucas_avaliacoes: i8,
    pub mal_avaliada: i8,
    pub anuncia: i8,
    pub recente: i8,
    pub antiga: i8,
    pub celular: i8,
    pub fixo: i8,
    pub email: i8,
}

impl Default for Pesos {
    fn default() -> Self {
        SITES
    }
}

const SITES: Pesos = Pesos {
    sem_site: 2, so_rede: 2, site_ruim: 2, site_bom: 0,
    bem_avaliada: 2, poucas_avaliacoes: 0, mal_avaliada: 0, anuncia: 1,
    recente: 2, antiga: 0,
    celular: 2, fixo: 2, email: 2,
};

/// Um ponto de partida para cada tipo de oferta.
#[derive(Debug, Serialize)]
pub struct Modelo {
    pub nome: &'static str,
    pub pesos: Pesos,
}

pub const MODELOS: [Modelo; 4] = [
    Modelo { nome: "Sites", pesos: SITES },
    // Quem já tem para onde levar o cliente, está começando ou já paga por divulgação.
    Modelo {
        nome: "Anúncios e redes sociais",
        pesos: Pesos { sem_site: 0, so_rede: 1, site_ruim: 1, site_bom: 2, poucas_avaliacoes: 1, mal_avaliada: -1, anuncia: 3, recente: 3, ..SITES },
    },
    // Quem já tem movimento e estrada.
    Modelo {
        nome: "Sistemas",
        pesos: Pesos { sem_site: 0, so_rede: 0, site_ruim: 0, site_bom: 1, bem_avaliada: 3, anuncia: 2, recente: 0, antiga: 2, ..SITES },
    },
    // Só o que serve para qualquer venda: dá para falar com ela, e ela tem clientes.
    Modelo {
        nome: "Outra coisa",
        pesos: Pesos { sem_site: 0, so_rede: 0, site_ruim: 0, site_bom: 0, anuncia: 0, recente: 1, ..SITES },
    },
];

/// Como os pesos eram guardados até a 0.14.0, por assunto.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct PesosAntigos {
    site: i8,
    movimento: i8,
    novidade: i8,
    contato: i8,
}

impl From<PesosAntigos> for Pesos {
    fn from(p: PesosAntigos) -> Self {
        let [site, movimento, novidade, contato] = [p.site, p.movimento, p.novidade, p.contato].map(|n| n.clamp(0, 3));
        Self {
            sem_site: site, so_rede: site, site_ruim: site, site_bom: 0,
            bem_avaliada: movimento, poucas_avaliacoes: 0, mal_avaliada: 0, anuncia: [0, 1, 1, 2][usize::from(movimento.unsigned_abs())],
            recente: novidade, antiga: 0,
            celular: contato, fixo: contato, email: contato,
        }
    }
}

/// Pontos de um critério antes de a soma virar 100.
fn vale(nivel: i8, base: f64) -> f64 {
    base * match nivel {
        ..=-1 => -1.0,
        0 => 0.0,
        1 => 0.5,
        2 => 1.0,
        3.. => 2.0,
    }
}

/// O valor de cada critério, já na escala em que a melhor empresa possível tem 100.
struct Valores {
    sem_site: f64,
    so_rede: f64,
    site_ruim: f64,
    site_bom: f64,
    bem_avaliada: f64,
    poucas_avaliacoes: f64,
    mal_avaliada: f64,
    anuncia: f64,
    recente: f64,
    antiga: f64,
    celular: f64,
    fixo: f64,
    email: f64,
}

impl Pesos {
    fn valores(self) -> Valores {
        let mut v = Valores {
            sem_site: vale(self.sem_site, 50.0),
            so_rede: vale(self.so_rede, 45.0),
            site_ruim: vale(self.site_ruim, 50.0),
            site_bom: vale(self.site_bom, 50.0),
            bem_avaliada: vale(self.bem_avaliada, 15.0),
            poucas_avaliacoes: vale(self.poucas_avaliacoes, 15.0),
            mal_avaliada: vale(self.mal_avaliada, 15.0),
            anuncia: vale(self.anuncia, 9.0),
            recente: vale(self.recente, 10.0),
            antiga: vale(self.antiga, 10.0),
            celular: vale(self.celular, 25.0),
            fixo: vale(self.fixo, 12.5),
            email: vale(self.email, 7.5),
        };
        // Em cada grupo, uma empresa só pode ganhar por um critério.
        let maior = |g: &[f64]| g.iter().copied().fold(0.0, f64::max);
        let soma = maior(&[v.sem_site, v.so_rede, v.site_ruim, v.site_bom])
            + maior(&[v.bem_avaliada, v.poucas_avaliacoes, v.mal_avaliada])
            + maior(&[v.recente, v.antiga])
            + maior(&[v.celular, v.fixo, v.email]);
        // O anúncio é um a mais, que não diminui os outros: a nota para em 100.
        let soma = soma.max(v.anuncia);
        let escala = if soma > 0.0 { 100.0 / soma } else { 1.0 };
        for x in [
            &mut v.sem_site, &mut v.so_rede, &mut v.site_ruim, &mut v.site_bom, &mut v.bem_avaliada, &mut v.poucas_avaliacoes, &mut v.mal_avaliada,
            &mut v.anuncia, &mut v.recente, &mut v.antiga, &mut v.celular, &mut v.fixo, &mut v.email,
        ] {
            *x *= escala;
        }
        v
    }

    /// Quem aparece primeiro, em uma frase.
    pub fn quem_vem_primeiro(self) -> String {
        let v = self.valores();
        let criterios = [
            (v.sem_site, "sem site"),
            (v.so_rede, "só com rede social"),
            (v.site_ruim, "com um site com problema"),
            (v.site_bom, "com um site que funciona bem"),
            (v.bem_avaliada, "bem avaliadas no Google"),
            (v.poucas_avaliacoes, "com poucas avaliações no Google"),
            (v.mal_avaliada, "com nota baixa no Google"),
            (v.anuncia, "que já anunciam"),
            (v.recente, "abertas há pouco tempo"),
            (v.antiga, "há anos no mercado"),
            (v.celular, "com celular"),
            (v.fixo, "com telefone fixo"),
            (v.email, "com e-mail"),
        ];
        let maior = criterios.iter().map(|c| c.0).fold(0.0, f64::max);
        if maior <= 0.0 {
            return "Nenhum critério soma pontos agora, e todas ficam com nota zero.".into();
        }
        let quem: Vec<_> = criterios.iter().filter(|c| maior - c.0 < 0.01).map(|c| c.1).collect();
        match quem[..] {
            [ref inicio @ .., fim] if !inicio.is_empty() => format!("Primeiro vêm as empresas {} ou {fim}.", inicio.join(", ")),
            _ => format!("Primeiro vêm as empresas {}.", quem.join("")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Motivo {
    pub texto: String,
    /// `None`: não se sabe, e por isso não soma nem tira.
    pub pontos: Option<i32>,
}

#[derive(Debug, Default)]
pub struct Fatos<'a> {
    pub no_maps: bool,
    pub na_receita: bool,
    pub site: Option<&'a str>,
    pub rede: Option<&'a str>,
    pub analise: Option<&'a Analise>,
    pub nota_google: Option<f64>,
    pub avaliacoes: Option<i64>,
    pub abertura: Option<NaiveDate>,
    pub celular: bool,
    pub fixo: bool,
    pub email: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Nota {
    pub nota: u32,
    pub motivos: Vec<Motivo>,
    /// Quantos defeitos foram verificados no site.
    pub problemas: u32,
}

/// Cinco anos, em dias.
const ANTIGA: i64 = 1826;

pub fn calcular(f: &Fatos<'_>, pesos: Pesos, hoje: NaiveDate) -> Nota {
    let v = pesos.valores();
    let conta = |grupo: &[f64]| grupo.iter().any(|x| *x != 0.0);
    let conta_site = conta(&[v.sem_site, v.so_rede, v.site_ruim, v.site_bom]);
    let conta_google = conta(&[v.bem_avaliada, v.poucas_avaliacoes, v.mal_avaliada]);
    let conta_contato = conta(&[v.celular, v.fixo, v.email]);
    let mut motivos = vec![];
    // Assunto que a pessoa mandou não contar some da lista.
    let mut somar = |texto: String, pontos: f64, assunto_conta: bool| {
        if assunto_conta {
            motivos.push(Motivo { texto, pontos: Some(pontos.round() as i32) });
        }
    };
    let mut nao_sei = vec![];

    let mut problemas = 0;
    match (f.site, f.rede) {
        (Some(_), _) => match f.analise {
            Some(a) if a.situacao == Situacao::ForaDoAr => {
                problemas = 1;
                somar("O site do perfil não abre".into(), 0.9 * v.site_ruim, conta_site);
            }
            Some(a) if a.situacao == Situacao::Estacionado => {
                problemas = 1;
                somar("O endereço do site está parado, sem o site da empresa".into(), 0.9 * v.site_ruim, conta_site);
            }
            Some(a) if a.situacao == Situacao::NoAr => {
                let defeitos = [
                    (a.celular == Some(false), "Site não se adapta ao celular", 0.45),
                    (a.seguro == Some(false), if a.detalhe.is_some() { "Site com certificado de segurança inválido" } else { "Site abre sem conexão segura" }, 0.35),
                    (a.contato == Some(false), "Site sem WhatsApp, telefone ou formulário na página inicial", 0.3),
                    (a.lento == Some(true), "Site demorou para abrir", 0.2),
                ];
                let mut sobra = 0.8;
                for (_, texto, parte) in defeitos.iter().filter(|(tem, ..)| *tem) {
                    problemas += 1;
                    let quanto = f64::min(*parte, sobra);
                    sobra -= quanto;
                    somar((*texto).into(), quanto * v.site_ruim, conta_site);
                }
                if problemas == 0 {
                    somar("Tem site sem problema aparente".into(), v.site_bom, conta_site);
                } else if v.site_bom != 0.0 {
                    // Quanto menor o defeito, mais perto de um site bom.
                    somar("O site está no ar".into(), (0.2 + sobra) * v.site_bom, true);
                }
            }
            Some(_) => nao_sei.push("Não consegui verificar o site"),
            None => nao_sei.push("O site ainda não foi verificado"),
        },
        (None, Some(r)) if em_guia(r) => somar("Só tem página em guia ou aplicativo, sem site próprio".into(), v.so_rede, conta_site),
        (None, Some(_)) => somar("Só tem rede social, sem site próprio".into(), v.so_rede, conta_site),
        (None, None) if f.no_maps => somar("Sem site no perfil do Google".into(), v.sem_site, conta_site),
        (None, None) => nao_sei.push("Não sei se tem site: não apareceu no Google"),
    }

    match (f.nota_google, f.avaliacoes) {
        (Some(n), Some(q)) if q > 0 => {
            let pontos = match q {
                ..5 if v.poucas_avaliacoes != 0.0 => v.poucas_avaliacoes,
                5.. if n < 4.0 && v.mal_avaliada != 0.0 => v.mal_avaliada,
                50.. if n >= 4.0 => v.bem_avaliada,
                15.. if n >= 4.0 => 0.8 * v.bem_avaliada,
                5.. if n >= 4.0 => 0.5 * v.bem_avaliada,
                5.. => 0.3 * v.bem_avaliada.max(0.0),
                _ => 0.1 * v.bem_avaliada.max(0.0),
            };
            let vezes = if q == 1 { "avaliação" } else { "avaliações" };
            somar(format!("Nota {} no Google, com {q} {vezes}", format!("{n:.1}").replace('.', ",")), pontos, conta_google);
        }
        _ if f.no_maps => nao_sei.push("O Google não mostrou avaliações"),
        _ => {}
    }

    // Sinal de que investe em divulgação. Não prova que há anúncio no ar.
    if let Some(de) = f.analise.filter(|_| f.site.is_some()).and_then(|a| a.anuncios.as_deref()) {
        somar(format!("O site tem código de anúncios {de}"), v.anuncia, v.anuncia != 0.0);
    }

    match f.abertura {
        Some(d) => {
            let dias = (hoje - d).num_days();
            if dias <= 180 {
                somar(format!("Aberta em {}", d.format("%d/%m/%Y")), v.recente, v.recente != 0.0);
            } else if dias <= 730 {
                somar(format!("Aberta em {}", d.format("%d/%m/%Y")), 0.5 * v.recente, v.recente != 0.0);
            } else if dias >= ANTIGA {
                somar(format!("No mercado desde {}", d.year()), v.antiga, v.antiga != 0.0);
            }
        }
        None => nao_sei.push("Data de abertura desconhecida: não achei na Receita"),
    }

    if f.celular {
        somar("Tem celular, provável WhatsApp".into(), v.celular, conta_contato);
    } else if f.fixo {
        somar("Só tem telefone fixo".into(), v.fixo, conta_contato);
    } else if f.email {
        somar("Só tem e-mail".into(), v.email, conta_contato);
    } else {
        somar("Sem telefone nem e-mail".into(), 0.0, conta_contato);
    }

    motivos.sort_by_key(|m| std::cmp::Reverse(m.pontos));
    let nota = motivos.iter().filter_map(|m| m.pontos).sum::<i32>().clamp(0, 100) as u32;
    motivos.extend(nao_sei.into_iter().map(|t| Motivo { texto: t.into(), pontos: None }));
    Nota { nota, motivos, problemas }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::fontes::site::{fora_do_ar, nao_verificado};

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
    }

    fn nota(f: &Fatos<'_>) -> u32 {
        calcular(f, Pesos::default(), hoje()).nota
    }

    #[test]
    fn quem_mais_precisa_de_site_vem_primeiro() {
        let no_ar = Analise { situacao: Situacao::NoAr, seguro: Some(true), celular: Some(true), lento: Some(false), contato: Some(true), anuncios: None, detalhe: None, em: String::new() };
        let ruim = Analise { celular: Some(false), seguro: Some(false), contato: Some(false), lento: Some(true), ..no_ar.clone() };
        let fora = fora_do_ar("x");
        let base = || Fatos { no_maps: true, celular: true, nota_google: Some(4.8), avaliacoes: Some(60), ..Fatos::default() };
        let com = |analise| Fatos { site: Some("https://a.com"), analise: Some(analise), ..base() };
        let notas = [nota(&base()), nota(&Fatos { rede: Some("i"), ..base() }), nota(&com(&fora)), nota(&com(&ruim)), nota(&com(&no_ar))];
        assert_eq!(notas, [90, 85, 85, 81, 40]);
        let perfeita = Fatos { abertura: NaiveDate::from_ymd_opt(2026, 11, 1), ..base() };
        assert_eq!(nota(&perfeita), 100);
        assert_eq!(calcular(&com(&ruim), Pesos::default(), hoje()).problemas, 4);
        let parado = Analise { situacao: Situacao::Estacionado, ..no_ar.clone() };
        let anuncia = Analise { anuncios: Some("da Meta".into()), ..no_ar.clone() };
        assert_eq!([nota(&com(&parado)), nota(&com(&anuncia))], [85, 45]);
        assert_eq!(calcular(&com(&parado), Pesos::default(), hoje()).problemas, 1);
    }

    #[test]
    fn o_que_nao_se_sabe_nao_soma_nem_vira_afirmacao() {
        let n = calcular(&Fatos { na_receita: true, fixo: true, ..Fatos::default() }, Pesos::default(), hoje());
        assert_eq!(n.motivos[0], Motivo { texto: "Só tem telefone fixo".into(), pontos: Some(13) });
        assert!(n.motivos.iter().any(|m| m.pontos.is_none() && m.texto.starts_with("Não sei se tem site")));
        let talvez = nao_verificado("x");
        let n = calcular(&Fatos { site: Some("s"), analise: Some(&talvez), ..Fatos::default() }, Pesos::default(), hoje());
        assert_eq!((n.nota, n.problemas), (0, 0));
        assert!(n.motivos.contains(&Motivo { texto: "Não consegui verificar o site".into(), pontos: None }));
        let guia = calcular(&Fatos { no_maps: true, rede: Some("https://www.solutudo.com.br/empresas/x"), ..Fatos::default() }, Pesos::default(), hoje());
        assert_eq!(guia.motivos[0], Motivo { texto: "Só tem página em guia ou aplicativo, sem site próprio".into(), pontos: Some(45) });
    }

    #[test]
    fn quem_ja_tinha_ajustado_por_assunto_fica_com_as_mesmas_notas() {
        // As contas da 0.14.0: o máximo de cada assunto, repartido em 100.
        let antes = |site: i8, movimento: i8, novidade: i8, contato: i8, partes: [f64; 4]| -> i32 {
            let vezes = |n: i8| [0.0, 0.5, 1.0, 2.0][n as usize];
            let brutos = [50.0 * vezes(site), 15.0 * vezes(movimento), 10.0 * vezes(novidade), 25.0 * vezes(contato)];
            let soma: f64 = brutos.iter().sum();
            brutos.iter().zip(partes).map(|(b, p)| if soma > 0.0 { (p * (b * 100.0 / soma)).round() as i32 } else { 0 }).sum::<i32>().min(100)
        };
        let abertura = NaiveDate::from_ymd_opt(2026, 1, 10);
        let casos = [
            (Fatos { no_maps: true, celular: true, nota_google: Some(4.8), avaliacoes: Some(20), abertura, ..Fatos::default() }, [1.0, 0.8, 0.5, 1.0]),
            (Fatos { no_maps: true, rede: Some("i"), fixo: true, nota_google: Some(3.1), avaliacoes: Some(9), abertura: Some(hoje()), ..Fatos::default() }, [0.9, 0.3, 1.0, 0.5]),
            (Fatos { no_maps: true, email: true, nota_google: Some(5.0), avaliacoes: Some(2), ..Fatos::default() }, [1.0, 0.1, 0.0, 0.3]),
        ];
        for n in 0..256_i32 {
            let [site, movimento, novidade, contato] = [n & 3, n >> 2 & 3, n >> 4 & 3, n >> 6].map(|x| x as i8);
            let pesos = Pesos::from(PesosAntigos { site, movimento, novidade, contato });
            for (f, partes) in &casos {
                let (agora, era) = (calcular(f, pesos, hoje()).nota as i32, antes(site, movimento, novidade, contato, *partes));
                // Um ponto de diferença é só o arredondamento de uma conta feita em outra ordem.
                assert!((agora - era).abs() <= 1, "{site}{movimento}{novidade}{contato}: {agora} e {era}");
            }
        }
        assert_eq!(Pesos::from(PesosAntigos { site: 2, movimento: 2, novidade: 2, contato: 2 }), Pesos::default());
    }

    #[test]
    fn cada_modelo_poe_outra_empresa_na_frente() {
        let bom = Analise { situacao: Situacao::NoAr, seguro: Some(true), celular: Some(true), lento: Some(false), contato: Some(true), anuncios: Some("do Google".into()), detalhe: None, em: String::new() };
        let sem_site = Fatos { no_maps: true, celular: true, ..Fatos::default() };
        let anuncia = Fatos { no_maps: true, celular: true, site: Some("s"), analise: Some(&bom), abertura: Some(hoje()), ..Fatos::default() };
        let antiga = Fatos { no_maps: true, celular: true, nota_google: Some(4.7), avaliacoes: Some(300), abertura: NaiveDate::from_ymd_opt(2010, 1, 1), ..Fatos::default() };
        let primeira = |m: &Modelo| {
            let notas = [&sem_site, &anuncia, &antiga].map(|f| calcular(f, m.pesos, hoje()).nota);
            (0..3).max_by_key(|i| notas[*i]).unwrap()
        };
        assert_eq!(MODELOS.each_ref().map(primeira), [2, 1, 2, 2]);
        assert!(MODELOS.iter().all(|m| calcular(&antiga, m.pesos, hoje()).nota <= 100));
        assert_eq!(MODELOS[0].pesos.quem_vem_primeiro(), "Primeiro vêm as empresas sem site ou com um site com problema.");
    }

    #[test]
    fn tirar_pontos_desce_a_empresa_sem_passar_de_zero() {
        let p = Pesos { mal_avaliada: -1, sem_site: -1, so_rede: 0, ..Pesos::default() };
        let ruim = Fatos { no_maps: true, celular: true, nota_google: Some(2.5), avaliacoes: Some(40), ..Fatos::default() };
        let n = calcular(&ruim, p, hoje());
        assert!(n.motivos.iter().filter(|m| m.pontos.is_some_and(|x| x < 0)).count() == 2);
        assert_eq!(n.nota, 0);
        let nada = Pesos::from(PesosAntigos { site: 0, movimento: 0, novidade: 0, contato: 0 });
        assert_eq!(calcular(&ruim, nada, hoje()).nota, 0);
        assert!(nada.quem_vem_primeiro().starts_with("Nenhum critério"));
    }

    #[test]
    fn os_pesos_mudam_a_ordem_sem_passar_de_cem() {
        let nova = Fatos { na_receita: true, abertura: Some(hoje()), celular: true, ..Fatos::default() };
        let contador = Pesos::from(PesosAntigos { site: 0, movimento: 2, novidade: 3, contato: 2 });
        assert!(calcular(&nova, contador, hoje()).nota > nota(&nova));
        for n in [3, 0] {
            let p = Pesos::from(PesosAntigos { site: n, movimento: n, novidade: n, contato: n });
            assert!(calcular(&Fatos { no_maps: true, abertura: Some(hoje()), celular: true, nota_google: Some(5.0), avaliacoes: Some(99), ..Fatos::default() }, p, hoje()).nota <= 100);
        }
    }
}
