use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::arquivos::{self, Anexo};
use super::audios::Audio;
use super::recebidos::Recebido;
use super::robo::{self, Robo};
use super::saindo::{self, Saindo};
use super::{agora, automatica, conversa, exigir, fila, listar, onde_parou, responder, texto};

/// O que a pessoa pode registrar e apagar. O resto é o app que escreve.
pub const MANUAIS: [&str; 6] = ["nota", "ligacao", "mensagemEnviada", "mensagemRecebida", "email", "reuniao"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evento {
    pub id: i64,
    /// Um dos tipos da tabela, ou "tarefa" para uma tarefa concluída.
    pub tipo: String,
    pub texto: String,
    pub em: String,
    /// Resposta automática do WhatsApp do cliente.
    pub automatica: bool,
    pub audio: Option<Audio>,
    /// O arquivo que foi junto.
    pub anexo: Option<Anexo>,
    /// Da mensagem enviada pelo aparelho conectado, quando o WhatsApp contou.
    pub entregue_em: Option<String>,
    pub lida_em: Option<String>,
    /// A IA enviou sem ninguém ler antes.
    pub por_ia: bool,
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Evento>> {
    listar(
        c,
        "SELECT v.id AS id, v.tipo, v.texto, v.em AS em, v.automatica, a.estado, a.motivo, a.som IS NOT NULL, a.som IS NOT NULL OR a.chave IS NOT NULL,
            x.nome, x.tipo, x.tamanho, x.miniatura, r.estado, r.motivo, v.entregue_em, v.lida_em, v.por_ia
            FROM eventos v LEFT JOIN audios a ON a.evento_id = v.id LEFT JOIN anexos x ON x.evento_id = v.id LEFT JOIN recebidos r ON r.evento_id = v.id WHERE v.empresa_id = ?1
         UNION ALL SELECT id, 'tarefa', titulo, concluida_em, 0, NULL, NULL, 0, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0 FROM tarefas WHERE empresa_id = ?1 AND concluida_em IS NOT NULL
         ORDER BY em DESC, id DESC LIMIT 500",
        [empresa],
        |l| {
            let estado: Option<String> = l.get(5)?;
            let audio = estado.map(|estado| Ok::<_, rusqlite::Error>(Audio { estado, motivo: l.get(6)?, tem_som: l.get(7)?, repete: l.get(8)? })).transpose()?;
            let nome: Option<String> = l.get(9)?;
            let anexo = nome
                .map(|nome| Ok::<_, rusqlite::Error>(Anexo { nome, foto: l.get::<_, String>(10)? == arquivos::FOTO, tamanho: l.get(11)?, miniatura: arquivos::na_tela(l.get(12)?),
                    recebido: l.get::<_, Option<String>>(13)?.map(|estado| Ok::<_, rusqlite::Error>(Recebido { estado, motivo: l.get(14)? })).transpose()? }))
                .transpose()?;
            Ok(Evento { id: l.get(0)?, tipo: l.get(1)?, texto: l.get(2)?, em: l.get(3)?, automatica: l.get(4)?, audio, anexo, entregue_em: l.get(15)?, lida_em: l.get(16)?, por_ia: l.get(17)? })
        },
    )
}

/// Registro feito pela pessoa. Verdadeiro se parece resposta automática.
pub fn registrar(c: &Connection, empresa: i64, negocio: Option<i64>, tipo: &str, escrito: &str) -> Result<bool> {
    if !MANUAIS.contains(&tipo) {
        bail!("esse tipo de registro não existe");
    }
    let escrito = texto::limpo(escrito).context("escreva o que aconteceu")?;
    let automatica = tipo == "mensagemRecebida" && automatica::reconhecer(&escrito, None, false);
    anotar(c, empresa, negocio, tipo, &escrito)?;
    if automatica {
        c.execute("UPDATE eventos SET automatica = 1 WHERE id = ?1", [c.last_insert_rowid()])?;
    } else if tipo == "mensagemRecebida" {
        fila::respondeu(c, empresa)?;
    }
    Ok(automatica)
}

/// A pessoa corrige o que o app achou da resposta. O retorno da campanha acompanha.
pub fn marcar(c: &Connection, id: i64, automatica: bool) -> Result<()> {
    let n = c.execute("UPDATE eventos SET automatica = ?2 WHERE id = ?1 AND tipo = 'mensagemRecebida'", params![id, automatica])?;
    exigir(n, "a resposta")?;
    let empresa = c.query_row("SELECT empresa_id FROM eventos WHERE id = ?1", [id], |l| l.get(0))?;
    if automatica { fila::voltar_a_esperar(c, empresa) } else { fila::respondeu(c, empresa) }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resposta {
    pub id: i64,
    pub empresa_id: i64,
    pub empresa: String,
    pub texto: String,
    pub em: String,
    /// Por onde responder no WhatsApp: o telefone que escreveu, quando se sabe.
    pub canal_id: Option<i64>,
    pub telefone: Option<String>,
    /// A resposta que o app mandou e ainda não foi confirmada.
    pub saindo: Option<Saindo>,
    pub pediu_parar: bool,
    /// O que a IA sugeriu responder.
    pub sugestao: Option<responder::Sugestao>,
    /// A mensagem é de um robô, com as opções que ele deu.
    pub robo: Option<Robo>,
    /// A pessoa respondia a um robô, e quem escreveu agora parece gente.
    pub assumiu: bool,
    /// O modo automático está cuidando desta. Na já respondida: foi ele quem respondeu.
    pub da_ia: bool,
    /// Por que ele deixou para a pessoa.
    pub passada: Option<String>,
    /// A pessoa disse que cuida da conversa.
    pub assumida: bool,
}

/// De `empresas e`, a última mensagem de gente que espera resposta, em `v`.
pub(super) const ESPERAM: &str = "FROM empresas e JOIN eventos v ON v.id = (
            SELECT id FROM eventos WHERE empresa_id = e.id AND tipo = 'mensagemRecebida' AND automatica = 0 ORDER BY em DESC, id DESC LIMIT 1)
         WHERE v.encerrada_em IS NULL AND e.bloqueada_em IS NULL
            AND NOT EXISTS (SELECT 1 FROM eventos d WHERE d.empresa_id = e.id AND (d.em, d.id) > (v.em, v.id)
                AND d.tipo IN ('mensagemEnviada', 'ligacao', 'email', 'reuniao', 'ganho', 'perdido'))
            AND NOT EXISTS (SELECT 1 FROM tarefas WHERE empresa_id = e.id AND concluida_em IS NULL AND criada_em >= v.em)";

/// Respostas de clientes que ninguém respondeu, adiou com uma tarefa nem encerrou. As mais antigas primeiro.
pub fn sem_retorno(c: &Connection) -> Result<Vec<Resposta>> {
    let mut lista = com_saindo(c, listar(
        c,
        &format!("SELECT v.id, e.id, e.nome, v.texto, v.em, {CANAL}, v.sugestao, (SELECT valor FROM canais_contato WHERE id = {CANAL}), v.passada, e.assumida_em IS NOT NULL {ESPERAM}
         ORDER BY v.em, v.id LIMIT 100", CANAL = por_onde()),
        [],
        |l| {
            let texto: String = l.get(3)?;
            let pediu_parar = automatica::pediu_parar(&texto);
            Ok(Resposta { id: l.get(0)?, empresa_id: l.get(1)?, empresa: l.get(2)?, texto, em: l.get(4)?, canal_id: l.get(5)?, telefone: l.get(7)?, saindo: None, pediu_parar, sugestao: responder::ler(l.get(6)?), robo: None, assumiu: false, da_ia: false, passada: l.get(8)?, assumida: l.get(9)? })
        },
    )?)?;
    for r in &mut lista {
        r.assumiu = conversa::com_robo(c, r.empresa_id, &r.em)?;
    }
    Ok(lista)
}

/// Conversas paradas no menu de um robô, ou numa IA que atende. As mais recentes primeiro. Só o que chegou depois da última mensagem enviada.
pub fn no_robo(c: &Connection) -> Result<Vec<Resposta>> {
    let chegaram: Vec<Resposta> = listar(
        c,
        &format!("SELECT v.id, e.id, e.nome, v.texto, v.em, {CANAL}, (SELECT valor FROM canais_contato WHERE id = {CANAL}) FROM eventos v JOIN empresas e ON e.id = v.empresa_id
         WHERE v.tipo = 'mensagemRecebida' AND v.automatica = 1 AND v.encerrada_em IS NULL AND e.bloqueada_em IS NULL AND v.em >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1)
            AND EXISTS (SELECT 1 FROM eventos m WHERE m.empresa_id = e.id AND m.tipo = 'mensagemEnviada' AND (m.em, m.id) < (v.em, v.id))
            AND NOT EXISTS (SELECT 1 FROM eventos d WHERE d.empresa_id = e.id AND (d.em, d.id) > (v.em, v.id)
                AND (d.tipo IN ('mensagemEnviada', 'ligacao', 'email', 'reuniao', 'ganho', 'perdido') OR d.tipo = 'mensagemRecebida' AND d.automatica = 0))
            AND NOT EXISTS (SELECT 1 FROM eventos d WHERE d.empresa_id = e.id AND d.encerrada_em IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM eventos s WHERE s.empresa_id = e.id AND s.tipo = 'mensagemEnviada' AND (s.em, s.id) > (d.em, d.id)))
            AND NOT EXISTS (SELECT 1 FROM tarefas WHERE empresa_id = e.id AND concluida_em IS NULL AND criada_em >= v.em)
         ORDER BY v.em DESC, v.id DESC LIMIT 500", CANAL = por_onde()),
        [format!("-{A_VISTA} days")],
        |l| {
            let texto: String = l.get(3)?;
            let robo = robo::ler(&texto);
            Ok(Resposta { id: l.get(0)?, empresa_id: l.get(1)?, empresa: l.get(2)?, texto, em: l.get(4)?, canal_id: l.get(5)?, telefone: l.get(6)?, saindo: None, pediu_parar: false, sugestao: None, robo, assumiu: false, da_ia: false, passada: None, assumida: false })
        },
    )?;
    // O robô manda várias seguidas: vale a última que dá opções. Sem nenhuma, a última que espera algo.
    let mut lista: Vec<Resposta> = vec![];
    for r in chegaram.into_iter().filter(|r| r.robo.is_some()) {
        let com_opcoes = |r: &Resposta| r.robo.as_ref().is_some_and(|x| !x.opcoes.is_empty());
        match lista.iter_mut().find(|x| x.empresa_id == r.empresa_id) {
            None => lista.push(r),
            Some(x) if !com_opcoes(x) && com_opcoes(&r) => *x = r,
            Some(_) => {}
        }
    }
    lista.truncate(100);
    com_saindo(c, lista)
}

/// O telefone que escreveu, ou o melhor da empresa.
pub(super) fn por_onde() -> String {
    format!("coalesce(v.canal_id, ({}))", fila::MELHOR_CANAL)
}

fn com_saindo(c: &Connection, mut lista: Vec<Resposta>) -> Result<Vec<Resposta>> {
    for r in &mut lista {
        r.saindo = saindo::da_empresa(c, r.empresa_id)?;
    }
    Ok(lista)
}

/// Por quantos dias uma conversa já respondida fica à vista.
const A_VISTA: u32 = 14;

/// Conversas em que a última palavra foi da pessoa. As mais recentes primeiro. `texto` e `em` são da última mensagem enviada,
/// e `id` é da última recebida, que é por onde se responde e se encerra. A de um robô só conta se a pessoa respondeu a ele.
pub fn respondidas(c: &Connection) -> Result<Vec<Resposta>> {
    com_saindo(c, listar(
        c,
        &format!("SELECT v.id, e.id, e.nome, m.texto, m.em, {CANAL}, v.texto, (SELECT valor FROM canais_contato WHERE id = {CANAL}), e.assumida_em IS NOT NULL, m.por_ia FROM empresas e
         JOIN eventos v ON v.id = (SELECT id FROM eventos WHERE empresa_id = e.id AND tipo = 'mensagemRecebida' AND (automatica = 0 OR EXISTS (
                SELECT 1 FROM eventos s WHERE s.empresa_id = e.id AND s.tipo = 'mensagemEnviada' AND (s.em, s.id) > (eventos.em, eventos.id) AND NOT EXISTS (SELECT 1 FROM fila WHERE evento_id = s.id)))
            ORDER BY em DESC, id DESC LIMIT 1)
         JOIN eventos m ON m.id = (SELECT id FROM eventos WHERE empresa_id = e.id AND tipo = 'mensagemEnviada' ORDER BY em DESC, id DESC LIMIT 1)
         WHERE v.encerrada_em IS NULL AND e.bloqueada_em IS NULL AND (m.em, m.id) > (v.em, v.id) AND m.em >= strftime('%Y-%m-%dT%H:%M:%SZ', 'now', ?1)
            AND NOT EXISTS (SELECT 1 FROM eventos d WHERE d.empresa_id = e.id AND (d.em, d.id) > (v.em, v.id) AND (d.tipo IN ('ganho', 'perdido') OR d.encerrada_em IS NOT NULL))
         ORDER BY m.em DESC, m.id DESC LIMIT 50", CANAL = por_onde()),
        [format!("-{A_VISTA} days")],
        |l| {
            let pediu_parar = automatica::pediu_parar(&l.get::<_, String>(6)?);
            Ok(Resposta { id: l.get(0)?, empresa_id: l.get(1)?, empresa: l.get(2)?, texto: l.get(3)?, em: l.get(4)?, canal_id: l.get(5)?, telefone: l.get(7)?, saindo: None, pediu_parar, sugestao: None, robo: None, assumiu: false, da_ia: l.get(9)?, passada: None, assumida: l.get(8)? })
        },
    )?)
}

/// Não precisa de resposta.
pub fn encerrar(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("UPDATE eventos SET encerrada_em = ?2 WHERE id = ?1 AND tipo = 'mensagemRecebida'", params![id, agora()])?, "a resposta")
}

/// Desfaz o encerrar: a conversa volta para a lista.
pub fn reabrir(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("UPDATE eventos SET encerrada_em = NULL WHERE id = ?1 AND tipo = 'mensagemRecebida'", [id])?, "a resposta")
}

pub(super) fn anotar(c: &Connection, empresa: i64, negocio: Option<i64>, tipo: &str, escrito: &str) -> Result<()> {
    c.prepare_cached("INSERT INTO eventos (empresa_id, negocio_id, tipo, texto, em) VALUES (?1, ?2, ?3, ?4, ?5)")?
        .execute(params![empresa, negocio, tipo, escrito, agora()])?;
    Ok(())
}

pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    let tipos = MANUAIS.map(|t| format!("'{t}'")).join(",");
    let apagado: Option<(i64, String)> = c
        .query_row(&format!("DELETE FROM eventos WHERE id = ?1 AND tipo IN ({tipos}) RETURNING empresa_id, tipo"), [id], |l| Ok((l.get(0)?, l.get(1)?)))
        .optional()?;
    exigir(usize::from(apagado.is_some()), "o registro")?;
    if let Some((empresa, _)) = apagado.as_ref().filter(|(_, tipo)| tipo.starts_with("mensagem")) {
        onde_parou::esquecer(c, *empresa)?;
    }
    match apagado {
        // O retorno que ela cancelou volta a valer.
        Some((empresa, tipo)) if tipo == "mensagemRecebida" => fila::voltar_a_esperar(c, empresa),
        _ => Ok(()),
    }
}
