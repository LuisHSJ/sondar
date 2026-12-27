//! Planilha (CSV ou XLSX) para o cadastro. A prévia faz a importação de verdade e desfaz no fim,
//! então os números dela são exatamente os que a pessoa vai ter.

use std::io::{Cursor, Read};

use anyhow::{Context, Result, bail};
use base64::Engine;
use calamine::{Data, DataRef, Reader};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::empresas::{self, Dados};
use super::negocios::{self, Novo};
use super::{contatos, eventos, listar, texto};

const LIMITE_LINHAS: usize = 50_000;
const LIMITE_AVISOS: usize = 100;
/// A última linha que o Excel aceita.
const ULTIMA_LINHA: usize = 1_048_576;
/// Lugares na tabela, contando os vazios: 50 mil linhas com 100 colunas.
const LIMITE_CELULAS: usize = 5_000_000;
const LIMITE_TEXTO: usize = 100 * 1024 * 1024;
/// O arquivo XLSX é compactado: estes são os tamanhos depois de abrir. As partes de apoio, como a dos estilos, são pequenas.
const LIMITE_ABERTO: u64 = 120 * 1024 * 1024;
const LIMITE_APOIO: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Campo {
    Nome,
    RazaoSocial,
    Cnpj,
    Atividade,
    Cidade,
    Uf,
    Endereco,
    Site,
    Telefone,
    Email,
    Contato,
    Cargo,
    Nota,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arquivo {
    pub nome: String,
    /// Base64.
    pub conteudo: String,
}

#[derive(Debug, Serialize)]
pub struct Leitura {
    pub colunas: Vec<Coluna>,
    pub linhas: usize,
}

#[derive(Debug, Serialize)]
pub struct Coluna {
    pub titulo: String,
    pub exemplo: String,
    pub campo: Option<Campo>,
}

#[derive(Debug, Default, Serialize)]
pub struct Resultado {
    pub novas: usize,
    /// Já existiam e ganharam dados que faltavam.
    pub completadas: usize,
    /// Já existiam e nada mudou.
    pub iguais: usize,
    pub ignoradas: usize,
    /// Só os primeiros. O total de linhas puladas está em `ignoradas`.
    pub avisos: Vec<Aviso>,
}

#[derive(Debug, Serialize)]
pub struct Aviso {
    /// Como a pessoa vê na planilha: o título é a linha 1.
    pub linha: usize,
    pub texto: String,
}

struct Tabela {
    titulos: Vec<String>,
    /// Número da linha no arquivo e as células.
    linhas: Vec<(usize, Vec<String>)>,
}

pub fn ler(arquivo: &Arquivo) -> Result<Leitura> {
    let t = tabela(arquivo)?;
    let mut usados = Vec::new();
    let colunas = t
        .titulos
        .iter()
        .enumerate()
        .map(|(i, titulo)| {
            // Só telefone e e-mail podem vir em mais de uma coluna.
            let campo = sugerir(titulo).filter(|c| matches!(c, Campo::Telefone | Campo::Email) || !usados.contains(c));
            usados.extend(campo);
            Coluna {
                titulo: titulo.clone(),
                exemplo: t.linhas.iter().filter_map(|(_, l)| texto::limpo(l.get(i)?)).next().unwrap_or_default(),
                campo,
            }
        })
        .collect();
    Ok(Leitura { colunas, linhas: t.linhas.len() })
}

fn sugerir(titulo: &str) -> Option<Campo> {
    let t = texto::normalizar(titulo);
    let tem = |p: &str| t.split(' ').any(|x| x == p);
    Some(match t.as_str() {
        "nome" | "empresa" | "nome fantasia" | "fantasia" | "nome da empresa" | "cliente" | "title" | "name" => Campo::Nome,
        "contato" | "responsavel" | "pessoa" | "nome do contato" | "decisor" | "socio" => Campo::Contato,
        "razao" | "razao social" => Campo::RazaoSocial,
        "estado" | "uf" => Campo::Uf,
        "cidade" | "municipio" | "city" => Campo::Cidade,
        "cargo" | "funcao" => Campo::Cargo,
        "site" | "website" | "url" | "pagina" => Campo::Site,
        "atividade" | "segmento" | "ramo" | "categoria" | "category" | "setor" | "cnae" => Campo::Atividade,
        "endereco" | "address" | "logradouro" | "endereco completo" => Campo::Endereco,
        "observacao" | "observacoes" | "obs" | "nota" | "notas" | "anotacoes" => Campo::Nota,
        _ if tem("cnpj") => Campo::Cnpj,
        _ if ["telefone", "telefones", "celular", "whatsapp", "fone", "tel", "phone"].iter().any(|p| tem(p)) => Campo::Telefone,
        _ if tem("email") || tem("mail") => Campo::Email,
        _ => return None,
    })
}

pub fn executar(c: &Connection, arquivo: &Arquivo, mapa: &[Option<Campo>], por_no_funil: bool) -> Result<Resultado> {
    let t = tabela(arquivo)?;
    if !mapa.iter().flatten().any(|m| matches!(m, Campo::Nome | Campo::RazaoSocial)) {
        bail!("diga qual coluna tem o nome da empresa");
    }
    let mut r = Resultado::default();
    for (linha, celulas) in &t.linhas {
        let mut avisar = |texto: String| {
            if r.avisos.len() < LIMITE_AVISOS {
                r.avisos.push(Aviso { linha: *linha, texto });
            }
        };
        let ficha = juntar_colunas(celulas, mapa, &mut avisar);
        if ficha.dados.nome.is_empty() {
            avisar("sem nome, não entrou".into());
            r.ignoradas += 1;
            continue;
        }
        let (id, nova) = match existente(c, &ficha.dados, None)? {
            Some(id) => (id, false),
            None => {
                let id = empresas::salvar(c, None, &ficha.dados, None)?;
                c.execute("DELETE FROM origens WHERE empresa_id = ?1", [id])?;
                (id, true)
            }
        };
        let mudou = guardar(c, id, nova, &ficha)?;
        if nova {
            r.novas += 1;
            if por_no_funil {
                negocios::salvar(c, None, &Novo { empresa_id: id, titulo: String::new(), valor_centavos: None, etapa_id: None })?;
            }
        } else if mudou {
            r.completadas += 1;
        } else {
            r.iguais += 1;
        }
        if nova || mudou {
            empresas::registrar_origem(c, id, "planilha", Some(&arquivo.nome))?;
            empresas::indexar(c, id)?;
        }
    }
    Ok(r)
}

#[derive(Default)]
struct Ficha {
    dados: Dados,
    telefones: Vec<String>,
    emails: Vec<String>,
    contato: String,
    cargo: String,
    notas: Vec<String>,
}

/// Dado ruim vira aviso e fica de fora; a empresa entra mesmo assim.
fn juntar_colunas(celulas: &[String], mapa: &[Option<Campo>], avisar: &mut impl FnMut(String)) -> Ficha {
    let mut f = Ficha::default();
    for (celula, campo) in celulas.iter().zip(mapa) {
        let (Some(campo), Some(valor)) = (campo, texto::limpo(celula)) else { continue };
        match campo {
            Campo::Nome => f.dados.nome = valor,
            Campo::RazaoSocial => f.dados.razao_social = valor,
            Campo::Atividade => f.dados.atividade = valor,
            Campo::Cidade => f.dados.cidade = valor,
            Campo::Endereco => f.dados.endereco = valor,
            Campo::Contato => f.contato = valor,
            Campo::Cargo => f.cargo = valor,
            Campo::Nota => f.notas.push(valor),
            Campo::Cnpj => {
                // O Excel guarda CNPJ como número e come os zeros da esquerda.
                let completo = if valor.bytes().all(|b| b.is_ascii_digit()) { format!("{valor:0>14}") } else { valor };
                match texto::cnpj(&completo) {
                    Ok(v) => f.dados.cnpj = v.unwrap_or_default(),
                    Err(e) => avisar(format!("{e}")),
                }
            }
            Campo::Uf => match texto::uf(&valor) {
                Ok(v) => f.dados.uf = v.unwrap_or_default(),
                Err(e) => avisar(format!("{e}")),
            },
            Campo::Site => match texto::site(&valor) {
                Ok(v) => f.dados.site = v.unwrap_or_default(),
                Err(e) => avisar(format!("{e}")),
            },
            Campo::Telefone => {
                for parte in valor.split(['/', ';', ',', '|', '\n']) {
                    match texto::telefone(parte) {
                        Ok(v) => f.telefones.extend(v),
                        Err(e) => avisar(format!("{e}")),
                    }
                }
            }
            Campo::Email => {
                for parte in valor.split(['/', ';', ',', '|', '\n', ' ']) {
                    match texto::email(parte) {
                        Ok(v) => f.emails.extend(v),
                        Err(e) => avisar(format!("{e}")),
                    }
                }
            }
        }
    }
    if f.dados.nome.is_empty() {
        f.dados.nome = f.dados.razao_social.clone();
    }
    // "Goiânia - GO" e "Goiânia/GO"
    if f.dados.uf.is_empty()
        && let Some((cidade, uf)) = f.dados.cidade.rsplit_once(['-', '/'])
        && let Ok(Some(uf)) = texto::uf(uf)
    {
        (f.dados.cidade, f.dados.uf) = (cidade.trim().to_owned(), uf);
    }
    f
}

/// A mesma empresa com certeza: mesmo CNPJ, ou mesmo nome e cidade sem CNPJs nem estados diferentes.
/// Telefone igual não basta, porque contador e galeria atendem várias. Esses casos a ficha aponta.
/// `achado`: de qual resultado de busca vêm os dados. Dois perfis no Maps são duas empresas, a menos que tenham um telefone em comum.
pub fn existente(c: &Connection, d: &Dados, achado: Option<i64>) -> Result<Option<i64>> {
    let candidatas = listar(
        c,
        "SELECT e.id, e.cnpj, e.cidade, e.uf,
            EXISTS (SELECT 1 FROM achados a JOIN achados x ON x.maps_id <> a.maps_id WHERE a.id = ?4 AND x.empresa_id = e.id)
            AND NOT EXISTS (SELECT 1 FROM canais_contato k JOIN achados_telefones t ON t.valor = k.valor
                WHERE t.achado_id = ?4 AND k.empresa_id = e.id AND k.tipo = 'telefone')
         FROM empresas e WHERE e.cnpj = ?1 OR e.nome_normal = ?2
         ORDER BY coalesce(e.cnpj = ?1, 0) DESC, coalesce(e.uf = ?3, 0) DESC, e.cnpj IS ?1 DESC, e.id",
        params![texto::limpo(&d.cnpj), texto::normalizar(&d.nome), texto::limpo(&d.uf), achado],
        |l| Ok((l.get::<_, i64>(0)?, l.get::<_, Option<String>>(1)?, l.get::<_, Option<String>>(2)?, l.get::<_, Option<String>>(3)?, l.get::<_, bool>(4)?)),
    )?;
    let cidade = texto::normalizar(&d.cidade);
    Ok(candidatas
        .into_iter()
        .find(|(_, cnpj, dela, uf, outro_perfil)| match cnpj {
            Some(x) if !d.cnpj.is_empty() => *x == d.cnpj,
            _ => {
                let outro_estado = uf.as_ref().is_some_and(|uf| !d.uf.is_empty() && *uf != d.uf);
                texto::normalizar(dela.as_deref().unwrap_or("")) == cidade && !outro_estado && !outro_perfil
            }
        })
        .map(|(id, ..)| id))
}

fn guardar(c: &Connection, id: i64, nova: bool, f: &Ficha) -> Result<bool> {
    let mut mudou = !nova && empresas::completar(c, id, &f.dados)?;
    let mut pessoa = None;
    if !f.contato.is_empty() {
        let normal = texto::normalizar(&f.contato);
        let ja = contatos::da_empresa(c, id)?.into_iter().find(|p| texto::normalizar(&p.nome) == normal);
        pessoa = Some(match ja {
            Some(p) => p.id,
            None => {
                mudou = true;
                contatos::salvar(c, None, id, &f.contato, &f.cargo)?
            }
        });
    }
    for (tipo, valores) in [("telefone", &f.telefones), ("email", &f.emails)] {
        for valor in valores {
            mudou |= contatos::acrescentar_canal(c, id, pessoa, tipo, valor)?;
        }
    }
    for nota in &f.notas {
        let ja: bool = c.prepare_cached("SELECT EXISTS (SELECT 1 FROM eventos WHERE empresa_id = ?1 AND texto = ?2)")?
            .query_row(params![id, nota], |l| l.get(0))?;
        if !ja {
            eventos::registrar(c, id, None, "nota", nota)?;
            mudou = true;
        }
    }
    Ok(mudou)
}

fn tabela(arquivo: &Arquivo) -> Result<Tabela> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(&arquivo.conteudo).context("o arquivo não chegou inteiro")?;
    let brutas = if bytes.starts_with(b"PK") {
        ler_xlsx(bytes)?
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        bail!("esse é o formato antigo do Excel (.xls). Abra e salve como .xlsx ou .csv");
    } else {
        ler_csv(&bytes)?
    };
    let mut cheias = brutas.into_iter().enumerate().map(|(i, l)| (i + 1, l)).filter(|(_, l)| l.iter().any(|x| !x.trim().is_empty()));
    let (_, titulos) = cheias.next().context("a planilha está vazia")?;
    let titulos: Vec<String> = titulos.iter().map(|t| t.trim().to_owned()).collect();
    let linhas: Vec<_> = cheias.collect();
    if linhas.is_empty() {
        bail!("a planilha só tem a linha de títulos");
    }
    if linhas.len() > LIMITE_LINHAS {
        bail!("a planilha tem {} linhas. Divida em partes de até {LIMITE_LINHAS}", linhas.len());
    }
    Ok(Tabela { titulos, linhas })
}

fn ler_xlsx(bytes: Vec<u8>) -> Result<Vec<Vec<String>>> {
    conferir_tamanho(&bytes)?;
    let mut livro: calamine::Xlsx<_> =
        calamine::open_workbook_from_rs(Cursor::new(bytes)).context("não foi possível abrir a planilha do Excel")?;
    let aba = livro.sheet_names().first().cloned().context("a planilha não tem nenhuma aba")?;
    let mut folha = livro.worksheet_cells_reader(&aba).context("a primeira aba não pôde ser lida")?;
    // Uma célula por vez: duas nos cantos da folha não podem virar uma tabela de bilhões de vazias.
    // As linhas vazias do topo contam, para o número da linha bater com o do Excel.
    let mut linhas: Vec<Vec<String>> = Vec::new();
    let (mut lugares, mut letras, mut primeira) = (0, 0, usize::MAX);
    while let Some(c) = folha.next_cell().context("a primeira aba não pôde ser lida")? {
        letras += match c.get_value() {
            DataRef::Empty => continue,
            DataRef::SharedString(s) => s.len(),
            DataRef::String(s) => s.len(),
            _ => 0,
        };
        let (linha, coluna) = (c.get_position().0 as usize, c.get_position().1 as usize);
        if linhas.len() <= linha && linha < ULTIMA_LINHA {
            linhas.resize_with(linha + 1, Vec::new);
        }
        let destino = linhas.get_mut(linha).context("a planilha tem uma linha fora do lugar")?;
        lugares += (coluna + 1).saturating_sub(destino.len());
        if lugares > LIMITE_CELULAS || letras > LIMITE_TEXTO {
            bail!("a planilha é grande demais. Deixe só as colunas das empresas, ou divida em partes");
        }
        if destino.len() <= coluna {
            destino.resize(coluna + 1, String::new());
        }
        destino[coluna] = celula(&Data::from(c.get_value().clone()));
        primeira = primeira.min(coluna);
    }
    // As colunas vazias da esquerda não entram.
    for l in &mut linhas {
        l.drain(..primeira.min(l.len()));
    }
    Ok(linhas)
}

/// Um arquivo pequeno pode abrir em gigabytes. O tamanho escrito nele pode mentir, então aqui ele é aberto por partes, sem guardar nada.
fn conferir_tamanho(bytes: &[u8]) -> Result<()> {
    let mut pacote = zip::ZipArchive::new(Cursor::new(bytes)).context("não foi possível abrir a planilha do Excel")?;
    let mut total = 0;
    for i in 0..pacote.len() {
        let parte = pacote.by_index(i).context("não foi possível abrir a planilha do Excel")?;
        let nome = parte.name().context("não foi possível abrir a planilha do Excel")?.to_lowercase();
        let apoio = (nome.ends_with(".xml") || nome.ends_with(".rels")) && !nome.contains("worksheets/") && !nome.ends_with("sharedstrings.xml");
        let limite = if apoio { LIMITE_APOIO.min(LIMITE_ABERTO - total) } else { LIMITE_ABERTO - total };
        let lidos = std::io::copy(&mut parte.take(limite + 1), &mut std::io::sink()).context("a planilha do Excel está danificada")?;
        if lidos > limite {
            bail!("a planilha é grande demais. Deixe só a aba das empresas e tente de novo");
        }
        total += lidos;
    }
    Ok(())
}

fn celula(d: &Data) -> String {
    match d {
        // Número grande sem ".0" nem notação científica: telefone e CNPJ vêm assim.
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
        Data::Empty | Data::Error(_) => String::new(),
        outro => outro.to_string(),
    }
}

/// Alguns programas escrevem "sep=;" antes dos títulos, para o Excel. A linha fica em branco, para a numeração não mudar.
fn sem_declaracao(texto: String) -> (String, Option<u8>) {
    let linha = texto.lines().next().unwrap_or("");
    let limpa = linha.trim().trim_matches('"').to_ascii_lowercase();
    match limpa.strip_prefix("sep=").map(str::as_bytes) {
        Some([s]) if s.is_ascii_punctuation() || *s == b'\t' => (texto[linha.len()..].to_owned(), Some(*s)),
        // Fora das aspas, a tabulação some na limpeza.
        Some([]) => (texto[linha.len()..].to_owned(), Some(b'\t')),
        _ => (texto, None),
    }
}

/// O que separa as colunas. O que está entre aspas ou parênteses faz parte do título. No empate vale o ";", que é o do Excel em português.
fn separador(titulo: &str) -> u8 {
    let mut contas = [(b'\t', 0), (b',', 0), (b';', 0)];
    let (mut aspas, mut parenteses) = (false, false);
    for b in titulo.bytes() {
        match b {
            b'"' => aspas = !aspas,
            b'(' if !aspas => parenteses = true,
            b')' if !aspas => parenteses = false,
            _ if !aspas && !parenteses => contas.iter_mut().filter(|(s, _)| *s == b).for_each(|(_, n)| *n += 1),
            _ => {}
        }
    }
    contas.into_iter().max_by_key(|(_, n)| *n).map_or(b';', |(s, _)| s)
}

fn ler_csv(bytes: &[u8]) -> Result<Vec<Vec<String>>> {
    // O Excel brasileiro salva CSV em Windows-1252; quase todo o resto usa UTF-8.
    let texto = match std::str::from_utf8(bytes) {
        Ok(t) => t.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => encoding_rs::Encoding::for_bom(bytes).map_or(encoding_rs::WINDOWS_1252, |(e, _)| e).decode(bytes).0.into_owned(),
    };
    if texto.contains('\0') {
        bail!("esse arquivo não é uma planilha CSV nem XLSX");
    }
    let (texto, declarado) = sem_declaracao(texto);
    let titulo = texto.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let separador = declarado.unwrap_or_else(|| separador(titulo));
    let mut leitor = csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(separador).from_reader(texto.as_bytes());
    let mut linhas: Vec<Vec<String>> = Vec::new();
    for registro in leitor.records() {
        let registro = registro.context("o arquivo CSV tem uma linha que não dá para ler")?;
        // Repõe as linhas em branco, que o leitor pula, para a numeração bater. A posição dele é a do
        // começo das linhas puladas.
        let numero = registro.position().map_or(0, |p| {
            let puladas = texto.as_bytes()[p.byte() as usize..].iter().take_while(|b| matches!(b, b'\r' | b'\n'));
            p.line() as usize + puladas.filter(|b| **b == b'\n').count()
        });
        while linhas.len() + 1 < numero {
            linhas.push(Vec::new());
        }
        linhas.push(registro.iter().map(str::to_owned).collect());
    }
    Ok(linhas)
}

#[cfg(test)]
pub mod testes {
    use super::super::apoio::banco;
    use super::super::empresas::{Consulta, Filtro};
    use super::*;

    pub fn arquivo(bytes: &[u8]) -> Arquivo {
        Arquivo { nome: "lista.csv".into(), conteudo: base64::engine::general_purpose::STANDARD.encode(bytes) }
    }

    fn mapa(a: &Arquivo) -> Vec<Option<Campo>> {
        ler(a).unwrap().colunas.iter().map(|c| c.campo).collect()
    }

    fn numeros(r: &Resultado) -> (usize, usize, usize, usize) {
        (r.novas, r.completadas, r.iguais, r.ignoradas)
    }

    fn todas(c: &Connection) -> Vec<empresas::Item> {
        let q = Consulta { busca: String::new(), cidade: None, filtro: Filtro::Todas, inicio: 0, limite: 100, ordem: super::empresas::Ordem::Nome, descendente: false };
        empresas::consultar(c, &q).unwrap().itens
    }

    const LISTA: &str = "Empresa;CNPJ;Telefone;E-mail;Cidade;Contato;Observações;Extra\n\
        Pão Bom;11222333000181;(62) 99999-1234 / 62 3222-1234;ana@pao.com;Goiânia - GO;Ana;Cliente antigo;x\n\
        Pão Bom;;;;Anápolis;;;\n\
        \n\
        ;;62999990000;;;;;\n\
        Oficina;11222333000182;123;;Goiânia/GO;;;\n\
        PAO BOM;;62 98888-0000;;goiania;;;\n";

    #[test]
    fn importa_sem_repetir_e_aponta_a_linha_do_problema() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = arquivo(LISTA.as_bytes());
        use Campo::*;
        assert_eq!(mapa(&a), [Some(Nome), Some(Cnpj), Some(Telefone), Some(Email), Some(Cidade), Some(Contato), Some(Nota), None]);

        let r = executar(c, &a, &mapa(&a), true).unwrap();
        assert_eq!(numeros(&r), (3, 1, 0, 1));
        assert_eq!(r.avisos.iter().map(|a| a.linha).collect::<Vec<_>>(), [5, 6, 6]);
        let lista = todas(c);
        assert_eq!(lista.iter().map(|i| (i.nome.as_str(), i.cidade.as_deref())).collect::<Vec<_>>(), [
            ("Oficina", Some("Goiânia")), ("Pão Bom", Some("Goiânia")), ("Pão Bom", Some("Anápolis")),
        ]);
        assert!(lista.iter().all(|i| i.etapa.as_deref() == Some("Novo")));
        let f = empresas::abrir(c, lista[1].id).unwrap();
        assert_eq!((f.canais.len(), f.contatos.len(), f.dados.uf.as_str()), (4, 1, "GO"));
        assert_eq!(f.origens[0].detalhe.as_deref(), Some("lista.csv"));

        let r = executar(c, &a, &mapa(&a), true).unwrap();
        assert_eq!(numeros(&r), (0, 0, 4, 1), "importar de novo não muda nada");
        assert_eq!(empresas::abrir(c, lista[1].id).unwrap().negocios.len(), 1);
    }

    #[test]
    fn nao_troca_o_que_a_pessoa_escreveu() {
        let (_d, b) = banco();
        let c = b.conexao();
        let d = Dados { nome: "Pão Bom".into(), cidade: "Goiânia".into(), atividade: "Meu texto".into(), ..Dados::default() };
        let id = empresas::salvar(c, None, &d, None).unwrap();
        let a = arquivo("nome,cidade,segmento,site\nPão Bom,Goiânia,Padaria,paobom.com.br\n".as_bytes());
        assert_eq!(numeros(&executar(c, &a, &mapa(&a), false).unwrap()), (0, 1, 0, 0));
        let f = empresas::dados(c, id).unwrap();
        assert_eq!((f.atividade.as_str(), f.site.as_str()), ("Meu texto", "https://paobom.com.br"));
    }

    #[test]
    fn le_csv_do_excel_brasileiro() {
        let a = arquivo(&encoding_rs::WINDOWS_1252.encode("Nome;Município\r\nAção \"\"X\"\";São Luís\r\n").0);
        let l = ler(&a).unwrap();
        assert_eq!((l.colunas[1].titulo.as_str(), l.colunas[1].exemplo.as_str(), l.linhas), ("Município", "São Luís", 1));
        assert!(ler(&arquivo(b"\xD0\xCF\x11\xE0resto")).unwrap_err().to_string().contains(".xls"));
        assert!(ler(&arquivo(b"")).is_err());
        assert!(ler(&arquivo(b"nome;cidade\n")).is_err());
    }

    #[test]
    fn mesmo_nome_em_outro_estado_e_outra_empresa() {
        let (_d, b) = banco();
        let c = b.conexao();
        let a = arquivo("nome;uf;telefone\nAuto Escola Brasil;GO;(62) 99999-1234\nAuto Escola Brasil;SP;(11) 99999-1234\n".as_bytes());
        assert_eq!(numeros(&executar(c, &a, &mapa(&a), false).unwrap()), (2, 0, 0, 0));
        // A do mesmo estado vem antes da que não tem estado, mesmo mais nova.
        for uf in ["", "MG"] {
            empresas::salvar(c, None, &Dados { nome: "Loja".into(), uf: uf.into(), ..Dados::default() }, None).unwrap();
        }
        let mg = Dados { nome: "Loja".into(), uf: "MG".into(), ..Dados::default() };
        let achou = existente(c, &mg, None).unwrap().unwrap();
        assert_eq!(empresas::dados(c, achou).unwrap().uf, "MG");
    }

    #[test]
    fn separador_nao_se_engana_com_virgula_no_titulo_nem_com_sep() {
        let l = ler(&arquivo("Nome;Telefone (fixo, celular, zap)\nPão Bom;62 99999-1234\n".as_bytes())).unwrap();
        assert_eq!(l.colunas.iter().map(|c| c.campo).collect::<Vec<_>>(), [Some(Campo::Nome), Some(Campo::Telefone)]);
        let l = ler(&arquivo("Nome;\"Telefone, fixo, celular\"\nPão Bom;62 99999-1234\n".as_bytes())).unwrap();
        assert_eq!(l.colunas.len(), 2);
        let l = ler(&arquivo("\u{feff}sep=;\r\nNome;Cidade\r\nPão Bom;Goiânia\r\n".as_bytes())).unwrap();
        assert_eq!((l.colunas[0].titulo.as_str(), l.linhas), ("Nome", 1));
        let t = tabela(&arquivo(b"sep=,\nNome,Cidade; UF; Pais\nA,B\n")).unwrap();
        assert_eq!((t.titulos.len(), t.linhas[0].0), (2, 3), "a linha continua a do arquivo");
        assert_eq!(tabela(&arquivo(b"sep=\t\nNome\tCidade\nA\tB\n")).unwrap().titulos.len(), 2);
    }

    /// Uma planilha com a aba e os textos dados.
    fn xlsx(folha: &str, textos: &str) -> Arquivo {
        use std::io::Write;
        const NS: &str = "http://schemas.openxmlformats.org";
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (nome, corpo) in [
            ("_rels/.rels", format!("<Relationships xmlns=\"{NS}/package/2006/relationships\"><Relationship Id=\"r1\" Type=\"{NS}/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")),
            ("xl/workbook.xml", format!("<workbook xmlns=\"{NS}/spreadsheetml/2006/main\" xmlns:r=\"{NS}/officeDocument/2006/relationships\"><sheets><sheet name=\"A\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>")),
            ("xl/_rels/workbook.xml.rels", format!("<Relationships xmlns=\"{NS}/package/2006/relationships\"><Relationship Id=\"r1\" Type=\"{NS}/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"r2\" Type=\"{NS}/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>")),
            ("xl/sharedStrings.xml", format!("<sst xmlns=\"{NS}/spreadsheetml/2006/main\">{textos}</sst>")),
            ("xl/worksheets/sheet1.xml", format!("<worksheet xmlns=\"{NS}/spreadsheetml/2006/main\"><sheetData>{folha}</sheetData></worksheet>")),
        ] {
            z.start_file(nome, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(corpo.as_bytes()).unwrap();
        }
        arquivo(&z.finish().unwrap().into_inner())
    }

    #[test]
    fn le_a_planilha_do_excel_com_a_linha_certa() {
        let folha = "<row r=\"2\"><c r=\"B2\" t=\"s\"><v>0</v></c><c r=\"C2\" t=\"s\"><v>1</v></c></row>
            <row r=\"4\"><c r=\"B4\" t=\"s\"><v>2</v></c><c r=\"C4\"><v>62999991234</v></c><c r=\"XFD4\" s=\"0\"/></row>";
        let t = tabela(&xlsx(folha, "<si><t>Nome</t></si><si><t>Telefone</t></si><si><t>Pão Bom</t></si>")).unwrap();
        assert_eq!(t.titulos, ["Nome", "Telefone"]);
        assert_eq!(t.linhas, [(4, vec!["Pão Bom".to_owned(), "62999991234".to_owned()])]);
    }

    #[test]
    fn planilha_minuscula_nao_gasta_gigabytes() {
        let erro = |a: &Arquivo| tabela(a).err().map(|e| format!("{e:#}")).unwrap_or_default();
        // Só duas células, nos dois cantos da folha: antes, a tabela inteira era criada, com 17 bilhões de lugares.
        let cantos = xlsx("<row r=\"1\"><c r=\"A1\"><v>1</v></c></row><row r=\"1048576\"><c r=\"XFD1048576\"><v>1</v></c></row>", "");
        assert_eq!(tabela(&cantos).unwrap().linhas.len(), 1);
        let largas: String = (1..=400).map(|l| format!("<row r=\"{l}\"><c r=\"XFD{l}\"><v>1</v></c></row>")).collect();
        assert!(erro(&xlsx(&largas, "")).contains("grande demais"));
        // Um texto comprido repetido em muitas células.
        let repetido: String = (1..=300).map(|l| format!("<row r=\"{l}\"><c r=\"A{l}\" t=\"s\"><v>0</v></c></row>")).collect();
        assert!(erro(&xlsx(&repetido, &format!("<si><t>{}</t></si>", "a".repeat(1024 * 1024)))).contains("grande demais"));
        // Um arquivo que abre em mais de 120 MB.
        let bomba = xlsx("", &" ".repeat(121 * 1024 * 1024));
        assert!(bomba.conteudo.len() < 1024 * 1024 && erro(&bomba).contains("grande demais"));
    }

    #[test]
    fn numeros_do_excel_viram_texto_inteiro() {
        assert_eq!(celula(&Data::Float(62_999_991_234.0)), "62999991234");
        assert_eq!(celula(&Data::Float(191_000_000.0)), "191000000");
        assert_eq!(celula(&Data::Float(1.5)), "1.5");
        // CNPJ do Banco do Brasil, que começa com oito zeros.
        let f = juntar_colunas(&["191".into()], &[Some(Campo::Cnpj)], &mut |_| {});
        assert_eq!(f.dados.cnpj, "00000000000191");
    }
}
