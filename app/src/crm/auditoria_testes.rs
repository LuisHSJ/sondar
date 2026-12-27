use chrono::{Local, NaiveDate};
use rusqlite::Connection;

use super::apoio::{banco, empresa};
use super::campanhas::{self, Nova, Passo};
use super::contatos::{self, NovoCanal, Tipo};
use super::{conversa, envio, eventos, fila};

fn hoje() -> NaiveDate {
    Local::now().date_naive()
}
fn fone(c: &Connection, e: i64, f: &str) {
    contatos::salvar_canal(c, None, &NovoCanal::simples(e, None, Tipo::Telefone, f)).unwrap();
}
fn campanha(c: &Connection, passos: &[&str]) -> i64 {
    let passos = passos.iter().map(|t| Passo { dias: if t.starts_with("Oi") { 0 } else { 2 }, texto: (*t).into() }).collect();
    campanhas::salvar(c, None, &Nova { nome: "Sites".into(), oferta: String::new(), passos }).unwrap()
}
fn proxima(c: &Connection) -> Option<i64> {
    envio::escolher(c, hoje(), false, false, "").unwrap().item.map(|i| i.id)
}
fn estado(c: &Connection, id: i64) -> String {
    c.query_row("SELECT estado FROM fila WHERE id = ?1", [id], |l| l.get(0)).unwrap()
}

/// Antes de tudo: com o mesmo texto do telefone o aviso aparece. Sem o nono dígito, devia aparecer igual.
#[test]
fn nono_digito_avisa_repetido() {
    let (_d, b) = banco();
    let c = b.conexao();
    let (a, z) = (empresa(&b, "Loja A"), empresa(&b, "Loja Z"));
    fone(c, a, "62 99999-1234");
    fone(c, z, "62 9999-1234");
    let k = campanha(c, &["Oi, {empresa}!"]);
    campanhas::adicionar(c, k, &[a, z], hoje()).unwrap();
    // A primeira sai sozinha. A segunda é a mesma pessoa.
    let id = proxima(c);
    if let Some(id) = id {
        fila::mandar(c, id, "Oi!", hoje(), 20).unwrap();
        fila::enviei(c, id, hoje()).unwrap();
    }
    assert_eq!((id, proxima(c)), (None, None), "as duas saem sozinhas para o mesmo celular");
}

#[test]
fn controle_telefone_igual_espera_a_pessoa() {
    let (_d, b) = banco();
    let c = b.conexao();
    let (a, z) = (empresa(&b, "Loja A"), empresa(&b, "Loja Z"));
    fone(c, a, "62 99999-1234");
    fone(c, z, "62 99999-1234");
    let k = campanha(c, &["Oi, {empresa}!"]);
    campanhas::adicionar(c, k, &[a, z], hoje()).unwrap();
    assert_eq!(proxima(c), None);
}

#[test]
fn celular_de_estranho_nao_e_o_fixo_da_empresa() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 3222-1234");
    assert!(conversa::do_numero(c, "5562932221234").unwrap().is_empty(), "outra pessoa virou a Loja A");
}

#[test]
fn deixar_para_depois_nao_devolve_quem_respondeu() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 99999-1234");
    let k = campanha(c, &["Oi!"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    fila::abrir(c, id, "Oi!", hoje(), 20).unwrap();
    eventos::registrar(c, a, None, "mensagemRecebida", "Quero sim, quanto custa?").unwrap();
    fila::adiar(c, id, hoje()).unwrap();
    c.execute("UPDATE fila SET dia = ?1", [hoje().to_string()]).unwrap();
    assert_eq!((estado(c, id).as_str(), proxima(c)), ("cancelado", None));
}

#[test]
fn trocar_o_telefone_tira_a_aprovacao() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 99999-1234");
    let k = campanha(c, &["Oi!"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    fila::aprovar(c, &[id], true, hoje(), "").unwrap();
    let canal: i64 = c.query_row("SELECT id FROM canais_contato", [], |l| l.get(0)).unwrap();
    contatos::salvar_canal(c, Some(canal), &NovoCanal::simples(a, None, Tipo::Telefone, "62 98888-0000")).unwrap();
    assert!(envio::escolher(c, hoje(), true, false, "").unwrap().item.is_none(), "sai para um numero que ninguem aprovou");
}

#[test]
fn a_duzentos_e_um_tambem_e_vista() {
    let (_d, b) = banco();
    let c = b.conexao();
    let ids: Vec<i64> = (0..201).map(|n| { let e = empresa(&b, &format!("Loja {n}")); fone(c, e, &format!("62 99999-{n:04}")); e }).collect();
    let k = campanha(c, &["Oi, {empresa}!"]);
    campanhas::adicionar(c, k, &ids, hoje()).unwrap();
    let ultima: i64 = c.query_row("SELECT max(id) FROM fila", [], |l| l.get(0)).unwrap();
    assert_eq!(fila::aprovar(c, &[ultima], true, hoje(), "").unwrap(), 1, "aprovar nao fez nada e nao avisou");
}

/// 200 paradas na frente por falta de algo: a que está pronta e aprovada nunca é escolhida.
#[test]
fn duzentas_paradas_nao_seguram_a_pronta() {
    let (_d, b) = banco();
    let c = b.conexao();
    let ids: Vec<i64> = (0..201).map(|n| { let e = empresa(&b, &format!("Loja {n}")); fone(c, e, &format!("62 99999-{n:04}")); e }).collect();
    let k = campanha(c, &["Oi, {empresa}!"]);
    campanhas::adicionar(c, k, &ids, hoje()).unwrap();
    let ultima: i64 = c.query_row("SELECT max(id) FROM fila", [], |l| l.get(0)).unwrap();
    c.execute("UPDATE fila SET texto = 'Oi {pessoa}' WHERE id <> ?1", [ultima]).unwrap();
    assert_eq!(proxima(c), Some(ultima));
}

#[test]
fn desfazer_tirar_nao_devolve_quem_respondeu() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 99999-1234");
    let k = campanha(c, &["Oi!", "Viu?"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    fila::abrir(c, id, "Oi!", hoje(), 20).unwrap();
    fila::enviei(c, id, hoje()).unwrap();
    let retorno: i64 = c.query_row("SELECT id FROM fila WHERE passo = 2", [], |l| l.get(0)).unwrap();
    fila::pular(c, retorno).unwrap();
    eventos::registrar(c, a, None, "mensagemRecebida", "Obrigado, ja tenho site").unwrap();
    let _ = fila::desfazer(c, retorno);
    assert_ne!(estado(c, retorno), "rascunho", "o retorno volta para quem ja respondeu");
}

/// Duas respostas de verdade antes de qualquer envio. A pessoa marca uma como automática.
#[test]
fn uma_resposta_de_verdade_basta_para_nao_devolver() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 99999-1234");
    let k = campanha(c, &["Oi!"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    eventos::registrar(c, a, None, "mensagemRecebida", "Quero um site, me liga").unwrap();
    eventos::registrar(c, a, None, "mensagemRecebida", "Bom dia").unwrap();
    assert_eq!(estado(c, id), "cancelado");
    let v: i64 = c.query_row("SELECT max(id) FROM eventos WHERE tipo = 'mensagemRecebida'", [], |l| l.get(0)).unwrap();
    eventos::marcar(c, v, true).unwrap();
    assert_eq!((estado(c, id).as_str(), proxima(c)), ("cancelado", None));
}

#[test]
fn telefone_importado_depois_de_aprovar_nao_muda_o_destino() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 3222-1234");
    let k = campanha(c, &["Oi!"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    fila::aprovar(c, &[id], true, hoje(), "").unwrap();
    contatos::acrescentar_canal(c, a, None, "telefone", "5562988880000").unwrap();
    let vai = envio::escolher(c, hoje(), true, false, "").unwrap().item.map(|i| i.telefone.unwrap());
    assert!(vai.is_none() || vai.as_deref() == Some("556232221234"), "{vai:?}");
}

#[test]
fn texto_da_ia_so_sai_depois_de_lido() {
    let (_d, b) = banco();
    let c = b.conexao();
    let a = empresa(&b, "Loja A");
    fone(c, a, "62 99999-1234");
    let k = campanha(c, &["Oi, {empresa}!"]);
    campanhas::adicionar(c, k, &[a], hoje()).unwrap();
    let id = proxima(c).unwrap();
    c.execute("UPDATE fila SET texto = 'Oi da IA', ia = '{}' WHERE id = ?1", [id]).unwrap();
    assert_eq!(proxima(c), None);
    fila::aprovar(c, &[id], true, hoje(), "").unwrap();
    assert_eq!(proxima(c), Some(id));
}

#[test]
fn a_fila_continua_rapida_com_muitas_empresas() {
    let (_d, b) = banco();
    let c = b.conexao();
    let k = campanha(c, &["Oi, {empresa}!"]);
    c.execute_batch(&format!("BEGIN;
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
        INSERT INTO empresas (id, nome, nome_normal, criada_em, atualizada_em) SELECT i, 'Loja ' || i, 'loja ' || i, 'x', 'x' FROM n;
        INSERT INTO canais_contato (empresa_id, tipo, valor) SELECT id, 'telefone', '55629' || (90000000 + id) FROM empresas;
        INSERT INTO fila (campanha_id, empresa_id, passo, dia, estado) SELECT {k}, id, 1, '2026-01-01', 'rascunho' FROM empresas WHERE id <= 1000;
        COMMIT;")).unwrap();
    let antes = std::time::Instant::now();
    assert!(envio::escolher(c, hoje(), true, false, "").unwrap().item.is_none());
    let levou = antes.elapsed();
    eprintln!("escolher entre mil: {levou:?}");
    assert!(levou.as_secs() < 5, "{levou:?}");
}

#[test]
fn hoje_continua_rapido_com_muitas_conversas_no_robo() {
    let (_d, b) = banco();
    let c = b.conexao();
    c.execute_batch("BEGIN;
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000)
        INSERT INTO empresas (id, nome, nome_normal, criada_em, atualizada_em) SELECT i, 'Loja ' || i, 'loja ' || i, 'x', 'x' FROM n;
        INSERT INTO canais_contato (empresa_id, tipo, valor) SELECT id, 'telefone', '55629' || (90000000 + id) FROM empresas;
        INSERT INTO eventos (empresa_id, tipo, texto, em) SELECT id, 'mensagemEnviada', 'Oi!', strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-1 day') FROM empresas;
        INSERT INTO eventos (empresa_id, tipo, texto, em, automatica) SELECT id, 'mensagemRecebida', 'Escolha uma opção:' || char(10) || '1 - Vendas' || char(10) || '2 - Atendente', strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), 1 FROM empresas;
        COMMIT;").unwrap();
    let antes = std::time::Instant::now();
    assert_eq!((super::eventos::no_robo(c).unwrap().len(), super::eventos::respondidas(c).unwrap().len()), (100, 0));
    let levou = antes.elapsed();
    eprintln!("cinco mil no robô: {levou:?}");
    assert!(levou.as_secs() < 5, "{levou:?}");
}
