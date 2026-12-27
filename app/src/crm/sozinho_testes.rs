use super::super::apoio::{banco, empresa};
use super::super::{bloqueios, tarefas};
use super::*;

fn agora_local() -> NaiveDateTime {
    Local::now().naive_local()
}

fn ligado() -> Modo {
    Modo { ligado: true, desde: Some(em_utc(agora_local() - Duration::hours(1))), ..Modo::default() }
}

/// Uma conversa que começou com a abordagem. Os textos do cliente chegaram há um minuto.
fn conversa(b: &Banco, nome: &str, dele: &[&str]) -> i64 {
    let c = b.conexao();
    let e = empresa(b, nome);
    let por = |tipo: &str, texto: &str, ha: Duration| {
        c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, ?2, ?3, ?4)", params![e, tipo, texto, em_utc(agora_local() - ha)]).unwrap();
    };
    por("mensagemEnviada", "Oi! Faço sites.", Duration::minutes(30));
    dele.iter().for_each(|t| por("mensagemRecebida", t, Duration::minutes(1)));
    e
}

fn passo(b: &Banco, m: &Modo) -> Option<Passo> {
    proxima(b.conexao(), m, agora_local()).unwrap().map(|(_, p)| p)
}

#[test]
fn comeca_desligado_e_recusa_limites_sem_sentido() {
    let (_d, b) = banco();
    assert!(!Modo::ler(&b).unwrap().ligado);
    conversa(&b, "A", &["Quanto custa?"]);
    assert_eq!(passo(&b, &Modo::default()), None);
    assert!(Modo { por_dia: 0, ..Modo::default() }.gravar(&b).is_err() && Modo { por_conversa: 31, ..Modo::default() }.gravar(&b).is_err());
    ligado().gravar(&b).unwrap();
    Modo::desligar(&b).unwrap();
    assert_eq!(Modo::ler(&b).unwrap(), Modo::default());
}

#[test]
fn espera_quem_ainda_escreve_e_so_responde_o_que_chegou_depois_de_ligar() {
    let (_d, b) = banco();
    let e = conversa(&b, "A", &["Oi", "Quanto custa?"]);
    assert_eq!(passo(&b, &ligado()), Some(Passo::Responder));
    assert_eq!(passo(&b, &Modo { desde: Some(agora()), ..ligado() }), None);
    b.conexao().execute("UPDATE eventos SET em = ?1 WHERE texto = 'Quanto custa?'", [em_utc(agora_local() - Duration::seconds(10))]).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    // Há quatro dias: a pessoa decide.
    b.conexao().execute("UPDATE eventos SET em = ?1 WHERE tipo = 'mensagemRecebida'", [em_utc(agora_local() - Duration::days(4))]).unwrap();
    b.conexao().execute("UPDATE eventos SET em = ?1 WHERE tipo = 'mensagemEnviada'", [em_utc(agora_local() - Duration::days(5))]).unwrap();
    assert_eq!(passo(&b, &Modo { desde: Some(em_utc(agora_local() - Duration::days(9))), ..ligado() }), None);
    assert_eq!(e, 1);
}

#[test]
fn nao_mexe_na_conversa_que_e_da_pessoa() {
    let (_d, b) = banco();
    let c = b.conexao();
    let e = conversa(&b, "A", &["Quanto custa?"]);
    assumir(c, e, true).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    assumir(c, e, false).unwrap();
    assert_eq!(passo(&b, &ligado()), Some(Passo::Responder));
    passar(c, 2, "motivo").unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    c.execute("UPDATE eventos SET passada = NULL", []).unwrap();
    tarefas::salvar(c, None, Some(e), "Ligar", "2099-01-15", None).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    c.execute("DELETE FROM tarefas", []).unwrap();
    bloqueios::bloquear(c, e).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
}

#[test]
fn robo_nao_recebe_resposta_e_quem_pede_para_parar_nao_passa_pela_ia() {
    let (_d, b) = banco();
    conversa(&b, "A", &["Bem-vindo! Digite 1 para vendas"]);
    b.conexao().execute("UPDATE eventos SET automatica = 1 WHERE id = 2", []).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    // O pedido vale mesmo se veio outra coisa depois.
    conversa(&b, "B", &["Para de mandar mensagem", "Que saco"]);
    assert_eq!(passo(&b, &ligado()), Some(Passo::Despedir));
}

#[test]
fn o_que_a_ia_nao_le_fica_com_a_pessoa() {
    for t in ["(Imagem)", "(Documento) contrato.pdf", "(Áudio)", conversa::NAO_ABRIU, conversa::LIGACAO] {
        let (_d, b) = banco();
        conversa(&b, "A", &["Olha isso", t]);
        assert!(matches!(passo(&b, &ligado()), Some(Passo::Passar(_))), "{t}");
    }
    let (_d, b) = banco();
    conversa(&b, "A", &["(Imagem) É esta fachada", "(Áudio) quanto fica?"]);
    assert_eq!(passo(&b, &ligado()), Some(Passo::Responder));
}

#[test]
fn espera_o_audio_virar_texto_mas_nao_para_sempre() {
    let (_d, b) = banco();
    conversa(&b, "A", &["(Áudio)"]);
    b.conexao().execute("INSERT INTO audios (evento_id, estado, criado_em, som) VALUES (2, 'transcrever', ?1, x'00')", [agora()]).unwrap();
    assert_eq!(passo(&b, &ligado()), None);
    b.conexao().execute("UPDATE eventos SET em = ?1 WHERE id = 2", [em_utc(agora_local() - Duration::minutes(12))]).unwrap();
    assert!(matches!(passo(&b, &ligado()), Some(Passo::Passar(_))));
}

#[test]
fn respeita_os_limites_do_dia() {
    let (_d, b) = banco();
    let c = b.conexao();
    let e = conversa(&b, "A", &[]);
    c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em, por_ia) VALUES (?1, 'mensagemEnviada', 'Oi', ?2, 1)", params![e, em_utc(agora_local() - Duration::minutes(5))]).unwrap();
    c.execute("INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (?1, 'mensagemRecebida', 'E o prazo?', ?2)", params![e, em_utc(agora_local() - Duration::minutes(1))]).unwrap();
    assert!(matches!(passo(&b, &Modo { por_conversa: 1, ..ligado() }), Some(Passo::Passar(m)) if m.contains("limite")));
    assert_eq!(passo(&b, &Modo { por_dia: 1, ..ligado() }), None);
    assert_eq!(passo(&b, &ligado()), Some(Passo::Responder));
    // O pedido de parada vale mesmo depois do limite.
    conversa(&b, "B", &["SAIR"]);
    assert_eq!(passo(&b, &Modo { por_dia: 1, ..ligado() }), Some(Passo::Despedir));
}

#[test]
fn percebe_repeticao_e_desiste_depois_de_tres_falhas() {
    let (_d, b) = banco();
    let e = conversa(&b, "A", &["ok, obrigado"]);
    let c = b.conexao();
    assert!(repetida(c, e, "oi, faço SITES").unwrap() && !repetida(c, e, "Faço lojas").unwrap());
    assert!(so_agradece(c, e).unwrap());
    assert_eq!([falhou(c, 2).unwrap(), falhou(c, 2).unwrap(), falhou(c, 2).unwrap()], [false, false, true]);
    let outra = conversa(&b, "B", &["ok", "e quanto custa?"]);
    assert!(!so_agradece(c, outra).unwrap());
}
