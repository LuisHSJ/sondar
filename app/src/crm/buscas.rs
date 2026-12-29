//! Cada busca por ramo e cidade, com o andamento de cada fonte.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{agora, exigir, listar, texto};
use crate::fontes::lugares::Cidade;
use crate::fontes::ramos::Ramo;
use crate::fontes::{Fim, Fonte, Posicao};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Estado {
    #[default]
    Esperando,
    Rodando,
    Pronta,
    /// Terminou antes de ver tudo.
    Limite,
    Parada,
    Falhou,
    Pulada,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Etapa {
    pub estado: Estado,
    pub quantas: u32,
    pub total: Option<u32>,
    pub mensagem: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Andamento {
    pub receita: Etapa,
    pub maps: Etapa,
    pub sites: Etapa,
}

impl Andamento {
    pub fn da(&mut self, fonte: Fonte) -> &mut Etapa {
        match fonte {
            Fonte::Receita => &mut self.receita,
            Fonte::Maps => &mut self.maps,
            Fonte::Site => &mut self.sites,
        }
    }
}

impl Etapa {
    pub fn pulada(mensagem: &str) -> Self {
        Self { estado: Estado::Pulada, mensagem: Some(mensagem.into()), ..Self::default() }
    }

    pub fn terminar(&mut self, fim: &Fim) {
        let (estado, mensagem) = match fim {
            Fim::Completa => (Estado::Pronta, None),
            Fim::Teto(m) => (Estado::Pronta, Some(m)),
            Fim::Limite(m) => (Estado::Limite, Some(m)),
            Fim::Parada => (Estado::Parada, None),
            Fim::Falhou(m) => (Estado::Falhou, Some(m)),
        };
        self.estado = estado;
        // O aviso do começo, como o do ramo que a Receita não separa, continua valendo.
        if let Some(m) = mensagem {
            self.mensagem = Some(self.mensagem.take().map_or_else(|| m.clone(), |antes| format!("{antes}. Além disso, {m}")));
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Busca {
    pub id: i64,
    pub ramo: String,
    /// "Goiânia, GO" ou "Brasil inteiro".
    pub cidade: String,
    pub pais_inteiro: bool,
    pub em: String,
    pub rodando: bool,
    pub andamento: Andamento,
    pub total: i64,
    /// A abertura mais nova que a Receita informou: mostra o atraso dos dados.
    pub abertura_mais_nova: Option<String>,
    /// O centro da cidade.
    pub centro: Posicao,
    /// Os pontos da cidade que a busca já consultou no Google Maps, na ordem.
    pub areas: Vec<Posicao>,
    /// O app repete esta busca toda semana.
    pub acompanhada: bool,
    /// As que ainda não tinham aparecido e não foram adicionadas nem descartadas.
    pub novas: i64,
    pub novas_vistas: bool,
}

const CAMPOS: &str = "b.id, b.ramo, b.cidade, b.em, b.rodando, b.andamento,
    (SELECT count(*) FROM buscas_achados WHERE busca_id = b.id),
    (SELECT max(a.abertura) FROM achados a JOIN buscas_achados x ON x.achado_id = a.id WHERE x.busca_id = b.id), b.areas, b.acompanhada,
    (SELECT count(*) FROM buscas_achados x JOIN achados a ON a.id = x.achado_id WHERE x.busca_id = b.id AND x.nova = 1 AND a.empresa_id IS NULL AND a.descartado = 0),
    b.novas_vistas
    FROM buscas b";

type Linha = (i64, String, String, String, bool, String, i64, Option<String>, String, bool, i64, bool);

fn ler(l: &Row<'_>) -> rusqlite::Result<Linha> {
    Ok((l.get(0)?, l.get(1)?, l.get(2)?, l.get(3)?, l.get(4)?, l.get(5)?, l.get(6)?, l.get(7)?, l.get(8)?, l.get(9)?, l.get(10)?, l.get(11)?))
}

fn montar(t: Linha) -> Result<Busca> {
    let (ramo, cidade): (Ramo, Cidade) = (serde_json::from_str(&t.1)?, serde_json::from_str(&t.2)?);
    Ok(Busca {
        id: t.0,
        ramo: ramo.nome,
        cidade: cidade.rotulo(),
        pais_inteiro: cidade.pais_inteiro(),
        em: t.3,
        rodando: t.4,
        andamento: serde_json::from_str(&t.5)?,
        total: t.6,
        abertura_mais_nova: t.7,
        centro: Posicao { lat: cidade.lat, lon: cidade.lon },
        areas: serde_json::from_str(&t.8)?,
        acompanhada: t.9,
        novas: t.10,
        novas_vistas: t.11,
    })
}

pub fn todas(c: &Connection) -> Result<Vec<Busca>> {
    listar(c, &format!("SELECT {CAMPOS} ORDER BY b.em DESC, b.id DESC"), [], ler)?.into_iter().map(montar).collect()
}

pub fn abrir(c: &Connection, id: i64) -> Result<Busca> {
    montar(c.prepare_cached(&format!("SELECT {CAMPOS} WHERE b.id = ?1"))?.query_row([id], ler).optional()?.context("essa busca não existe mais")?)
}

/// O ramo e a cidade de uma busca.
pub fn alvo(c: &Connection, id: i64) -> Result<(Ramo, Cidade)> {
    let (r, k): (String, String) = c
        .query_row("SELECT ramo, cidade FROM buscas WHERE id = ?1", [id], |l| Ok((l.get(0)?, l.get(1)?)))
        .optional()?
        .context("essa busca não existe mais")?;
    Ok((serde_json::from_str(&r)?, serde_json::from_str(&k)?))
}

fn chave(ramo: &Ramo, cidade: &Cidade) -> String {
    format!("{}|{}", texto::normalizar(&ramo.nome), cidade.codigo)
}

/// O ramo como ficou na última vez que esta busca rodou, com as atividades marcadas.
pub fn ramo_de_antes(c: &Connection, ramo: &Ramo, cidade: &Cidade) -> Result<Option<Ramo>> {
    let texto: Option<String> = c.query_row("SELECT ramo FROM buscas WHERE chave = ?1", [chave(ramo, cidade)], |l| l.get(0)).optional()?;
    Ok(texto.map(|t| serde_json::from_str(&t)).transpose()?)
}

/// Cria ou reabre a busca desse ramo e cidade, já marcada como rodando.
pub fn iniciar(c: &Connection, ramo: &Ramo, cidade: &Cidade, andamento: &Andamento) -> Result<i64> {
    let chave = chave(ramo, cidade);
    // Quando o Maps não é consultado de novo, valem as áreas da última vez.
    let recomeca = andamento.maps.estado == Estado::Rodando;
    // As novas que a pessoa já viu deixam de ser novas. As que ninguém viu continuam esperando.
    c.execute("UPDATE buscas_achados SET nova = 0 WHERE nova = 1 AND busca_id IN (SELECT id FROM buscas WHERE chave = ?1 AND novas_vistas = 1)", [&chave])?;
    Ok(c.query_row(
        "INSERT INTO buscas (chave, ramo, cidade, em, rodando, andamento) VALUES (?1, ?2, ?3, ?4, 1, ?5)
         ON CONFLICT (chave) DO UPDATE SET ramo = excluded.ramo, em = excluded.em, rodando = 1, andamento = excluded.andamento,
            areas = iif(?6, '[]', areas)
         RETURNING id",
        params![chave, serde_json::to_string(ramo)?, serde_json::to_string(cidade)?, agora(), serde_json::to_string(andamento)?, recomeca],
        |l| l.get(0),
    )?)
}

/// Como o Maps terminou neste ramo e cidade, se respondeu há pouco tempo. A busca cortada pelo limite da hora não vale: falta ver o resto.
/// Nem a de antes do mapa, que não guardou onde as empresas ficam.
pub fn maps_guardado(c: &Connection, ramo: &Ramo, cidade: &Cidade) -> Result<Option<Etapa>> {
    const DIAS: i64 = 7;
    let desde = (chrono::Utc::now() - chrono::TimeDelta::days(DIAS)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let texto: Option<String> = c.query_row(
        "SELECT andamento FROM buscas WHERE chave = ?1 AND maps_em >= ?2
            AND json_extract(andamento, '$.maps.estado') = 'pronta' AND areas <> '[]'",
        params![chave(ramo, cidade), desde],
        |l| l.get(0),
    )
    .optional()?;
    Ok(texto.map(|t| serde_json::from_str::<Andamento>(&t)).transpose()?.map(|a| a.maps))
}

/// Quantas consultas ao Google fizeram as buscas que a pessoa apagou, e quando foi a última.
const DAS_APAGADAS: &str = "maps_das_apagadas";

/// Consultas ao Google na última hora, em todas as buscas, mesmo nas apagadas.
pub fn consultas_na_hora(c: &Connection) -> Result<u32> {
    let desde = (chrono::Utc::now() - chrono::TimeDelta::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    Ok(c.query_row(
        "SELECT (SELECT coalesce(sum(maps_consultas), 0) FROM buscas WHERE maps_em >= ?1)
            + coalesce((SELECT json_extract(valor, '$.quantas') FROM configuracoes WHERE chave = ?2 AND json_extract(valor, '$.em') >= ?1), 0)",
        [desde.as_str(), DAS_APAGADAS],
        |l| l.get(0),
    )?)
}

pub fn contar_consulta(c: &Connection, id: i64) -> Result<()> {
    let desde = (chrono::Utc::now() - chrono::TimeDelta::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    c.execute(
        "UPDATE buscas SET maps_consultas = 1 + CASE WHEN maps_em >= ?2 THEN maps_consultas ELSE 0 END, maps_em = ?3 WHERE id = ?1",
        params![id, desde, agora()],
    )?;
    Ok(())
}

/// As páginas seguintes do mesmo ponto não contam de novo.
pub fn anotar_area(c: &Connection, id: i64, area: Posicao) -> Result<()> {
    let texto: String = c.query_row("SELECT areas FROM buscas WHERE id = ?1", [id], |l| l.get(0))?;
    let mut areas: Vec<Posicao> = serde_json::from_str(&texto)?;
    if areas.last() != Some(&area) {
        areas.push(area);
        c.execute("UPDATE buscas SET areas = ?2 WHERE id = ?1", params![id, serde_json::to_string(&areas)?])?;
    }
    Ok(())
}

pub fn ligar(c: &Connection, busca: i64, achado: i64) -> Result<bool> {
    let n = c.prepare_cached("INSERT OR IGNORE INTO buscas_achados (busca_id, achado_id, nova) SELECT id, ?2, acompanhada FROM buscas WHERE id = ?1")?.execute([busca, achado])?;
    if n > 0 {
        c.prepare_cached("UPDATE buscas SET novas_vistas = 0 WHERE id = ?1 AND novas_vistas = 1")?.execute([busca])?;
    }
    Ok(n > 0)
}

pub fn acompanhar(c: &Connection, id: i64, sim: bool) -> Result<()> {
    // No meio da primeira busca, tudo que chega pareceria novo.
    if sim && abrir(c, id)?.rodando {
        bail!("Espere a busca terminar para acompanhar");
    }
    c.execute("UPDATE buscas_achados SET nova = 0 WHERE busca_id = ?1", [id])?;
    exigir(c.execute("UPDATE buscas SET acompanhada = ?2, novas_vistas = 0 WHERE id = ?1", params![id, sim])?, "essa busca")
}

pub fn ver_novas(c: &Connection, id: i64) -> Result<()> {
    exigir(c.execute("UPDATE buscas SET novas_vistas = 1 WHERE id = ?1", [id])?, "essa busca")
}

/// Quantas empresas novas a pessoa ainda não viu, em todas as buscas.
pub fn por_ver(c: &Connection) -> Result<i64> {
    Ok(c.query_row(
        "SELECT count(DISTINCT x.achado_id) FROM buscas_achados x JOIN buscas b ON b.id = x.busca_id JOIN achados a ON a.id = x.achado_id
         WHERE x.nova = 1 AND b.novas_vistas = 0 AND a.empresa_id IS NULL AND a.descartado = 0",
        [],
        |l| l.get(0),
    )?)
}

/// As acompanhadas que já podem rodar de novo, a mais antiga primeiro. A que falhou ou foi interrompida tenta no dia seguinte.
pub fn a_repetir(c: &Connection) -> Result<Vec<i64>> {
    let ha = |dias| (chrono::Utc::now() - chrono::TimeDelta::days(dias)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    // `maps_em` entra na conta porque o resultado do Google vale por 7 dias: antes disso, ele seria só repetido.
    listar(
        c,
        "SELECT id FROM buscas WHERE acompanhada = 1 AND rodando = 0 AND (max(em, coalesce(maps_em, '')) < ?1
            OR (em < ?2 AND (json_extract(andamento, '$.receita.estado') IN ('falhou', 'parada') OR json_extract(andamento, '$.maps.estado') IN ('falhou', 'parada'))))
         ORDER BY em, id",
        [ha(7), ha(1)],
        |l| l.get(0),
    )
}

pub fn existe(c: &Connection, id: i64) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS (SELECT 1 FROM buscas WHERE id = ?1)", [id], |l| l.get(0))?)
}

pub fn andar(c: &Connection, id: i64, mudar: impl FnOnce(&mut Andamento)) -> Result<()> {
    let texto: String = c.query_row("SELECT andamento FROM buscas WHERE id = ?1", [id], |l| l.get(0))?;
    let mut a: Andamento = serde_json::from_str(&texto)?;
    mudar(&mut a);
    c.execute("UPDATE buscas SET andamento = ?2 WHERE id = ?1", params![id, serde_json::to_string(&a)?])?;
    Ok(())
}

pub fn encerrar(c: &Connection, id: i64) -> Result<()> {
    c.execute("UPDATE buscas SET rodando = 0 WHERE id = ?1", [id])?;
    Ok(())
}

/// O app fechou, ou os dados foram trocados, com uma busca no meio.
pub fn interromper(c: &Connection) -> Result<()> {
    for id in listar(c, "SELECT id FROM buscas WHERE rodando = 1", [], |l| l.get::<_, i64>(0))? {
        andar(c, id, |a| {
            for e in [&mut a.receita, &mut a.maps, &mut a.sites] {
                if matches!(e.estado, Estado::Rodando | Estado::Esperando) {
                    e.terminar(&Fim::Parada);
                }
            }
        })?;
        encerrar(c, id)?;
    }
    Ok(())
}

/// Apaga a busca e o que ela achou, menos o que foi para o CRM, foi descartado ou está em outra busca.
pub fn apagar(c: &Connection, id: i64) -> Result<()> {
    // Sem isto, apagar e buscar de novo passaria do limite por hora do Google.
    let desde = (chrono::Utc::now() - chrono::TimeDelta::hours(1)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    c.execute(
        "INSERT INTO configuracoes (chave, valor)
         SELECT ?2, json_object('quantas', maps_consultas, 'em', maps_em) FROM buscas WHERE id = ?1 AND maps_em >= ?3 AND maps_consultas > 0
         ON CONFLICT (chave) DO UPDATE SET valor = json_object(
            'quantas', json_extract(excluded.valor, '$.quantas') + iif(json_extract(valor, '$.em') >= ?3, json_extract(valor, '$.quantas'), 0),
            'em', max(json_extract(excluded.valor, '$.em'), json_extract(valor, '$.em')))",
        params![id, DAS_APAGADAS, desde],
    )?;
    c.execute(
        "DELETE FROM achados WHERE empresa_id IS NULL AND descartado = 0
            AND id IN (SELECT achado_id FROM buscas_achados WHERE busca_id = ?1)
            AND id NOT IN (SELECT achado_id FROM buscas_achados WHERE busca_id <> ?1)",
        [id],
    )?;
    exigir(c.execute("DELETE FROM buscas WHERE id = ?1", [id])?, "essa busca")
}
