//! Os motores de IA. Para escrever, cada um recebe um pedido fechado e devolve um JSON no formato pedido, sem ferramentas.
//! Para conversar, usa as ferramentas que o app oferece pelo `servidor`. Nenhum tem acesso ao banco.

pub mod chave;
pub mod claude;
pub mod codex;
mod passos;
mod programa;
pub mod rede;
pub mod servidor;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Com qual IA o app fala, e por onde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Via {
    /// O Claude Code instalado, com o plano da pessoa.
    #[default]
    ClaudeCode,
    /// O Claude por uma chave de API, cobrada por uso.
    Chave,
    /// O Codex instalado, com o plano do ChatGPT da pessoa.
    Codex,
    Openai,
    Gemini,
    Deepseek,
    /// Outro servidor que fala como o da OpenAI, neste computador ou na internet.
    Compativel,
}

impl Via {
    pub const TODAS: [Self; 7] = [Self::ClaudeCode, Self::Chave, Self::Codex, Self::Openai, Self::Gemini, Self::Deepseek, Self::Compativel];

    /// Cobra por uso, e o app sabe quanto.
    pub fn paga(self) -> bool {
        matches!(self, Self::Chave | Self::Openai | Self::Gemini | Self::Deepseek)
    }

    /// O arquivo da chave. Cada empresa tem o seu.
    pub fn segredo(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode | Self::Codex => None,
            Self::Chave => Some("anthropic"),
            Self::Openai => Some("openai"),
            Self::Gemini => Some("gemini"),
            Self::Deepseek => Some("deepseek"),
            Self::Compativel => Some("compativel"),
        }
    }
}

/// Do mais barato ao melhor, com os nomes do Claude. Cada IA tem o seu de cada tamanho.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Modelo {
    Haiku,
    #[default]
    Sonnet,
    Opus,
}

impl Modelo {
    pub fn apelido(self) -> &'static str {
        match self {
            Self::Haiku => "haiku",
            Self::Sonnet => "sonnet",
            Self::Opus => "opus",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pergunta {
    pub modelo: Modelo,
    /// As regras. Nunca leva texto de cliente, de site ou de outra fonte de fora.
    pub regras: String,
    /// O material do pedido, com os dados de fora.
    pub material: String,
    /// JSON Schema da resposta.
    pub formato: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resposta {
    pub valor: Value,
    pub uso: Uso,
}

/// O pedido falhou. O que ele gastou até ali conta do mesmo jeito.
#[derive(Debug, Clone, PartialEq)]
pub struct Falha {
    /// Em palavras para a pessoa.
    pub erro: String,
    pub uso: Option<Uso>,
}

impl From<String> for Falha {
    fn from(erro: String) -> Self {
        Self { erro, uso: None }
    }
}

/// Quantos tokens tem um texto, por alto. Só para quando o pedido parou antes de a IA dizer o número.
fn tokens(letras: usize) -> u64 {
    letras.div_ceil(4) as u64
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Uso {
    pub modelo: String,
    pub lidos: u64,
    pub escritos: u64,
    /// Em milionésimos de dólar, a preço de tabela. Em um plano, sai da franquia.
    pub custo: u64,
    /// Sai da conta da pessoa na empresa da IA.
    pub cobrado: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Condicao {
    Pronto,
    /// Entrou com uma conta que cobra por uso, e não com um plano.
    PorUso,
    SemEntrar,
    NaoInstalado,
    /// A chave de API funciona.
    ComChave,
    SemChave,
    ChaveRecusada,
    /// Sem internet, ou a IA fora do ar.
    SemResposta,
    /// Falta dizer o endereço ou o modelo.
    Incompleto,
}

/// O que uma conversa precisa para começar.
pub struct Abertura {
    pub modelo: Modelo,
    pub regras: String,
    /// O endereço e a senha do servidor de ferramentas.
    pub url: String,
    pub senha: String,
    /// As mesmas ferramentas, para quem não usa o servidor.
    pub ferramentas: Vec<Value>,
    pub usar: servidor::Usar,
}

#[derive(Debug)]
pub enum Fala {
    /// Começou um novo parágrafo, depois de usar uma ferramenta.
    Bloco,
    Texto(String),
    Usou(String),
    /// Uma vez por mensagem enviada, mesmo se o motor fechar no meio.
    Fim { uso: Option<Uso>, erro: Option<String> },
}

pub type Ouvir = Arc<dyn Fn(Fala) + Send + Sync>;

/// Uma conversa aberta. Largar fecha o motor.
pub trait Conversa: Send {
    fn dizer(&mut self, texto: &str) -> Result<(), String>;
    /// Falso se o motor fechou: a próxima mensagem precisa de outra conversa.
    fn aberta(&self) -> bool;
}

pub trait Motor: Send + Sync {
    fn condicao(&self) -> Condicao;
    /// Abre a entrada na conta do plano. Quem entra é a pessoa, no navegador.
    fn entrar(&self) -> Result<(), String> {
        Err("com uma chave não é preciso entrar na conta".into())
    }
    fn perguntar(&self, pergunta: &Pergunta) -> Result<Resposta, Falha>;
    /// O gasto de um pedido que ninguém esperou terminar.
    fn estimar(&self, modelo: Modelo, lidos: u64) -> Uso {
        Uso { modelo: modelo.apelido().into(), lidos, ..Uso::default() }
    }
    fn conversar(&self, abertura: &Abertura, ouvir: Ouvir) -> Result<Box<dyn Conversa>, String>;
}
