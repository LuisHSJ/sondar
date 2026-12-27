//! Reconhece a resposta automática de um WhatsApp comercial, por regras. Na dúvida, é resposta de gente.

use chrono::Duration;

use super::{robo, texto::normalizar};

/// Bastam sozinhas.
const CERTAS: [&str; 35] = [
    "mensagem automatica", "resposta automatica", "atendimento automatico", "assistente virtual", "atendente virtual", "fora do horario", "fora do nosso horario",
    "digite 1", "digite o numero", "digite uma das opcoes", "escolha uma das opcoes", "escolha uma opcao", "selecione uma opcao", "selecione uma das", "opcao invalida",
    "opcao desejada", "numero da opcao", "opcao valida", "nao entendi sua resposta", "para iniciar o atendimento", "para iniciar seu atendimento", "por inatividade", "atendimento foi encerrado",
    "atendimento encerrado", "menu principal", "voltar ao menu", "atendente falara com", "atendente ira", "atendente vai te", "um de nossos atendentes", "transferindo", "posicao na fila",
    "na fila de atendimento", "numero de protocolo", "seu protocolo",
];
/// Precisam de outra junto, ou de ter chegado logo depois do envio.
const PROVAVEIS: [&str; 26] = [
    "horario de atendimento", "horario de funcionamento", "nosso horario", "atendemos de segunda", "atendimento de segunda", "agradece seu contato",
    "agradece o seu contato", "agradecemos seu contato", "agradecemos o seu contato", "agradecemos o contato", "obrigado por entrar em contato",
    "obrigada por entrar em contato", "obrigado pelo contato", "seja bem vindo", "seja muito bem vindo", "bem vindo a", "em breve retornaremos",
    "retornaremos", "em breve responderemos", "em breve um de nossos", "responderemos assim que", "como podemos ajudar", "nao podemos responder no momento",
    "deixe sua mensagem", "em instantes", "estamos te transferindo",
];
const LOGO: Duration = Duration::seconds(90);

/// `depois`: quanto tempo depois do último envio ela chegou, quando se sabe. `robo`: ela responde a algo que a pessoa mandou para um robô.
/// Aí a rapidez não diz mais nada, porque pode ser o atendente assumindo.
pub fn reconhecer(texto: &str, depois: Option<Duration>, robo: bool) -> bool {
    let logo = !robo && depois.is_some_and(|d| d >= Duration::zero() && d <= LOGO);
    // Antes de tudo: um menu pode ter "digite SAIR para sair da lista".
    if robo::e_menu(texto, logo || robo) {
        return true;
    }
    // "Pare de mandar mensagem automática" é gente, e é o pedido mais importante de todos.
    if pediu_parar(texto) {
        return false;
    }
    let t = normalizar(texto);
    // "Isso é mensagem automática?" é gente desconfiada, e precisa de resposta.
    let desconfia = texto.split_inclusive(['.', '!', '?', '\n']).any(|f| {
        let n = normalizar(f);
        // "Sou a Bia, assistente virtual. Como posso ajudar?" não é pergunta sobre isso.
        f.ends_with('?') && !n.contains("sou ") && ["automatic", "virtual", "inteligencia artificial", "robo"].iter().any(|p| n.contains(p))
    });
    if desconfia {
        return false;
    }
    if CERTAS.iter().any(|f| t.contains(f)) || robo::diz_que_e_ia(texto) || logo && robo::se_apresenta(texto) {
        return true;
    }
    let sinais = PROVAVEIS.iter().filter(|f| t.contains(**f)).count();
    // Quem pergunta o preço está conversando.
    let conversa = ["quanto custa", "qual o valor", "qual valor", "qual o preco", "me manda", "pode mandar", "tenho interesse"].iter().any(|f| t.contains(f));
    sinais > 0 && !conversa && (sinais > 1 || logo)
}

/// Parece um pedido para não receber mais mensagens. Só muda o que o app oferece: quem decide é a pessoa.
pub fn pediu_parar(texto: &str) -> bool {
    const PEDIDOS: [&str; 30] = [
        "para de mandar", "pare de mandar", "parar de mandar", "para de enviar", "pare de enviar", "parar de enviar", "parar de receber mensage", "parem de", "nao mande mais", "nao manda mais", "nao me mande",
        "nao me manda", "nao envie mais", "nao me envie", "nao quero receber", "nao quero mais receber", "nao me chame mais", "me tira da lista", "me tire da",
        "sair da lista", "me remova", "vou denunciar",
        "me descadastr", "quero me descadastrar", "apague meus dados", "apaga meus dados", "apaguem meus dados", "exclua meus dados", "apagar meus dados", "nao me mandem",
    ];
    /// Só quando a mensagem é isto e mais nada: no meio de uma frase, querem dizer outra coisa.
    const SOZINHAS: [&str; 14] = [
        "sair", "quero sair", "pare", "parar", "parem", "pare por favor", "para por favor", "stop", "descadastrar", "descadastre", "descadastro", "remover", "cancelar envio", "cancelar mensagens",
    ];
    let t = normalizar(texto);
    SOZINHAS.contains(&t.as_str()) || PEDIDOS.iter().any(|p| t.contains(p))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn percebe_quem_quer_parar() {
        for t in ["Para de mandar mensagem", "Não me mande mais isso!", "me tira da lista por favor", "SAIR", "Pare!", "stop", "Descadastrar", "Por favor, apague meus dados",
            "Pare de mandar mensagem automática", "Gostaria de parar de receber mensagens"] {
            assert!(pediu_parar(t), "{t}");
        }
        for t in ["Não tenho interesse, obrigado", "Pode mandar sim", "não manda o preço por aqui, me liga", "Para quando fica pronto?", "Vou sair agora, falo depois", "Pode parar aqui na loja", "Para"] {
            assert!(!pediu_parar(t), "{t}");
        }
    }

    #[test]
    fn separa_a_maquina_da_pessoa() {
        let logo = Some(Duration::seconds(3));
        for t in [
            "Esta é uma mensagem automática.",
            "Olá! Agradecemos seu contato. Em breve retornaremos.",
            "Nosso horário de atendimento é de segunda a sexta, das 8h às 18h",
            "Oi! Digite 1 para agendar",
        ] {
            assert!(reconhecer(t, None, false), "{t}");
        }
        assert!(reconhecer("Olá, seja bem-vindo!", logo, false) && !reconhecer("Olá, seja bem-vindo!", None, false));
        assert!(!reconhecer("Olá, seja bem-vindo!", Some(Duration::minutes(10)), false));
        for t in [
            "Olá! Bem-vindo à Clínica Sol 😊\n\nEscolha o setor:\n1 - Agendamento\n2 - Financeiro\n3 - Falar com atendente", "1️⃣ Orçamento\n2️⃣ Suporte\n3️⃣ Falar com um atendente",
            "Para falar com vendas, tecle 1. Para suporte, tecle 2.", "Selecione uma opção abaixo:\n[1] Vendas\n[2] Suporte", "Por favor, digite o número da opção desejada",
            "Opção inválida. Tente novamente.", "Informe seu nome para iniciar o atendimento", "Aguarde, em instantes um atendente falará com você.",
            "Seu atendimento foi encerrado por inatividade.", "Olá! Sou a Bia, a inteligência artificial da Loja X. Me conta: o que você procura?",
            "Não entendi sua resposta. Responda com o número da opção.", "Como prefere seguir?\n▸ Quero comprar\n▸ Outros assuntos",
            "Oi, eu sou a Bia, assistente virtual da loja, como posso ajudar?", "Digite 1 para falar com a gente ou SAIR para sair da lista",
        ] {
            assert!(reconhecer(t, None, false), "{t}");
        }
        let lia = "Oi, eu sou a Lia, assistente da Clínica Sol. Como posso te ajudar hoje?";
        assert!(reconhecer(lia, logo, false) && !reconhecer(lia, None, false));
        // Depois de escolher uma opção, quem chega rápido pode ser o atendente.
        for t in [lia, "Olá, seja bem-vindo! Sou o Caio", "Oi, tudo bem? Como posso ajudar?"] {
            assert!(!reconhecer(t, logo, true), "{t}");
        }
        assert!(reconhecer("1 - Site\n2 - Aplicativo", logo, true));
        for t in ["Obrigado pelo contato! Quanto custa?", "Pode mandar sim", "Oi", "Não tenho interesse", "👍", "Oi Ana. Isso é mensagem automática? Me liga",
            "Pare de mandar mensagem automática", "Vocês usam inteligência artificial?", "Tô falando com um robô?", "1) Quanto custa?\n2) Qual o prazo?",
            "Oi, como posso ajudar?", "Vou te transferir para a Ana, ela cuida disso"] {
            assert!(!reconhecer(t, logo, false), "{t}");
        }
    }
}
