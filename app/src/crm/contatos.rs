use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::empresas::indexar;
use super::{bloqueios, exigir, fila, listar, texto};

#[derive(Debug, Serialize)]
pub struct Contato {
    pub id: i64,
    pub nome: String,
    pub cargo: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tipo {
    Telefone,
    Email,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Estado {
    Provavel,
    Confirmado,
    SemWhatsapp,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Canal {
    pub id: i64,
    pub contato_id: Option<i64>,
    pub tipo: String,
    pub valor: String,
    pub estado: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NovoCanal {
    pub empresa_id: i64,
    pub contato_id: Option<i64>,
    pub tipo: Tipo,
    pub valor: String,
    pub estado: Estado,
}

impl NovoCanal {
    pub fn simples(empresa_id: i64, contato_id: Option<i64>, tipo: Tipo, valor: &str) -> Self {
        Self { empresa_id, contato_id, tipo, valor: valor.to_owned(), estado: Estado::Provavel }
    }

    fn conferido(&self) -> Result<(&'static str, String)> {
        let (tipo, valor) = match self.tipo {
            Tipo::Telefone => ("telefone", texto::telefone(&self.valor)?.context("escreva o telefone")?),
            Tipo::Email => ("email", texto::email(&self.valor)?.context("escreva o e-mail")?),
        };
        Ok((tipo, valor))
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Como {
    Whatsapp,
    Ligacao,
    Email,
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Contato>> {
    listar(c, "SELECT id, nome, cargo FROM contatos WHERE empresa_id = ?1 ORDER BY id", [empresa], |l| {
        Ok(Contato { id: l.get(0)?, nome: l.get(1)?, cargo: l.get(2)? })
    })
}

pub fn canais_da_empresa(c: &Connection, empresa: i64) -> Result<Vec<Canal>> {
    listar(
        c,
        "SELECT id, contato_id, tipo, valor, estado FROM canais_contato WHERE empresa_id = ?1 ORDER BY tipo DESC, id",
        [empresa],
        |l| Ok(Canal { id: l.get(0)?, contato_id: l.get(1)?, tipo: l.get(2)?, valor: l.get(3)?, estado: l.get(4)? }),
    )
}

pub fn salvar(c: &Connection, id: Option<i64>, empresa: i64, nome: &str, cargo: &str) -> Result<i64> {
    let nome = texto::limpo(nome).context("escreva o nome da pessoa")?;
    let cargo = texto::limpo(cargo);
    let id = if let Some(id) = id {
        let n = c.execute(
            "UPDATE contatos SET nome = ?3, cargo = ?4 WHERE id = ?1 AND empresa_id = ?2",
            params![id, empresa, nome, cargo],
        )?;
        exigir(n, "a pessoa")?;
        id
    } else {
        c.execute("INSERT INTO contatos (empresa_id, nome, cargo) VALUES (?1, ?2, ?3)", params![empresa, nome, cargo])?;
        c.last_insert_rowid()
    };
    indexar(c, empresa)?;
    Ok(id)
}

/// Faz a mudança nos telefones. Se o que receberia a mensagem passou a ser outro, a aprovação dada para o anterior não vale mais.
pub(super) fn vigiar<T>(c: &Connection, empresa: i64, mudar: impl FnOnce() -> Result<T>) -> Result<T> {
    let antes = fila::destino(c, empresa)?;
    let r = mudar()?;
    if fila::destino(c, empresa)? != antes {
        fila::mudou_o_telefone(c, empresa)?;
    }
    Ok(r)
}

/// Leva junto os telefones e e-mails da pessoa.
pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    let empresa: Option<i64> = c.query_row("SELECT empresa_id FROM contatos WHERE id = ?1", [id], |l| l.get(0)).optional()?;
    let empresa = empresa.context("a pessoa não existe mais")?;
    vigiar(c, empresa, || Ok(c.execute("DELETE FROM contatos WHERE id = ?1", [id])?))?;
    indexar(c, empresa)
}

pub fn salvar_canal(c: &Connection, id: Option<i64>, novo: &NovoCanal) -> Result<()> {
    let (tipo, valor) = novo.conferido()?;
    if let Some(pessoa) = novo.contato_id {
        let dela: bool = c.query_row(
            "SELECT EXISTS (SELECT 1 FROM contatos WHERE id = ?1 AND empresa_id = ?2)",
            [pessoa, novo.empresa_id],
            |l| l.get(0),
        )?;
        exigir(usize::from(dela), "a pessoa")?;
    }
    let repetido: Option<i64> = c
        .query_row(
            "SELECT id FROM canais_contato WHERE empresa_id = ?1 AND tipo = ?2 AND valor = ?3",
            params![novo.empresa_id, tipo, valor],
            |l| l.get(0),
        )
        .optional()?;
    if repetido.is_some_and(|r| Some(r) != id) {
        bail!("esse contato já está nesta empresa");
    }
    let estado = match novo.estado {
        Estado::Provavel => "provavel",
        Estado::Confirmado => "confirmado",
        Estado::SemWhatsapp => "semWhatsapp",
    };
    let antes = fila::destino(c, novo.empresa_id)?;
    if let Some(id) = id {
        let n = c.execute(
            "UPDATE canais_contato SET contato_id = ?3, tipo = ?4, valor = ?5, estado = ?6 WHERE id = ?1 AND empresa_id = ?2",
            params![id, novo.empresa_id, novo.contato_id, tipo, valor, estado],
        )?;
        exigir(n, "o contato")?;
    } else {
        c.execute(
            "INSERT INTO canais_contato (empresa_id, contato_id, tipo, valor, estado) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![novo.empresa_id, novo.contato_id, tipo, valor, estado],
        )?;
    }
    let destino = fila::destino(c, novo.empresa_id)?;
    if destino != antes {
        fila::mudou_o_telefone(c, novo.empresa_id)?;
    }
    if antes.is_none() && destino.is_some() {
        fila::ganhou_numero(c, novo.empresa_id)?;
    }
    bloqueios::ao_ganhar_canal(c, novo.empresa_id, &valor)?;
    indexar(c, novo.empresa_id)
}

/// Para a importação: já conferido lá, e repetido não é erro. Verdadeiro se entrou.
pub fn acrescentar_canal(c: &Connection, empresa: i64, pessoa: Option<i64>, tipo: &str, valor: &str) -> Result<bool> {
    let n = vigiar(c, empresa, || {
        Ok(c.prepare_cached("INSERT OR IGNORE INTO canais_contato (empresa_id, contato_id, tipo, valor) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![empresa, pessoa, tipo, valor])?)
    })?;
    if n > 0 {
        bloqueios::ao_ganhar_canal(c, empresa, valor)?;
    }
    Ok(n > 0)
}

pub fn apagar_canal(c: &Connection, id: i64) -> Result<()> {
    let empresa: Option<i64> = c.query_row("SELECT empresa_id FROM canais_contato WHERE id = ?1", [id], |l| l.get(0)).optional()?;
    let empresa = empresa.context("o contato não existe mais")?;
    vigiar(c, empresa, || Ok(c.execute("DELETE FROM canais_contato WHERE id = ?1", [id])?))?;
    indexar(c, empresa)
}

/// O endereço que abre o programa certo. Montado aqui a partir do que já foi conferido e guardado.
pub fn endereco(c: &Connection, id: i64, como: Como) -> Result<String> {
    let (tipo, valor, empresa): (String, String, i64) = c
        .query_row("SELECT tipo, valor, empresa_id FROM canais_contato WHERE id = ?1", [id], |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)))
        .optional()?
        .context("o contato não existe mais")?;
    if !matches!(como, Como::Ligacao) {
        bloqueios::conferir_empresa(c, empresa)?;
    }
    match (como, tipo.as_str()) {
        (Como::Whatsapp, "telefone") => Ok(format!("https://wa.me/{valor}")),
        (Como::Ligacao, "telefone") => Ok(format!("tel:+{valor}")),
        (Como::Email, "email") => Ok(format!("mailto:{valor}")),
        _ => bail!("esse contato não abre desse jeito"),
    }
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::*;

    #[test]
    fn telefone_e_pessoa_ficam_na_empresa_certa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let (a, o) = (empresa(&b, "A"), empresa(&b, "B"));
        let ana = salvar(c, None, a, "Ana", "Dona").unwrap();
        let novo = |e, p| NovoCanal::simples(e, p, Tipo::Telefone, "62 99999-1234");
        salvar_canal(c, None, &novo(a, Some(ana))).unwrap();
        assert!(salvar_canal(c, None, &novo(a, None)).unwrap_err().to_string().contains("já está"));
        assert!(salvar_canal(c, None, &novo(o, Some(ana))).is_err(), "pessoa de outra empresa");
        salvar_canal(c, None, &novo(o, None)).unwrap();

        let canal = canais_da_empresa(c, a).unwrap()[0].id;
        assert_eq!(endereco(c, canal, Como::Whatsapp).unwrap(), "https://wa.me/5562999991234");
        assert!(endereco(c, canal, Como::Email).is_err());

        apagar(c, ana).unwrap();
        assert!(canais_da_empresa(c, a).unwrap().is_empty());
        assert_eq!(canais_da_empresa(c, o).unwrap().len(), 1);
    }
}
