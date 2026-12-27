//! Quem pediu para não receber mensagens. O que fica guardado é um código do telefone ou e-mail, nunca o próprio.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use super::{agora, exigir, fila, listar, texto};

pub const MOTIVO: &str = "pediu para parar";
const SAL: &str = "SELECT json_extract(valor, '$') FROM configuracoes WHERE chave = 'sal_bloqueios'";

/// Os segredos de outros computadores, que vieram com as cópias deles. Uma lista em JSON.
const OUTROS_SAIS: &str = "SELECT j.value FROM configuracoes, json_each(valor) j WHERE chave = 'saisDeOutrasCopias'";

pub(super) fn codigo(c: &Connection, valor: &str) -> Result<String> {
    Ok(com_sal(&sal(c)?, valor))
}

fn sal(c: &Connection) -> Result<String> {
    c.prepare_cached(SAL)?.query_row([], |l| l.get(0)).context("falta o segredo dos bloqueios no banco")
}

fn com_sal(sal: &str, valor: &str) -> String {
    Sha256::digest(format!("{sal}|{valor}")).iter().map(|b| format!("{b:02x}")).collect()
}

/// Todos os códigos que este telefone, e-mail ou `do_cnpj` pode ter: com e sem o nono dígito, e com o segredo de cada computador.
/// O primeiro é o usado nos bloqueios novos.
fn codigos(c: &Connection, valor: &str) -> Result<Vec<String>> {
    let sais = guardados(c)?;
    Ok(texto::formas(valor).iter().flat_map(|v| sais.iter().map(move |s| com_sal(s, v))).collect())
}

/// O primeiro segredo é o deste computador.
fn guardados(c: &Connection) -> Result<Vec<String>> {
    let mut sais = vec![sal(c)?];
    sais.extend(listar(c, OUTROS_SAIS, [], |l| l.get::<_, String>(0))?);
    Ok(sais)
}

pub fn tem(c: &Connection, valor: &str) -> Result<bool> {
    let mut existe = c.prepare_cached("SELECT EXISTS (SELECT 1 FROM bloqueios WHERE codigo = ?1)")?;
    for codigo in codigos(c, valor)? {
        if existe.query_row([codigo], |l| l.get(0))? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn do_cnpj(cnpj: &str) -> String {
    format!("cnpj:{cnpj}")
}

pub fn conferir_empresa(c: &Connection, empresa: i64) -> Result<()> {
    if da_empresa(c, empresa)?.is_some() {
        bail!("essa empresa pediu para não receber mensagens");
    }
    Ok(())
}

pub fn da_empresa(c: &Connection, empresa: i64) -> Result<Option<String>> {
    Ok(c.prepare_cached("SELECT bloqueada_em FROM empresas WHERE id = ?1")?.query_row([empresa], |l| l.get(0)).optional()?.flatten())
}

fn canais(c: &Connection, empresa: i64) -> Result<Vec<String>> {
    listar(c, "SELECT valor FROM canais_contato WHERE empresa_id = ?1", [empresa], |l| l.get(0))
}

/// Tudo que identifica a empresa: telefones, e-mails e o CNPJ.
fn sinais(c: &Connection, empresa: i64) -> Result<Vec<String>> {
    let mut v = canais(c, empresa)?;
    let cnpj: Option<String> = c.query_row("SELECT cnpj FROM empresas WHERE id = ?1", [empresa], |l| l.get(0)).optional()?.flatten();
    v.extend(cnpj.map(|x| do_cnpj(&x)));
    Ok(v)
}

/// Guarda os códigos sem espalhar o bloqueio para quem divide o telefone com ela.
pub fn guardar_codigos(c: &Connection, empresa: i64) -> Result<()> {
    for valor in sinais(c, empresa)? {
        guardar_codigo(c, &valor)?;
    }
    Ok(())
}

fn guardar_codigo(c: &Connection, valor: &str) -> Result<()> {
    c.prepare_cached("INSERT OR IGNORE INTO bloqueios (codigo, em) VALUES (?1, ?2)")?.execute(params![codigo(c, valor)?, agora()])?;
    Ok(())
}

/// Vale para os telefones e e-mails dela, em qualquer cadastro que os tenha ou venha a ter, e para o CNPJ.
pub fn bloquear(c: &Connection, empresa: i64) -> Result<()> {
    exigir(marcar(c, empresa)?, "a empresa")?;
    guardar_codigos(c, empresa)?;
    for valor in canais(c, empresa)?.iter().flat_map(|v| texto::formas(v)) {
        for outra in listar(c, "SELECT empresa_id FROM canais_contato WHERE valor = ?1", [&valor], |l| l.get::<_, i64>(0))? {
            marcar(c, outra)?;
        }
        c.execute("UPDATE achados SET descartado = 1 WHERE id IN (SELECT achado_id FROM achados_telefones WHERE valor = ?1)", [&valor])?;
    }
    c.execute("UPDATE achados SET descartado = 1 WHERE cnpj = (SELECT cnpj FROM empresas WHERE id = ?1)", [empresa])?;
    Ok(())
}

pub fn desbloquear(c: &Connection, empresa: i64) -> Result<()> {
    exigir(c.execute("UPDATE empresas SET bloqueada_em = NULL WHERE id = ?1", [empresa])?, "a empresa")?;
    for valor in sinais(c, empresa)? {
        // Outra empresa bloqueada tem o mesmo telefone: ele continua bloqueado para quem entrar depois.
        let mut de_outra = false;
        for forma in texto::formas(&valor) {
            de_outra |= c.query_row(
                "SELECT EXISTS (SELECT 1 FROM canais_contato k JOIN empresas e ON e.id = k.empresa_id WHERE k.valor = ?1 AND e.bloqueada_em IS NOT NULL)",
                [forma], |l| l.get::<_, bool>(0))?;
        }
        if de_outra {
            continue;
        }
        for codigo in codigos(c, &valor)? {
            c.execute("DELETE FROM bloqueios WHERE codigo = ?1", [codigo])?;
        }
    }
    fila::devolver(c, empresa, MOTIVO)
}

/// Chamar sempre que uma empresa ganha um telefone, e-mail ou CNPJ. O que uma empresa bloqueada ganha também fica bloqueado.
pub fn ao_ganhar_canal(c: &Connection, empresa: i64, valor: &str) -> Result<()> {
    if tem(c, valor)? {
        marcar(c, empresa)?;
    } else if da_empresa(c, empresa)?.is_some() {
        guardar_codigo(c, valor)?;
    }
    Ok(())
}

/// Os bloqueios feitos antes de o celular valer com e sem o nono dígito, e antes de o CNPJ contar.
pub fn reaplicar_uma_vez(c: &Connection) -> Result<()> {
    const FEITO: &str = "bloqueiosReaplicados";
    if c.query_row("SELECT EXISTS (SELECT 1 FROM configuracoes WHERE chave = ?1)", [FEITO], |l| l.get(0))? {
        return Ok(());
    }
    reaplicar(c)?;
    c.execute("INSERT INTO configuracoes (chave, valor) VALUES (?1, 'true')", [FEITO])?;
    Ok(())
}

/// Marca quem está no cadastro e tem um bloqueio, e guarda os códigos de quem está marcado com o segredo deste computador.
fn reaplicar(c: &Connection) -> Result<()> {
    const DE_TODAS: &str = "SELECT empresa_id, valor FROM canais_contato UNION ALL SELECT id, 'cnpj:' || cnpj FROM empresas WHERE cnpj IS NOT NULL";
    for (empresa, valor) in listar(c, DE_TODAS, [], |l| Ok((l.get(0)?, l.get::<_, String>(1)?)))? {
        if tem(c, &valor)? {
            marcar(c, empresa)?;
        }
    }
    for empresa in listar(c, "SELECT id FROM empresas WHERE bloqueada_em IS NOT NULL", [], |l| l.get(0))? {
        guardar_codigos(c, empresa)?;
    }
    Ok(())
}

fn marcar(c: &Connection, empresa: i64) -> Result<usize> {
    let n = c.execute("UPDATE empresas SET bloqueada_em = coalesce(bloqueada_em, ?2) WHERE id = ?1", params![empresa, agora()])?;
    fila::cancelar(c, empresa, MOTIVO, true)?;
    Ok(n)
}

/// O que não pode se perder ao voltar uma cópia antiga: um pedido de parada feito depois dela.
pub struct Guardados {
    /// O primeiro é o deste computador.
    sais: Vec<String>,
    linhas: Vec<(String, String)>,
}

pub fn guardar(c: &Connection) -> Result<Guardados> {
    Ok(Guardados { sais: guardados(c)?, linhas: listar(c, "SELECT codigo, em FROM bloqueios", [], |l| Ok((l.get(0)?, l.get(1)?)))? })
}

/// Junta aos da cópia. Os códigos dela podem ter outro segredo: ele fica guardado, para continuarem valendo.
pub fn devolver(c: &Connection, g: &Guardados) -> Result<()> {
    let mut outros = guardar(c)?.sais;
    outros.extend_from_slice(&g.sais);
    outros.sort();
    outros.dedup();
    outros.retain(|s| *s != g.sais[0]);
    c.execute("UPDATE configuracoes SET valor = json_quote(?1) WHERE chave = 'sal_bloqueios'", [&g.sais[0]])?;
    c.execute("INSERT INTO configuracoes (chave, valor) VALUES ('saisDeOutrasCopias', ?1) ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor", [serde_json::to_string(&outros)?])?;
    for (codigo, em) in &g.linhas {
        c.execute("INSERT OR IGNORE INTO bloqueios (codigo, em) VALUES (?1, ?2)", [codigo, em])?;
    }
    reaplicar(c)
}

#[cfg(test)]
mod testes {
    use super::super::apoio::{banco, empresa};
    use super::super::contatos::{self, NovoCanal, Tipo};
    use super::super::empresas;
    use super::*;

    fn com_telefone(b: &crate::banco::Banco, nome: &str, fone: &str) -> i64 {
        let e = empresa(b, nome);
        contatos::salvar_canal(b.conexao(), None, &NovoCanal::simples(e, None, Tipo::Telefone, fone)).unwrap();
        e
    }

    #[test]
    fn continua_valendo_depois_de_apagar_e_sem_guardar_o_telefone() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_telefone(&b, "A", "62 99999-1234");
        let mesma = com_telefone(&b, "A filial", "62 99999-1234");
        bloquear(c, a).unwrap();
        assert!(da_empresa(c, mesma).unwrap().is_some(), "o mesmo telefone em outro cadastro");
        empresas::apagar(c, a).unwrap();
        empresas::apagar(c, mesma).unwrap();
        let guardado: String = c.query_row("SELECT group_concat(codigo) FROM bloqueios", [], |l| l.get(0)).unwrap();
        assert!(guardado.len() == 64 && !guardado.contains("999991234"));

        let nova = com_telefone(&b, "A de novo", "(62) 99999-1234");
        assert!(conferir_empresa(c, nova).is_err());
        assert!(conferir_empresa(c, com_telefone(&b, "B", "62 99999-0000")).is_ok());
        desbloquear(c, nova).unwrap();
        assert!(conferir_empresa(c, com_telefone(&b, "C", "62 99999-1234")).is_ok());
    }

    #[test]
    fn telefone_que_chega_depois_do_pedido_tambem_fica_bloqueado() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_telefone(&b, "A", "62 99999-1234");
        bloquear(c, a).unwrap();
        contatos::salvar_canal(c, None, &NovoCanal::simples(a, None, Tipo::Telefone, "62 98888-0000")).unwrap();
        let o = com_telefone(&b, "Outra", "62 97777-0000");
        empresas::juntar(c, a, o).unwrap();
        empresas::apagar(c, a).unwrap();
        assert!(conferir_empresa(c, com_telefone(&b, "A de novo", "62 98888-0000")).is_err());
        assert!(conferir_empresa(c, com_telefone(&b, "Outra de novo", "62 97777-0000")).is_err());
    }

    #[test]
    fn vale_para_o_mesmo_celular_sem_o_nono_digito_mas_nao_para_um_fixo_parecido() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_telefone(&b, "A", "62 99999-1234");
        let antiga = com_telefone(&b, "A na planilha", "62 9999-1234");
        bloquear(c, a).unwrap();
        assert!(conferir_empresa(c, antiga).is_err(), "é o mesmo celular");
        assert!(conferir_empresa(c, com_telefone(&b, "A de novo", "(62) 9999-1234")).is_err());
        let fixo = com_telefone(&b, "Fixo", "62 3222-1234");
        bloquear(c, fixo).unwrap();
        assert!(conferir_empresa(c, com_telefone(&b, "Celular", "62 93222-1234")).is_ok());
    }

    #[test]
    fn o_cnpj_tambem_fica_bloqueado() {
        let (_d, b) = banco();
        let c = b.conexao();
        let com_cnpj = || super::super::apoio::dados("Padaria", "Goiânia");
        let nova = || empresas::salvar(c, None, &empresas::Dados { cnpj: "11222333000181".into(), ..com_cnpj() }, None).unwrap();
        let a = nova();
        bloquear(c, a).unwrap();
        empresas::apagar(c, a).unwrap();
        let de_novo = nova();
        assert!(conferir_empresa(c, de_novo).is_err());
        desbloquear(c, de_novo).unwrap();
        empresas::apagar(c, de_novo).unwrap();
        assert!(conferir_empresa(c, nova()).is_ok());
    }

    #[test]
    fn os_bloqueios_antigos_passam_a_valer_para_as_duas_formas() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = com_telefone(&b, "A", "62 99999-1234");
        let antiga = com_telefone(&b, "A na planilha", "62 9999-1234");
        bloquear(c, a).unwrap();
        c.execute("UPDATE empresas SET bloqueada_em = NULL WHERE id = ?1", [antiga]).unwrap();
        c.execute("DELETE FROM configuracoes WHERE chave = 'bloqueiosReaplicados'", []).unwrap();
        reaplicar_uma_vez(c).unwrap();
        assert!(conferir_empresa(c, antiga).is_err());
        // Só uma vez: depois disso, quem divide o telefone com um bloqueado não é bloqueado de surpresa.
        c.execute("UPDATE empresas SET bloqueada_em = NULL WHERE id = ?1", [antiga]).unwrap();
        reaplicar_uma_vez(c).unwrap();
        assert!(conferir_empresa(c, antiga).is_ok());
    }

    #[test]
    fn voltar_uma_copia_antiga_nao_esquece_quem_pediu_para_parar() {
        let (d, mut b) = banco();
        let a = com_telefone(&b, "A", "62 99999-1234");
        let copia = b.copiar("manual").unwrap();
        bloquear(b.conexao(), a).unwrap();
        b.restaurar(&d.path().join("copias").join(copia.arquivo)).unwrap();
        assert!(conferir_empresa(b.conexao(), a).is_err());
    }

    #[test]
    fn copia_de_outro_computador_junta_os_pedidos_dos_dois() {
        let (d, antigo) = banco();
        let da_copia = com_telefone(&antigo, "Da cópia", "62 98888-0000");
        com_telefone(&antigo, "X", "62 99999-1234");
        let apagada = com_telefone(&antigo, "Apagada na cópia", "62 97777-0000");
        for e in [da_copia, apagada] {
            bloquear(antigo.conexao(), e).unwrap();
        }
        empresas::apagar(antigo.conexao(), apagada).unwrap();
        let copia = d.path().join("copias").join(antigo.copiar("manual").unwrap().arquivo);

        let (_d2, mut novo) = banco();
        for (nome, fone) in [("X", "62 99999-1234"), ("Só daqui", "62 96666-0000")] {
            let e = com_telefone(&novo, nome, fone);
            bloquear(novo.conexao(), e).unwrap();
        }
        // Repetir não perde nem repete.
        for _ in 0..2 {
            novo.restaurar(&copia).unwrap();
            let c = novo.conexao();
            for fone in ["5562988880000", "5562999991234", "5562977770000", "5562966660000"] {
                assert!(tem(c, fone).unwrap(), "{fone}");
            }
            assert!(!tem(c, "5562955550000").unwrap());
            assert_eq!(codigos(c, "x").unwrap().len(), 2);
            let livres: i64 = c.query_row("SELECT count(*) FROM empresas WHERE bloqueada_em IS NULL", [], |l| l.get(0)).unwrap();
            assert_eq!(livres, 0);
        }
        // Quem está no cadastro usa o segredo deste computador, e desbloquear funciona.
        desbloquear(novo.conexao(), da_copia).unwrap();
        assert!(!tem(novo.conexao(), "5562988880000").unwrap());
        // Quem não está continua bloqueado se voltar.
        assert!(conferir_empresa(novo.conexao(), com_telefone(&novo, "Voltou", "62 97777-0000")).is_err());
    }
}
