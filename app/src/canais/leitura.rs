//! O que a janela do WhatsApp mostra, lido por `leitor.js`. Tudo que chega é dado de fora: conferido aqui, nunca obedecido.

use std::collections::HashSet;

use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Deserialize;

use crate::crm::texto;

/// O app roda isto na página e recebe um texto JSON. A página não ganha nenhuma função do app.
pub const LEITOR: &str = include_str!("leitor.js");

/// Uma conversa cheia não passa disto. Acima, a resposta é descartada.
const TAMANHO: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lado {
    Enviada,
    Recebida,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tipo {
    Texto,
    Audio,
    Imagem,
    Documento,
    Video,
    Contato,
    Figurinha,
    Localizacao,
    /// Chegou, mas o app não conseguiu abrir.
    NaoAbriu,
    /// O cliente ligou, e ninguém atendeu.
    Ligacao,
    Outro,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Mensagem {
    pub codigo: String,
    /// `None`: os sinais da tela não bastaram ou se contradisseram.
    pub lado: Option<Lado>,
    /// Uma data, ou o que o WhatsApp escreve entre as mensagens: "Hoje", "Ontem", "segunda-feira".
    pub dia: Option<String>,
    pub hora: Option<String>,
    pub autor: Option<String>,
    pub tipo: Tipo,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "estado", rename_all = "camelCase")]
pub enum Tela {
    Carregando,
    SemLogin,
    SemConversa,
    /// Grupos não são lidos.
    Grupo,
    /// A página não é mais a que o leitor conhece.
    Mudou,
    Conversa { nome: String, idioma: Option<String>, mensagens: Vec<Mensagem> },
}

/// `resposta` é o que o WebView2 devolve: o texto JSON, dentro de outro texto JSON.
pub fn entender(resposta: &str) -> Option<Tela> {
    if resposta.len() > TAMANHO {
        return None;
    }
    serde_json::from_str(&serde_json::from_str::<String>(resposta).ok()?).ok()
}

impl Mensagem {
    /// Quando a mensagem foi mandada, no minuto. `None` se a página não mostrou o dia.
    pub fn momento(&self, idioma: Option<&str>, hoje: NaiveDate) -> Option<NaiveDateTime> {
        let hora = self.hora.as_deref()?.replace(['\u{202f}', '\u{a0}'], " ");
        let hora = ["%H:%M", "%I:%M %p"].iter().find_map(|f| NaiveTime::parse_from_str(hora.trim(), f).ok())?;
        Some(dia(self.dia.as_deref()?, idioma, hoje)?.and_time(hora))
    }
}

/// A ordem do dia e do mês segue o idioma da página.
fn dia(texto: &str, idioma: Option<&str>, hoje: NaiveDate) -> Option<NaiveDate> {
    let texto = texto.trim().to_lowercase();
    let semana = match texto.as_str() {
        "hoje" | "today" => return Some(hoje),
        "ontem" | "yesterday" => return hoje.pred_opt(),
        "segunda-feira" | "monday" => 0,
        "terça-feira" | "tuesday" => 1,
        "quarta-feira" | "wednesday" => 2,
        "quinta-feira" | "thursday" => 3,
        "sexta-feira" | "friday" => 4,
        "sábado" | "saturday" => 5,
        "domingo" | "sunday" => 6,
        _ => {
            let n: Vec<u32> = texto.split('/').filter_map(|p| p.parse().ok()).collect();
            let [a, b, ano] = n[..] else { return None };
            let americano = idioma.is_some_and(|i| i.eq_ignore_ascii_case("en") || i.eq_ignore_ascii_case("en-us"));
            let (dia, mes) = if americano { (b, a) } else { (a, b) };
            return NaiveDate::from_ymd_opt(i32::try_from(if ano < 100 { ano + 2000 } else { ano }).ok()?, mes, dia);
        }
    };
    // O nome do dia só aparece na última semana: é o mais recente antes de hoje.
    let atras = (hoje.weekday().num_days_from_monday() + 7 - semana - 1) % 7 + 1;
    hoje.checked_sub_days(Days::new(atras.into()))
}

/// O telefone, quando o topo da conversa mostra um número em vez de um nome salvo.
pub fn numero_do_topo(nome: &str) -> Option<String> {
    if !nome.starts_with('+') || !nome.chars().all(|c| c.is_ascii_digit() || "+ -()\u{a0}".contains(c)) {
        return None;
    }
    texto::telefone(nome).ok()?
}

/// Separa o que ainda não foi visto. O código da mensagem serve só para isso.
#[derive(Debug, Default)]
pub struct Vistas(HashSet<String>);

impl Vistas {
    pub fn novas(&mut self, mensagens: Vec<Mensagem>) -> Vec<Mensagem> {
        mensagens.into_iter().filter(|m| !m.codigo.is_empty() && self.0.insert(m.codigo.clone())).collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mensagem(codigo: &str, dia: &str, hora: &str) -> Mensagem {
        let (dia, hora) = (Some(dia.into()), Some(hora.into()));
        Mensagem { codigo: codigo.into(), lado: None, dia, hora, autor: None, tipo: Tipo::Texto, texto: "oi".into() }
    }

    #[test]
    fn entende_o_dia_e_a_hora_de_cada_idioma() {
        // Uma quarta-feira.
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let em = |d: &str, h: &str, i| mensagem("a", d, h).momento(Some(i), hoje).map(|d| d.format("%d/%m %H:%M").to_string());
        assert_eq!(em("05/12/2026", "14:32", "pt").as_deref(), Some("05/12 14:32"));
        assert_eq!(em("12/5/2026", "2:32\u{202f}PM", "en").as_deref(), Some("05/12 14:32"));
        assert_eq!(em("Hoje", "07:38", "pt").as_deref(), Some("23/12 07:38"));
        assert_eq!(em("Ontem", "07:38", "pt").as_deref(), Some("22/12 07:38"));
        assert_eq!(em("segunda-feira", "10:30", "pt").as_deref(), Some("21/12 10:30"));
        assert_eq!(em("quarta-feira", "10:30", "pt").as_deref(), Some("16/12 10:30"));
        assert_eq!(em("quinta-feira", "10:30", "pt").as_deref(), Some("17/12 10:30"));
        assert_eq!(em("31/02/2026", "14:32", "pt"), None);
        assert_eq!(em("gestern", "14:32", "de"), None);
    }

    #[test]
    fn so_um_numero_inteiro_no_topo_vira_telefone() {
        assert_eq!(numero_do_topo("+55 62 99999-1234").as_deref(), Some("5562999991234"));
        assert_eq!(numero_do_topo("Ana +55 62 99999-1234"), None);
        assert_eq!(numero_do_topo("5562999991234"), None, "pode ser um nome salvo");
    }

    #[test]
    fn resposta_estranha_nao_vira_leitura() {
        assert_eq!(entender("null"), None);
        assert_eq!(entender("\"{}\""), None);
        assert_eq!(entender("\"{\\\"estado\\\":\\\"grupo\\\",\\\"versao\\\":1}\""), Some(Tela::Grupo));
    }

    #[test]
    fn a_mesma_mensagem_so_e_nova_uma_vez() {
        let mut v = Vistas::default();
        assert_eq!(v.novas(vec![mensagem("a", "", ""), mensagem("b", "", "")]).len(), 2);
        assert_eq!(v.novas(vec![mensagem("b", "", ""), mensagem("c", "", ""), mensagem("", "", "")]).len(), 1);
    }
}
