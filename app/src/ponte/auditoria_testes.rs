use chrono::{Days, Local, NaiveDateTime};
use serde_json::json;

use super::testes::{certo, conectar, ponte, povoar};
use crate::canais::aparelho::{Aconteceu, Desfecho, Ordem, Recebida};
use crate::canais::leitura::Tipo;

fn agora() -> NaiveDateTime {
    Local::now().naive_local()
}

/// Sexta à noite, tarefa na segunda às 9h: se nada pede para acordar, o app só olha quando o relógio das cópias vencer.
#[test]
fn o_aviso_acorda_depois_do_fim_de_semana() {
    let (_d, mut p) = ponte();
    let dia = (Local::now().date_naive() + Days::new(3)).to_string();
    certo(&mut p, "tarefa.salvar", json!({ "id": null, "empresaId": null, "titulo": "Ligar", "dia": dia, "hora": "09:00" }));
    p.tocar(agora());
    assert!(p.acordar_em().is_some_and(|t| t.as_secs() <= 60), "{:?}", p.acordar_em());
}

/// A resposta de um estranho com celular 9 3222-1234 cai na empresa com fixo 3222-1234, e a resposta da pessoa vai para o fixo.
#[test]
fn estranho_nao_cancela_nem_entra_na_empresa_do_fixo() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    let b = p.banco.conexao();
    let e: i64 = b.query_row("SELECT empresa_id FROM fila WHERE id = 1", [], |l| l.get(0)).unwrap();
    b.execute("UPDATE canais_contato SET valor = '556232221234' WHERE empresa_id = ?1 AND tipo = 'telefone'", [e]).unwrap();
    f.acontecer(Aconteceu::Chegou(Recebida { codigo: "X1".into(), numero: Some("5562932221234".into()), lid: None, minha: false, em: chrono::Utc::now(), tipo: Tipo::Texto, texto: "Mae, cheguei".into(), midia: None }));
    p.tocar(agora());
    let c = p.banco.conexao();
    let quantas: i64 = c.query_row("SELECT count(*) FROM eventos WHERE texto = 'Mae, cheguei'", [], |l| l.get(0)).unwrap();
    let fila: String = c.query_row("SELECT estado FROM fila WHERE id = 1", [], |l| l.get(0)).unwrap();
    let v: i64 = p.banco.conexao().query_row("SELECT max(id) FROM eventos WHERE tipo = 'mensagemRecebida'", [], |l| l.get(0)).unwrap();
    let _ = p.atender(&json!({ "id": 7, "metodo": "resposta.enviar", "parametros": { "id": v, "texto": "Oi", "arquivo": null, "materialId": null } }).to_string());
    let para: Vec<String> = f.pedidas.lock().unwrap().iter().filter_map(|o| if let Ordem::Enviar(x) = o { Some(x.numero.clone()) } else { None }).collect();
    assert_eq!((quantas, fila.as_str()), (0, "rascunho"), "resposta foi para {para:?}");
}

/// Fecha o negócio enquanto a mensagem sai, ela sai, e a pessoa reabre.
#[test]
fn a_que_saiu_enquanto_o_negocio_fechava_nao_volta_a_fila() {
    let (_d, mut p) = ponte();
    povoar(&mut p);
    let f = conectar(&mut p);
    *f.desfecho.lock().unwrap() = None;
    let e: i64 = p.banco.conexao().query_row("SELECT empresa_id FROM fila WHERE id = 1", [], |l| l.get(0)).unwrap();
    certo(&mut p, "negocio.salvar", json!({ "id": null, "negocio": { "empresaId": e, "titulo": "Site", "valorCentavos": 100, "etapaId": 1 } }));
    let n: i64 = p.banco.conexao().query_row("SELECT max(id) FROM negocios", [], |l| l.get(0)).unwrap();
    p.atender(&json!({ "id": 9, "metodo": "fila.enviar", "parametros": { "id": 1, "texto": "Oi, tudo bem?" } }).to_string());
    certo(&mut p, "negocio.fechar", json!({ "id": n, "ganho": true, "motivo": "", "valorCentavos": 100, "falarEmMeses": null }));
    let codigo = f.pedidas.lock().unwrap().iter().find_map(|o| if let Ordem::Enviar(x) = o { Some(x.codigo) } else { None }).unwrap();
    f.acontecer(Aconteceu::Resultado { codigo, desfecho: Desfecho::Saiu { mensagem: "M1".into(), lid: None } });
    p.tocar(agora());
    certo(&mut p, "negocio.reabrir", json!({ "id": n }));
    let s: (String, Option<String>) = p.banco.conexao().query_row("SELECT estado, saida FROM fila WHERE id = 1", [], |l| Ok((l.get(0)?, l.get(1)?))).unwrap();
    assert!(s.0 == "enviado" || s.0 == "cancelado", "{s:?}");
}
