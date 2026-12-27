//! Modo de teste: uma cópia separada dos dados, em que toda conversa abre no número que a pessoa escolheu.
//! Enquanto a pasta do teste existir, o app abre nela. Assim, fechar e abrir não sai do teste sem querer.

use std::fs;

use anyhow::{Context, Result, bail};
use rusqlite::OptionalExtension;

use crate::banco::Banco;
use crate::caminhos::Caminhos;
use crate::crm::sozinho::Modo;
use crate::crm::{envio, texto};
use crate::preferencias::Preferencias;

const CHAVE: &str = "numeroDeTeste";

fn do_teste(reais: &Caminhos) -> Caminhos {
    Caminhos::em(reais.raiz.join("teste"))
}

/// O banco em uso: o do teste, se há um em andamento, com o número dele.
pub fn abrir(reais: &Caminhos) -> Result<(Banco, Caminhos, Option<String>)> {
    let teste = do_teste(reais);
    if !teste.raiz.exists() {
        return Ok((Banco::abrir(reais)?, reais.clone(), None));
    }
    // Sem o número, seguir seria abrir a conversa das empresas de verdade.
    let falta = || format!("o modo de teste está incompleto. Para sair dele, feche o app e apague a pasta {}", teste.raiz.display());
    if !teste.banco.is_file() {
        bail!(falta());
    }
    let banco = Banco::abrir(&teste)?;
    let numero = banco.ler_configuracao::<String>(CHAVE)?.with_context(falta)?;
    Ok((banco, teste, Some(numero)))
}

/// Copia os dados de agora para o teste. Nada muda nos de verdade.
pub fn entrar(atual: &Banco, reais: &Caminhos, digitado: &str) -> Result<()> {
    let numero = texto::telefone(digitado)?.context("escreva o número que vai receber as mensagens")?;
    let dona: Option<String> = atual
        .conexao()
        .query_row(
            "SELECT e.nome FROM canais_contato k JOIN empresas e ON e.id = k.empresa_id WHERE k.valor = ?1 LIMIT 1",
            [&numero],
            |l| l.get(0),
        )
        .optional()?;
    if let Some(dona) = dona {
        bail!("esse número é de {dona}, que está no seu cadastro. Use um número seu ou de alguém que saiba do teste");
    }
    // Montado à parte: só vira o teste quando está completo.
    let novo = Caminhos::em(reais.raiz.join("teste-novo"));
    if novo.raiz.exists() {
        fs::remove_dir_all(&novo.raiz).context("não foi possível limpar um teste anterior")?;
    }
    fs::create_dir_all(&novo.copias)?;
    atual.conexao().execute("VACUUM INTO ?1", [novo.banco.to_str().context("o caminho da pasta tem caracteres inválidos")?])?;
    let banco = Banco::abrir(&novo)?;
    banco.gravar_configuracao(CHAVE, &numero)?;
    // As cópias do teste não vão para a segunda pasta da pessoa.
    Preferencias { pasta_copias: String::new(), ..Preferencias::ler(&banco)? }.gravar(&banco)?;
    // O envio automático começa desligado, e o teste tem o próprio login no WhatsApp.
    envio::Situacao::default().gravar(&banco)?;
    Modo::desligar(&banco)?;
    drop(banco);
    fs::rename(&novo.raiz, do_teste(reais).raiz).context("não foi possível preparar o teste")
}

/// Apaga o teste. O banco dele já precisa estar fechado.
pub fn sair(reais: &Caminhos) -> Result<()> {
    let teste = do_teste(reais);
    guardar_uso(reais, &teste).unwrap_or_else(|erro| tracing::warn!(erro = %format!("{erro:#}"), "o gasto da IA no teste não foi somado"));
    let velho = reais.raiz.join("teste-novo");
    if velho.exists() {
        fs::remove_dir_all(&velho)?;
    }
    fs::rename(&teste.raiz, &velho).context("não foi possível fechar os arquivos do teste")?;
    // Se sobrar algo aqui, o próximo teste limpa.
    if let Err(erro) = fs::remove_dir_all(&velho) {
        tracing::warn!(%erro, "sobrou uma parte do teste");
    }
    Ok(())
}

/// O que a IA gastou no teste foi gasto de verdade.
fn guardar_uso(reais: &Caminhos, teste: &Caminhos) -> Result<()> {
    let banco = Banco::abrir(reais)?;
    let c = banco.conexao();
    c.execute("ATTACH ?1 AS teste", [teste.banco.to_str().context("caminho")?])?;
    let r = c.execute("INSERT INTO main.uso_ia SELECT * FROM teste.uso_ia WHERE id > (SELECT coalesce(max(id), 0) FROM main.uso_ia)", []);
    c.execute("DETACH teste", [])?;
    r?;
    Ok(())
}
