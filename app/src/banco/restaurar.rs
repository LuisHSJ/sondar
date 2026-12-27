//! Voltar a uma cópia. Tudo é montado num banco à parte, criado por este app, e só vale quando está completo.
//!
//! A cópia pode ter vindo de qualquer lugar. Dela só saem linhas de tabelas que o app conhece: nada do que ela traz é executado.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rusqlite::backup::Backup;
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, params_from_iter};

use super::{Banco, Copia, MIGRACOES, conferir, copias_em, eh_futura, migrar};
use crate::caminhos::Caminhos;
use crate::copias;
use crate::crm::envio::{Ajustes, Situacao};
use crate::crm::sozinho::Modo;
use crate::crm::{bloqueios, empresas};
use crate::ponte::BLOQUEADO_ATE;
use crate::preferencias::Preferencias;

const CONFIRA: &str = "Os dados foram restaurados de uma cópia. Confira a fila antes de ligar: ela pode ter mensagens que já saíram";

/// Um banco ainda fora de uso. Se não for aproveitado, o arquivo é apagado.
struct Montado {
    banco: Option<Banco>,
    arquivo: PathBuf,
}

impl Montado {
    fn banco(&self) -> Result<&Banco> {
        self.banco.as_ref().context("a cópia preparada já foi fechada")
    }
}

impl Drop for Montado {
    fn drop(&mut self) {
        drop(self.banco.take());
        let _ = fs::remove_file(&self.arquivo);
    }
}

impl Banco {
    /// Troca todos os dados pelos da cópia, de uma vez. Se algo falhar antes, os de agora ficam como estão. Antes de trocar, eles vão para outra cópia.
    /// Continua valendo o que é deste computador: pedidos de parada, permissões, limites e o gasto da IA.
    pub fn restaurar(&mut self, arquivo: &Path) -> Result<()> {
        let novo = montar(arquivo, &self.pasta_copias)?;
        manter_deste_computador(self, novo.banco()?)?;
        travar_envio(novo.banco()?, Situacao::ler(self)?)?;
        conferir(&novo.banco()?.conexao)?;
        self.copiar("antes-de-restaurar").context("não foi possível guardar os dados atuais antes de restaurar")?;
        // O SQLite faz a troca inteira ou nenhuma parte dela.
        Backup::new(&novo.banco()?.conexao, &mut self.conexao)?.run_to_completion(1000, Duration::ZERO, None)?;
        Ok(())
    }
}

/// A cópia mais nova que serve, já pronta para virar o banco.
pub struct Volta {
    pub copia: Copia,
    novo: Montado,
}

/// Para quando o banco sumiu ou estragou. `None` se nenhuma cópia serve.
pub fn preparar_volta(caminhos: &Caminhos) -> Option<Volta> {
    let (futuras, passadas): (Vec<_>, Vec<_>) = copias_em(&caminhos.copias).into_iter().partition(eh_futura);
    // Uma data no futuro é de quando o relógio estava errado: só serve se não houver outra.
    passadas.into_iter().chain(futuras).find_map(|copia| {
        let pronta = montar(&caminhos.copias.join(&copia.arquivo), &caminhos.raiz).and_then(|novo| {
            let situacao = Situacao::ler(novo.banco()?)?;
            travar_envio(novo.banco()?, situacao)?;
            conferir(&novo.banco()?.conexao)?;
            Ok(novo)
        });
        match pronta {
            Ok(novo) => Some(Volta { copia, novo }),
            Err(erro) => {
                tracing::warn!(copia = copia.arquivo, erro = %format!("{erro:#}"), "essa cópia não serve");
                None
            }
        }
    })
}

impl Volta {
    /// Põe a cópia no lugar do banco. O que havia ali fica na mesma pasta, com outro nome.
    pub fn usar(mut self, caminhos: &Caminhos) -> Result<()> {
        drop(self.novo.banco.take());
        fs::File::options().write(true).open(&self.novo.arquivo)?.sync_all()?;
        let guardado = caminhos.raiz.join(format!("crm-danificado-{}.db", chrono::Local::now().format("%Y-%m-%d-%H%M%S%3f")));
        // O que ainda não tinha entrado no banco fica em arquivos ao lado dele. O banco sai primeiro: sem ele, o app oferece a cópia de novo.
        for fim in ["", "-wal", "-shm"] {
            let com_fim = |p: &Path| PathBuf::from(format!("{}{fim}", p.display()));
            let de = com_fim(&caminhos.banco);
            if de.exists() {
                fs::rename(&de, com_fim(&guardado)).with_context(|| format!("não foi possível guardar {}", de.display()))?;
            }
        }
        fs::rename(&self.novo.arquivo, &caminhos.banco).context("não foi possível pôr a cópia no lugar do banco")
    }
}

fn montar(arquivo: &Path, pasta: &Path) -> Result<Montado> {
    let origem = Connection::open_with_flags(arquivo, OpenFlags::SQLITE_OPEN_READ_ONLY).context("não foi possível abrir a cópia")?;
    // Nem ao ler: uma regra escondida no arquivo não pode chamar funções.
    origem.execute_batch("PRAGMA trusted_schema = OFF; BEGIN").context("não foi possível ler a cópia")?;
    conferir(&origem).context("esse arquivo não é uma cópia válida, ou está danificado")?;
    let versao: i64 = origem.pragma_query_value(None, "user_version", |l| l.get(0))?;
    let nossa: bool = origem.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = 'configuracoes')", [], |l| l.get(0))?;
    if versao < 1 || !nossa {
        bail!("esse arquivo não é uma cópia deste app");
    }
    let versao = usize::try_from(versao)?;
    if versao > MIGRACOES.len() {
        bail!("essa cópia foi feita por uma versão mais nova do app. Instale a versão mais recente para usar");
    }

    fs::create_dir_all(pasta)?;
    let destino = pasta.join("restaurando.parcial");
    // Pode ter sobrado se o computador desligou no meio.
    if destino.exists() {
        fs::remove_file(&destino).context("não foi possível limpar uma restauração anterior")?;
    }
    let mut novo = Montado { banco: None, arquivo: destino };
    let conexao = Connection::open(&novo.arquivo)?;
    conexao.execute_batch("PRAGMA journal_mode = MEMORY; PRAGMA synchronous = OFF; PRAGMA foreign_keys = OFF; PRAGMA secure_delete = ON;")?;
    let banco = novo.banco.insert(Banco { conexao, pasta_copias: pasta.to_owned() });

    migrar(&mut banco.conexao, &MIGRACOES[..versao])?;
    banco.escrever(|c| trazer(&origem, c)).context("a cópia não pôde ser lida")?;
    banco.conexao.execute_batch("PRAGMA foreign_keys = ON")?;
    migrar(&mut banco.conexao, MIGRACOES)?;
    // O índice da busca é refeito aqui, e não copiado.
    banco.escrever(|c| {
        let ids = c.prepare("SELECT id FROM empresas")?.query_map([], |l| l.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
        ids.into_iter().try_for_each(|id| empresas::indexar(c, id))
    })?;
    // Se algo aqui não puder ser lido, o app também não abriria depois.
    Preferencias::ler(banco)?;
    bloqueios::guardar(&banco.conexao)?;
    Ok(novo)
}

/// Copia as linhas das tabelas que o app conhece. As regras de cada tabela são as do app, e valem para o que entra.
fn trazer(origem: &Connection, destino: &Connection) -> Result<()> {
    const PARTES: &str = "SELECT type || ' ' || name FROM sqlite_master WHERE type IN ('table', 'view', 'trigger') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'";
    let nomes = |c: &Connection, sql: &str| -> Result<Vec<String>> { Ok(c.prepare(sql)?.query_map([], |l| l.get(0))?.collect::<rusqlite::Result<_>>()?) };
    let conhecidas = nomes(destino, PARTES)?;
    if nomes(origem, PARTES)?.iter().any(|p| !conhecidas.contains(p)) {
        bail!("ela tem partes que não foram criadas por este app");
    }
    const TABELAS: &str = "SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'";
    let da_copia = nomes(origem, TABELAS)?;
    for tabela in nomes(destino, TABELAS)? {
        ensure!(da_copia.contains(&tabela), "falta a parte \"{tabela}\"");
        let colunas = |c: &Connection| nomes(c, &format!("SELECT name FROM pragma_table_info('{tabela}')"));
        let (minhas, dela) = (colunas(destino)?, colunas(origem)?);
        ensure!(minhas.iter().all(|c| dela.contains(c)), "a parte \"{tabela}\" está incompleta");
        let lista = minhas.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
        let vagas = vec!["?"; minhas.len()].join(", ");

        // As etapas e o segredo que as atualizações criaram dão lugar aos da cópia.
        destino.execute(&format!("DELETE FROM {tabela}"), [])?;
        let mut guardar = destino.prepare(&format!("INSERT INTO {tabela} ({lista}) VALUES ({vagas})"))?;
        let mut ler = origem.prepare(&format!("SELECT {lista} FROM {tabela}"))?;
        let mut linhas = ler.query([])?;
        while let Some(linha) = linhas.next()? {
            let valores = (0..minhas.len()).map(|i| linha.get::<_, Value>(i)).collect::<rusqlite::Result<Vec<_>>>()?;
            guardar.execute(params_from_iter(valores)).with_context(|| format!("a parte \"{tabela}\" tem dados inválidos"))?;
        }
    }
    // Para um número já usado e apagado não voltar em outra empresa ou campanha.
    if nomes(destino, "SELECT name FROM sqlite_master WHERE name = 'sqlite_sequence'")?.len() == 1 {
        let mut ler = origem.prepare("SELECT name, seq FROM sqlite_sequence WHERE typeof(name) = 'text' AND typeof(seq) = 'integer'")?;
        for contagem in ler.query_map([], |l| Ok((l.get::<_, String>(0)?, l.get::<_, i64>(1)?)))? {
            let (tabela, ultimo) = contagem?;
            if destino.execute("UPDATE sqlite_sequence SET seq = max(seq, ?2) WHERE name = ?1", (&tabela, ultimo))? == 0 && conhecidas.contains(&format!("table {tabela}")) {
                destino.execute("INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)", (&tabela, ultimo))?;
            }
        }
    }
    ensure!(!destino.prepare("PRAGMA foreign_key_check")?.exists([])?, "há registros soltos nela");
    Ok(())
}

/// O que a cópia não decide.
fn manter_deste_computador(atual: &Banco, novo: &Banco) -> Result<()> {
    let bloqueados = bloqueios::guardar(&atual.conexao)?;
    novo.escrever(|c| {
        bloqueios::devolver(c, &bloqueados)?;
        manter_gasto(&atual.conexao, c)
    })?;
    let daqui = Preferencias::ler(atual)?;
    Preferencias {
        pasta_copias: daqui.pasta_copias,
        buscar_no_maps: daqui.buscar_no_maps,
        ver_mapa: daqui.ver_mapa,
        limite_diario: daqui.limite_diario,
        escrever_com_ia: daqui.escrever_com_ia,
        responder_com_ia: daqui.responder_com_ia,
        assistente_com_ia: daqui.assistente_com_ia,
        consulta_externa: daqui.consulta_externa,
        via_ia: daqui.via_ia,
        modelos_ia: daqui.modelos_ia,
        endereco_ia: daqui.endereco_ia,
        limite_ia: daqui.limite_ia,
        limite_dolares: daqui.limite_dolares,
        janela_whatsapp: daqui.janela_whatsapp,
        ..Preferencias::ler(novo)?
    }
    .gravar(novo)?;
    Ajustes::ler(atual)?.gravar(novo)?;
    // O bloqueio da conta é do login, que não vem na cópia.
    novo.gravar_configuracao(BLOQUEADO_ATE, &atual.ler_configuracao::<i64>(BLOQUEADO_ATE)?.unwrap_or_default())?;
    copias::manter(atual, novo)
}

/// O gasto do mês é o maior dos dois. O cobrado conta em dinheiro, e o do plano, em tokens.
fn manter_gasto(atual: &Connection, novo: &Connection) -> Result<()> {
    const DO_MES: &str = "strftime('%Y-%m', em, 'localtime') = strftime('%Y-%m', 'now', 'localtime')";
    for (cobrado, medida) in [(true, "custo"), (false, "lidos + escritos")] {
        let total = |c: &Connection| c.query_row(&format!("SELECT coalesce(sum({medida}), 0) FROM uso_ia WHERE {DO_MES} AND cobrado = ?1"), [cobrado], |l| l.get::<_, i64>(0));
        if total(atual)? <= total(novo)? {
            continue;
        }
        novo.execute(&format!("DELETE FROM uso_ia WHERE {DO_MES} AND cobrado = ?1"), [cobrado])?;
        let mut ler = atual.prepare(&format!("SELECT em, tarefa, modelo, lidos, escritos, custo, cobrado FROM uso_ia WHERE {DO_MES} AND cobrado = ?1 ORDER BY id"))?;
        let mut linhas = ler.query([cobrado])?;
        while let Some(linha) = linhas.next()? {
            let valores = (0..7).map(|i| linha.get::<_, Value>(i)).collect::<rusqlite::Result<Vec<_>>>()?;
            novo.execute("INSERT INTO uso_ia (em, tarefa, modelo, lidos, escritos, custo, cobrado) VALUES (?, ?, ?, ?, ?, ?, ?)", params_from_iter(valores))?;
        }
    }
    Ok(())
}

/// Na cópia, o que foi enviado depois dela volta a parecer por enviar. Nada sai até a pessoa ligar o envio e aprovar de novo.
fn travar_envio(novo: &Banco, atual: Situacao) -> Result<()> {
    // O que veio da cópia pode não ser um valor que o app aceite.
    let ligado = atual.ligado || Situacao::ler(novo).is_ok_and(|s| s.ligado);
    if ligado { Situacao { travado: Some(CONFIRA.into()), ..Situacao::default() } } else { atual }.gravar(novo)?;
    let ajustes = Ajustes { aprovar: true, ..Ajustes::ler(novo).unwrap_or_default() };
    if ajustes.gravar(novo).is_err() {
        Ajustes::default().gravar(novo)?;
    }
    // Quem voltou a ficar sem resposta na cópia pode já ter sido respondido.
    Modo::desligar(novo)?;
    novo.conexao.execute("UPDATE fila SET aprovada_em = NULL WHERE estado IN ('rascunho', 'aberto')", [])?;
    Ok(())
}
