use chrono::{Duration as Tempo, Local};
use serde_json::{Value, json};

use super::super::testes::{Fingido, certo, conectar, escutar, ponte, povoar, resposta};
use super::*;
use crate::canais::aparelho::{Midia, falso::Falso};
use crate::canais::leitura::Tipo;
use crate::crm::escrita::testes::MotorFalso;

fn agora() -> NaiveDateTime {
    Local::now().naive_local()
}

fn enviadas(f: &Falso) -> Vec<Envio> {
    f.pedidas.lock().unwrap().iter().filter_map(|o| if let Ordem::Enviar(e) = o { Some(e.clone()) } else { None }).collect()
}

fn estado(p: &Ponte, id: i64) -> (String, Option<String>) {
    p.banco.conexao().query_row("SELECT estado, saida FROM fila WHERE id = ?1", [id], |l| Ok((l.get(0)?, l.get(1)?))).unwrap()
}

/// Qualquer dia e hora, e sem esperar a chegada das mensagens guardadas.
fn liberar(p: &mut Ponte, aprovar: bool) {
    let ajustes = json!({ "dias": vec![true; 7], "de": "00:00", "ate": "23:59", "intervalo": 5, "porDia": 10, "aprovar": aprovar });
    certo(p, "aparelho.ajustar", json!({ "ajustes": ajustes }));
    certo(p, "aparelho.ligarEnvio", json!({ "ligar": true }));
    p.aparelho.em_dia = Some(Instant::now());
}

fn na_tela(p: &mut Ponte) -> Value {
    certo(p, "aparelho.abrir", json!({}))
}

/// No teste, para valer também em feriado. As mensagens 1, 4 e 5 esperam, cada uma de uma empresa.
fn no_teste() -> (tempfile::TempDir, Ponte, Falso) {
    let (d, mut p) = ponte();
    let passos = json!([{ "dias": 0, "texto": "Oi, {empresa}!" }]);
    certo(&mut p, "campanha.salvar", json!({ "id": null, "campanha": { "nome": "Sites", "oferta": "Sites", "passos": passos } }));
    let empresas: Vec<Value> = (1..=3).map(|n| {
        let dados = json!({ "nome": format!("Barbearia {n}"), "razaoSocial": "", "cnpj": "", "atividade": "", "cidade": "Goiânia", "uf": "GO", "endereco": "", "site": "" });
        let contato = json!({ "nome": "", "telefone": format!("62 98888-000{n}"), "email": "" });
        certo(&mut p, "empresa.salvar", json!({ "id": null, "dados": dados, "contato": contato }))
    }).collect();
    certo(&mut p, "campanha.adicionar", json!({ "id": 1, "empresas": empresas }));
    certo(&mut p, "teste.entrar", json!({ "numero": "11 95555-4444" }));
    let f = conectar(&mut p);
    (d, p, f)
}

fn chega(f: &Falso, codigo: &str, numero: &str, texto: &str) {
    f.acontecer(Aconteceu::Chegou(Recebida {
        codigo: codigo.into(), numero: Some(numero.into()), lid: None, minha: false, em: chrono::Utc::now(), tipo: Tipo::Texto, texto: texto.into(), midia: None,
    }));
}

#[test]
fn conecta_so_quando_a_pessoa_pede_e_nao_deixa_login_pela_metade() {
    let (_d, mut p) = ponte();
    assert_eq!(na_tela(&mut p)["conexao"], "desligado");
    let f = Falso::default();
    p.telefonia = std::sync::Arc::new(f.clone());
    assert!(resposta(&mut p, "aparelho.ligarEnvio", json!({ "ligar": true }))["erro"].is_string());
    certo(&mut p, "aparelho.conectar", json!({}));
    f.acontecer(Aconteceu::Qr("<svg/>".into()));
    p.tocar(agora());
    assert_eq!((&na_tela(&mut p)["conexao"], &na_tela(&mut p)["qr"]), (&json!("esperandoQr"), &json!("<svg/>")));

    f.acontecer(Aconteceu::QrVenceu);
    p.tocar(agora());
    assert_eq!((&na_tela(&mut p)["conexao"], f.aberto(), p.caminhos.aparelho.exists()), (&json!("qrVenceu"), false, false));

    certo(&mut p, "aparelho.conectar", json!({}));
    std::fs::write(p.caminhos.aparelho.join("sessao.db"), "x").unwrap();
    f.acontecer(Aconteceu::Conectou { numero: Some("5562977770000".into()) });
    p.tocar(agora());
    assert_eq!((&na_tela(&mut p)["conexao"], &na_tela(&mut p)["numero"]), (&json!("conectado"), &json!("5562977770000")));

    // Ao abrir de novo, volta sozinho. Se o login não vale mais, a pessoa fica sabendo, sem QR code na frente dela.
    p.encerrar_aparelho();
    assert!(p.caminhos.aparelho.join("sessao.db").exists());
    p.comecar_aparelho().unwrap();
    p.tocar(agora());
    assert!(f.aberto());
    f.acontecer(Aconteceu::Qr("<svg/>".into()));
    p.tocar(agora());
    assert_eq!((&na_tela(&mut p)["conexao"], f.aberto(), p.caminhos.aparelho.exists()), (&json!("desligado"), false, false));
    assert!(na_tela(&mut p)["aviso"].as_str().unwrap().contains("venceu"));
}

#[test]
fn envia_uma_por_vez_no_ritmo_e_so_o_que_foi_aprovado() {
    let (_d, mut p, f) = no_teste();
    // Entrar no teste desliga o envio, e ele só começa quando a pessoa liga.
    p.aparelho.em_dia = Some(Instant::now());
    p.tocar(agora());
    assert_eq!((enviadas(&f).len(), &na_tela(&mut p)["ligado"]), (0, &json!(false)));

    liberar(&mut p, true);
    p.tocar(agora());
    assert_eq!((enviadas(&f).len(), &na_tela(&mut p)["agora"]), (0, &json!("3 mensagens esperam você")));
    assert_eq!(certo(&mut p, "fila.aprovar", json!({ "ids": [2, 3], "aprovar": true })), 2);
    p.tocar(agora());
    let saiu = enviadas(&f);
    // No teste, tudo vai para o número da pessoa, com o texto que ela aprovou.
    assert_eq!((saiu.len(), saiu[0].numero.as_str(), saiu[0].texto.as_str()), (1, "5511955554444", "Oi, Barbearia 2!"));
    p.tocar(agora());
    assert_eq!(estado(&p, 2).0, "enviado");
    p.tocar(agora() + Tempo::minutes(4));
    assert_eq!(enviadas(&f).len(), 1);
    assert!(na_tela(&mut p)["agora"].as_str().unwrap().starts_with("A próxima sai"));
    p.tocar(agora() + Tempo::minutes(6));
    assert_eq!(enviadas(&f)[1].texto, "Oi, Barbearia 3!");
    p.tocar(agora() + Tempo::minutes(12));
    assert_eq!((enviadas(&f).len(), estado(&p, 1).0.as_str()), (2, "rascunho"));

    // Sem pedir aprovação, a outra também sai.
    liberar(&mut p, false);
    p.tocar(agora() + Tempo::minutes(20));
    assert_eq!(enviadas(&f)[2].texto, "Oi, Barbearia 1!");
}

#[test]
fn respeita_o_limite_do_dia_e_espera_o_que_chegou_com_o_app_fechado() {
    let (_d, mut p, f) = no_teste();
    liberar(&mut p, false);
    p.aparelho.em_dia = Some(Instant::now() + Duration::from_secs(60));
    p.tocar(agora());
    assert_eq!(enviadas(&f).len(), 0);
    let mut a = na_tela(&mut p)["ajustes"].clone();
    a["porDia"] = json!(1);
    certo(&mut p, "aparelho.ajustar", json!({ "ajustes": a }));
    p.aparelho.em_dia = Some(Instant::now());
    p.tocar(agora());
    p.tocar(agora());
    // O próximo dia permitido, e não daqui a uma hora.
    let limite = Preferencias::ler(&p.banco).unwrap().limite_diario;
    assert_eq!(p.quando(&Ajustes::ler(&p.banco).unwrap(), limite, agora()).unwrap().unwrap().date(), agora().date() + Tempo::days(1));
    assert!(na_tela(&mut p)["agora"].as_str().unwrap().starts_with("A de hoje já saiu"));
    assert_eq!(enviadas(&f).len(), 1);
}

#[test]
fn cada_problema_deixa_a_fila_no_estado_certo() {
    for (desfecho, fica, saida, travou) in [
        (Desfecho::NaoSaiu("x".into()), "rascunho", None, false),
        (Desfecho::Duvida("x".into()), "aberto", Some("duvida"), false),
        (Desfecho::Recusada("463".into()), "rascunho", None, true),
        (Desfecho::SemWhatsapp, "rascunho", None, true),
    ] {
        let (_d, mut p, f) = no_teste();
        *f.desfecho.lock().unwrap() = Some(desfecho.clone());
        liberar(&mut p, false);
        p.tocar(agora());
        p.tocar(agora());
        assert_eq!(estado(&p, 1), (fica.to_owned(), saida.map(str::to_owned)), "{desfecho:?}");
        let tela = na_tela(&mut p);
        assert_eq!((tela["travado"].is_string(), tela["ligado"] == json!(false)), (travou, travou), "{desfecho:?}");
        p.tocar(agora() + Tempo::minutes(6));
        assert_eq!(enviadas(&f).len(), if travou { 1 } else { 2 }, "{desfecho:?}");
        if saida.is_some() {
            // A dúvida nunca é reenviada sozinha. A pessoa olha e diz.
            assert_ne!(enviadas(&f)[1].texto, enviadas(&f)[0].texto);
            certo(&mut p, "fila.naoSaiu", json!({ "id": 1 }));
            assert_eq!(estado(&p, 1).0, "rascunho");
        }
    }
}

#[test]
fn tres_falhas_seguidas_ou_uma_restricao_param_tudo() {
    let (_d, mut p, f) = no_teste();
    *f.desfecho.lock().unwrap() = Some(Desfecho::NaoSaiu("sem rede".into()));
    liberar(&mut p, false);
    for n in 0..6 {
        p.tocar(agora() + Tempo::minutes(n * 6));
    }
    assert_eq!(enviadas(&f).len(), 3);
    assert!(na_tela(&mut p)["travado"].as_str().unwrap().contains("3 envios"));

    certo(&mut p, "aparelho.ligarEnvio", json!({ "ligar": true }));
    f.acontecer(Aconteceu::Restringiu("O WhatsApp restringiu a conta".into()));
    p.tocar(agora() + Tempo::minutes(60));
    assert_eq!((enviadas(&f).len(), &na_tela(&mut p)["travado"]), (3, &json!("O WhatsApp restringiu a conta")));
    assert!(resposta(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi" }))["erro"].as_str().unwrap().contains("restringiu"));
}

#[test]
fn se_a_conexao_fecha_no_meio_a_mensagem_fica_em_duvida() {
    let (_d, mut p, f) = no_teste();
    *f.desfecho.lock().unwrap() = None;
    liberar(&mut p, false);
    p.tocar(agora());
    assert_eq!(estado(&p, 1), ("aberto".into(), Some("enviando".into())));
    assert!(resposta(&mut p, "fila.pular", json!({ "id": 1 }))["erro"].as_str().unwrap().contains("saindo agora"));
    p.encerrar_aparelho();
    assert_eq!(estado(&p, 1), ("aberto".into(), Some("duvida".into())));

    // O app morreu sem fechar direito.
    p.banco.conexao().execute("UPDATE fila SET saida = 'enviando' WHERE id = 1", []).unwrap();
    p.comecar_aparelho().unwrap();
    assert_eq!(estado(&p, 1), ("aberto".into(), Some("duvida".into())));
}

#[test]
fn a_resposta_chega_na_empresa_certa_e_cancela_o_que_falta() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    let saiu = enviadas(&f);
    assert_eq!((saiu[0].numero.as_str(), saiu[0].texto.as_str(), estado(&p, 1).0.as_str()), ("5562988880001", "Oi, tudo bem?", "enviado"));
    let falta = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM fila WHERE empresa_id = (SELECT empresa_id FROM fila WHERE id = 1) AND estado = 'rascunho'", [], |l| l.get::<_, u32>(0)).unwrap();
    assert_eq!(falta(&p), 1);

    // Sem o nono dígito, como o WhatsApp às vezes manda. A mesma mensagem duas vezes conta uma.
    chega(&f, "R1", "556288880001", "Fazem loja?");
    chega(&f, "R1", "556288880001", "Fazem loja?");
    chega(&f, "R2", "5511900000000", "Mãe, cheguei");
    let saidas = p.tocar(agora());
    assert_eq!(saidas.iter().filter(|s| matches!(s, Saida::Respondeu(_))).collect::<Vec<_>>(), [&Saida::Respondeu("Barbearia 1".into())]);
    assert_eq!(falta(&p), 0);
    let recebidas = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM eventos WHERE texto IN ('Fazem loja?', 'Mãe, cheguei')", [], |l| l.get::<_, u32>(0)).unwrap();
    assert_eq!(recebidas(&p), 1);

    // Só com o código interno: vale a empresa que recebeu a mensagem.
    f.acontecer(Aconteceu::Chegou(Recebida { codigo: "R3".into(), numero: None, lid: Some("998877".into()), minha: false, em: chrono::Utc::now(), tipo: Tipo::Audio, texto: String::new(), midia: None }));
    assert!(p.tocar(agora()).contains(&Saida::Respondeu("Barbearia 1".into())));
}

#[test]
fn o_menu_do_robo_espera_a_pessoa_escolher_e_avisa_quando_alguem_assume() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    let falta = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM fila WHERE empresa_id = (SELECT empresa_id FROM fila WHERE id = 1) AND estado = 'rascunho'", [], |l| l.get::<_, u32>(0)).unwrap();
    let em = |p: &mut Ponte, grupo: &str| certo(p, "hoje.abrir", json!({}))[grupo].as_array().unwrap().iter().find(|r| r["empresa"] == "Barbearia 1").cloned();
    chega(&f, "M1", "5562988880001", "Olá! Escolha uma opção:\n1 - Agendar\n2 - Falar com atendente");
    chega(&f, "M2", "5562988880001", "Atendemos das 8h às 18h. Este é um atendimento automático.");
    let saidas = p.tocar(agora());
    assert!(!saidas.iter().any(|s| matches!(s, Saida::Respondeu(_) | Saida::Tarefa { .. })), "robô não é gente respondendo");
    assert_eq!(falta(&p), 1, "o retorno continua");
    let menu = em(&mut p, "robos").unwrap();
    assert_eq!((menu["robo"]["texto"].as_str(), menu["robo"]["opcoes"].as_array().unwrap().len()), (Some("2"), 2));
    assert!(em(&mut p, "respostas").is_none() && em(&mut p, "respondidas").is_none());
    assert_eq!(enviadas(&f).len(), 1, "o app não responde sozinho");

    // Tirar da lista vale para o menu e para o que veio junto dele.
    certo(&mut p, "evento.encerrar", json!({ "id": menu["id"], "encerrar": true }));
    assert!(em(&mut p, "robos").is_none());
    certo(&mut p, "evento.encerrar", json!({ "id": menu["id"], "encerrar": false }));

    certo(&mut p, "resposta.enviar", json!({ "id": menu["id"], "texto": "2", "arquivo": null, "materialId": null }));
    assert_eq!(enviadas(&f).last().unwrap().texto, "2");
    assert!(em(&mut p, "robos").is_none() && em(&mut p, "respondidas").is_some_and(|r| r["texto"] == "2"), "continua à vista");
    chega(&f, "M3", "5562988880001", "Aguarde, em instantes um atendente falará com você.");
    p.tocar(agora());
    assert!(em(&mut p, "respondidas").is_some() && falta(&p) == 1);

    chega(&f, "M4", "5562988880001", "Oi, bem-vindo! Aqui é o Caio");
    let saidas = p.tocar(agora());
    assert!(saidas.iter().any(|s| matches!(s, Saida::Tarefa { titulo, .. } if titulo == "Barbearia 1: uma pessoa assumiu a conversa")), "{saidas:?}");
    assert_eq!((em(&mut p, "respostas").unwrap()["assumiu"].as_bool(), falta(&p)), (Some(true), 0));
}

#[test]
fn a_resposta_sai_e_fica_na_ficha() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let pedido = json!({ "id": 50, "texto": "R$ 1.500" });
    assert!(resposta(&mut p, "resposta.enviar", pedido.clone())["erro"].as_str().unwrap().contains("não está conectado"));
    let f = conectar(&mut p);
    certo(&mut p, "resposta.enviar", pedido);
    let saiu = enviadas(&f);
    assert_eq!((saiu[0].numero.as_str(), saiu[0].texto.as_str()), ("5562988880003", "R$ 1.500"));
    let na_ficha: i64 = p.banco.conexao().query_row("SELECT count(*) FROM eventos WHERE tipo = 'mensagemEnviada' AND texto = 'R$ 1.500'
        AND empresa_id = (SELECT empresa_id FROM eventos WHERE id = 50)", [], |l| l.get(0)).unwrap();
    assert_eq!(na_ficha, 1);
}

#[test]
fn o_arquivo_vai_com_a_legenda_e_fica_na_conversa() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let foto = json!({ "nome": "a.jpg", "tipo": "image/jpeg", "dados": "/9j/4AAE", "miniatura": "/9j/4AAE" });
    certo(&mut p, "resposta.enviar", json!({ "id": 50, "texto": " Olha só ", "arquivo": foto, "materialId": null }));
    certo(&mut p, "resposta.enviar", json!({ "id": 50, "texto": "", "arquivo": null, "materialId": 1 }));
    let saiu = enviadas(&f);
    assert!(saiu[0].texto == "Olha só" && saiu[0].arquivo.as_ref().unwrap().foto());
    assert!(saiu[1].texto.is_empty() && *saiu[1].arquivo.as_ref().unwrap().bytes == b"%PDF-");

    let empresa: i64 = p.banco.conexao().query_row("SELECT empresa_id FROM eventos WHERE id = 50", [], |l| l.get(0)).unwrap();
    let ficha = certo(&mut p, "empresa.abrir", json!({ "id": empresa }));
    let na_conversa: Vec<_> = ficha["eventos"].as_array().unwrap().iter().filter(|e| !e["anexo"].is_null()).collect();
    let da = |t: &str| na_conversa.iter().find(|e| e["texto"] == t).unwrap_or_else(|| panic!("{t}: {na_conversa:?}"));
    assert_eq!(da("(Imagem) Olha só")["anexo"], json!({ "nome": "a.jpg", "foto": true, "tamanho": 6, "miniatura": "data:image/jpeg;base64,/9j/4AAE", "recebido": null }));
    assert_eq!(da("(Documento) portfolio.pdf")["anexo"]["foto"], false);

    let pedido = |texto: &str, material: i64| json!({ "id": 50, "texto": texto, "arquivo": null, "materialId": material });
    assert!(resposta(&mut p, "resposta.enviar", pedido(&"a".repeat(1025), 1))["erro"].as_str().unwrap().contains("letras"));
    assert!(resposta(&mut p, "resposta.enviar", pedido("", 2))["erro"].as_str().unwrap().contains("não existe"));
    assert!(resposta(&mut p, "resposta.enviar", json!({ "id": 50, "texto": "", "arquivo": null, "materialId": null }))["erro"].as_str().unwrap().contains("screva a resposta"));
    // Uma falha não deixa rastro na conversa, e a pessoa pode tentar de novo.
    *f.desfecho.lock().unwrap() = Some(Desfecho::NaoSaiu("o arquivo não chegou ao WhatsApp".into()));
    assert!(resposta(&mut p, "resposta.enviar", pedido("", 1))["erro"].as_str().unwrap().contains("não saiu"));
    let anexos: i64 = p.banco.conexao().query_row("SELECT count(*) FROM anexos", [], |l| l.get(0)).unwrap();
    assert_eq!((enviadas(&f).len(), anexos), (3, 2));
}

#[test]
fn fora_do_teste_vai_para_a_empresa_e_a_copia_restaurada_nao_reenvia() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    liberar(&mut p, false);
    let copia = p.banco.copias()[0].arquivo.clone();
    let quando = Ajustes::ler(&p.banco).unwrap().proximo(agora(), None, false, false).unwrap() + Tempo::minutes(10);
    p.tocar(quando);
    assert_eq!(enviadas(&f)[0].numero, "5562988880001");
    p.tocar(quando);
    certo(&mut p, "copia.restaurar", json!({ "arquivo": copia }));
    assert_eq!(estado(&p, 1).0, "rascunho");
    let tela = na_tela(&mut p);
    assert!(tela["ligado"] == json!(false) && tela["travado"].as_str().unwrap().contains("cópia"));
}

#[test]
fn sair_do_teste_sai_da_conta() {
    let (_d, mut p, f) = no_teste();
    certo(&mut p, "teste.sair", json!({}));
    assert_eq!(f.pedidas.lock().unwrap().last(), Some(&Ordem::Sair));
    assert!(!f.aberto() && na_tela(&mut p)["conexao"] == json!("desligado"));
}

#[test]
fn o_audio_do_cliente_e_baixado_uma_vez_e_vira_texto() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let (envia, recebe) = std::sync::mpsc::channel();
    p.enviar = std::sync::Arc::new(move |n| { let _ = envia.send(n); });
    let audio = |codigo: &str, numero: &str| f.acontecer(Aconteceu::Chegou(Recebida { codigo: codigo.into(), numero: Some(numero.into()), lid: None, minha: false,
        em: chrono::Utc::now(), tipo: Tipo::Audio, texto: String::new(), midia: Some(Midia { chave: b"chave".to_vec(), ..Midia::default() }) }));
    let pedidos = |f: &Falso| f.pedidas.lock().unwrap().iter().filter_map(|o| if let Ordem::Baixar { evento, chave, .. } = o { Some((*evento, chave.clone())) } else { None }).collect::<Vec<_>>();
    let linha = |p: &Ponte, id: i64| p.banco.conexao().query_row("SELECT a.estado, v.texto, a.chave IS NULL FROM audios a JOIN eventos v ON v.id = a.evento_id WHERE v.id = ?1", [id],
        |l| Ok((l.get::<_, String>(0)?, l.get::<_, String>(1)?, l.get::<_, bool>(2)?))).unwrap();

    // De quem não está no app, nada é baixado nem guardado.
    audio("A0", "5511900000000");
    audio("A1", "5562988880001");
    audio("A1", "5562988880001");
    p.tocar(agora());
    p.tocar(agora());
    let [(id, chave)] = &pedidos(&f)[..] else { panic!("{:?}", pedidos(&f)) };
    let id = *id;
    assert_eq!((chave.as_slice(), linha(&p, id)), (b"chave".as_slice(), ("baixando".into(), "(Áudio)".into(), false)));

    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Ok(b"OggS som".to_vec()) });
    p.tocar(agora());
    assert_eq!(linha(&p, id), ("transcrever".into(), "(Áudio)".into(), true));
    let transcrita = || loop {
        match recebe.recv_timeout(Duration::from_secs(5)).unwrap() {
            n @ Novidade::Transcrita { .. } => return n,
            _ => {}
        }
    };
    assert!(p.receber(transcrita()).unwrap().contains("mudou"));
    assert_eq!(linha(&p, id), ("pronto".into(), "(Áudio) Quanto custa?".into(), true));
    assert_eq!(certo(&mut p, "audio.ouvir", json!({ "id": id })), json!("data:audio/ogg;base64,T2dnUyBzb20="));

    // A internet falhou: tenta de novo mais tarde e, depois de três vezes, desiste.
    audio("A2", "5562988880001");
    p.tocar(agora());
    let outro = pedidos(&f)[1].0;
    for vez in 2..=4 {
        assert_eq!(pedidos(&f).len(), vez);
        f.acontecer(Aconteceu::Baixou { evento: outro, bytes: Err("caiu".into()) });
        p.tocar(agora());
        assert_eq!(pedidos(&f).len(), vez);
        p.audios.sem_espera();
        p.tocar(agora());
    }
    assert_eq!((linha(&p, outro).0.as_str(), pedidos(&f).len()), ("falhou", 4));
    certo(&mut p, "audio.tentar", json!({ "id": outro }));
    p.tocar(agora());
    assert_eq!(pedidos(&f).len(), 5);

    // O que saiu dos dados antigos não vale nos novos.
    f.acontecer(Aconteceu::Baixou { evento: outro, bytes: Ok(b"OggS som".to_vec()) });
    p.enviar = { let (envia, _) = std::sync::mpsc::channel(); std::sync::Arc::new(move |n| { let _ = envia.send(n); }) };
    assert!(p.receber(Novidade::Transcrita { dados: p.dados + 1, evento: outro, resultado: Ok("x".into()) }).is_none());
}

#[test]
fn a_foto_vem_sozinha_e_o_documento_so_quando_a_pessoa_abre() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let abertos = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    p.sistema = Box::new(Fingido { abertos: std::sync::Arc::clone(&abertos), ..Fingido::default() });
    let f = conectar(&mut p);
    let mandar = |codigo: &str, tipo: Tipo, nome: &str, texto: &str| f.acontecer(Aconteceu::Chegou(Recebida { codigo: codigo.into(), numero: Some("5562988880001".into()), lid: None, minha: false,
        em: chrono::Utc::now(), tipo, texto: texto.into(), midia: Some(Midia { chave: b"chave".to_vec(), nome: Some(nome.into()), tamanho: 9, miniatura: Some(b"<svg".to_vec()) }) }));
    let pedidos = |f: &Falso| f.pedidas.lock().unwrap().iter().filter_map(|o| if let Ordem::Baixar { evento, tipo, .. } = o { Some((*evento, *tipo)) } else { None }).collect::<Vec<_>>();
    let achar = |p: &Ponte, texto: &str| {
        let c = p.banco.conexao();
        let empresa: i64 = c.query_row("SELECT empresa_id FROM eventos WHERE texto = ?1", [texto], |l| l.get(0)).unwrap();
        crate::crm::eventos::da_empresa(c, empresa).unwrap().into_iter().find(|v| v.texto == texto).unwrap()
    };
    let estado = |p: &Ponte, texto: &str| achar(p, texto).anexo.unwrap().recebido.unwrap().estado;

    mandar("F1", Tipo::Imagem, "", "Olha a fachada");
    mandar("F1", Tipo::Imagem, "", "Olha a fachada");
    mandar("D1", Tipo::Documento, "C:\\x\\Cardápio.pdf", "Segue");
    mandar("D2", Tipo::Documento, "nota.pdf.exe", "");
    p.tocar(agora());
    let (foto, doc, exe) = ("(Imagem) Olha a fachada", "(Documento) Cardápio.pdf\nSegue", "(Documento) nota.pdf.exe");
    let id = achar(&p, foto).id;
    assert_eq!(pedidos(&f), [(id, Tipo::Imagem)]);
    assert!(achar(&p, foto).anexo.unwrap().miniatura.is_none(), "a miniatura não era um JPEG");
    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Ok(vec![0xFF, 0xD8, 0xFF, 0]) });
    p.tocar(agora());
    assert_eq!((estado(&p, foto).as_str(), estado(&p, doc).as_str()), ("pronto", "esperando"));
    assert_eq!(certo(&mut p, "arquivo.ver", json!({ "id": id })), json!("data:image/jpeg;base64,/9j/AA=="));

    let id = achar(&p, doc).id;
    assert!(resposta(&mut p, "arquivo.ver", json!({ "id": id }))["erro"].is_string());
    assert_eq!(certo(&mut p, "arquivo.abrir", json!({ "id": id })), Value::Null);
    p.tocar(agora());
    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Ok(b"%PDF".to_vec()) });
    assert!(p.tocar(agora()).iter().any(|s| matches!(s, Saida::Json(j) if j.contains("Cardápio.pdf está na pasta Downloads"))));
    assert_eq!(abertos.lock().unwrap().join(","), "abriu downloads\\Cardápio.pdf");
    assert_eq!(estado(&p, doc), "esperando");

    // Um programa nunca abre: a pasta aparece. E o que ninguém pediu não vai para o disco.
    let id = achar(&p, exe).id;
    certo(&mut p, "arquivo.abrir", json!({ "id": id }));
    p.tocar(agora());
    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Ok(b"MZ".to_vec()) });
    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Ok(b"MZ".to_vec()) });
    p.tocar(agora());
    assert_eq!(abertos.lock().unwrap()[1..].join(","), "mostrou downloads\\nota.pdf.exe");

    certo(&mut p, "arquivo.abrir", json!({ "id": id }));
    p.tocar(agora());
    f.acontecer(Aconteceu::Baixou { evento: id, bytes: Err("404".into()) });
    p.tocar(agora());
    assert_eq!(estado(&p, exe), "falhou");
}

fn segundo_telefone(p: &mut Ponte, empresa: i64, fone: &str) {
    certo(p, "canal.salvar", json!({ "id": null, "canal": { "empresaId": empresa, "contatoId": null, "tipo": "telefone", "valor": fone, "estado": "provavel" } }));
}

#[test]
fn a_resposta_vai_para_o_numero_que_escreveu() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let empresa: i64 = p.banco.conexao().query_row("SELECT empresa_id FROM eventos WHERE id = 50", [], |l| l.get(0)).unwrap();
    segundo_telefone(&mut p, empresa, "62 97777-0003");
    chega(&f, "SOCIO1", "5562977770003", "Pode me passar o preço?");
    p.tocar(agora());
    let evento: i64 = p.banco.conexao().query_row("SELECT evento_id FROM lidas WHERE codigo = 'SOCIO1'", [], |l| l.get(0)).unwrap();
    let na_lista = certo(&mut p, "hoje.abrir", json!({}));
    assert!(na_lista["respostas"].as_array().unwrap().iter().any(|r| r["id"] == json!(evento) && r["telefone"] == "5562977770003"));
    certo(&mut p, "resposta.enviar", json!({ "id": evento, "texto": "R$ 1.500", "arquivo": null, "materialId": null }));
    assert_eq!(enviadas(&f).last().unwrap().numero, "5562977770003");
}

#[test]
fn a_restricao_vale_mesmo_com_o_envio_automatico_desligado() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    assert_eq!(na_tela(&mut p)["ligado"], json!(false));
    f.acontecer(Aconteceu::Atrapalhou("Este login foi usado em outro lugar".into()));
    p.tocar(agora());
    assert_eq!(na_tela(&mut p)["travado"], Value::Null, "não é um limite da conta");
    f.acontecer(Aconteceu::Restringiu("O WhatsApp restringiu a conta para conversas novas".into()));
    p.tocar(agora());
    assert!(na_tela(&mut p)["travado"].as_str().is_some_and(|t| t.contains("restringiu")));
    assert!(resposta(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi" }))["erro"].is_string());
    assert_eq!(enviadas(&f).len(), 0);
    // A pessoa libera o envio à mão, sem ligar o automático.
    certo(&mut p, "aparelho.ligarEnvio", json!({ "ligar": false }));
    assert_eq!((&na_tela(&mut p)["travado"], &na_tela(&mut p)["ligado"]), (&Value::Null, &json!(false)));
}

#[test]
fn sem_whatsapp_volta_para_a_fila_sem_parecer_que_esta_saindo() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let empresa: i64 = p.banco.conexao().query_row("SELECT empresa_id FROM fila WHERE id = 1", [], |l| l.get(0)).unwrap();
    segundo_telefone(&mut p, empresa, "62 3333-0001");
    *f.desfecho.lock().unwrap() = Some(Desfecho::SemWhatsapp);
    assert!(resposta(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi" }))["erro"].is_string());
    assert_eq!(estado(&p, 1), ("rascunho".into(), None));
}

#[test]
fn conta_bloqueada_espera_o_prazo_e_as_outras_esperam_cada_vez_mais() {
    let espera = |p: &Ponte| p.aparelho.religar_em.map(|t| t.saturating_duration_since(Instant::now()).as_secs()).unwrap();
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let mut esperas = vec![];
    for _ in 0..7 {
        f.acontecer(Aconteceu::Terminou);
        p.tocar(agora());
        esperas.push((espera(&p) + 5) / 60);
        p.ligar_aparelho().unwrap();
    }
    assert_eq!(esperas, [1, 2, 4, 8, 16, 30, 30]);
    f.acontecer(Aconteceu::Bloqueou { por: Duration::from_secs(24 * 3600), motivo: "O WhatsApp bloqueou a conta por 24 horas".into() });
    f.acontecer(Aconteceu::Terminou);
    p.tocar(agora());
    assert!(espera(&p) > 23 * 3600);
    // Fechar e abrir o app não encurta a espera.
    std::fs::create_dir_all(&p.caminhos.aparelho).unwrap();
    std::fs::write(p.caminhos.aparelho.join("sessao.db"), "x").unwrap();
    p.comecar_aparelho().unwrap();
    assert!(espera(&p) > 23 * 3600);
}

#[test]
fn resposta_que_nao_se_sabe_se_saiu_espera_a_pessoa_conferir() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    *f.desfecho.lock().unwrap() = None;
    let pedido = json!({ "id": 50, "texto": "R$ 1.500", "arquivo": null, "materialId": null });
    let mandar = |p: &mut Ponte| p.atender(&json!({ "id": 9, "metodo": "resposta.enviar", "parametros": pedido }).to_string());
    let _ = mandar(&mut p);
    let saindo = |p: &mut Ponte| certo(p, "hoje.abrir", json!({}))["respostas"].as_array().unwrap().iter().find(|r| r["id"] == 50).map(|r| r["saindo"].clone());
    assert_eq!(saindo(&mut p).unwrap()["duvida"], json!(false));
    let _ = mandar(&mut p);
    assert_eq!(enviadas(&f).len(), 1, "a segunda não sai enquanto a primeira está no caminho");
    // O app fecha antes da confirmação.
    p.encerrar_aparelho();
    let s = saindo(&mut p).unwrap();
    assert_eq!((&s["duvida"], &s["texto"]), (&json!(true), &json!("R$ 1.500")));
    certo(&mut p, "resposta.conferir", json!({ "id": s["id"], "saiu": true }));
    assert!(saindo(&mut p).is_none(), "respondida");
    assert!(resposta(&mut p, "resposta.conferir", json!({ "id": s["id"], "saiu": true }))["erro"].is_string());
}

#[test]
fn numero_desconhecido_aparece_sem_o_texto_e_vira_cliente_ou_some() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let novos = |p: &mut Ponte| certo(p, "hoje.abrir", json!({}))["numerosNovos"].as_array().unwrap().clone();
    chega(&f, "N1", "5562955550001", "segredo do cliente");
    chega(&f, "N2", "5562955550002", "Oi mãe");
    p.tocar(agora());
    let lista = novos(&mut p);
    let id = |fim: &str| lista.iter().find(|n| n["numero"].as_str().unwrap().ends_with(fim)).unwrap()["id"].clone();
    let guardado: i64 = p.banco.conexao().query_row("SELECT (SELECT count(*) FROM eventos WHERE texto LIKE '%segredo%') + (SELECT count(*) FROM lidas WHERE codigo = 'N1')", [], |l| l.get(0)).unwrap();
    assert_eq!(guardado, 0);
    certo(&mut p, "numero.resolver", json!({ "id": id("0002"), "empresaId": null }));
    let chaves: String = p.banco.conexao().query_row("SELECT group_concat(chave) FROM numeros_novos WHERE ignorado", [], |l| l.get(0)).unwrap();
    assert!(!chaves.contains("55550002"), "de quem não é cliente, o número não fica");
    chega(&f, "N3", "5562955550002", "Mãe?");
    p.tocar(agora());
    assert!(novos(&mut p).iter().all(|n| n["numero"] != "5562955550002"));

    let empresa: i64 = p.banco.conexao().query_row("SELECT empresa_id FROM fila WHERE id = 1", [], |l| l.get(0)).unwrap();
    certo(&mut p, "numero.resolver", json!({ "id": id("0001"), "empresaId": empresa }));
    let hoje = certo(&mut p, "hoje.abrir", json!({}));
    assert!(hoje["respostas"].as_array().unwrap().iter().any(|r| r["empresaId"] == json!(empresa) && r["telefone"] == "5562955550001"));
    assert!(novos(&mut p).iter().all(|n| n["numero"] != "5562955550001"));
}

fn avisar(f: &Falso, codigo: &str, numero: &str, tipo: Tipo, texto: &str) {
    f.acontecer(Aconteceu::Chegou(Recebida { codigo: codigo.into(), numero: Some(numero.into()), lid: None, minha: false, em: chrono::Utc::now(), tipo, texto: texto.into(), midia: None }));
}

#[test]
fn entregue_e_lida_aparecem_mesmo_se_o_recibo_chega_antes_do_resultado() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let ids = || f.pedidas.lock().unwrap().iter().filter(|o| matches!(o, Ordem::Enviar(_))).count();
    let ver = |p: &Ponte, texto: &str| -> (bool, bool) {
        p.banco.conexao().query_row("SELECT entregue_em IS NOT NULL, lida_em IS NOT NULL FROM eventos WHERE tipo = 'mensagemEnviada' AND texto = ?1", [texto], |l| Ok((l.get(0)?, l.get(1)?))).unwrap()
    };
    let recibo = |codigo: &str, lida| f.acontecer(Aconteceu::Recibo { codigos: vec![codigo.into()], lida, em: chrono::Utc::now() });
    let codigo = |p: &Ponte, texto: &str| -> String {
        p.banco.conexao().query_row("SELECT codigo FROM lidas l JOIN eventos v ON v.id = l.evento_id WHERE v.texto = ?1", [texto], |l| l.get(0)).unwrap()
    };

    // Da fila e da conversa.
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    *f.desfecho.lock().unwrap() = Some(Desfecho::Saiu { mensagem: "OUTRA".into(), lid: None });
    certo(&mut p, "resposta.enviar", json!({ "id": 50, "texto": "R$ 1.500" }));
    assert_eq!((ids(), ver(&p, "Oi, tudo bem?"), ver(&p, "R$ 1.500")), (2, (false, false), (false, false)));
    recibo(&codigo(&p, "Oi, tudo bem?"), false);
    recibo(&codigo(&p, "R$ 1.500"), true);
    recibo("de outra conversa", true);
    p.tocar(agora());
    assert_eq!((ver(&p, "Oi, tudo bem?"), ver(&p, "R$ 1.500")), ((true, false), (true, true)));

    // Enquanto uma está saindo, o recibo dela espera.
    p.aparelho.saindo.insert(99, Pendente { assunto: Assunto::Resposta(0), empresa: 1, pedido: None, por_ia: None, texto: "Oi de novo".into(), canal: None, arquivo: None });
    recibo("CEDO", true);
    p.tocar(agora());
    f.acontecer(Aconteceu::Resultado { codigo: 99, desfecho: Desfecho::Saiu { mensagem: "CEDO".into(), lid: None } });
    p.tocar(agora());
    assert_eq!((ver(&p, "Oi de novo"), p.aparelho.recibos.len()), ((true, true), 0));
}

#[test]
fn a_mensagem_que_nao_abre_vale_como_resposta_e_e_trocada_quando_chega() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    let falta = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM fila WHERE empresa_id = (SELECT empresa_id FROM fila WHERE id = 1) AND estado = 'rascunho'", [], |l| l.get::<_, u32>(0)).unwrap();
    let recebidas = |p: &Ponte| -> Vec<String> {
        let mut q = p.banco.conexao().prepare("SELECT texto FROM eventos WHERE empresa_id = (SELECT empresa_id FROM fila WHERE id = 1) AND tipo = 'mensagemRecebida' ORDER BY id").unwrap();
        q.query_map([], |l| l.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(falta(&p), 1);

    avisar(&f, "F1", "5562988880001", Tipo::NaoAbriu, "");
    assert!(p.tocar(agora()).contains(&Saida::Respondeu("Barbearia 1".into())));
    assert_eq!((falta(&p), recebidas(&p).len()), (0, 1));
    assert!(recebidas(&p)[0].contains("não conseguiu abrir"));
    // Não é pedido para parar.
    assert_eq!(crate::crm::eventos::sem_retorno(p.banco.conexao()).unwrap().iter().find(|r| r.empresa == "Barbearia 1").map(|r| r.pediu_parar), Some(false));

    // O texto chega depois: entra no lugar, sem avisar a pessoa outra vez. Repetida, não muda nada.
    avisar(&f, "F1", "5562988880001", Tipo::Texto, "Quanto custa?");
    avisar(&f, "F1", "5562988880001", Tipo::NaoAbriu, "");
    let saidas = p.tocar(agora());
    assert!(!saidas.iter().any(|s| matches!(s, Saida::Respondeu(_))));
    assert_eq!(recebidas(&p), ["Quanto custa?"]);

    // A ligação perdida avisa com outras palavras, uma vez só. A de quem não é cliente não aparece.
    let estranhos = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM numeros_novos", [], |l| l.get::<_, u32>(0)).unwrap();
    let antes = estranhos(&p);
    for _ in 0..2 {
        avisar(&f, "ligacao:1", "5562988880001", Tipo::Ligacao, "");
    }
    avisar(&f, "ligacao:2", "5511900000000", Tipo::Ligacao, "");
    let saidas = p.tocar(agora());
    assert_eq!(saidas.iter().filter(|s| matches!(s, Saida::Tarefa { titulo, .. } if titulo == "Barbearia 1 ligou no WhatsApp")).count(), 1);
    assert_eq!(recebidas(&p).len(), 2);
    assert_eq!(estranhos(&p), antes);
}

#[test]
fn se_o_que_nao_abria_era_automatico_os_retornos_voltam() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    let falta = |p: &Ponte| p.banco.conexao().query_row("SELECT count(*) FROM fila WHERE empresa_id = (SELECT empresa_id FROM fila WHERE id = 1) AND estado = 'rascunho'", [], |l| l.get::<_, u32>(0)).unwrap();
    avisar(&f, "F1", "5562988880001", Tipo::NaoAbriu, "");
    p.tocar(agora());
    assert_eq!(falta(&p), 0);
    avisar(&f, "F1", "5562988880001", Tipo::Texto, "Mensagem automática: nosso horário é das 9h às 18h");
    p.tocar(agora());
    assert_eq!(falta(&p), 1);
}

#[test]
fn o_freio_para_o_automatico_e_deixa_enviar_uma_por_uma() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let antes = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-3 days')";
    p.banco.conexao().execute_batch(&format!("WITH RECURSIVE n(i) AS (SELECT 1000 UNION ALL SELECT i + 1 FROM n WHERE i < 1029)
        INSERT INTO empresas (id, nome, nome_normal, criada_em, atualizada_em) SELECT i, 'Loja', 'loja', {antes}, {antes} FROM n;
        INSERT INTO fila (campanha_id, empresa_id, passo, dia, estado, enviado_em) SELECT (SELECT min(id) FROM campanhas), id, 1, '2026-12-01', 'enviado', {antes} FROM empresas WHERE id >= 1000;")).unwrap();
    assert!(na_tela(&mut p)["alerta"].as_str().unwrap().starts_with("nenhuma das últimas 30"));

    // Já ligado quando os números pioram: para sozinho, e nada sai.
    let quando = Ajustes::default().proximo(agora(), None, false, false).unwrap() + Tempo::minutes(10);
    certo(&mut p, "aparelho.ajustar", json!({ "ajustes": { "dias": vec![true; 7], "de": "00:00", "ate": "23:59", "intervalo": 5, "porDia": 10, "aprovar": false, "devagarDesde": null } }));
    envio::Situacao { ligado: true, ..Default::default() }.gravar(&p.banco).unwrap();
    p.aparelho.em_dia = Some(Instant::now());
    p.tocar(quando);
    let tela = na_tela(&mut p);
    assert_eq!((enviadas(&f).len(), &tela["ligado"], &tela["freio"], &tela["alerta"]), (0, &json!(false), &json!(true), &Value::Null));
    assert!(tela["travado"].as_str().unwrap().contains("Mude a primeira mensagem"));

    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    assert_eq!(enviadas(&f).len(), 1);

    // Quem leu e ligou de novo não para outra vez pelas mesmas empresas.
    // O retorno vai para quem recebeu agora há pouco, e a mesma empresa não recebe duas no mesmo dia: ele vence em outro.
    let outro_dia = Ajustes::default().proximo(quando + Tempo::days(1), None, false, false).unwrap();
    p.banco.conexao().execute("UPDATE fila SET dia = ?1 WHERE estado = 'rascunho'", [outro_dia.date().to_string()]).unwrap();
    certo(&mut p, "aparelho.ligarEnvio", json!({ "ligar": true }));
    p.tocar(outro_dia);
    let tela = na_tela(&mut p);
    assert_eq!((enviadas(&f).len(), &tela["ligado"], &tela["travado"]), (2, &json!(true), &Value::Null));
    certo(&mut p, "aparelho.ligarEnvio", json!({ "ligar": false }));
    assert_eq!(na_tela(&mut p)["alerta"], Value::Null);
}

/// Conectado, com a mensagem 1 enviada, o modo automático ligado e a IA respondendo o que o teste mandar, na ordem.
fn sozinho(respostas: Vec<Result<Value, String>>) -> (tempfile::TempDir, Ponte, Falso, mpsc::Receiver<Novidade>, std::sync::Arc<MotorFalso>) {
    let (d, mut p) = ponte();
    povoar(&mut p);
    // Outra empresa já esperava resposta.
    p.banco.conexao().execute("UPDATE eventos SET encerrada_em = em WHERE tipo = 'mensagemRecebida'", []).unwrap();
    let f = conectar(&mut p);
    p.aparelho.em_dia = Some(Instant::now());
    certo(&mut p, "fila.enviar", json!({ "id": 1, "texto": "Oi, tudo bem?" }));
    certo(&mut p, "preferencias.salvar", json!({ "responderComIa": false, "escreverComIa": false }));
    assert!(resposta(&mut p, "aparelho.ligarModo", json!({ "ligar": true }))["erro"].as_str().unwrap().contains("respostas com IA"));
    certo(&mut p, "preferencias.salvar", json!({ "responderComIa": true }));
    certo(&mut p, "aparelho.ajustarModo", json!({ "modo": { "porConversa": 6, "porDia": 60, "aQualquerHora": true, "campanhas": false } }));
    certo(&mut p, "aparelho.ligarModo", json!({ "ligar": true }));
    let motor = std::sync::Arc::new(MotorFalso { respostas: std::sync::Mutex::new(respostas.into_iter().rev().collect()), ..Default::default() });
    p.motor = std::sync::Arc::clone(&motor) as std::sync::Arc<dyn crate::ia::Motor>;
    let recebe = escutar(&mut p);
    (d, p, f, recebe, motor)
}

fn da_ia(mensagem: &str) -> Value {
    json!({ "mensagem": mensagem, "fatos": [], "duvidas": [], "parar": false, "material": 0, "esperar": false })
}

/// O tempo de quem escreve em pedaços já passou.
fn depois() -> NaiveDateTime {
    agora() + Tempo::minutes(1)
}

fn uma<T: rusqlite::types::FromSql>(p: &Ponte, sql: &str) -> T {
    p.banco.conexao().query_row(sql, [], |l| l.get(0)).unwrap()
}

#[test]
fn no_modo_automatico_a_ia_responde_e_fica_marcado() {
    let (_d, mut p, f, _, _) = sozinho(vec![Ok(da_ia("Faço sim! Que tipo de site você procura?"))]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    // A pessoa não é avisada: a IA cuida. E o app espera um pouco, porque pode vir mais.
    assert!(!p.tocar(agora()).iter().any(|s| matches!(s, Saida::Respondeu(_))));
    assert_eq!(certo(&mut p, "hoje.abrir", json!({}))["respostas"][0]["daIa"], true);
    let recebe = escutar(&mut p);
    p.tocar(depois());
    assert!(na_tela(&mut p)["modo"]["agora"].as_str().unwrap().starts_with("Escrevendo para"));
    *f.desfecho.lock().unwrap() = Some(Desfecho::Saiu { mensagem: "3EB0BB".into(), lid: None });
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    let saiu = enviadas(&f);
    assert_eq!((saiu.len(), saiu[1].texto.as_str(), saiu[1].numero.as_str()), (2, "Faço sim! Que tipo de site você procura?", "5562988880001"));
    p.tocar(depois());
    assert_eq!(uma::<i64>(&p, "SELECT por_ia FROM eventos WHERE texto LIKE 'Faço sim%'"), 1);
    assert_eq!(uma::<i64>(&p, "SELECT por_ia FROM eventos WHERE texto = 'Oi, tudo bem?'"), 0);
    assert_eq!(na_tela(&mut p)["modo"]["hoje"], 1);
}

#[test]
fn se_a_conversa_mudou_enquanto_a_ia_pensava_a_resposta_e_descartada() {
    let (_d, mut p, f, recebe, motor) = sozinho(vec![Ok(da_ia("Uma.")), Ok(da_ia("Outra."))]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    p.tocar(depois());
    let pronta = recebe.recv_timeout(Duration::from_secs(5)).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    chega(&f, "R2", "5562988880001", "E blog?");
    p.tocar(agora());
    p.receber(pronta);
    assert_eq!(enviadas(&f).len(), 1);
    p.tocar(depois());
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(enviadas(&f)[1].texto, "Outra.");
    assert!(motor.perguntas.lock().unwrap()[1].material.contains("E blog?"));

    // Desligar enquanto ela pensa também vale.
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(da_ia("Uma."))]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    p.tocar(depois());
    certo(&mut p, "aparelho.ligarModo", json!({ "ligar": false }));
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(enviadas(&f).len(), 1);
}

#[test]
fn o_que_a_ia_nao_sabe_espera_a_pessoa() {
    let mut duvida = da_ia("Vou confirmar.");
    duvida["duvidas"] = json!([{ "pergunta": "Você faz loja virtual?", "decisao": false }]);
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(duvida)]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    p.tocar(depois());
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    let saidas = p.tocar(depois());
    assert!(saidas.iter().any(|s| matches!(s, Saida::Tarefa { titulo, .. } if titulo.ends_with("precisa de você"))));
    let r = &certo(&mut p, "hoje.abrir", json!({}))["respostas"][0];
    assert!(r["passada"].as_str().unwrap().contains("loja virtual") && r["daIa"] == false && r["sugestao"]["duvidas"][0]["pergunta"] == "Você faz loja virtual?");
    assert_eq!(enviadas(&f).len(), 1);
    // A resposta da pessoa sai como dela, e a conversa segue com a IA.
    let id = r["id"].clone();
    certo(&mut p, "resposta.enviar", json!({ "id": id, "texto": "Faço, sim.", "arquivo": null, "materialId": null }));
    assert_eq!(uma::<i64>(&p, "SELECT count(*) FROM empresas WHERE assumida_em IS NOT NULL"), 0);
}

#[test]
fn quem_pede_para_parar_recebe_uma_despedida_e_mais_nada() {
    let (_d, mut p, f, _recebe, motor) = sozinho(vec![]);
    chega(&f, "R1", "5562988880001", "Pare de mandar mensagem");
    let saidas = p.tocar(depois());
    assert!(saidas.iter().any(|s| matches!(s, Saida::Tarefa { titulo, .. } if titulo.ends_with("pediu para parar"))));
    assert_eq!((enviadas(&f)[1].texto.as_str(), motor.perguntas.lock().unwrap().len()), (crate::crm::sozinho::DESPEDIDA, 0));
    assert!(uma::<bool>(&p, "SELECT bloqueada_em IS NOT NULL FROM empresas WHERE id = (SELECT empresa_id FROM fila WHERE id = 1)"));
    chega(&f, "R2", "5562988880001", "ok");
    p.tocar(depois());
    assert_eq!(enviadas(&f).len(), 2);
}

#[test]
fn quem_escreve_no_celular_assume_a_conversa() {
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(da_ia("Faço."))]);
    f.acontecer(Aconteceu::Chegou(Recebida { codigo: "M1".into(), numero: Some("5562988880001".into()), lid: None, minha: true, em: chrono::Utc::now(), tipo: Tipo::Texto, texto: "Aqui é o dono".into(), midia: None }));
    p.tocar(agora());
    std::thread::sleep(Duration::from_millis(1100));
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    // Volta a avisar a pessoa.
    assert!(p.tocar(agora()).iter().any(|s| matches!(s, Saida::Respondeu(_))));
    p.tocar(depois());
    assert!(recebe.try_recv().is_err());
    let r = certo(&mut p, "hoje.abrir", json!({}))["respostas"][0].clone();
    assert_eq!(r["assumida"], true);
    certo(&mut p, "conversa.assumir", json!({ "empresaId": r["empresaId"], "assumir": false }));
    let recebe = escutar(&mut p);
    p.tocar(depois());
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(enviadas(&f)[1].texto, "Faço.");
}

#[test]
fn falha_tres_vezes_e_passa_e_uma_restricao_desliga_o_modo() {
    let (_d, mut p, f, recebe, _) = sozinho(vec![]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    for n in 1..=3 {
        p.sozinho.depois = None;
        p.tocar(depois());
        p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
        assert_eq!(uma::<i64>(&p, "SELECT max(falhas_ia) FROM eventos"), n);
    }
    assert!(uma::<Option<String>>(&p, "SELECT max(passada) FROM eventos").is_some());
    assert_eq!(enviadas(&f).len(), 1);
    f.acontecer(Aconteceu::Restringiu("O WhatsApp limitou a conta".into()));
    p.tocar(agora());
    assert_eq!(na_tela(&mut p)["modo"]["ligado"], false);
}

#[test]
fn resposta_da_ia_que_o_whatsapp_recusa_volta_para_a_pessoa() {
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(da_ia("Faço."))]);
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    p.tocar(depois());
    *f.desfecho.lock().unwrap() = Some(Desfecho::NaoSaiu("sem rede".into()));
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    p.tocar(depois());
    let r = certo(&mut p, "hoje.abrir", json!({}))["respostas"][0].clone();
    assert!(r["passada"].as_str().unwrap().contains("sem rede") && r["sugestao"]["texto"] == "Faço.");
}

#[test]
fn fora_do_horario_espera_e_o_teste_e_a_copia_comecam_desligados() {
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(da_ia("Faço."))]);
    let hoje = agora().date();
    let mut dias = [true; 7];
    dias[chrono::Datelike::weekday(&hoje).num_days_from_monday() as usize] = false;
    certo(&mut p, "aparelho.ajustarModo", json!({ "modo": { "porConversa": 6, "porDia": 60, "aQualquerHora": false, "campanhas": false } }));
    certo(&mut p, "aparelho.ajustar", json!({ "ajustes": { "dias": dias, "de": "09:00", "ate": "18:00", "intervalo": 5, "porDia": 10, "aprovar": true } }));
    chega(&f, "R1", "5562988880001", "Fazem loja?");
    assert!(p.tocar(agora()).iter().any(|s| matches!(s, Saida::Respondeu(_))));
    p.tocar(hoje.and_hms_opt(12, 0, 0).unwrap());
    assert!(recebe.try_recv().is_err() && na_tela(&mut p)["modo"]["agora"].as_str().unwrap().contains("Volta a responder"));

    certo(&mut p, "teste.entrar", json!({ "numero": "11 95555-4444" }));
    assert_eq!(na_tela(&mut p)["modo"]["ligado"], false);
}

#[test]
fn a_ia_escreve_e_envia_a_campanha_so_se_a_pessoa_deixou() {
    let (_d, mut p, f, recebe, _) = sozinho(vec![Ok(json!({ "mensagem": "Oi! Faço sites aqui na cidade. Posso te mostrar um exemplo?", "fatos": [] }))]);
    let modo = json!({ "porConversa": 6, "porDia": 60, "aQualquerHora": true, "campanhas": true });
    assert!(resposta(&mut p, "aparelho.ajustarModo", json!({ "modo": modo }))["erro"].as_str().unwrap().contains("escrita com IA"));
    certo(&mut p, "preferencias.salvar", json!({ "escreverComIa": true }));
    certo(&mut p, "aparelho.ajustarModo", json!({ "modo": modo }));
    // Pedindo aprovação, nada sai nem é escrito.
    p.banco.conexao().execute("UPDATE fila SET estado = 'rascunho', texto = NULL, ia = NULL, aberto_em = NULL WHERE id = 2", []).unwrap();
    let ajustes = |aprovar: bool| json!({ "ajustes": { "dias": vec![true; 7], "de": "00:00", "ate": "23:59", "intervalo": 5, "porDia": 10, "aprovar": aprovar } });
    certo(&mut p, "aparelho.ajustar", ajustes(true));
    certo(&mut p, "aparelho.ligarEnvio", json!({ "ligar": true }));
    // Em feriado o envio não sai: o teste usa um dia útil adiante.
    let mut dia = agora() + Tempo::days(1);
    while (Ajustes { dias: [true; 7], de: "00:00".into(), ate: "23:59".into(), ..Ajustes::default() }).proximo(dia, None, false, false) != Some(dia) {
        dia += Tempo::days(1);
    }
    p.tocar(dia);
    assert!(recebe.try_recv().is_err());
    certo(&mut p, "aparelho.ajustar", ajustes(false));
    let recebe = escutar(&mut p);
    p.tocar(dia);
    p.receber(recebe.recv_timeout(Duration::from_secs(5)).unwrap());
    p.tocar(dia);
    assert_eq!(enviadas(&f)[1].texto, "Oi! Faço sites aqui na cidade. Posso te mostrar um exemplo?");
}
