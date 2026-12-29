//! O que a pessoa escolhe em Configurações, e onde a janela estava.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::banco::Banco;
use crate::ia::{Modelo, Via};

const CHAVE: &str = "preferencias";
const CHAVE_JANELA: &str = "janela";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tema {
    #[default]
    Sistema,
    Claro,
    Escuro,
}

/// Aumenta tudo que aparece na janela, e não só as letras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TamanhoTexto {
    #[default]
    Normal,
    Grande,
    MuitoGrande,
}

impl TamanhoTexto {
    pub fn escala(self) -> f64 {
        match self {
            Self::Normal => 1.0,
            Self::Grande => 1.15,
            Self::MuitoGrande => 1.3,
        }
    }
}

/// Traz para o app o texto selecionado em qualquer programa. São poucas opções, que não atrapalham a digitação em português.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Atalho {
    Desligado,
    #[default]
    CtrlAltR,
    CtrlAltC,
    CtrlShiftF8,
}

/// Quando o Windows avisa de uma tarefa com hora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AvisoTarefa {
    Desligado,
    #[default]
    NaHora,
    DezMinutos,
    MeiaHora,
    UmaHora,
}

impl AvisoTarefa {
    /// Quantos minutos antes.
    pub fn minutos(self) -> Option<i64> {
        match self {
            Self::Desligado => None,
            Self::NaHora => Some(0),
            Self::DezMinutos => Some(10),
            Self::MeiaHora => Some(30),
            Self::UmaHora => Some(60),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferencias {
    pub nome_negocio: String,
    pub tema: Tema,
    pub manter_na_bandeja: bool,
    /// Segunda pasta para as cópias. Vazia: só no computador.
    pub pasta_copias: String,
    /// O Google pode recusar as consultas. A pessoa pode desligar.
    pub buscar_no_maps: bool,
    /// Mostra as empresas achadas em um mapa. As ruas vêm da internet: só liga depois de a pessoa ler o que sai do computador.
    pub ver_mapa: bool,
    /// Quantas mensagens de campanha por dia.
    pub limite_diario: u32,
    /// Manda dados das empresas para a IA. Só liga depois de a pessoa ler o que é enviado.
    pub escrever_com_ia: bool,
    /// Manda também a conversa com o cliente. Tem a própria permissão.
    pub responder_com_ia: bool,
    /// Deixa a IA consultar os dados do app para conversar. Tem a própria permissão.
    pub assistente_com_ia: bool,
    /// Deixa outros programas de IA deste computador lerem os dados. Só liga depois de a pessoa ler o que eles veem.
    pub consulta_externa: bool,
    pub via_ia: Via,
    pub modelo_ia: Modelo,
    /// O modelo que a pessoa escreveu para cada IA, no lugar do que o app usa.
    pub modelos_ia: BTreeMap<String, String>,
    /// O servidor da IA compatível.
    pub endereco_ia: String,
    /// Quantos tokens a IA pode usar por mês, somando tudo. Zero: sem limite.
    pub limite_ia: u64,
    /// Quantos dólares a IA pode gastar por mês, nas que cobram por uso. Zero: sem limite.
    pub limite_dolares: u64,
    pub atalho: Atalho,
    /// Abre o WhatsApp Web dentro do app e registra as conversas de clientes. Só liga depois de a pessoa ler o risco.
    pub janela_whatsapp: bool,
    pub tamanho_texto: TamanhoTexto,
    /// O menu lateral mostra só os ícones.
    pub barra_recolhida: bool,
    pub aviso_tarefa: AvisoTarefa,
    /// Pergunta ao GitHub, uma vez por dia, se saiu versão nova.
    pub avisar_versao: bool,
    /// Quanto a pessoa quer vender por mês, em centavos. Zero: sem meta.
    pub meta_mes: u64,
}

impl Default for Preferencias {
    fn default() -> Self {
        Self {
            nome_negocio: String::new(),
            tema: Tema::Sistema,
            manter_na_bandeja: true,
            pasta_copias: String::new(),
            buscar_no_maps: true,
            ver_mapa: false,
            limite_diario: 20,
            escrever_com_ia: false,
            responder_com_ia: false,
            assistente_com_ia: false,
            consulta_externa: false,
            via_ia: Via::default(),
            modelo_ia: Modelo::default(),
            modelos_ia: BTreeMap::new(),
            endereco_ia: String::new(),
            limite_ia: 0,
            limite_dolares: 5,
            atalho: Atalho::default(),
            janela_whatsapp: false,
            tamanho_texto: TamanhoTexto::default(),
            barra_recolhida: false,
            aviso_tarefa: AvisoTarefa::default(),
            avisar_versao: true,
            meta_mes: 0,
        }
    }
}

/// Como a via se chama na tela e nos dados.
fn nome_da_via(via: Via) -> &'static str {
    match via {
        Via::ClaudeCode => "claudeCode",
        Via::Chave => "chave",
        Via::Codex => "codex",
        Via::Openai => "openai",
        Via::Gemini => "gemini",
        Via::Deepseek => "deepseek",
        Via::Compativel => "compativel",
    }
}

const MAXIMO_DIARIO: u32 = 100;

pub fn conferir_limite_diario(limite: u32) -> Result<()> {
    anyhow::ensure!((1..=MAXIMO_DIARIO).contains(&limite), "o limite precisa ser de 1 a {MAXIMO_DIARIO} mensagens por dia");
    Ok(())
}

impl Preferencias {
    pub fn ler(banco: &Banco) -> Result<Self> {
        Ok(banco.ler_configuracao(CHAVE)?.unwrap_or_default())
    }

    /// Vazio: o app escolhe.
    pub fn modelo_escrito(&self) -> &str {
        self.modelos_ia.get(nome_da_via(self.via_ia)).map_or("", String::as_str)
    }

    pub fn escrever_modelo(&mut self, modelo: &str) {
        let (via, modelo) = (nome_da_via(self.via_ia).to_owned(), modelo.trim());
        if modelo.is_empty() {
            self.modelos_ia.remove(&via);
        } else {
            self.modelos_ia.insert(via, modelo.to_owned());
        }
    }

    pub fn gravar(&self, banco: &Banco) -> Result<()> {
        banco.gravar_configuracao(CHAVE, self)
    }
}

/// Em pixels físicos: a mesma medida que o Windows usa para os monitores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Janela {
    pub x: i32,
    pub y: i32,
    pub largura: u32,
    pub altura: u32,
    pub maximizada: bool,
}

impl Janela {
    pub fn ler(banco: &Banco) -> Result<Option<Self>> {
        banco.ler_configuracao(CHAVE_JANELA)
    }

    pub fn gravar(&self, banco: &Banco) -> Result<()> {
        banco.gravar_configuracao(CHAVE_JANELA, self)
    }

    /// Verdadeiro se dá para ver e arrastar a janela em algum monitor (x, y, largura, altura).
    pub fn cabe_em(&self, monitores: &[(i32, i32, u32, u32)]) -> bool {
        const VISIVEL: i64 = 100;
        monitores.iter().any(|&(mx, my, ml, ma)| {
            let (x, y) = (i64::from(self.x), i64::from(self.y));
            let (mx, my, ml, ma) = (i64::from(mx), i64::from(my), i64::from(ml), i64::from(ma));
            let sobra = (x + i64::from(self.largura)).min(mx + ml) - x.max(mx);
            sobra >= VISIVEL && y >= my - 8 && y + VISIVEL <= my + ma
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn campo_novo_recebe_o_padrao_ao_ler_dados_antigos() {
        let p: Preferencias = serde_json::from_str(r#"{"tema":"escuro"}"#).unwrap();
        assert_eq!(p, Preferencias { tema: Tema::Escuro, ..Preferencias::default() });
    }

    #[test]
    fn janela_de_um_monitor_desligado_nao_volta() {
        let principal = (0, 0, 1920, 1080);
        let segundo = (1920, 0, 1920, 1080);
        let j = Janela { x: 2200, y: 100, largura: 1100, altura: 740, maximizada: false };
        assert!(j.cabe_em(&[principal, segundo]));
        assert!(!j.cabe_em(&[principal]));
        assert!(!Janela { x: 100, y: 2000, ..j }.cabe_em(&[principal]));
        assert!(!Janela { x: 100, y: -500, ..j }.cabe_em(&[principal]));
    }
}
