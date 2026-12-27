//! Avisa, pelo Windows, que está na hora de uma tarefa.

use std::collections::HashSet;
use std::time::Duration;

use anyhow::Result;
use chrono::{Days, NaiveDateTime, TimeDelta};

use super::{Ponte, Saida};
use crate::crm::tarefas::{self, Tarefa};
use crate::preferencias::Preferencias;

/// Enquanto o computador dorme, a espera não conta. Conferindo a cada minuto, o aviso sai logo que ele acorda.
const CONFERIR: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Lembretes {
    /// A última conferência. O que venceu antes de o app abrir já aparece em Hoje e não vira aviso.
    visto_ate: Option<NaiveDateTime>,
    avisadas: HashSet<(i64, NaiveDateTime)>,
    proximo: Option<NaiveDateTime>,
    ligado: bool,
}

impl Lembretes {
    pub(super) fn acordar_em(&self) -> Option<Duration> {
        // Mesmo sem tarefa para hoje: o computador pode dormir na sexta e acordar na segunda.
        let falta = self.proximo.map(|p| (p - chrono::Local::now().naive_local()).to_std().unwrap_or_default());
        self.ligado.then(|| falta.unwrap_or(CONFERIR).min(CONFERIR))
    }
}

impl Ponte {
    pub(super) fn avisar_tarefas(&mut self, agora: NaiveDateTime) -> Result<()> {
        let de = self.lembretes.visto_ate.replace(agora).unwrap_or(agora);
        self.lembretes.proximo = None;
        let antes = Preferencias::ler(&self.banco)?.aviso_tarefa.minutos().map(TimeDelta::minutes);
        self.lembretes.ligado = antes.is_some();
        let Some(antes) = antes else { return Ok(()) };
        let mut na_hora = vec![];
        for (tarefa, hora) in tarefas::com_hora(self.banco.conexao(), de.date(), agora.date() + Days::new(1))? {
            // Quem marca em cima da hora perde o aviso antecipado, e recebe o da hora.
            let momentos = [hora - antes, hora];
            let chave = (tarefa.id, hora);
            if momentos.iter().any(|m| de < *m && *m <= agora) {
                if self.lembretes.avisadas.insert(chave) {
                    na_hora.push((tarefa, hora));
                }
            } else if !self.lembretes.avisadas.contains(&chave) {
                let proximo = momentos.into_iter().filter(|m| *m > agora).min();
                self.lembretes.proximo = self.lembretes.proximo.into_iter().chain(proximo).min();
            }
        }
        self.saidas.extend(aviso(&na_hora, agora));
        Ok(())
    }
}

fn aviso(tarefas: &[(Tarefa, NaiveDateTime)], agora: NaiveDateTime) -> Option<Saida> {
    match tarefas {
        [] => None,
        [(t, hora)] => {
            let quando = quando(*hora, agora);
            let texto = t.empresa.as_ref().map_or_else(|| format!("{quando}."), |e| format!("{quando}. {e}"));
            Some(Saida::Tarefa { titulo: t.titulo.clone(), texto })
        }
        varias => {
            let linhas = varias.iter().map(|(t, hora)| {
                let empresa = t.empresa.as_ref().map(|e| format!(", {e}")).unwrap_or_default();
                format!("{} {}{empresa}", hora.format("%H:%M"), t.titulo)
            });
            Some(Saida::Tarefa { titulo: format!("{} tarefas esperando você", varias.len()), texto: linhas.collect::<Vec<_>>().join("\n") })
        }
    }
}

fn quando(hora: NaiveDateTime, agora: NaiveDateTime) -> String {
    let as_horas = hora.format("%H:%M");
    match (hora - agora).num_seconds() {
        // Falta mais de um minuto: arredonda, porque a conferência pode passar uns segundos do momento.
        falta if falta > 60 => match (falta + 30) / 60 {
            60 => format!("Às {as_horas}, daqui a 1 hora"),
            minutos => format!("Às {as_horas}, daqui a {minutos} minutos"),
        },
        falta if falta > -120 => format!("Agora, às {as_horas}"),
        _ if hora.date() == agora.date() => format!("Estava marcada para {as_horas}"),
        _ => format!("Estava marcada para {}, {as_horas}", hora.format("%d/%m")),
    }
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    use super::super::testes::{certo, ponte};
    use super::*;

    fn as_(hora: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("2026-12-28 {hora}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn avisos(p: &mut Ponte, hora: &str) -> Vec<(String, String)> {
        p.tocar(as_(hora)).into_iter().filter_map(|s| if let Saida::Tarefa { titulo, texto } = s { Some((titulo, texto)) } else { None }).collect()
    }

    fn marcar(p: &mut Ponte, titulo: &str, hora: Option<&str>) {
        certo(p, "tarefa.salvar", json!({ "id": null, "empresaId": null, "titulo": titulo, "dia": "2026-12-28", "hora": hora }));
    }

    fn um(titulo: &str, texto: &str) -> Vec<(String, String)> {
        vec![(titulo.into(), texto.into())]
    }

    #[test]
    fn avisa_uma_vez_na_hora_e_logo_que_o_computador_acorda() {
        let (_d, mut p) = ponte();
        marcar(&mut p, "Já passou", Some("08:00"));
        marcar(&mut p, "Ligar", Some("15:00"));
        marcar(&mut p, "Visita", Some("16:00"));
        marcar(&mut p, "Proposta", Some("16:30"));
        marcar(&mut p, "Sem hora", None);
        assert!(avisos(&mut p, "09:00:00").is_empty());
        assert_eq!(p.lembretes.proximo, Some(as_("15:00:00")));
        // Marcada para um horário que já passou não avisa.
        marcar(&mut p, "Atrasada", Some("08:30"));
        assert!(avisos(&mut p, "14:59:59").is_empty());
        assert_eq!(avisos(&mut p, "15:00:00"), um("Ligar", "Agora, às 15:00."));
        assert!(avisos(&mut p, "15:00:01").is_empty());
        assert_eq!(p.lembretes.proximo, Some(as_("16:00:00")));
        assert_eq!(avisos(&mut p, "18:00:00"), um("2 tarefas esperando você", "16:00 Visita\n16:30 Proposta"));
        assert_eq!(p.lembretes.proximo, None);
    }

    #[test]
    fn avisa_antes_se_a_pessoa_pediu_e_a_concluida_nao_avisa() {
        let (_d, mut p) = ponte();
        certo(&mut p, "preferencias.salvar", json!({ "avisoTarefa": "meiaHora" }));
        marcar(&mut p, "Visita", Some("15:00"));
        assert!(avisos(&mut p, "14:00:00").is_empty());
        assert_eq!(avisos(&mut p, "14:30:02"), um("Visita", "Às 15:00, daqui a 30 minutos."));
        // Em cima da hora: o momento de avisar antes já passou.
        marcar(&mut p, "Ligar", Some("14:50"));
        assert!(avisos(&mut p, "14:40:00").is_empty());
        assert_eq!(avisos(&mut p, "14:55:00"), um("Ligar", "Estava marcada para 14:50."));
        assert!(avisos(&mut p, "15:00:00").is_empty());

        marcar(&mut p, "Feita", Some("17:00"));
        p.banco.conexao().execute("UPDATE tarefas SET concluida_em = '2026-12-28T12:00:00Z' WHERE titulo = 'Feita'", []).unwrap();
        assert!(avisos(&mut p, "17:00:00").is_empty());
        marcar(&mut p, "Calada", Some("18:00"));
        certo(&mut p, "preferencias.salvar", json!({ "avisoTarefa": "desligado" }));
        assert!(avisos(&mut p, "18:00:00").is_empty());
        certo(&mut p, "preferencias.salvar", json!({ "avisoTarefa": "naHora" }));
        assert!(avisos(&mut p, "18:01:00").is_empty());
    }
}
