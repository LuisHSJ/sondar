//! Quando copiar, por quanto tempo guardar e a segunda pasta (pendrive, OneDrive...).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::banco::{Banco, Copia, eh_futura};
use crate::caminhos::Caminhos;
use crate::preferencias::Preferencias;

const AUTOMATICA: &str = "automatica";
/// Só as automáticas são apagadas. As outras ficam até a pessoa apagar.
const GUARDAR: usize = 14;
const CHAVE_AVISO: &str = "avisoCopia";
/// Por que a última cópia do dia não foi feita. Some quando uma dá certo.
const CHAVE_FALHA: &str = "falhaCopia";
/// As automáticas que este computador pôs na segunda pasta. Outro computador pode usar a mesma.
const CHAVE_LEVADAS: &str = "copiasLevadas";
/// Dias sem uma cópia boa até avisar em Hoje.
const TOLERANCIA: i64 = 3;

/// Copia e leva para a segunda pasta, se houver. Se só a segunda falhar, a cópia vale e fica um aviso.
pub fn fazer(banco: &Banco, caminhos: &Caminhos, rotulo: &str) -> Result<Copia> {
    let copia = banco.copiar(rotulo).context("não foi possível criar a cópia")?;
    let aviso = levar(banco, caminhos, &copia).err().map(|erro| {
        tracing::warn!(erro = %format!("{erro:#}"), "a cópia não chegou à segunda pasta");
        format!("A última cópia não chegou à outra pasta: {erro}.")
    });
    banco.gravar_configuracao(CHAVE_AVISO, &aviso)?;
    banco.gravar_configuracao(CHAVE_FALHA, &None::<String>)?;
    Ok(copia)
}

pub fn aviso(banco: &Banco) -> Result<Option<String>> {
    if let Some(falha) = falha(banco)? {
        return Ok(Some(format!("A cópia do dia não foi feita: {falha}.")));
    }
    Ok(banco.ler_configuracao::<Option<String>>(CHAVE_AVISO)?.flatten())
}

fn falha(banco: &Banco) -> Result<Option<String>> {
    Ok(banco.ler_configuracao::<Option<String>>(CHAVE_FALHA)?.flatten())
}

/// O aviso de Hoje: as cópias estão falhando, e a última boa já tem dias.
pub fn atraso(banco: &Banco) -> Result<Option<String>> {
    let Some(falha) = falha(banco)? else { return Ok(None) };
    let ultima = banco.ultima_copia().and_then(|c| chrono::DateTime::parse_from_rfc3339(&c.criada_em).ok());
    let desde = match ultima {
        Some(q) if chrono::Local::now().signed_duration_since(q) <= chrono::TimeDelta::days(TOLERANCIA) => return Ok(None),
        Some(q) => format!("A última cópia de segurança é de {}.", q.format("%d/%m/%Y")),
        None => "Ainda não há nenhuma cópia de segurança.".into(),
    };
    Ok(Some(format!("{desde} As novas não estão sendo feitas: {falha}.")))
}

/// Ao voltar uma cópia, o que se sabe das cópias continua sendo o deste computador.
pub fn manter(atual: &Banco, novo: &Banco) -> Result<()> {
    for chave in [CHAVE_AVISO, CHAVE_FALHA] {
        novo.gravar_configuracao(chave, &atual.ler_configuracao::<Option<String>>(chave)?.flatten())?;
    }
    novo.gravar_configuracao(CHAVE_LEVADAS, &levadas(atual)?)
}

fn levadas(banco: &Banco) -> Result<Vec<String>> {
    Ok(banco.ler_configuracao(CHAVE_LEVADAS)?.unwrap_or_default())
}

fn levar(banco: &Banco, caminhos: &Caminhos, copia: &Copia) -> Result<()> {
    let segunda = Preferencias::ler(banco)?.pasta_copias;
    if segunda.is_empty() {
        return Ok(());
    }
    let segunda = Path::new(&segunda);
    if !segunda.is_dir() {
        anyhow::bail!("{} não foi encontrada", segunda.display());
    }
    let parcial = segunda.join(format!("{}.parcial", copia.arquivo));
    let resultado = fs::copy(caminhos.copias.join(&copia.arquivo), &parcial)
        .and_then(|_| fs::rename(&parcial, segunda.join(&copia.arquivo)));
    if resultado.is_err() {
        let _ = fs::remove_file(&parcial);
    }
    resultado.with_context(|| format!("não foi possível gravar em {}", segunda.display()))
}

/// Uma por dia, enquanto o app está aberto ou na bandeja. Se falhar, o motivo fica guardado para a pessoa ver.
pub fn diaria(banco: &Banco, caminhos: &Caminhos) -> Result<Option<Copia>> {
    let feita = tentar_diaria(banco, caminhos);
    if let Err(erro) = &feita {
        banco.gravar_configuracao(CHAVE_FALHA, &Some(format!("{erro:#}")))?;
    }
    feita
}

fn tentar_diaria(banco: &Banco, caminhos: &Caminhos) -> Result<Option<Copia>> {
    let limite = chrono::Local::now() - chrono::TimeDelta::hours(20);
    let recente = banco.copias().iter().filter(|c| c.rotulo == AUTOMATICA && !eh_futura(c)).any(|c| {
        chrono::DateTime::parse_from_rfc3339(&c.criada_em).is_ok_and(|q| q > limite)
    });
    if recente {
        return Ok(None);
    }
    let copia = fazer(banco, caminhos, AUTOMATICA)?;
    // As que estão aqui também são deste computador: as de antes de o app anotar o que leva.
    let daqui: Vec<_> = banco.copias().into_iter().filter(|c| c.rotulo == AUTOMATICA && !eh_futura(c)).map(|c| c.arquivo).collect();
    limpar(&caminhos.copias, daqui.clone());
    let segunda = Preferencias::ler(banco)?.pasta_copias;
    if !segunda.is_empty() && Path::new(&segunda).is_dir() {
        let mut nossas = levadas(banco)?;
        nossas.extend(daqui);
        nossas.sort();
        nossas.dedup();
        // A lista pode ter vindo de uma cópia: só nomes de cópias, nunca outro caminho.
        nossas.retain(|n| eh_automatica(n) && Path::new(&segunda).join(n).is_file());
        banco.gravar_configuracao(CHAVE_LEVADAS, &limpar(Path::new(&segunda), nossas))?;
    }
    Ok(Some(copia))
}

fn eh_automatica(nome: &str) -> bool {
    nome.starts_with("crm-") && nome.ends_with(&format!("-{AUTOMATICA}.db")) && !nome.contains(['/', '\\', ':'])
}

/// Apaga as mais antigas da lista e devolve as que ficaram.
fn limpar(pasta: &Path, mut nomes: Vec<String>) -> Vec<String> {
    nomes.sort();
    let sobram = nomes.len().saturating_sub(GUARDAR);
    let mut ficam = nomes.split_off(sobram);
    for velha in nomes {
        if let Err(erro) = fs::remove_file(pasta.join(&velha)) {
            tracing::warn!(%erro, "cópia automática antiga não foi apagada");
            ficam.push(velha);
        }
    }
    ficam
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn diaria_faz_uma_leva_para_a_segunda_pasta_e_limpa_so_as_automaticas() {
        let dir = tempfile::tempdir().unwrap();
        let c = Caminhos::em(dir.path().join("dados"));
        c.criar().unwrap();
        let segunda = dir.path().join("pendrive");
        fs::create_dir(&segunda).unwrap();
        let banco = Banco::abrir(&c).unwrap();
        let prefs = Preferencias { pasta_copias: segunda.to_str().unwrap().into(), ..Preferencias::default() };
        prefs.gravar(&banco).unwrap();
        for dia in 1..=20 {
            fs::write(c.copias.join(format!("crm-2026-01-{dia:02}-100000000-automatica.db")), "x").unwrap();
        }
        fs::write(c.copias.join("crm-2026-01-01-100000000-manual.db"), "x").unwrap();
        fs::write(segunda.join("foto.db"), "x").unwrap();

        let nova = diaria(&banco, &c).unwrap().unwrap();
        assert!(segunda.join(&nova.arquivo).exists() && segunda.join("foto.db").exists());
        assert_eq!(diaria(&banco, &c).unwrap(), None);
        assert_eq!(banco.copias().len(), GUARDAR + 1);
        assert_eq!(aviso(&banco).unwrap(), None);

        fs::remove_dir_all(&segunda).unwrap();
        fazer(&banco, &c, "manual").unwrap();
        assert!(aviso(&banco).unwrap().unwrap().contains("não foi encontrada"));
    }

    fn com_segunda() -> (tempfile::TempDir, Caminhos, std::path::PathBuf, Banco) {
        let dir = tempfile::tempdir().unwrap();
        let c = Caminhos::em(dir.path().join("dados"));
        c.criar().unwrap();
        let segunda = dir.path().join("nuvem");
        fs::create_dir(&segunda).unwrap();
        let banco = Banco::abrir(&c).unwrap();
        Preferencias { pasta_copias: segunda.to_str().unwrap().into(), ..Preferencias::default() }.gravar(&banco).unwrap();
        (dir, c, segunda, banco)
    }

    #[test]
    fn na_segunda_pasta_so_apaga_o_que_este_computador_levou() {
        let (_d, c, segunda, banco) = com_segunda();
        let nome = |mes: u32, dia: u32| format!("crm-2026-{mes:02}-{dia:02}-100000000-automatica.db");
        for dia in 1..=20 {
            fs::write(segunda.join(nome(1, dia)), "de outro computador").unwrap();
        }
        // Umas foram anotadas; outras são de antes, e ainda estão aqui.
        for dia in 1..=20 {
            fs::write(segunda.join(nome(2, dia)), "deste").unwrap();
            if dia > 10 {
                fs::write(c.copias.join(nome(2, dia)), "deste").unwrap();
            }
        }
        banco.gravar_configuracao(CHAVE_LEVADAS, &(1..=10).map(|d| nome(2, d)).chain(["../dados/crm.db".into()]).collect::<Vec<_>>()).unwrap();
        diaria(&banco, &c).unwrap().unwrap();
        assert!((1..=20).all(|d| segunda.join(nome(1, d)).exists()));
        assert_eq!((1..=20).filter(|d| segunda.join(nome(2, *d)).exists()).collect::<Vec<_>>(), (8..=20).collect::<Vec<_>>());
        assert_eq!(levadas(&banco).unwrap().len(), GUARDAR);
        assert!(c.banco.exists());
    }

    #[test]
    fn a_falha_da_copia_do_dia_chega_a_pessoa_e_some_quando_da_certo() {
        let (_d, c, _s, banco) = com_segunda();
        // Um arquivo no lugar da pasta: nenhuma cópia pode ser gravada.
        fs::remove_dir_all(&c.copias).unwrap();
        fs::write(&c.copias, "x").unwrap();
        assert!(diaria(&banco, &c).is_err());
        assert!(aviso(&banco).unwrap().unwrap().contains("não foi feita"));
        assert!(atraso(&banco).unwrap().unwrap().contains("não há nenhuma"));

        fs::remove_file(&c.copias).unwrap();
        fs::create_dir(&c.copias).unwrap();
        let ha = |dias| (chrono::Local::now() - chrono::TimeDelta::days(dias)).format("crm-%Y-%m-%d-%H%M%S%3f-manual.db").to_string();
        fs::write(c.copias.join(ha(5)), "x").unwrap();
        assert!(atraso(&banco).unwrap().unwrap().contains("é de"));
        fs::write(c.copias.join(ha(2)), "x").unwrap();
        assert_eq!(atraso(&banco).unwrap(), None);

        diaria(&banco, &c).unwrap().unwrap();
        assert_eq!((aviso(&banco).unwrap(), atraso(&banco).unwrap()), (None, None));
    }

    #[test]
    fn copia_com_data_no_futuro_nao_para_as_diarias() {
        let (_d, c, _s, banco) = com_segunda();
        fs::write(c.copias.join("crm-2099-01-01-100000000-automatica.db"), "x").unwrap();
        let nova = diaria(&banco, &c).unwrap();
        assert!(nova.is_some());
        assert_eq!(banco.ultima_copia(), nova);
        assert_eq!(diaria(&banco, &c).unwrap(), None);
    }
}
