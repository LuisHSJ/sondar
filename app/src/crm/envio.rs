//! Quando o app pode enviar sozinho, e qual mensagem vai. Quem fala com o WhatsApp é outro módulo.

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::fila::{self, Item};
use super::{automatica, conversa, listar};
use crate::banco::Banco;

const AJUSTES: &str = "ritmoDoEnvio";
const SITUACAO: &str = "envioAutomatico";
/// Desde quando o freio conta. Muda quando a pessoa lê o aviso e decide continuar.
const FREIO: &str = "freioDesde";
/// Com número novo, o limite do primeiro dia.
const DEVAGAR: u32 = 3;

/// O ritmo que a pessoa escolheu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ajustes {
    /// De segunda a domingo.
    pub dias: [bool; 7],
    /// "09:00"
    pub de: String,
    pub ate: String,
    /// Minutos entre uma mensagem e outra.
    pub intervalo: u32,
    pub por_dia: u32,
    /// Só sai o que a pessoa aprovou.
    pub aprovar: bool,
    /// O número é novo: o limite começa baixo e sobe um por dia de envio, a partir deste momento.
    #[serde(default)]
    pub devagar_desde: Option<String>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self { dias: [true, true, true, true, true, false, false], de: "09:00".into(), ate: "18:00".into(), intervalo: 5, por_dia: 10, aprovar: true, devagar_desde: None }
    }
}

/// Começa desligado. `travado`: por que parou sozinho, até a pessoa ligar de novo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Situacao {
    pub ligado: bool,
    pub travado: Option<String>,
    /// Parou porque quase ninguém respondeu, ou porque muitos pediram para parar.
    pub freio: bool,
}

fn hora(h: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(h, "%H:%M").ok()
}

impl Ajustes {
    pub fn ler(b: &Banco) -> Result<Self> {
        Ok(b.ler_configuracao(AJUSTES)?.unwrap_or_default())
    }

    pub fn gravar(&self, b: &Banco) -> Result<()> {
        ensure!(self.dias.contains(&true), "escolha pelo menos um dia da semana");
        ensure!(matches!((hora(&self.de), hora(&self.ate)), (Some(a), Some(b)) if a < b), "o horário de terminar precisa ser depois do de começar");
        ensure!((2..=240).contains(&self.intervalo), "o intervalo precisa ser de 2 a 240 minutos");
        ensure!((1..=100).contains(&self.por_dia), "o envio automático aceita de 1 a 100 mensagens por dia");
        ensure!(self.devagar_desde.as_deref().is_none_or(|d| DateTime::parse_from_rfc3339(d).is_ok()), "a data de início não é válida");
        b.gravar_configuracao(AJUSTES, self)
    }

    /// Quantas podem sair hoje. `limite`: o de todas as campanhas. Dia sem envio não faz o limite subir.
    pub fn limite_de_hoje(&self, c: &Connection, hoje: NaiveDate, limite: u32) -> Result<u32> {
        let maximo = self.por_dia.min(limite);
        let Some(desde) = &self.devagar_desde else { return Ok(maximo) };
        let desde = DateTime::parse_from_rfc3339(desde).context("a data de início não é válida")?;
        let dias: u32 = c.query_row(
            "SELECT count(DISTINCT date(enviado_em, 'localtime')) FROM fila WHERE estado = 'enviado' AND enviado_em >= ?1 AND enviado_em < ?2",
            params![conversa::utc(desde.to_utc()), fila::inicio_do_dia(hoje)?],
            |l| l.get(0),
        )?;
        Ok(maximo.min(DEVAGAR.saturating_add(dias)))
    }

    /// O primeiro momento permitido a partir de `t`.
    fn permitido(&self, mut t: NaiveDateTime, com_feriados: bool) -> Option<NaiveDateTime> {
        let (de, ate) = (hora(&self.de)?, hora(&self.ate)?);
        for _ in 0..15 {
            let dia = t.date();
            if self.dias[dia.weekday().num_days_from_monday() as usize] && (com_feriados || !fila::feriado(dia)) && t.time() < ate {
                return Some(t.max(dia.and_time(de)));
            }
            t = (dia + Days::new(1)).and_time(NaiveTime::MIN);
        }
        None
    }

    /// Quando dá para responder: agora, ou a partir de quando.
    pub fn aberto(&self, agora: NaiveDateTime) -> Option<NaiveDateTime> {
        self.permitido(agora, true)
    }

    /// Quando sai a próxima. Se já passou, é agora. `ultima`: quando saiu a anterior.
    pub fn proximo(&self, agora: NaiveDateTime, ultima: Option<NaiveDateTime>, completou_o_dia: bool, com_feriados: bool) -> Option<NaiveDateTime> {
        let mut t = ultima.map_or(agora, |u| agora.max(u + Duration::minutes(self.intervalo.into())));
        if completou_o_dia {
            t = t.max((agora.date() + Days::new(1)).and_time(NaiveTime::MIN));
        }
        self.permitido(t, com_feriados)
    }
}

impl Situacao {
    pub fn ler(b: &Banco) -> Result<Self> {
        Ok(b.ler_configuracao(SITUACAO)?.unwrap_or_default())
    }

    pub fn gravar(&self, b: &Banco) -> Result<()> {
        b.gravar_configuracao(SITUACAO, self)
    }

    pub fn travar(b: &Banco, motivo: &str) -> Result<()> {
        Self { travado: Some(motivo.to_owned()), ..Self::default() }.gravar(b)
    }
}

/// Ligado e sem aprovação: o que entra na campanha pode sair sem ninguém ler.
pub fn sai_sozinho(b: &Banco) -> Result<bool> {
    let s = Situacao::ler(b)?;
    Ok(s.ligado && s.travado.is_none() && !Ajustes::ler(b)?.aprovar)
}

/// Quantas das últimas empresas abordadas o freio olha, e com quantas ele já pode dizer algo.
const OLHADAS: u32 = 40;
const POUCAS: u32 = 30;
/// Antes disto, ainda é cedo para esperar a resposta.
const ESPERA: Duration = Duration::hours(48);
const VALE: Days = Days::new(60);
const PEDIRAM: u32 = 3;

/// Por que é melhor parar: muita gente pediu para não receber, ou quase ninguém respondeu.
pub fn freio(b: &Banco) -> Result<Option<String>> {
    let c = b.conexao();
    let agora = Utc::now();
    let desde = b.ler_configuracao::<String>(FREIO)?.unwrap_or_default().max(conversa::utc(agora - VALE));
    let ultimas: Vec<(i64, String)> = listar(
        c,
        "SELECT empresa_id, min(enviado_em) em FROM fila WHERE passo = 1 AND estado = 'enviado' AND enviado_em >= ?1 GROUP BY empresa_id ORDER BY em DESC, empresa_id DESC",
        [desde],
        |l| Ok((l.get(0)?, l.get(1)?)),
    )?;
    let respostas = |empresa: i64, em: &str| {
        listar(c, "SELECT texto FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemRecebida' AND automatica = 0 AND em >= ?2", params![empresa, em], |l| l.get::<_, String>(0))
    };
    let (mut total, mut pediram) = (0, 0);
    for (e, em) in ultimas.iter().take(OLHADAS as usize) {
        total += 1;
        pediram += u32::from(respostas(*e, em)?.iter().any(|t| automatica::pediu_parar(t)));
    }
    if pediram >= PEDIRAM && pediram * 10 >= total {
        return Ok(Some(format!("{pediram} das últimas {total} empresas pediram para não receber mensagens. {MUDE}")));
    }
    let maduras = conversa::utc(agora - ESPERA);
    let (mut total, mut responderam) = (0, 0);
    for (e, em) in ultimas.iter().filter(|(_, em)| *em <= maduras).take(OLHADAS as usize) {
        total += 1;
        responderam += u32::from(!respostas(*e, em)?.is_empty());
    }
    Ok((total >= POUCAS && responderam * 20 < total).then(|| match responderam {
        0 => format!("nenhuma das últimas {total} empresas respondeu. {MUDE}"),
        _ => format!("só {responderam} das últimas {total} empresas respondeu. {MUDE}"),
    }))
}

const MUDE: &str = "Mude a primeira mensagem ou o público antes de continuar";

/// A pessoa leu o aviso: as contas começam de novo.
pub fn soltar_freio(b: &Banco) -> Result<()> {
    b.gravar_configuracao(FREIO, &conversa::utc(Utc::now()))
}

/// O que já saiu hoje, contando as que não se sabe se saíram.
pub fn feitas(c: &Connection, hoje: NaiveDate) -> Result<u32> {
    let inicio = fila::inicio_do_dia(hoje)?;
    let duvidas: u32 = c.query_row("SELECT count(*) FROM fila WHERE estado = 'aberto' AND saida IS NOT NULL AND aberto_em >= ?1", [inicio], |l| l.get(0))?;
    Ok(fila::enviadas(c, hoje)? + duvidas)
}

/// A última mensagem de campanha que saiu, pelo app ou pela pessoa.
pub fn ultima(c: &Connection) -> Result<Option<NaiveDateTime>> {
    let em: Option<String> = c.query_row(
        "SELECT max(coalesce(enviado_em, aberto_em)) FROM fila WHERE estado = 'enviado' OR estado = 'aberto' AND saida IS NOT NULL", [], |l| l.get(0))?;
    Ok(em.and_then(|t| DateTime::parse_from_rfc3339(&t).ok()).map(|t| t.with_timezone(&Local).naive_local()))
}

#[derive(Debug, Default)]
pub struct Escolha {
    pub item: Option<Item>,
    /// Quantas esperam a pessoa: por aprovar, ou com algo que ela precisa resolver.
    pub esperando: u32,
}

/// A próxima que pode sair, na mesma ordem em que a pessoa vê a fila. `da_ia`: a pessoa deixou sair o que a IA escreve, sem ler.
pub fn escolher(c: &Connection, hoje: NaiveDate, aprovar: bool, da_ia: bool, negocio: &str) -> Result<Escolha> {
    let inicio = fila::inicio_do_dia(hoje)?;
    let mut e = Escolha::default();
    for i in fila::do_dia(c, hoje, fila::TODAS, negocio)?.itens.into_iter().filter(|i| !i.aberto) {
        // Sem aprovação, só sai sozinho o texto que a pessoa escreveu. O da IA ela lê antes, a não ser que tenha dispensado.
        let pode = if i.aprovada { i.impedimento.as_ref().is_none_or(|m| m.aprovavel) } else { !aprovar && i.impedimento.is_none() && (da_ia || i.origem != fila::Origem::Ia) };
        if !pode {
            e.esperando += 1;
            continue;
        }
        // Duas campanhas não falam com a mesma empresa no mesmo dia, nem enquanto não se sabe se a outra saiu.
        let ja_falou: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM eventos WHERE empresa_id = ?1 AND tipo = 'mensagemEnviada' AND em >= ?2)
                 OR EXISTS (SELECT 1 FROM fila WHERE empresa_id = ?1 AND estado = 'aberto')
                 OR EXISTS (SELECT 1 FROM respostas_saindo WHERE empresa_id = ?1)", params![i.empresa_id, inicio], |l| l.get(0))?;
        if !ja_falou {
            e.item = Some(i);
            return Ok(e);
        }
    }
    Ok(e)
}

/// "às 10:05", "amanhã às 9:00", "segunda às 9:00".
pub fn dizer(quando: NaiveDateTime, agora: NaiveDateTime) -> String {
    const DIAS: [&str; 7] = ["segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo"];
    let horario = format!("às {}:{:02}", quando.hour(), quando.minute());
    match (quando.date() - agora.date()).num_days() {
        ..=0 => horario,
        1 => format!("amanhã {horario}"),
        2..=6 => format!("{} {horario}", DIAS[quando.weekday().num_days_from_monday() as usize]),
        _ => format!("{} {horario}", quando.format("%d/%m")),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn em(t: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn respeita_dia_horario_intervalo_limite_e_feriado() {
        let a = Ajustes::default();
        let p = |agora: &str, ultima: Option<&str>, cheio: bool| a.proximo(em(agora), ultima.map(em), cheio, false).unwrap();
        // 28/12/2026 é segunda.
        assert_eq!(p("2026-12-28 10:00", None, false), em("2026-12-28 10:00"));
        assert_eq!(p("2026-12-28 10:00", Some("2026-12-28 09:58"), false), em("2026-12-28 10:03"));
        assert_eq!(p("2026-12-28 07:00", None, false), em("2026-12-28 09:00"));
        assert_eq!(p("2026-12-28 18:00", None, false), em("2026-12-29 09:00"));
        assert_eq!(p("2026-12-28 17:58", Some("2026-12-28 17:57"), false), em("2026-12-29 09:00"));
        assert_eq!(p("2026-12-28 10:00", None, true), em("2026-12-29 09:00"));
        // Natal na sexta, e depois o fim de semana.
        assert_eq!(p("2026-12-25 10:00", None, false), em("2026-12-28 09:00"));
        assert_eq!(a.proximo(em("2026-12-25 10:00"), None, false, true), Some(em("2026-12-25 10:00")));
        assert_eq!(dizer(em("2026-12-28 09:00"), em("2026-12-25 10:00")), "segunda às 9:00");
        assert_eq!(dizer(em("2026-12-26 09:05"), em("2026-12-25 10:00")), "amanhã às 9:05");
    }

    /// `n` empresas que receberam a primeira mensagem há `horas`.
    fn abordar(b: &Banco, n: i64, horas: i64) {
        let em = conversa::utc(Utc::now() - Duration::hours(horas));
        let c = b.conexao();
        c.execute("INSERT OR IGNORE INTO campanhas (id, nome, criada_em) VALUES (1, 'x', ?1)", [&em]).unwrap();
        for _ in 0..n {
            let e = super::super::apoio::empresa(b, "Loja");
            c.execute("INSERT INTO fila (campanha_id, empresa_id, passo, dia, estado, enviado_em) VALUES (1, ?1, 1, '2026-12-01', 'enviado', ?2)", params![e, em]).unwrap();
        }
    }

    fn responder(b: &Banco, empresa: i64, texto: &str) {
        super::super::eventos::registrar(b.conexao(), empresa, None, "mensagemRecebida", texto).unwrap();
    }

    #[test]
    fn o_freio_espera_ter_o_que_contar_e_solta_quando_a_pessoa_le() {
        let (_d, b) = super::super::apoio::banco();
        abordar(&b, 29, 72);
        // As de ontem ainda podem responder.
        abordar(&b, 20, 20);
        assert_eq!(freio(&b).unwrap(), None);
        abordar(&b, 1, 72);
        assert!(freio(&b).unwrap().unwrap().starts_with("nenhuma das últimas 30 empresas respondeu"));
        // Resposta automática não é gente.
        responder(&b, 1, "Mensagem automática: nosso horário é das 9h às 18h");
        responder(&b, 2, "Oi, me fala mais");
        assert!(freio(&b).unwrap().unwrap().starts_with("só 1 das últimas 30"));
        responder(&b, 3, "Quanto custa?");
        assert_eq!(freio(&b).unwrap(), None);
        // Três pedidos para parar entre as últimas bastam, sem esperar dois dias.
        for e in 45..=47 {
            responder(&b, e, "Pare de mandar mensagem");
        }
        assert_eq!(freio(&b).unwrap(), None, "3 de 40 ainda é menos de 10%");
        responder(&b, 48, "Não quero receber");
        assert!(freio(&b).unwrap().unwrap().starts_with("4 das últimas 40 empresas pediram"));
        soltar_freio(&b).unwrap();
        assert_eq!(freio(&b).unwrap(), None);
    }

    #[test]
    fn numero_novo_comeca_com_poucas_e_sobe_so_nos_dias_com_envio() {
        let (_d, b) = super::super::apoio::banco();
        let c = b.conexao();
        let hoje = Local::now().date_naive();
        let mut a = Ajustes::default();
        assert_eq!(a.limite_de_hoje(c, hoje, 20).unwrap(), 10);
        a.devagar_desde = Some((Utc::now() - Days::new(30)).to_rfc3339());
        a.gravar(&b).unwrap();
        assert_eq!(a.limite_de_hoje(c, hoje, 20).unwrap(), 3);
        // O que saiu antes de começar, ou hoje, não faz subir.
        abordar(&b, 2, 24 * 40);
        abordar(&b, 1, 0);
        assert_eq!(a.limite_de_hoje(c, hoje, 20).unwrap(), 3);
        abordar(&b, 3, 48);
        abordar(&b, 1, 24 * 5);
        assert_eq!((a.limite_de_hoje(c, hoje, 20).unwrap(), a.limite_de_hoje(c, hoje, 4).unwrap()), (5, 4));
        assert!(Ajustes { devagar_desde: Some("ontem".into()), ..a }.gravar(&b).is_err());
        // O ritmo guardado por uma versão antiga continua valendo.
        let antigo = r#"{"dias":[true,true,true,true,true,false,false],"de":"09:00","ate":"18:00","intervalo":5,"porDia":7,"aprovar":true}"#;
        assert_eq!(serde_json::from_str::<Ajustes>(antigo).unwrap(), Ajustes { por_dia: 7, ..Ajustes::default() });
    }

    #[test]
    fn nao_aceita_ritmo_impossivel() {
        let (_d, b) = super::super::apoio::banco();
        let com = |f: fn(&mut Ajustes)| { let mut a = Ajustes::default(); f(&mut a); a.gravar(&b) };
        assert!(com(|_| {}).is_ok());
        let ruins: [fn(&mut Ajustes); 5] = [|a| a.dias = [false; 7], |a| a.ate = "08:00".into(), |a| a.de = "x".into(), |a| a.intervalo = 0, |a| a.por_dia = 500];
        for f in ruins {
            assert!(com(f).is_err());
        }
        assert_eq!(Situacao::ler(&b).unwrap(), Situacao::default());
    }
}
