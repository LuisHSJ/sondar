//! O banco de dados (SQLite): abrir, atualizar a estrutura e copiar.
//!
//! Se algo der errado ao abrir, o app para e explica. Ele nunca apaga, move nem recria o arquivo sozinho.
//! Se há cópias, `Perdido` diz a quem abriu que dá para oferecer uma delas.

mod restaurar;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::caminhos::Caminhos;

pub use restaurar::{Volta, preparar_volta};

/// Em ordem. A posição é a versão do banco: nunca mudar nem remover uma que já foi publicada.
const MIGRACOES: &[&str] = &[include_str!("migracoes/0001_base.sql"), include_str!("migracoes/0002_crm.sql"), include_str!("migracoes/0003_buscas.sql"),
    include_str!("migracoes/0004_campanhas.sql"), include_str!("migracoes/0005_ia.sql"),
    include_str!("migracoes/0006_abordagem.sql"), include_str!("migracoes/0007_conversando.sql"),
    include_str!("migracoes/0008_respostas.sql"), include_str!("migracoes/0009_assistente.sql"),
    include_str!("migracoes/0010_envio.sql"), include_str!("migracoes/0011_audios.sql"),
    include_str!("migracoes/0012_materiais.sql"), include_str!("migracoes/0013_recebidos.sql"),
    include_str!("migracoes/0014_correcoes.sql"), include_str!("migracoes/0015_mapa.sql"),
    include_str!("migracoes/0016_ceps.sql"), include_str!("migracoes/0017_ganho.sql"), include_str!("migracoes/0018_garimpo.sql"),
    include_str!("migracoes/0019_sozinho.sql"), include_str!("migracoes/0020_acompanhar.sql"), include_str!("migracoes/0021_regras.sql")];

pub struct Banco {
    conexao: Connection,
    pasta_copias: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copia {
    pub arquivo: String,
    /// Por que foi feita: "manual", "automatica", "antes-da-importacao"...
    pub rotulo: String,
    /// Data e hora com fuso, em RFC 3339.
    pub criada_em: String,
}

/// O banco não serve mais. Nada foi alterado.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Perdido {
    #[error("o banco em {} está danificado. Ele não foi alterado", .0.display())]
    Danificado(PathBuf),
    /// Só quando há cópias. Sem elas, é a primeira vez que o app abre.
    #[error("o banco em {} sumiu ou está vazio, mas há cópias de segurança", .0.display())]
    Sumiu(PathBuf),
}

impl Perdido {
    pub fn banco(&self) -> &Path {
        let (Self::Danificado(p) | Self::Sumiu(p)) = self;
        p
    }
}

impl Banco {
    pub fn abrir(caminhos: &Caminhos) -> Result<Self> {
        Self::abrir_com(caminhos, MIGRACOES)
    }

    fn abrir_com(caminhos: &Caminhos, migracoes: &[&str]) -> Result<Self> {
        let ja_existia = fs::metadata(&caminhos.banco).is_ok_and(|m| m.len() > 0);
        if !ja_existia && !copias_em(&caminhos.copias).is_empty() {
            // Começar vazio aqui faria as cópias diárias tomarem o lugar das boas.
            bail!(Perdido::Sumiu(caminhos.banco.clone()));
        }
        let conexao = Connection::open(&caminhos.banco)
            .with_context(|| format!("não foi possível abrir o banco em {}", caminhos.banco.display()))?;
        conexao.busy_timeout(Duration::from_secs(5))?;

        if ja_existia {
            conferir(&conexao).map_err(|erro| {
                // Um arquivo preso por outro programa não está danificado.
                let codigo = erro.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code);
                if codigo.is_none_or(|c| matches!(c, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)) {
                    erro.context(Perdido::Danificado(caminhos.banco.clone()))
                } else {
                    erro.context(format!("não foi possível ler o banco em {}", caminhos.banco.display()))
                }
            })?;
        }
        conexao.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;",
        )?;

        let mut banco = Self { conexao, pasta_copias: caminhos.copias.clone() };
        banco.atualizar(migracoes)?;
        Ok(banco)
    }

    fn atualizar(&mut self, migracoes: &[&str]) -> Result<()> {
        let atual = self.versao()?;
        if atual > migracoes.len() {
            bail!("o banco foi criado por uma versão mais nova do app. Instale a versão mais recente para abrir");
        }
        if atual > 0 && atual < migracoes.len() {
            self.copiar(&format!("antes-da-v{}", migracoes.len()))
                .context("não foi possível fazer a cópia de segurança antes de atualizar o banco")?;
        }
        migrar(&mut self.conexao, migracoes)
    }

    pub fn conexao(&self) -> &Connection {
        &self.conexao
    }

    /// Tudo ou nada: se algo falhar no meio, o banco fica como estava.
    pub fn escrever<T>(&self, acao: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let transacao = self.conexao.unchecked_transaction()?;
        let resultado = acao(&transacao)?;
        transacao.commit()?;
        Ok(resultado)
    }

    /// Faz de verdade, devolve o resultado e desfaz.
    pub fn simular<T>(&self, acao: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let transacao = self.conexao.unchecked_transaction()?;
        let resultado = acao(&transacao);
        transacao.rollback()?;
        resultado
    }

    pub fn versao(&self) -> Result<usize> {
        versao_de(&self.conexao)
    }

    pub fn ler_configuracao<T: DeserializeOwned>(&self, chave: &str) -> Result<Option<T>> {
        let texto: Option<String> = self
            .conexao
            .query_row("SELECT valor FROM configuracoes WHERE chave = ?1", [chave], |l| l.get(0))
            .optional()?;
        texto.map(|t| serde_json::from_str(&t).with_context(|| format!("configuração \"{chave}\" ilegível"))).transpose()
    }

    pub fn gravar_configuracao<T: Serialize>(&self, chave: &str, valor: &T) -> Result<()> {
        self.conexao.execute(
            "INSERT INTO configuracoes (chave, valor) VALUES (?1, ?2)
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            (chave, serde_json::to_string(valor)?),
        )?;
        Ok(())
    }

    /// Copia o banco inteiro para um arquivo próprio e confere a cópia antes de dar por pronta.
    pub fn copiar(&self, rotulo: &str) -> Result<Copia> {
        fs::create_dir_all(&self.pasta_copias)?;
        let nome = format!("crm-{}-{rotulo}.db", chrono::Local::now().format("%Y-%m-%d-%H%M%S%3f"));
        let destino = self.pasta_copias.join(&nome);
        let parcial = destino.with_extension("parcial");

        let resultado = (|| {
            let texto = parcial.to_str().context("o caminho da cópia tem caracteres inválidos")?;
            self.conexao.execute("VACUUM INTO ?1", [texto])?;
            let copia = Connection::open_with_flags(&parcial, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            conferir(&copia)?;
            drop(copia);
            fs::rename(&parcial, &destino)?;
            descrever(&destino).context("a cópia não foi encontrada depois de criada")
        })();
        if resultado.is_err() {
            let _ = fs::remove_file(&parcial);
        }
        resultado
    }

    /// Uma com data no futuro é de quando o relógio estava errado: não diz se há cópias em dia.
    pub fn ultima_copia(&self) -> Option<Copia> {
        self.copias().into_iter().find(|c| !eh_futura(c))
    }

    /// Da mais nova para a mais antiga.
    pub fn copias(&self) -> Vec<Copia> {
        copias_em(&self.pasta_copias)
    }
}

fn copias_em(pasta: &Path) -> Vec<Copia> {
    let mut lista: Vec<_> = fs::read_dir(pasta).into_iter().flatten().flatten().filter_map(|e| descrever(&e.path())).collect();
    // O nome começa pela data, então a ordem alfabética é a ordem do tempo.
    lista.sort_by(|a, b| b.arquivo.cmp(&a.arquivo));
    lista
}

pub fn eh_futura(copia: &Copia) -> bool {
    chrono::DateTime::parse_from_rfc3339(&copia.criada_em).is_ok_and(|q| q > chrono::Local::now() + chrono::TimeDelta::minutes(1))
}

fn versao_de(conexao: &Connection) -> Result<usize> {
    let versao: i64 = conexao.pragma_query_value(None, "user_version", |l| l.get(0))?;
    usize::try_from(versao).context("versão do banco inválida")
}

/// Aplica as que faltam, uma por vez.
fn migrar(conexao: &mut Connection, migracoes: &[&str]) -> Result<()> {
    for (indice, sql) in migracoes.iter().enumerate().skip(versao_de(conexao)?) {
        let versao = indice + 1;
        let transacao = conexao.transaction()?;
        transacao.execute_batch(sql).with_context(|| format!("atualização {versao} do banco"))?;
        transacao.pragma_update(None, "user_version", versao as i64)?;
        transacao.commit()?;
        tracing::info!(versao, "banco atualizado");
    }
    Ok(())
}

/// Lê o nome `crm-2026-12-23-163044861-manual.db`. `None` se o arquivo não for uma cópia do app.
fn descrever(caminho: &Path) -> Option<Copia> {
    let arquivo = caminho.file_name()?.to_str()?;
    let resto = arquivo.strip_prefix("crm-")?.strip_suffix(".db")?;
    let (data, rotulo) = (resto.get(..20)?, resto.get(20..)?.strip_prefix('-')?);
    let quando = chrono::NaiveDateTime::parse_from_str(data, "%Y-%m-%d-%H%M%S%3f").ok()?;
    let quando = quando.and_local_timezone(chrono::Local).earliest()?;
    Some(Copia { arquivo: arquivo.to_owned(), rotulo: rotulo.to_owned(), criada_em: quando.to_rfc3339() })
}

fn conferir(conexao: &Connection) -> Result<()> {
    let resposta: String = conexao.query_row("PRAGMA quick_check(1)", [], |l| l.get(0))?;
    if resposta != "ok" {
        bail!("a conferência do SQLite encontrou: {resposta}");
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::crm::envio::Situacao;
    use crate::preferencias::Preferencias;

    fn pasta() -> (tempfile::TempDir, Caminhos) {
        let dir = tempfile::tempdir().unwrap();
        let caminhos = Caminhos::em(dir.path().join("dados com ç e espaço"));
        caminhos.criar().unwrap();
        (dir, caminhos)
    }

    fn arquivos(p: &Path) -> Vec<PathBuf> {
        fs::read_dir(p).unwrap().flatten().map(|e| e.path()).collect()
    }

    #[test]
    fn os_dados_continuam_depois_de_reabrir() {
        let (_d, c) = pasta();
        Banco::abrir(&c).unwrap().gravar_configuracao("x", &"olá").unwrap();
        let banco = Banco::abrir(&c).unwrap();
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("olá"));
        assert_eq!(banco.versao().unwrap(), MIGRACOES.len());
        assert!(arquivos(&c.copias).is_empty(), "abrir sem atualizar não cria cópia");
    }

    #[test]
    fn atualizar_guarda_uma_copia_da_versao_anterior() {
        let (_d, c) = pasta();
        Banco::abrir(&c).unwrap().gravar_configuracao("x", &1).unwrap();
        let novas = [MIGRACOES, &["CREATE TABLE nova (id INTEGER)"]].concat();
        let banco = Banco::abrir_com(&c, &novas).unwrap();
        assert_eq!(banco.versao().unwrap(), novas.len());
        assert_eq!(banco.ler_configuracao::<i32>("x").unwrap(), Some(1));

        let copias = arquivos(&c.copias);
        assert_eq!(copias.len(), 1);
        let copia = Connection::open(&copias[0]).unwrap();
        let versao: i64 = copia.pragma_query_value(None, "user_version", |l| l.get(0)).unwrap();
        assert_eq!(versao as usize, MIGRACOES.len());
        assert_eq!(copia.query_row("SELECT valor FROM configuracoes WHERE chave <> 'sal_bloqueios'", [], |l| l.get::<_, String>(0)).unwrap(), "1");
    }

    #[test]
    fn atualizacao_com_erro_nao_muda_nada() {
        let (_d, c) = pasta();
        Banco::abrir(&c).unwrap().gravar_configuracao("x", &1).unwrap();
        let ruins = [MIGRACOES, &["CREATE TABLE meia (id INTEGER); ISTO NÃO É SQL;"]].concat();
        assert!(Banco::abrir_com(&c, &ruins).is_err());

        let banco = Banco::abrir(&c).unwrap();
        assert_eq!(banco.versao().unwrap(), MIGRACOES.len());
        assert_eq!(banco.ler_configuracao::<i32>("x").unwrap(), Some(1));
        let sobrou: i64 =
            banco.conexao.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'meia'", [], |l| l.get(0)).unwrap();
        assert_eq!(sobrou, 0);
    }

    #[test]
    fn banco_de_versao_mais_nova_nao_abre() {
        let (_d, c) = pasta();
        let novas = [MIGRACOES, &["CREATE TABLE nova (id INTEGER)"]].concat();
        drop(Banco::abrir_com(&c, &novas).unwrap());
        let erro = Banco::abrir(&c).err().unwrap().to_string();
        assert!(erro.contains("mais nova"), "{erro}");
    }

    #[test]
    fn arquivo_danificado_fica_intacto() {
        let (_d, c) = pasta();
        let lixo = vec![7u8; 8192];
        fs::write(&c.banco, &lixo).unwrap();
        let erro = format!("{:#}", Banco::abrir(&c).err().unwrap());
        assert!(erro.contains("danificado"), "{erro}");
        assert_eq!(fs::read(&c.banco).unwrap(), lixo);
    }

    #[test]
    fn copia_manual_tem_os_dados_e_vira_a_ultima() {
        let (_d, c) = pasta();
        let banco = Banco::abrir(&c).unwrap();
        assert_eq!(banco.ultima_copia(), None);
        banco.gravar_configuracao("x", &"dado").unwrap();
        banco.copiar("manual").unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let segunda = banco.copiar("manual").unwrap();
        assert_eq!(banco.ultima_copia(), Some(segunda.clone()));
        assert_eq!(arquivos(&c.copias).len(), 2);

        let copia = Connection::open(c.copias.join(segunda.arquivo)).unwrap();
        assert_eq!(copia.query_row("SELECT valor FROM configuracoes WHERE chave <> 'sal_bloqueios'", [], |l| l.get::<_, String>(0)).unwrap(), "\"dado\"");
    }

    #[test]
    fn restaurar_volta_os_dados_e_guarda_os_atuais() {
        let (_d, c) = pasta();
        let mut banco = Banco::abrir(&c).unwrap();
        banco.gravar_configuracao("x", &"antes").unwrap();
        let copia = banco.copiar("manual").unwrap();
        banco.gravar_configuracao("x", &"depois").unwrap();
        banco.restaurar(&c.copias.join(&copia.arquivo)).unwrap();
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("antes"));
        assert_eq!(banco.ultima_copia().unwrap().rotulo, "antes-de-restaurar");
        drop(banco);

        let mut banco = Banco::abrir(&c).unwrap();
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("antes"));
        let atual = banco.ultima_copia().unwrap().arquivo;
        banco.restaurar(&c.copias.join(atual)).unwrap();
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("depois"));
    }

    #[test]
    fn restaurar_copia_de_versao_antiga_atualiza_a_estrutura() {
        let (_d, c) = pasta();
        let (_d2, velho) = pasta();
        let antigo = Banco::abrir_com(&velho, &MIGRACOES[..1]).unwrap();
        let copia = antigo.copiar("manual").unwrap();
        let mut banco = Banco::abrir(&c).unwrap();
        banco.restaurar(&velho.copias.join(copia.arquivo)).unwrap();
        assert_eq!(banco.versao().unwrap(), MIGRACOES.len());
        banco.conexao().query_row("SELECT count(*) FROM empresas", [], |l| l.get::<_, i64>(0)).unwrap();
    }

    #[test]
    fn restaurar_recusa_o_que_nao_e_copia() {
        let (_d, c) = pasta();
        let mut banco = Banco::abrir(&c).unwrap();
        banco.gravar_configuracao("x", &1).unwrap();
        let outro = c.raiz.join("outro.db");
        fs::write(&outro, vec![7u8; 8192]).unwrap();
        assert!(banco.restaurar(&outro).is_err());
        fs::remove_file(&outro).unwrap();
        Connection::open(&outro).unwrap().execute_batch("CREATE TABLE t (a)").unwrap();
        assert!(banco.restaurar(&outro).is_err());
        assert_eq!(banco.ler_configuracao::<i32>("x").unwrap(), Some(1));
        assert!(banco.copias().is_empty());
    }

    #[test]
    fn falha_no_meio_desfaz_tudo() {
        let (_d, c) = pasta();
        let banco = Banco::abrir(&c).unwrap();
        let r: Result<()> = banco.escrever(|_| {
            banco.gravar_configuracao("x", &1)?;
            bail!("parou")
        });
        assert!(r.is_err());
        banco.simular(|_| banco.gravar_configuracao("x", &1)).unwrap();
        assert_eq!(banco.ler_configuracao::<i32>("x").unwrap(), None);
    }

    #[test]
    fn restaurar_que_falha_no_meio_deixa_os_dados_de_agora() {
        let (_d, c) = pasta();
        let (_d2, velho) = pasta();
        let antigo = Banco::abrir_com(&velho, &MIGRACOES[..12]).unwrap();
        antigo.gravar_configuracao("x", &"da copia").unwrap();
        antigo.conexao().execute_batch("CREATE TABLE recebidos (a)").unwrap();
        let copia = antigo.copiar("manual").unwrap();

        let mut banco = Banco::abrir(&c).unwrap();
        banco.gravar_configuracao("x", &"atual").unwrap();
        assert!(banco.restaurar(&velho.copias.join(copia.arquivo)).is_err());
        assert_eq!(banco.versao().unwrap(), MIGRACOES.len());
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("atual"));
        assert!(arquivos(&c.copias).is_empty(), "não sobra arquivo pela metade");
    }

    #[test]
    fn copia_com_dados_que_o_app_nao_aceita_e_recusada_inteira() {
        let (_d, c) = pasta();
        let mut banco = Banco::abrir(&c).unwrap();
        banco.gravar_configuracao("x", &"atual").unwrap();
        for estrago in [
            "PRAGMA foreign_keys = OFF; INSERT INTO contatos (empresa_id, nome) VALUES (999, 'Solto')",
            "PRAGMA ignore_check_constraints = ON; INSERT INTO configuracoes VALUES ('y', 'isto não é JSON')",
            "INSERT INTO configuracoes VALUES ('preferencias', '{\"tema\":\"roxo\"}')",
            "DELETE FROM configuracoes WHERE chave = 'sal_bloqueios'",
            "DROP TABLE perguntas",
            "ALTER TABLE perguntas DROP COLUMN resposta",
            "CREATE VIEW vista AS SELECT 1",
            "DROP TABLE perguntas; CREATE VIEW perguntas AS SELECT 1 AS id, 'a' AS pergunta, 'a' AS normal, 'a' AS resposta",
            "DROP TABLE perguntas; CREATE VIRTUAL TABLE perguntas USING fts5 (id, pergunta, normal, resposta)",
            "CREATE TRIGGER plantado AFTER UPDATE ON configuracoes BEGIN DELETE FROM bloqueios; END",
        ] {
            let copia = c.copias.join(banco.copiar("manual").unwrap().arquivo);
            Connection::open(&copia).unwrap().execute_batch(estrago).unwrap();
            assert!(banco.restaurar(&copia).is_err(), "{estrago}");
            assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("atual"));
            fs::remove_file(copia).unwrap();
            assert!(arquivos(&c.copias).is_empty(), "{estrago}");
        }
    }

    #[test]
    fn regra_da_copia_com_o_nome_de_uma_do_app_nao_entra() {
        let (_d, c) = pasta();
        let mut banco = Banco::abrir(&c).unwrap();
        let copia = c.copias.join(banco.copiar("manual").unwrap().arquivo);
        Connection::open(&copia).unwrap().execute_batch("DROP TRIGGER empresas_busca_apagar;
            CREATE TRIGGER empresas_busca_apagar AFTER INSERT ON configuracoes BEGIN DELETE FROM bloqueios; END").unwrap();
        let regra = |b: &Banco| b.conexao.query_row("SELECT sql FROM sqlite_master WHERE type = 'trigger'", [], |l| l.get::<_, String>(0)).unwrap();
        let antes = regra(&banco);
        banco.restaurar(&copia).unwrap();
        assert_eq!(regra(&banco), antes);
    }

    #[test]
    fn copias_desde_a_versao_7_voltam_com_tudo() {
        for versao in 7..=MIGRACOES.len() {
            let (_d, c) = pasta();
            let (_d2, velho) = pasta();
            let antigo = Banco::abrir_com(&velho, &MIGRACOES[..versao]).unwrap();
            let e = crate::crm::apoio::empresa(&antigo, "Pão Bom");
            let a = antigo.conexao();
            a.execute_batch("INSERT INTO empresas (nome, nome_normal, criada_em, atualizada_em) VALUES ('Apagada', 'apagada', 'x', 'x'); DELETE FROM empresas WHERE nome = 'Apagada';
                UPDATE etapas SET nome = 'Minha etapa' WHERE id = 1; DELETE FROM etapas WHERE id = 5;
                INSERT INTO eventos (id, empresa_id, tipo, texto, em) VALUES (9, 1, 'mensagemRecebida', 'Oi', '2026-01-01T00:00:00Z');").unwrap();
            if versao >= 11 {
                a.execute("INSERT INTO audios (evento_id, estado, criado_em, som) VALUES (9, 'pronto', 'x', x'00FF01')", []).unwrap();
            }
            if versao >= 12 {
                a.execute("INSERT INTO anexos (evento_id, nome, tipo, tamanho, miniatura) VALUES (9, 'Foto.jpg', 'image/jpeg', 4, x'FFD8')", []).unwrap();
            }
            let copia = antigo.copiar("manual").unwrap();

            let mut banco = Banco::abrir(&c).unwrap();
            banco.restaurar(&velho.copias.join(copia.arquivo)).unwrap();
            let um = |sql: &str| banco.conexao.query_row(sql, [], |l| l.get::<_, i64>(0)).unwrap();
            assert_eq!(banco.versao().unwrap(), MIGRACOES.len());
            assert_eq!(um("SELECT rowid FROM empresas_busca WHERE empresas_busca MATCH 'pao'"), e);
            assert_eq!(um("SELECT count(*) FROM etapas WHERE nome = 'Minha etapa' OR id = 5"), 1);
            assert_eq!(um("SELECT count(*) FROM audios WHERE som = x'00FF01'"), i64::from(versao >= 11));
            assert_eq!(um("SELECT count(*) FROM anexos WHERE miniatura = x'FFD8'"), i64::from(versao >= 12));
            assert_eq!(crate::crm::apoio::empresa(&banco, "Nova"), e + 2, "o número da apagada não volta");
            let modo: String = banco.conexao.pragma_query_value(None, "journal_mode", |l| l.get(0)).unwrap();
            assert_eq!(modo, "wal");
        }
    }

    #[test]
    fn banco_que_sumiu_nao_e_recriado_vazio() {
        let (_d, c) = pasta();
        let banco = Banco::abrir(&c).unwrap();
        banco.copiar("automatica").unwrap();
        drop(banco);
        fs::remove_file(&c.banco).unwrap();
        let perdido = |c: &Caminhos| Banco::abrir(c).err().unwrap().downcast::<Perdido>().unwrap();
        assert_eq!(perdido(&c), Perdido::Sumiu(c.banco.clone()));
        assert!(!c.banco.exists());
        fs::write(&c.banco, "").unwrap();
        assert_eq!(perdido(&c), Perdido::Sumiu(c.banco.clone()));

        fs::remove_dir_all(&c.copias).unwrap();
        Banco::abrir(&c).expect("sem cópias, um arquivo vazio não impede de abrir");
    }

    #[test]
    fn volta_a_copia_boa_mais_nova_e_guarda_o_arquivo_danificado() {
        let (_d, c) = pasta();
        assert!(preparar_volta(&c).is_none());
        let banco = Banco::abrir(&c).unwrap();
        Preferencias { pasta_copias: "D:/pendrive".into(), ..Preferencias::default() }.gravar(&banco).unwrap();
        Situacao { ligado: true, ..Situacao::default() }.gravar(&banco).unwrap();
        banco.gravar_configuracao("x", &"boa").unwrap();
        let boa = banco.copiar("automatica").unwrap();
        drop(banco);
        std::thread::sleep(Duration::from_millis(5));
        let ruim = format!("crm-{}-automatica.db", chrono::Local::now().format("%Y-%m-%d-%H%M%S%3f"));
        fs::write(c.copias.join(ruim), vec![7u8; 8192]).unwrap();
        let lixo = vec![9u8; 8192];
        fs::write(&c.banco, &lixo).unwrap();
        assert_eq!(Banco::abrir(&c).err().unwrap().downcast_ref(), Some(&Perdido::Danificado(c.banco.clone())));

        let volta = preparar_volta(&c).unwrap();
        assert_eq!(volta.copia, boa);
        drop(volta);
        assert_eq!(fs::read(&c.banco).unwrap(), lixo, "sem a resposta da pessoa, nada muda");

        preparar_volta(&c).unwrap().usar(&c).unwrap();
        let banco = Banco::abrir(&c).unwrap();
        assert_eq!(banco.ler_configuracao::<String>("x").unwrap().as_deref(), Some("boa"));
        assert_eq!(Preferencias::ler(&banco).unwrap().pasta_copias, "D:/pendrive", "a cópia é deste computador");
        assert!(!Situacao::ler(&banco).unwrap().ligado);
        let nomes: Vec<_> = arquivos(&c.raiz).into_iter().filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with("crm-danificado-")).collect();
        assert_eq!(fs::read(&nomes[0]).unwrap(), lixo);
        assert!(!c.raiz.join("restaurando.parcial").exists());
    }

    #[test]
    fn atualizar_de_qualquer_versao_nao_perde_dados() {
        for n in 4..MIGRACOES.len() {
            let (_d, c) = pasta();
            let b = Banco::abrir_com(&c, &MIGRACOES[..n]).unwrap();
            b.conexao().execute_batch("
                INSERT INTO empresas (id, nome, nome_normal, criada_em, atualizada_em) VALUES (1, 'Loja', 'loja', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z');
                INSERT INTO canais_contato (id, empresa_id, tipo, valor) VALUES (1, 1, 'telefone', '5562999991234');
                INSERT INTO campanhas (id, nome, oferta, criada_em) VALUES (1, 'Sites', '', '2026-12-01T00:00:00Z');
                INSERT INTO passos (campanha_id, ordem, dias, texto) VALUES (1, 1, 0, 'Oi');
                INSERT INTO fila (id, campanha_id, empresa_id, passo, dia, estado, texto, canal_id, aberto_em) VALUES (1, 1, 1, 1, '2026-12-20', 'aberto', 'Oi', 1, '2026-12-20T12:00:00Z');
                INSERT INTO eventos (empresa_id, tipo, texto, em) VALUES (1, 'mensagemEnviada', 'antes', '2026-12-20T12:00:00Z');
                INSERT INTO tarefas (empresa_id, titulo, dia, criada_em) VALUES (1, 'Ligar', '2026-12-28', '2026-12-01T00:00:00Z');").unwrap_or_else(|e| panic!("{n}: {e}"));
            drop(b);
            let b = Banco::abrir(&c).unwrap_or_else(|e| panic!("{n}: {e:#}"));
            let v: (i64, i64, String, i64, i64) = b.conexao().query_row("SELECT (SELECT count(*) FROM empresas), (SELECT count(*) FROM canais_contato), (SELECT estado || texto FROM fila), (SELECT count(*) FROM eventos), (SELECT count(*) FROM tarefas)", [], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?, l.get(4)?))).unwrap();
            assert_eq!(v, (1, 1, "abertoOi".into(), 1, 1), "{n}");
            assert_eq!(b.conexao().query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |l| l.get::<_, i64>(0)).unwrap(), 0);
        }
    }
}
