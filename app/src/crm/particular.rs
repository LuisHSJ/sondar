//! Tira telefones, CNPJs e e-mails dos textos que vão para a IA, também dos que o cliente escreveu.
//! Datas, horas, valores e prazos ficam: sem eles, a IA não entende a conversa.

use chrono::NaiveDate;
use serde_json::Value;

use super::texto;

pub const TELEFONE: &str = "[telefone]";
pub const EMAIL: &str = "[e-mail]";

/// Menos que isto não é um telefone.
const MENOR: usize = 8;

pub fn sem_contatos(t: &str) -> String {
    let visivel: String = t.chars().filter(|c| !invisivel(*c)).map(comum).collect();
    let l: Vec<char> = sem_emails(&visivel).chars().collect();
    let mut pronta = String::with_capacity(t.len());
    let mut i = 0;
    while i < l.len() {
        if let Some(fim) = cnpj(&l, i) {
            pronta.push_str(TELEFONE);
            i = fim;
            continue;
        }
        if !l[i].is_ascii_digit() && !matches!(l[i], '(' | '+') {
            pronta.push(l[i]);
            i += 1;
            continue;
        }
        // O parêntese e o "+" só fazem parte se um telefone começa logo depois.
        let Some(numero) = (i..l.len()).take_while(|j| *j == i || separa(l[*j]) || l[*j].is_ascii_digit()).find(|j| l[*j].is_ascii_digit()) else {
            pronta.push(l[i]);
            i += 1;
            continue;
        };
        let depois_do_cifrao = pronta.trim_end().ends_with('$');
        let legivel = legivel(&l, numero, depois_do_cifrao);
        let (fim, digitos) = corrida(&l, numero);
        if legivel.is_none() && digitos >= MENOR {
            pronta.push_str(TELEFONE);
            i = fim;
        } else {
            let ate = if numero > i { i + 1 } else { legivel.unwrap_or(fim) };
            pronta.extend(&l[i..ate]);
            i = ate;
        }
    }
    pronta
}

/// O mesmo, em tudo que está dentro de um JSON.
pub fn limpar(v: &mut Value) {
    match v {
        Value::String(s) => *s = sem_contatos(s),
        Value::Array(a) => a.iter_mut().for_each(limpar),
        Value::Object(o) => o.values_mut().for_each(limpar),
        _ => {}
    }
}

/// Marcas que o WhatsApp põe em volta dos telefones e que não aparecem na tela.
fn invisivel(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// Os números e o arroba largos, dos teclados de outras línguas.
fn comum(c: char) -> char {
    match c {
        '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
        '＠' => '@',
        '＋' => '+',
        _ => c,
    }
}

fn traco(c: char) -> bool {
    matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{2043}' | '\u{2212}' | '\u{fe58}' | '\u{fe63}' | '\u{ff0d}')
}

fn espaco(c: char) -> bool {
    c.is_whitespace() && c != '\n'
}

fn separa(c: char) -> bool {
    espaco(c) || traco(c) || "()+./_*~·•|".contains(c)
}

fn sem_emails(t: &str) -> String {
    let dominio = |p: &str| p.split('.').filter(|x| x.starts_with(char::is_alphanumeric)).count() > 1;
    let conhecido = |p: &str| p.trim_end_matches(|c: char| !c.is_alphanumeric()).rsplit('.').next().is_some_and(|f| ["com", "br", "net", "org"].contains(&f.to_lowercase().as_str()));
    let partes: Vec<(&str, &str)> = t.split_inclusive(char::is_whitespace).map(|p| { let n = p.trim_end().len(); (&p[..n], &p[n..]) }).collect();
    let mut saida: Vec<(&str, &str)> = vec![];
    let mut i = 0;
    while i < partes.len() {
        let (palavra, espaco) = partes[i];
        let seguinte = partes.get(i + 1).filter(|(p, _)| espaco != "\n" && dominio(p) && !p.contains('@'));
        let mut fica = (palavra, espaco);
        if let Some((_, depois)) = palavra.rsplit_once('@') {
            if dominio(depois) || depois.is_empty() && seguinte.is_some() {
                // "ana @ pao.com.br" e "ana @pao.com.br": o nome está na palavra anterior.
                let separado = palavra == "@" || palavra.starts_with('@') && conhecido(palavra);
                if separado && saida.last().is_some_and(|(p, e)| !p.is_empty() && *e != "\n") {
                    saida.pop();
                }
                fica = (EMAIL, espaco);
                if depois.is_empty() && let Some((_, e)) = seguinte {
                    fica.1 = e;
                    i += 1;
                }
            }
        }
        saida.push(fica);
        i += 1;
    }
    saida.into_iter().flat_map(|(p, e)| [p, e]).collect()
}

/// Quantos algarismos seguidos a partir daqui.
fn seguidos(l: &[char], i: usize) -> usize {
    l.get(i..).unwrap_or_default().iter().take_while(|c| c.is_ascii_digit()).count()
}

fn numero(l: &[char], i: usize, tamanho: usize) -> Option<u32> {
    (seguidos(l, i) == tamanho).then(|| l[i..i + tamanho].iter().filter_map(|c| c.to_digit(10)).fold(0, |n, d| n * 10 + d))
}

fn um_ou_dois(l: &[char], i: usize) -> Option<(u32, usize)> {
    [1, 2].into_iter().find_map(|t| Some((numero(l, i, t)?, i + t)))
}

/// Do começo ao último algarismo, com o que costuma separar os pedaços de um telefone. Outra data, hora ou prazo não entra.
fn corrida(l: &[char], i: usize) -> (usize, usize) {
    let (mut fim, mut digitos, mut j) = (i, 0, i);
    while j < l.len() && (l[j].is_ascii_digit() || separa(l[j])) {
        if l[j].is_ascii_digit() {
            let comeco = j > i && espaco(l[j - 1]);
            if comeco && (data(l, j).is_some() || hora(l, j).is_some() || digitos >= MENOR && (prazo(l, j) || valor_escrito(l, j).is_some())) {
                break;
            }
            digitos += 1;
            fim = j + 1;
        }
        j += 1;
    }
    (fim, digitos)
}

/// Onde termina o que não é contato: uma data, uma hora ou um valor.
fn legivel(l: &[char], i: usize, depois_do_cifrao: bool) -> Option<usize> {
    if depois_do_cifrao && let Some(fim) = valor(l, i) {
        return Some(fim);
    }
    data(l, i).or_else(|| hora(l, i)).or_else(|| valor_escrito(l, i)).or_else(|| {
        // Estes também podem ser o começo de um telefone: só valem se o que sobra ainda é um telefone inteiro.
        let fim = dia_e_mes(l, i).or_else(|| decimal(l, i)).or_else(|| milhar(l, i)).or_else(|| ano(l, i))?;
        let resto = l[fim..].iter().position(char::is_ascii_digit).map_or(0, |j| if l[fim..fim + j].iter().all(|c| separa(*c)) { corrida(l, fim + j).1 } else { 0 });
        (corrida(l, i).1 < MENOR || resto >= MENOR).then_some(fim)
    })
}

fn sem_numero(l: &[char], i: usize) -> bool {
    !l.get(i).is_some_and(char::is_ascii_digit)
}

fn data(l: &[char], i: usize) -> Option<usize> {
    let existe = |a: u32, m: u32, d: u32| NaiveDate::from_ymd_opt(a as i32, m, d).is_some_and(|_| (1900..2200).contains(&a));
    if let Some(a) = numero(l, i, 4) {
        let certa = l.get(i + 4) == Some(&'-') && l.get(i + 7) == Some(&'-') && existe(a, numero(l, i + 5, 2)?, numero(l, i + 8, 2)?);
        return certa.then_some(i + 10);
    }
    let (d, j) = um_ou_dois(l, i)?;
    let entre = *l.get(j).filter(|c| "/-.".contains(**c))?;
    let (m, j) = um_ou_dois(l, j + 1)?;
    if l.get(j) != Some(&entre) {
        return None;
    }
    let curta = || numero(l, j + 1, 2).filter(|_| entre == '/').map(|a| (2000 + a, j + 3));
    let (a, fim) = numero(l, j + 1, 4).map(|a| (a, j + 5)).or_else(curta)?;
    existe(a, m, d).then_some(fim)
}

fn hora(l: &[char], i: usize) -> Option<usize> {
    let (_, j) = um_ou_dois(l, i).filter(|(h, _)| *h < 24)?;
    let minutos = |j: usize| numero(l, j, 2).filter(|m| *m < 60).map(|_| j + 2);
    match l.get(j)? {
        ':' => {
            let fim = minutos(j + 1)?;
            let Some(fim) = (l.get(fim) == Some(&':')).then(|| minutos(fim + 1)).flatten() else { return Some(fim) };
            let fracao = if l.get(fim) == Some(&'.') { seguidos(l, fim + 1) } else { 0 };
            Some(if fracao > 0 { fim + 1 + fracao } else { fim })
        }
        'h' | 'H' => Some(minutos(j + 1).unwrap_or(j + 1)).filter(|f| sem_numero(l, *f)),
        _ => None,
    }
}

fn centavos(l: &[char], i: usize) -> Option<usize> {
    let casas = l.get(i).filter(|c| ",.".contains(**c)).map(|_| seguidos(l, i + 1))?;
    (1..=2).contains(&casas).then_some(i + 1 + casas)
}

/// "1.500", "1500,50". Comprido demais ou com traço no meio, é um telefone.
fn valor(l: &[char], i: usize) -> Option<usize> {
    let inteiro = seguidos(l, i);
    let (mut fim, mut digitos) = (i + inteiro, inteiro);
    while inteiro <= 3 && l.get(fim) == Some(&'.') && seguidos(l, fim + 1) == 3 {
        fim += 4;
        digitos += 3;
    }
    if let Some(fim) = centavos(l, fim) {
        return (digitos < 10).then_some(fim);
    }
    let segue = if digitos == inteiro && l.get(fim).is_some_and(|c| traco(*c)) { seguidos(l, fim + 1) } else { 0 };
    (digitos > 0 && digitos < 10 && !(segue > 0 && digitos + segue > MENOR)).then_some(fim)
}

/// A palavra logo depois, sem acento.
fn palavra(l: &[char], i: usize) -> String {
    let p: String = l[i..].iter().skip_while(|c| espaco(**c)).take_while(|c| c.is_alphabetic() || **c == '%').collect();
    if p.starts_with('%') { "%".into() } else { texto::normalizar(&p) }
}

fn valor_escrito(l: &[char], i: usize) -> Option<usize> {
    valor(l, i).filter(|f| ["reais", "real", "mil", "milhao", "milhoes"].contains(&palavra(l, *f).as_str()))
}

fn prazo(l: &[char], i: usize) -> bool {
    let n = seguidos(l, i);
    n <= 3 && ["dia", "dias", "semana", "semanas", "mes", "meses", "hora", "horas", "ano", "anos", "minutos", "x", "vezes", "parcelas", "%"].contains(&palavra(l, i + n).as_str())
}

fn dia_e_mes(l: &[char], i: usize) -> Option<usize> {
    let (d, j) = um_ou_dois(l, i)?;
    let (m, fim) = um_ou_dois(l, j + usize::from(l.get(j) == Some(&'/')))?;
    (l.get(j) == Some(&'/') && (1..=31).contains(&d) && (1..=12).contains(&m) && l.get(fim) != Some(&'/')).then_some(fim)
}

fn decimal(l: &[char], i: usize) -> Option<usize> {
    let fim = i + seguidos(l, i);
    (l.get(fim) == Some(&',')).then(|| centavos(l, fim)).flatten()
}

fn milhar(l: &[char], i: usize) -> Option<usize> {
    let n = seguidos(l, i);
    let fim = i + n + 4;
    if n > 3 || l.get(i + n) != Some(&'.') || seguidos(l, i + n + 1) != 3 {
        return None;
    }
    let colado = l.get(fim).is_some_and(|c| (traco(*c) || "./".contains(*c)) && !sem_numero(l, fim + 1));
    (!colado).then(|| (l.get(fim) == Some(&',')).then(|| centavos(l, fim)).flatten().unwrap_or(fim))
}

fn ano(l: &[char], i: usize) -> Option<usize> {
    numero(l, i, 4).filter(|a| (1900..2100).contains(a) && l.get(i + 4).is_some_and(|c| espaco(*c))).map(|_| i + 4)
}

/// O CNPJ, também o novo, que tem letras. Com números, espaços e traços no lugar de sempre.
fn cnpj(l: &[char], i: usize) -> Option<usize> {
    let colado = l[..i].iter().rev().take_while(|c| c.is_alphanumeric()).count();
    let depois_do_nome = colado >= 4 && l[i - 4..i].iter().collect::<String>().eq_ignore_ascii_case("cnpj");
    if colado > 0 && !depois_do_nome {
        return None;
    }
    let (mut j, mut escrito, mut pontuado) = (i, String::new(), true);
    for (vez, tamanho) in [2, 3, 3, 4, 2].into_iter().enumerate() {
        if vez > 0 {
            let espacos = |j: usize| j + l[j..].iter().take_while(|c| espaco(**c)).count();
            j = espacos(j);
            let sinal = l.get(j).is_some_and(|c| traco(*c) || "./".contains(*c));
            pontuado &= sinal;
            j = espacos(j + usize::from(sinal));
        }
        let parte = l.get(j..j + tamanho).filter(|p| p.iter().all(char::is_ascii_alphanumeric))?;
        escrito.extend(parte);
        j += tamanho;
    }
    if l.get(j).is_some_and(|c| c.is_alphanumeric()) || !escrito.ends_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    (pontuado || texto::cnpj(&escrito).is_ok()).then_some(j)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn telefones_emails_e_cnpj_somem_e_datas_e_valores_ficam() {
        for (de, para) in [
            ("Me liga no (62) 99999-1234, por favor", "Me liga no [telefone], por favor"),
            ("+55 62 9999 1234", "[telefone]"),
            ("wa.me/5562999991234?x", "wa.me/[telefone]?x"),
            ("CNPJ 11.222.333/0001-81.", "CNPJ [telefone]."),
            ("manda em ana@pao.com.br hoje", "manda em [e-mail] hoje"),
            ("2026-12-23T15:00:00Z", "2026-12-23T15:00:00Z"),
            ("dia 23/12/2026 às 10:00", "dia 23/12/2026 às 10:00"),
            ("R$ 12.500.000 em 10 dias", "R$ 12.500.000 em 10 dias"),
            ("Loja @paobom (nova)", "Loja @paobom (nova)"),
        ] {
            assert_eq!(sem_contatos(de), para);
        }
    }

    #[test]
    fn o_telefone_some_mesmo_perto_de_data_hora_valor_ou_prazo() {
        for (de, para) in [
            ("Ligar 23/12/2026 (62) 99999-1234", "Ligar 23/12/2026 [telefone]"),
            ("Retorno 2026-12-23 62 99999-1234", "Retorno 2026-12-23 [telefone]"),
            ("Fecho por R$ 1.500 (62) 99999-1234 me chama", "Fecho por R$ 1.500 [telefone] me chama"),
            ("R$ 1.500,00 (62) 99999-1234", "R$ 1.500,00 [telefone]"),
            ("R$ 1500 62 99999-1234", "R$ 1500 [telefone]"),
            ("R$ 99999-1234", "R$ [telefone]"),
            ("R$ 62999991234", "R$ [telefone]"),
            ("1.500 (62) 99999-1234", "1.500 [telefone]"),
            ("dia 23/12 62 99999-1234", "dia 23/12 [telefone]"),
            ("(23/12/26) 62 99999-1234", "(23/12/26) [telefone]"),
            ("às 10:30 62 99999-1234", "às 10:30 [telefone]"),
            ("às 10h30 62 99999-1234", "às 10h30 [telefone]"),
            ("nota 4,9 62 99999-1234", "nota 4,9 [telefone]"),
            ("em 2026 62 99999-1234", "em 2026 [telefone]"),
            ("62 99999-1234 23/12/2026 às 10:00", "[telefone] 23/12/2026 às 10:00"),
            ("62 99999-1234 10:30", "[telefone] 10:30"),
            ("62 99999-1234 10 dias", "[telefone] 10 dias"),
            ("62 99999-1234 1.500 reais", "[telefone] 1.500 reais"),
        ] {
            assert_eq!(sem_contatos(de), para);
        }
    }

    #[test]
    fn traco_espaco_ou_marca_diferente_nao_esconde_o_contato_do_filtro() {
        for de in [
            "(62) 99999\u{2013}1234", "(62) 99999\u{2011}1234", "62\u{2009}99999\u{2212}1234", "62\u{a0}99999\u{a0}1234", "62_99999_1234", "62.99999.1234", "6 2 9 9 9 9 9 1 2 3 4",
            "\u{202a}+55 62 99999\u{2060}1234\u{202c}", "６２ ９９９９９-１２３４", "*62* 99999-1234", "62.999 991 234", "62.999.991.234",
            "12.ABC.345/01DE-35", "12ABC34501DE35", "12abc345/01de-35", "12 ABC 345 01DE 35", "12.ABC.345\u{2013}01DE\u{2013}35", "11222333000181", "11 222 333 0001 81",
        ] {
            assert_eq!(sem_contatos(&format!("Zap {de} ok")).replace(['*'], ""), "Zap [telefone] ok", "{de}");
        }
        assert_eq!(sem_contatos("CNPJ12ABC34501DE35"), "CNPJ[telefone]");
        for de in ["ana @ pao.com.br", "ana @pao.com.br", "ana@ pao.com.br", "ana@pao.com.br", "ana＠pao.com.br"] {
            assert_eq!(sem_contatos(&format!("Manda em {de} hoje")), "Manda em [e-mail] hoje", "{de}");
        }
    }

    #[test]
    fn o_resto_continua_igual() {
        for t in [
            "12.500.000 reais", "De 1.500 a 2.000 em 3x de R$ 500", "R$ 1.500-2.000", "R$ 1500-2000", "R$ 1500.50", "de 09:00 até 18:00", "2026-12-23T15:00:00.123Z", "3, 4 e 5 dias", "10-15 dias",
            "(10) itens (dez)", "+ 2", "Rua 12, 345", "", "1\n2\n3\n4\n5\n6\n7\n8\n9", "10% e 24h", "de sao uma loja 10", "Meu @ é legal", "Transformação digital",
            "20 empresas em 23/12/2026 10:30 (confirmado)",
        ] {
            assert_eq!(sem_contatos(t), t);
        }
    }
}
