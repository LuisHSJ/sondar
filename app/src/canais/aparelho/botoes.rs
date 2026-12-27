//! Mensagens com botões ou lista, que robôs de atendimento mandam. Viram texto, com uma opção por linha.

use serde_json::Value;
use whatsapp_rust::waproto::whatsapp as wa;

use crate::crm::robo::BOTAO;

/// As opções de um botão ou item. Mais que isto não cabe numa conversa.
const MAXIMO: usize = 30;

#[derive(Default)]
struct Partes {
    escrito: Vec<String>,
    opcoes: Vec<String>,
}

impl Partes {
    fn diz(&mut self, t: Option<&String>) {
        self.escrito.extend(t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()));
    }

    fn opcao(&mut self, t: Option<&str>) {
        let nome = t.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        if !nome.is_empty() && self.opcoes.len() < MAXIMO && !self.opcoes.contains(&nome) {
            self.opcoes.push(nome);
        }
    }

    fn texto(self) -> Option<String> {
        let linhas: Vec<String> = self.escrito.into_iter().chain(self.opcoes.into_iter().map(|o| format!("{BOTAO}{o}"))).collect();
        (!linhas.is_empty()).then(|| linhas.join("\n"))
    }
}

pub fn texto(m: &wa::Message) -> Option<String> {
    let mut p = Partes::default();
    if let Some(b) = m.buttons_message.as_option() {
        if let Some(wa::message::buttons_message::Header::Text(t)) = &b.header {
            p.diz(Some(t));
        }
        p.diz(b.content_text.as_ref());
        p.diz(b.footer_text.as_ref());
        for x in &b.buttons {
            p.opcao(x.button_text.as_option().and_then(|t| t.display_text.as_deref()));
        }
    } else if let Some(l) = m.list_message.as_option() {
        p.diz(l.title.as_ref());
        p.diz(l.description.as_ref());
        p.diz(l.footer_text.as_ref());
        for x in l.sections.iter().flat_map(|s| &s.rows) {
            p.opcao(x.title.as_deref());
        }
    } else if let Some(t) = m.template_message.as_option() {
        use wa::message::template_message::Format;
        match &t.format {
            Some(Format::InteractiveMessageTemplate(i)) => interativa(&mut p, i),
            Some(Format::HydratedFourRowTemplate(h)) => modelo(&mut p, h),
            _ => modelo(&mut p, t.hydrated_template.as_option()?),
        }
    } else if let Some(i) = m.interactive_message.as_option() {
        interativa(&mut p, i);
    } else {
        return None;
    }
    p.texto()
}

fn modelo(p: &mut Partes, h: &wa::message::template_message::HydratedFourRowTemplate) {
    use wa::{hydrated_template_button::HydratedButton, message::template_message::hydrated_four_row_template::Title};
    if let Some(Title::HydratedTitleText(t)) = &h.title {
        p.diz(Some(t));
    }
    p.diz(h.hydrated_content_text.as_ref());
    p.diz(h.hydrated_footer_text.as_ref());
    for b in &h.hydrated_buttons {
        match &b.hydrated_button {
            Some(HydratedButton::QuickReplyButton(b)) => p.opcao(b.display_text.as_deref()),
            // Abrir um site ou ligar não é responder.
            Some(HydratedButton::UrlButton(b)) => p.diz(b.display_text.as_ref()),
            Some(HydratedButton::CallButton(b)) => p.diz(b.display_text.as_ref()),
            _ => {}
        }
    }
}

fn interativa(p: &mut Partes, i: &wa::message::InteractiveMessage) {
    use wa::message::interactive_message::InteractiveMessage as Forma;
    p.diz(i.header.as_option().and_then(|h| h.title.as_ref()));
    p.diz(i.body.as_option().and_then(|b| b.text.as_ref()));
    p.diz(i.footer.as_option().and_then(|f| f.text.as_ref()));
    if let Some(Forma::NativeFlowMessage(n)) = &i.interactive_message {
        for b in &n.buttons {
            let de: Value = serde_json::from_str(b.button_params_json.as_deref().unwrap_or_default()).unwrap_or_default();
            match b.name.as_deref() {
                Some("quick_reply") => p.opcao(de["display_text"].as_str()),
                Some("single_select") => {
                    for x in de["sections"].as_array().into_iter().flatten().filter_map(|s| s["rows"].as_array()).flatten() {
                        p.opcao(x["title"].as_str());
                    }
                }
                _ => p.diz(de["display_text"].as_str().map(str::to_owned).as_ref()),
            }
        }
    }
}
