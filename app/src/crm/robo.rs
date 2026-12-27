//! Lê o menu de um robô de atendimento: as opções, e qual parece levar a uma pessoa. Quem escolhe e envia é a pessoa.

use serde::Serialize;

use super::texto::normalizar;

/// Marca um botão ou item de lista do WhatsApp no texto do histórico. Ninguém digita isto.
pub const BOTAO: &str = "▸ ";
/// Para o robô que conversa em vez de dar opções.
const PEDIDO: &str = "Oi! Posso falar com a pessoa responsável, por favor?";
const VERBOS: [&str; 6] = ["digite", "tecle", "aperte", "pressione", "disque", "digitar"];
const NO_MENU: [&str; 13] = ["opcao", "opcoes", "escolha", "selecione", "digite", "tecle", "setor", "departamento", "assunto", "menu", "atendente", "numero correspondente", "bem vind"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opcao {
    pub nome: String,
    /// O que mandar para escolher esta: o número, ou o texto do botão.
    pub enviar: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Robo {
    pub opcoes: Vec<Opcao>,
    /// Qual das opções parece levar a uma pessoa.
    pub sugerida: Option<usize>,
    /// O que já vem escrito para a pessoa conferir.
    pub texto: String,
    /// São botões do WhatsApp: escrever o nome pode não bastar.
    pub botoes: bool,
}

/// O que o robô espera de quem escreveu. `None`: ele só avisou algo, como o horário, e não há o que escolher.
pub fn ler(texto: &str) -> Option<Robo> {
    let botoes = com_botoes(texto);
    let opcoes = opcoes(texto);
    if opcoes.is_empty() {
        let conversa = diz_que_e_ia(texto) || se_apresenta(texto);
        return (conversa || pede_algo(texto)).then(|| Robo { opcoes, sugerida: None, texto: if conversa { PEDIDO.into() } else { String::new() }, botoes });
    }
    let sugerida = leva_a_gente(&opcoes);
    let texto = sugerida.map(|i| opcoes[i].enviar.clone()).unwrap_or_default();
    Some(Robo { opcoes, sugerida, texto, botoes })
}

pub fn com_botoes(texto: &str) -> bool {
    texto.lines().any(|l| l.starts_with(BOTAO))
}

/// Um menu sem dúvida nenhuma, ou uma lista numerada que só faz sentido num menu. `esperado`: chegou logo, ou é a volta de um robô.
pub fn e_menu(texto: &str, esperado: bool) -> bool {
    if com_botoes(texto) || !por_verbo(texto).is_empty() {
        return true;
    }
    let t = normalizar(texto);
    por_linha(texto).len() >= 2 && (esperado || NO_MENU.iter().any(|p| t.contains(p)))
}

/// "Sou a Bia, a inteligência artificial da loja".
pub fn diz_que_e_ia(texto: &str) -> bool {
    texto.split_inclusive(['.', '!', '?', '\n']).any(|f| {
        let n = format!(" {} ", normalizar(f));
        n.contains(" sou ") && [" inteligencia artificial ", " robo ", " bot ", " chatbot ", " assistente virtual ", " atendente virtual ", " assistente digital ", " ia da ", " ia do "].iter().any(|p| n.contains(p))
            && !n.contains(" nao sou ")
    })
}

/// "Sou a Lia, assistente da clínica. Como posso ajudar?" Uma pessoa também escreve assim: sozinho, isto não basta.
pub fn se_apresenta(texto: &str) -> bool {
    let n = format!(" {} ", normalizar(texto));
    n.contains(" sou ") && n.contains(" assistente ") && n.contains(" ajudar ")
}

fn pede_algo(texto: &str) -> bool {
    let t = normalizar(texto);
    ["opcao invalida", "opcao desejada", "opcao valida", "numero da opcao", "digite o numero", "digite uma das opcoes", "escolha uma das opcoes", "escolha uma opcao", "selecione uma",
        "para iniciar o atendimento", "para iniciar seu atendimento", "para iniciarmos", "nao entendi sua resposta"].iter().any(|p| t.contains(p))
}

fn opcoes(texto: &str) -> Vec<Opcao> {
    let botoes: Vec<Opcao> = texto.lines().filter_map(|l| l.strip_prefix(BOTAO)).map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).map(|n| Opcao { enviar: n.clone(), nome: n }).collect();
    if !botoes.is_empty() {
        return botoes;
    }
    let linhas = por_linha(texto);
    if linhas.len() >= 2 { linhas } else { por_verbo(texto) }
}

/// "1 - Vendas", "[1] Vendas", "*1.* Vendas", "1️⃣ Vendas". Só vale a lista que começa em 0 ou 1 e não repete número.
fn por_linha(texto: &str) -> Vec<Opcao> {
    let mut lista: Vec<Opcao> = vec![];
    for linha in texto.lines() {
        let l = linha.trim_start_matches(|c: char| c.is_whitespace() || "*_~[(•➡👉-–".contains(c));
        let digitos: String = l.chars().take_while(char::is_ascii_digit).collect();
        if digitos.is_empty() || digitos.len() > 2 {
            continue;
        }
        let resto = &l[digitos.len()..];
        let nome = resto.trim_start_matches(|c: char| c.is_whitespace() || "*_~])}-–—.:=>➡→|\u{fe0f}\u{20e3}".contains(c));
        // "2 unidades" não é uma opção: precisa de algo entre o número e o nome.
        let separado = resto[..resto.len() - nome.len()].chars().any(|c| !c.is_whitespace());
        let nome = nome.trim_end_matches(|c: char| c.is_whitespace() || "*_~;.".contains(c));
        if separado && nome.starts_with(|c: char| !c.is_ascii_digit()) && nome.chars().any(char::is_alphabetic) && nome.chars().count() <= 60 && !nome.contains('?')
            && !lista.iter().any(|o| o.enviar == digitos) {
            lista.push(Opcao { nome: nome.to_owned(), enviar: digitos });
        }
    }
    if lista.iter().any(|o| matches!(o.enviar.as_str(), "0" | "1" | "00" | "01")) { lista } else { vec![] }
}

/// "Digite 1 para agendar" e "Para vendas, tecle 1".
fn por_verbo(texto: &str) -> Vec<Opcao> {
    let palavras: Vec<(&str, String)> = texto.split_whitespace().map(|p| (p.trim_matches(|c: char| !c.is_alphanumeric()), normalizar(p))).filter(|(_, n)| !n.is_empty()).collect();
    let e_verbo = |i: usize| palavras.get(i).is_some_and(|(_, n)| VERBOS.contains(&n.as_str()));
    let numero = |i: usize| palavras.get(i).map(|(_, n)| n.as_str()).filter(|n| n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()));
    let para = |i: usize| palavras.get(i).is_some_and(|(_, n)| n == "para" || n == "p");
    let nome = |de: usize, ate: usize| {
        let mut ate = ate.min(palavras.len());
        while ate > de && ["ou", "e", "para"].contains(&palavras[ate - 1].1.as_str()) {
            ate -= 1;
        }
        palavras[de..ate].iter().map(|p| p.0).collect::<Vec<_>>().join(" ")
    };
    let mut lista: Vec<Opcao> = vec![];
    let por = |enviar: &str, nome: String, lista: &mut Vec<Opcao>| {
        if !lista.iter().any(|o| o.enviar == enviar) {
            lista.push(Opcao { nome: if nome.is_empty() { enviar.to_owned() } else { nome }, enviar: enviar.to_owned() });
        }
    };
    let Some(primeiro) = (0..palavras.len()).find(|i| e_verbo(*i) && numero(i + 1).is_some()) else { return lista };
    let antes = |i: usize| (i.saturating_sub(7)..i).rev().take_while(|j| numero(*j).is_none()).find(|j| para(*j));
    if antes(primeiro).is_some() && !para(primeiro + 2) || antes(primeiro).is_some() && (primeiro + 2..palavras.len()).any(|i| e_verbo(i) && antes(i).is_some()) {
        for i in (primeiro..palavras.len()).filter(|i| e_verbo(*i)) {
            if let Some(n) = numero(i + 1) {
                por(n, antes(i).map(|p| nome(p + 1, i)).unwrap_or_default(), &mut lista);
            }
        }
        return lista;
    }
    // Depois do primeiro verbo, "2 para suporte" também é uma opção.
    for i in primeiro + 1..palavras.len() {
        let Some(n) = numero(i) else { continue };
        if !e_verbo(i - 1) && !para(i + 1) {
            continue;
        }
        let de = i + 1 + usize::from(para(i + 1));
        let fim = (de..palavras.len()).take(7).find(|j| e_verbo(*j) || numero(*j).is_some()).unwrap_or(de + 7);
        por(n, if para(i + 1) { nome(de, fim) } else { String::new() }, &mut lista);
    }
    lista
}

/// Da mais certa para a menos. "Vendas" fica de fora: ali atendem quem quer comprar.
const GENTE: [&[&str]; 5] = [
    &[" atendente", " humano", " humana", " consultor", " uma pessoa", " alguem "],
    &[" fornecedor", " parceria", " parceiro"],
    &[" recepcao", " secretaria", " administrativo", " administracao", " gerencia", " gerente"],
    &[" outros ", " outras ", " outro assunto"],
    &[" falar com ", " falar conosco", " atendimento "],
];

fn leva_a_gente(opcoes: &[Opcao]) -> Option<usize> {
    let nomes: Vec<String> = opcoes.iter().map(|o| format!(" {} ", normalizar(&o.nome))).collect();
    GENTE.iter().find_map(|frases| nomes.iter().position(|n| frases.iter().any(|f| n.contains(f))))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lido(texto: &str) -> (Vec<(String, String)>, String) {
        let r = ler(texto).unwrap_or_else(|| panic!("não leu: {texto}"));
        (r.opcoes.into_iter().map(|o| (o.enviar, o.nome)).collect(), r.texto)
    }
    fn pares(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()
    }

    #[test]
    fn le_as_opcoes_e_acha_a_que_leva_a_uma_pessoa() {
        let menu = [("1", "Agendamento"), ("2", "Financeiro"), ("3", "Falar com atendente")];
        for t in ["Olá! Escolha o setor:\n1 - Agendamento\n2 - Financeiro\n3 - Falar com atendente", "1️⃣ Agendamento\n2️⃣ Financeiro\n3️⃣ Falar com atendente",
            "*1.* Agendamento\n*2.* Financeiro\n*3.* Falar com atendente", "[1] Agendamento\r\n[2] Financeiro\r\n[3] Falar com atendente", "*[1]* - Agendamento;\n*[2]* - Financeiro;\n*[3]* - Falar com atendente."] {
            assert_eq!(lido(t), (pares(&menu), "3".into()), "{t}");
        }
        assert_eq!(lido("Para falar com vendas, tecle 1. Para suporte, tecle 2."), (pares(&[("1", "falar com vendas"), ("2", "suporte")]), "1".into()));
        assert_eq!(lido("Digite 1 para agendar, 2 para orçamento ou 3 para falar com um atendente"), (pares(&[("1", "agendar"), ("2", "orçamento"), ("3", "falar com um atendente")]), "3".into()));
        assert_eq!(lido("Oi! Digite 1 para agendar"), (pares(&[("1", "agendar")]), String::new()));
        assert_eq!(lido("Como prefere seguir?\n▸ Quero comprar\n▸ Outros assuntos"), (pares(&[("Quero comprar", "Quero comprar"), ("Outros assuntos", "Outros assuntos")]), "Outros assuntos".into()));
        assert!(ler("Como prefere?\n▸ Comprar").unwrap().botoes);
        assert_eq!(lido("1 - Vendas\n2 - Trabalhe conosco").1, "", "nenhuma leva com certeza");
        assert_eq!(lido("Olá! Sou a Bia, a inteligência artificial da Loja X. O que você procura?"), (vec![], PEDIDO.into()));
        assert_eq!(lido("Opção inválida. Tente novamente."), (vec![], String::new()));
    }

    #[test]
    fn o_que_nao_pede_nada_nao_vira_menu() {
        for t in ["Agradecemos seu contato. Em breve retornaremos.", "Aguarde, em instantes um atendente falará com você.", "Atendemos das 8h às 18h", "Quanto custa?", "Meu telefone é 62 90000-0000",
            "Você é um robô?", "Não sou robô não, pode falar"] {
            assert_eq!(ler(t), None, "{t}");
        }
    }

    #[test]
    fn lista_escrita_por_gente_nao_e_menu() {
        for t in ["1) Quanto custa?\n2) Qual o prazo?", "Preciso de:\n2 unidades\n3 fotos", "Dia 10.12 às 10:00\n11:30 também dá", "1 - logotipo\n2 - site"] {
            assert!(!e_menu(t, false), "{t}");
        }
        assert!(e_menu("1 - Site\n2 - Aplicativo", true));
    }
}
