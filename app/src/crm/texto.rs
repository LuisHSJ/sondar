//! Limpeza e conferência do que a pessoa digita ou importa.

use anyhow::{Result, bail};

pub const UFS: [&str; 27] = [
    "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO", "MA", "MG", "MS", "MT", "PA", "PB", "PE", "PI", "PR", "RJ",
    "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
];

/// Sem espaços sobrando. `None` se não restar nada.
pub fn limpo(texto: &str) -> Option<String> {
    let t = texto.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

/// Minúsculo, sem acento e só com letras, números e espaços simples.
pub fn normalizar(texto: &str) -> String {
    let base: String = texto
        .to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    base.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 14 caracteres, sem pontuação. Aceita o formato com letras e confere os dois dígitos finais.
pub fn cnpj(texto: &str) -> Result<Option<String>> {
    let c: String = texto.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_uppercase();
    if c.is_empty() {
        return Ok(None);
    }
    let b = c.as_bytes();
    let formato = b.len() == 14 && b.is_ascii() && b[12..].iter().all(u8::is_ascii_digit);
    if !formato || b.iter().all(|x| *x == b[0]) || digito(&b[..12]) != b[12] || digito(&b[..13]) != b[13] {
        bail!("o CNPJ {} não é válido. Confira os números", texto.trim());
    }
    Ok(Some(c))
}

fn digito(base: &[u8]) -> u8 {
    let soma: u32 = base.iter().rev().zip((2..=9).cycle()).map(|(c, peso)| u32::from(c - b'0') * peso).sum();
    match soma % 11 {
        0 | 1 => b'0',
        resto => b'0' + (11 - resto) as u8,
    }
}

/// Só dígitos, com o código do país. Sem código, assume Brasil.
pub fn telefone(texto: &str) -> Result<Option<String>> {
    let digitos: String = texto.chars().filter(char::is_ascii_digit).collect();
    if digitos.is_empty() {
        if limpo(texto).is_some() {
            bail!("o telefone \"{}\" não tem números", texto.trim());
        }
        return Ok(None);
    }
    if texto.trim_start().starts_with('+') && !digitos.starts_with("55") {
        if !(8..=15).contains(&digitos.len()) {
            bail!("o telefone {} não é válido", texto.trim());
        }
        return Ok(Some(digitos));
    }
    let nacional = match digitos.trim_start_matches('0') {
        d if matches!(d.len(), 12 | 13) && d.starts_with("55") => &d[2..],
        d => d,
    };
    let b = nacional.as_bytes();
    let celular = b.len() == 11 && b[2] == b'9';
    let fixo = b.len() == 10 && (b'2'..=b'9').contains(&b[2]);
    if !(celular || fixo) || b[0] == b'0' || b[1] == b'0' {
        bail!("o telefone {} não é válido. Use o DDD e o número, como (62) 99999-1234", texto.trim());
    }
    Ok(Some(format!("55{nacional}")))
}

/// O mesmo celular escrito com e sem o nono dígito. Telefone fixo só tem uma forma: com um 9 na frente, seria o celular de outra pessoa.
pub fn formas(fone: &str) -> Vec<String> {
    let b = fone.as_bytes();
    let celular = |i: usize| (b'6'..=b'9').contains(&b[i]);
    let outra = match b.len() {
        _ if !fone.starts_with("55") || !b.iter().all(u8::is_ascii_digit) => None,
        13 if b[4] == b'9' && celular(5) => Some(format!("{}{}", &fone[..4], &fone[5..])),
        12 if celular(4) => Some(format!("{}9{}", &fone[..4], &fone[4..])),
        _ => None,
    };
    std::iter::once(fone.to_owned()).chain(outra).collect()
}

pub fn email(texto: &str) -> Result<Option<String>> {
    let Some(e) = limpo(texto).map(|e| e.to_lowercase()) else { return Ok(None) };
    let valido = e.split_once('@').is_some_and(|(nome, dominio)| {
        !nome.is_empty()
            && !dominio.contains('@')
            && dominio.contains('.')
            && !dominio.starts_with('.')
            && !dominio.ends_with('.')
    }) && !e.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"?&,;".contains(c));
    if !valido {
        bail!("o e-mail {e} não é válido");
    }
    Ok(Some(e))
}

/// Endereço da web completo. Só http e https, para nunca abrir outro tipo de coisa no computador.
pub fn site(texto: &str) -> Result<Option<String>> {
    let Some(s) = limpo(texto) else { return Ok(None) };
    let minusculo = s.to_lowercase();
    let completo = if minusculo.starts_with("http://") || minusculo.starts_with("https://") {
        s.clone()
    } else {
        format!("https://{s}")
    };
    let servidor = completo.split_once("://").map_or("", |(_, r)| r.split(['/', '?', '#']).next().unwrap_or(""));
    let ruim = |c: char| c.is_whitespace() || c.is_control() || "\"<>\\".contains(c);
    if !servidor.contains('.') || servidor.contains('@') || completo.contains(ruim) || (!completo.starts_with(&s) && servidor.contains(':')) {
        bail!("o site {s} não é um endereço válido");
    }
    Ok(Some(completo))
}

pub fn uf(texto: &str) -> Result<Option<String>> {
    let Some(u) = limpo(texto).map(|u| u.to_uppercase()) else { return Ok(None) };
    if !UFS.contains(&u.as_str()) {
        bail!("o estado {u} não existe. Use a sigla, como GO");
    }
    Ok(Some(u))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_iguais_ficam_iguais_sem_acento_e_pontuacao() {
        assert_eq!(normalizar("  PADARIA  São João - ME. "), "padaria sao joao me");
        assert_eq!(normalizar("Sa\u{303}o Joa\u{303}o"), "sao joao");
    }

    #[test]
    fn cnpj_aceita_numeros_e_letras_e_confere_os_digitos() {
        assert_eq!(cnpj("11.222.333/0001-81").unwrap().unwrap(), "11222333000181");
        assert_eq!(cnpj("12.ABC.345/01de-35").unwrap().unwrap(), "12ABC34501DE35");
        assert_eq!(cnpj("  ").unwrap(), None);
        for ruim in ["11.222.333/0001-82", "00000000000000", "123", "12ABC34501DE3X", "ÇÇÇÇÇÇÇÇÇÇÇÇ35"] {
            assert!(cnpj(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn telefone_sai_sempre_com_pais_e_ddd() {
        for t in ["(62) 99999-1234", "062 99999-1234", "+55 62 99999 1234", "5562999991234"] {
            assert_eq!(telefone(t).unwrap().unwrap(), "5562999991234", "{t}");
        }
        assert_eq!(telefone("62 3222-1234").unwrap().unwrap(), "556232221234");
        // DDD 55 é o de Santa Maria (RS), não o código do país.
        assert_eq!(telefone("(55) 99999-1234").unwrap().unwrap(), "5555999991234");
        assert_eq!(telefone("+351 912 345 678").unwrap().unwrap(), "351912345678");
        for ruim in ["99999-1234", "62 89999-12345", "ligar depois", "123"] {
            assert!(telefone(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn so_celular_tem_duas_formas() {
        assert_eq!(formas("5562999991234"), ["5562999991234", "556299991234"]);
        assert_eq!(formas("556299991234"), ["556299991234", "5562999991234"]);
        for uma in ["556232221234", "5562932221234", "351912345678", "ana@loja.com", "cnpj:55222333000181"] {
            assert_eq!(formas(uma), [uma]);
        }
    }

    #[test]
    fn site_so_aceita_endereco_da_web() {
        assert_eq!(site("padaria.com.br").unwrap().unwrap(), "https://padaria.com.br");
        assert_eq!(site("http://a.com/x?y=1").unwrap().unwrap(), "http://a.com/x?y=1");
        for ruim in ["file:///c:/windows", "javascript:alert(1)", "calc.exe:abc", "https://a b.com", "semponto", "https://x@y.com"] {
            assert!(site(ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn email_e_uf() {
        assert_eq!(email(" Ana@Loja.com.br ").unwrap().unwrap(), "ana@loja.com.br");
        for ruim in ["ana", "ana@loja", "a@b@c.com", "a b@c.com", "a@c.com?cc=x@y.com"] {
            assert!(email(ruim).is_err(), "{ruim}");
        }
        assert_eq!(uf("go").unwrap().unwrap(), "GO");
        assert!(uf("XX").is_err());
    }
}
