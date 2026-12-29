//! A busca em segundo plano. As threads daqui só falam com a internet: tudo que acham vai como `Novidade`
//! para a thread de dados, a única que mexe no banco.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use rusqlite::Connection;

use crate::banco::Banco;
use crate::crm::achados;
use crate::crm::buscas::{self, Andamento, Estado, Etapa};
use crate::crm::escrita::{Escrita, Material};
use crate::crm::nota::Pesos;
use crate::crm::onde_parou::Conversa;
use crate::crm::responder::Sugestao;
use crate::fontes::lugares::{self, Cidade};
use crate::fontes::ramos::{self, Ramo};
use crate::fontes::receita::{self, Conferencia};
use crate::fontes::site::{self, Achados, Analise, Duvida, Visita};
use crate::ia::{Condicao, Fala, Uso};
use crate::fontes::{Fim, Fonte, Parada, Posicao, Rede, Registro, maps};

const POR_HORA: u32 = 120;
/// Quantas empresas vão de cada vez ao banco, para a janela continuar respondendo.
const LOTE: usize = 100;
const VISITAS_JUNTAS: usize = 6;
const ANTES_DE_REPETIR: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub enum Novidade {
    /// `area`: o ponto da cidade que foi consultado no Google Maps.
    Empresas { vez: u64, fonte: Fonte, area: Option<Posicao>, empresas: Vec<Registro> },
    Site { vez: u64, id: i64, site: String, analise: Analise, achados: Achados },
    Fim { vez: u64, fonte: Fonte, fim: Fim },
    /// A resposta de "Conferir na Receita", para o pedido com este id.
    Conferida { pedido: u64, empresa: i64, resultado: Result<Conferencia, String> },
    /// A IA terminou uma mensagem da fila. `dados` diz em qual banco: se outra cópia foi restaurada, não vale mais.
    Escrita { pedido: Option<u64>, dados: u64, id: i64, material: Box<Material>, gasto: Vec<Uso>, resultado: Result<Escrita, String> },
    /// A IA terminou a resposta sugerida para uma mensagem recebida.
    Sugerida { pedido: u64, dados: u64, evento: i64, gasto: Vec<Uso>, resultado: Result<Sugestao, String> },
    /// A IA resumiu a conversa de uma empresa.
    Resumida { pedido: u64, dados: u64, empresa: i64, conversa: Box<Conversa>, gasto: Vec<Uso>, resultado: Result<String, String> },
    /// O mesmo, no modo automático.
    Respondida { dados: u64, evento: i64, gasto: Vec<Uso>, resultado: Result<Sugestao, String> },
    Motor { pedido: u64, via: crate::ia::Via, condicao: Condicao },
    /// A pessoa escolheu uma pasta ou um arquivo, ou desistiu. Quem recebe é `Ponte::escolhida`.
    Escolhida { pedido: u64, o_que: crate::ponte::Escolha, resultado: Result<Option<std::path::PathBuf>, String> },
    /// Algo aconteceu na conexão do WhatsApp. O quê, a ponte lê na caixa dela.
    Aparelho,
    /// Um áudio virou texto.
    Transcrita { dados: u64, evento: i64, resultado: Result<String, String> },
    /// O modelo da transcrição foi baixado, ou não.
    Modelo { erro: Option<String> },
    /// Os endereços de uma cidade vieram do IBGE, ou não.
    Ceps { vez: u64, cidade: Cidade, resultado: Result<Vec<crate::fontes::ceps::Cep>, String> },
    /// O GitHub disse qual é a versão mais nova do app, ou não.
    Versao { resultado: Result<String, String> },
    /// O assistente falou. `vez` diz em qual conversa: as que já foram fechadas não contam.
    Fala { vez: u64, fala: Fala },
    /// Outro programa de IA consultou o app e espera o resultado.
    Consulta { nome: String, argumentos: serde_json::Value, responder: std::sync::mpsc::Sender<Result<String, String>> },
    /// O assistente pediu uma ferramenta e espera o resultado.
    Ferramenta { vez: u64, nome: String, argumentos: serde_json::Value, responder: std::sync::mpsc::Sender<Result<String, String>> },
}

pub type Enviar = Arc<dyn Fn(Novidade) + Send + Sync>;

struct Atual {
    vez: u64,
    id: i64,
    ramo: Ramo,
    cidade: Cidade,
    genericas: Vec<String>,
    parar: Arc<Parada>,
    faltam: Vec<Fonte>,
}

pub struct Buscador {
    rede: Arc<dyn Rede>,
    enviar: Enviar,
    vez: u64,
    atual: Option<Atual>,
}

impl Buscador {
    pub fn novo(rede: Arc<dyn Rede>, enviar: Enviar) -> Self {
        Self { rede, enviar, vez: 0, atual: None }
    }

    /// Como `iniciar_com`, com as atividades que esta busca já usou antes.
    pub fn iniciar(&mut self, banco: &mut Banco, ramo: &str, cidade: &str, com_maps: bool) -> Result<i64> {
        self.iniciar_com(banco, ramo, cidade, com_maps, None)
    }

    /// Começa e devolve o id. Uma busca por vez. Sem cidade, busca no Brasil inteiro. `atividades`: os códigos da Receita
    /// que a pessoa marcou para um ramo que não tem o próprio.
    pub fn iniciar_com(&mut self, banco: &mut Banco, ramo: &str, cidade: &str, com_maps: bool, atividades: Option<Vec<String>>) -> Result<i64> {
        if self.atual.is_some() {
            bail!("já há uma busca em andamento. Espere terminar ou pare antes de começar outra");
        }
        let mut ramo = ramos::entender(ramo).map_err(anyhow::Error::msg)?;
        let cidade = lugares::onde(cidade).map_err(anyhow::Error::msg)?;
        let c = banco.conexao();
        if ramo.cnaes.is_empty() {
            ramo.cnaes = match atividades {
                Some(marcadas) => marcadas,
                None => buscas::ramo_de_antes(c, &ramo, &cidade)?.map(|r| r.cnaes).unwrap_or_default(),
            };
            if ramo.cnaes.iter().any(|x| ramos::descricao(x).is_none()) {
                bail!("a Receita não tem uma das atividades marcadas");
            }
        }
        let parecidas = ramo.cnaes.is_empty() && !ramos::atividades(&ramo.nome).is_empty();
        if ramo.cnaes.is_empty() && !com_maps {
            bail!(if parecidas {
                "a Receita não reconhece esse ramo pelo nome, e o Google Maps está desligado. Marque uma das atividades parecidas"
            } else {
                "a Receita não reconhece esse ramo, e o Google Maps está desligado. Escolha um ramo da lista"
            });
        }
        let guardado = if com_maps { buscas::maps_guardado(c, &ramo, &cidade)? } else { None };
        let orcamento = POR_HORA.saturating_sub(buscas::consultas_na_hora(c)?);

        let rodando = || Etapa { estado: Estado::Rodando, ..Etapa::default() };
        let mut faltam = vec![];
        let receita = if ramo.cnaes.is_empty() {
            Etapa::pulada(if parecidas {
                "A Receita não reconhece esse ramo pelo nome. Para incluir, faça uma nova busca e marque as atividades parecidas"
            } else {
                "A Receita não reconhece esse ramo pelo nome. Escolha um da lista para incluir"
            })
        } else {
            faltam.push(Fonte::Receita);
            Etapa { mensagem: ramos::aviso(&ramo), ..rodando() }
        };
        let maps = match guardado {
            _ if !com_maps => Etapa::pulada("Desligado em Configurações"),
            Some(antes) => {
                const DE_ANTES: &str = "o Google Maps foi consultado há menos de 7 dias, e o app usa aquele resultado";
                // Se faltaram empresas daquela vez, o aviso continua.
                let parcial = antes.mensagem.as_deref().and_then(maps::parcial);
                Etapa { mensagem: Some(parcial.map_or_else(|| DE_ANTES.into(), |p| format!("{p}. O Maps foi consultado há menos de 7 dias"))), ..antes }
            }
            None => {
                faltam.push(Fonte::Maps);
                rodando()
            }
        };
        let andamento = Andamento { receita, maps, sites: Etapa::default() };
        let id = banco.escrever(|c| buscas::iniciar(c, &ramo, &cidade, &andamento))?;

        self.vez += 1;
        let parar = Arc::new(Parada::default());
        for fonte in &faltam {
            self.consultar(*fonte, &ramo, &cidade, orcamento, &parar)?;
        }
        self.atual =
            Some(Atual { vez: self.vez, id, genericas: achados::genericas(&ramo, &cidade), ramo, cidade, parar, faltam });
        self.ver_sites(banco)?;
        Ok(id)
    }

    fn consultar(&self, fonte: Fonte, ramo: &Ramo, cidade: &Cidade, orcamento: u32, parar: &Arc<Parada>) -> Result<()> {
        let (rede, enviar, parar, vez) = (Arc::clone(&self.rede), Arc::clone(&self.enviar), Arc::clone(parar), self.vez);
        let (ramo, cidade) = (ramo.clone(), cidade.clone());
        self.thread(fonte, move || match fonte {
            Fonte::Maps => maps::buscar(&*rede, &ramo.termo, &cidade, orcamento, &parar, |p| {
                enviar(Novidade::Empresas { vez, fonte, area: Some(p.area), empresas: p.empresas });
            }),
            _ => receita::buscar(&*rede, &ramo.cnaes, &cidade, &parar, |todas| {
                for parte in todas.chunks(LOTE) {
                    enviar(Novidade::Empresas { vez, fonte, area: None, empresas: parte.to_vec() });
                }
            }),
        })
    }

    /// Roda e avisa o fim, mesmo se o código falhar: senão a busca ficaria "rodando" para sempre.
    fn thread(&self, fonte: Fonte, trabalho: impl FnOnce() -> Fim + Send + 'static) -> Result<()> {
        let (enviar, vez) = (Arc::clone(&self.enviar), self.vez);
        std::thread::Builder::new()
            .name(format!("busca {fonte:?}"))
            .spawn(move || {
                let fim = catch_unwind(AssertUnwindSafe(trabalho)).unwrap_or_else(|_| {
                    tracing::error!(?fonte, "uma etapa da busca falhou de forma inesperada");
                    Fim::Falhou("essa parte falhou de forma inesperada".into())
                });
                enviar(Novidade::Fim { vez, fonte, fim });
            })
            .context("não foi possível iniciar a busca")?;
        Ok(())
    }

    /// Quando as fontes terminam, visita os sites que elas trouxeram.
    fn ver_sites(&mut self, banco: &mut Banco) -> Result<()> {
        let Some(a) = self.atual.as_mut().filter(|a| a.faltam.is_empty()) else { return Ok(()) };
        let sites = achados::sites_para_ver(banco.conexao(), a.id)?;
        let total = u32::try_from(sites.len()).unwrap_or(u32::MAX);
        a.faltam.push(Fonte::Site);
        let (id, vez, parar) = (a.id, a.vez, Arc::clone(&a.parar));
        banco.escrever(|c| buscas::andar(c, id, |x| x.sites = Etapa { estado: Estado::Rodando, total: Some(total), ..Etapa::default() }))?;
        let (rede, enviar) = (Arc::clone(&self.rede), Arc::clone(&self.enviar));
        self.thread(Fonte::Site, move || visitar_todos(&rede, sites, &parar, &enviar, vez))
    }

    /// Guarda o que chegou. Notícia de uma busca parada ou apagada é ignorada.
    pub fn receber(&mut self, banco: &mut Banco, pesos: Pesos, novidade: Novidade) -> Result<()> {
        match novidade {
            Novidade::Empresas { vez, fonte, area, empresas } => {
                let Some(a) = self.atual.as_ref().filter(|a| a.vez == vez) else { return Ok(()) };
                banco.escrever(|c| {
                    let mut novas = 0;
                    for r in &empresas {
                        let achado = match &r.cidade {
                            Some(dela) => achados::guardar(c, fonte, r, dela, &achados::genericas(&a.ramo, dela), pesos)?,
                            None => achados::guardar(c, fonte, r, &a.cidade, &a.genericas, pesos)?,
                        };
                        buscas::ligar(c, a.id, achado)?;
                        novas += 1;
                    }
                    if let Some(area) = area {
                        buscas::contar_consulta(c, a.id)?;
                        buscas::anotar_area(c, a.id, area)?;
                    }
                    buscas::andar(c, a.id, |x| x.da(fonte).quantas += novas)
                })
            }
            Novidade::Site { vez, id, site, analise, achados: contatos } => {
                let Some(a) = self.atual.as_ref().filter(|a| a.vez == vez) else { return Ok(()) };
                banco.escrever(|c| {
                    achados::guardar_analise(c, id, &site, &analise, &contatos, pesos)?;
                    buscas::andar(c, a.id, |x| x.sites.quantas += 1)
                })
            }
            Novidade::Fim { vez, fonte, fim } => {
                let Some(a) = self.atual.as_mut().filter(|a| a.vez == vez) else { return Ok(()) };
                a.faltam.retain(|f| *f != fonte);
                if let Fim::Falhou(motivo) = &fim {
                    tracing::warn!(?fonte, motivo, "uma fonte da busca falhou");
                }
                let id = a.id;
                banco.escrever(|c| buscas::andar(c, id, |x| x.da(fonte).terminar(&fim)))?;
                if fonte == Fonte::Site {
                    self.atual = None;
                    return banco.escrever(|c| buscas::encerrar(c, id));
                }
                self.ver_sites(banco)
            }
            Novidade::Conferida { .. } | Novidade::Escrita { .. } | Novidade::Sugerida { .. } | Novidade::Resumida { .. } | Novidade::Respondida { .. } | Novidade::Motor { .. } | Novidade::Escolhida { .. } | Novidade::Aparelho | Novidade::Transcrita { .. } | Novidade::Modelo { .. } | Novidade::Ceps { .. } | Novidade::Versao { .. } | Novidade::Fala { .. } | Novidade::Consulta { .. } | Novidade::Ferramenta { .. } => Ok(()),
        }
    }

    /// Para agora. O que já chegou fica; o que ainda viria é ignorado.
    pub fn parar(&mut self, c: &Connection) -> Result<()> {
        if let Some(a) = self.atual.take() {
            a.parar.pedir();
        }
        buscas::interromper(c)
    }

    pub fn rodando(&self) -> Option<i64> {
        self.atual.as_ref().map(|a| a.id)
    }

    pub fn conferir(&self, pedido: u64, empresa: i64, cnpj: String) -> Result<()> {
        let (rede, enviar) = (Arc::clone(&self.rede), Arc::clone(&self.enviar));
        std::thread::Builder::new()
            .name("conferir".into())
            .spawn(move || {
                let resultado = catch_unwind(AssertUnwindSafe(|| receita::conferir(&*rede, &cnpj)))
                    .unwrap_or_else(|_| Err("a conferência falhou de forma inesperada".into()));
                enviar(Novidade::Conferida { pedido, empresa, resultado });
            })
            .context("não foi possível consultar a Receita")?;
        Ok(())
    }
}

fn visitar_todos(rede: &Arc<dyn Rede>, sites: Vec<(i64, String)>, parar: &Parada, enviar: &Enviar, vez: u64) -> Fim {
    let duvidosos: Mutex<VecDeque<(i64, String, Duvida)>> = Mutex::default();
    let guardar = |id, site, analise: Analise, achados| enviar(Novidade::Site { vez, id, site, analise, achados });

    em_paralelo(&Mutex::new(sites.into()), parar, |(id, site)| match site::visitar(&**rede, &site, parar) {
        Visita::Pronta(analise, contatos) => guardar(id, site, analise, contatos),
        Visita::Talvez(duvida) => duvidosos.lock().unwrap_or_else(PoisonError::into_inner).push_back((id, site, duvida)),
    });
    if !duvidosos.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
        rede.esperar(ANTES_DE_REPETIR, parar);
        em_paralelo(&duvidosos, parar, |(id, site, antes)| match site::visitar(&**rede, &site, parar) {
            Visita::Pronta(analise, contatos) => guardar(id, site, analise, contatos),
            // Parou no meio: a visita não terminou, e não há o que concluir.
            Visita::Talvez(_) if parar.pedida() => {}
            Visita::Talvez(agora) => guardar(id, site, site::concluir(&antes, &agora, || site::internet_boa(&**rede)), Achados::default()),
        });
    }
    if parar.pedida() { Fim::Parada } else { Fim::Completa }
}

fn em_paralelo<T: Send>(fila: &Mutex<VecDeque<T>>, parar: &Parada, visitar: impl Fn(T) + Sync) {
    std::thread::scope(|s| {
        for _ in 0..VISITAS_JUNTAS {
            s.spawn(|| {
                while !parar.pedida() {
                    let Some(proximo) = fila.lock().unwrap_or_else(PoisonError::into_inner).pop_front() else { return };
                    visitar(proximo);
                }
            });
        }
    });
}

#[cfg(test)]
mod testes {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;
    use crate::crm::apoio::banco;
    use crate::crm::buscas::Busca;
    use crate::fontes::apoio::{RedeFalsa, resposta};
    use crate::fontes::{Falha, Resposta};

    const RECEITA: &str = include_str!("../testes/receita.json");
    const MAPS: &str = include_str!("../testes/maps.txt");

    fn preparar(tratar: impl Fn(&str, usize) -> Result<Resposta, Falha> + Send + Sync + 'static) -> (Buscador, Receiver<Novidade>) {
        let (envia, recebe) = channel();
        (Buscador::novo(Arc::new(RedeFalsa::nova(tratar)), Arc::new(move |n| { let _ = envia.send(n); })), recebe)
    }

    fn ate_o_fim(b: &mut Buscador, banco: &mut Banco, recebe: &Receiver<Novidade>, id: i64) -> Busca {
        while b.rodando().is_some() {
            let n = recebe.recv_timeout(Duration::from_secs(20)).unwrap();
            b.receber(banco, Pesos::default(), n).unwrap();
        }
        buscas::abrir(banco.conexao(), id).unwrap()
    }

    fn internet(e: &str) -> Result<Resposta, Falha> {
        match e {
            _ if e.contains("minhareceita") => Ok(resposta(200, e, RECEITA)),
            _ if e.contains("maps.google") => Ok(resposta(200, e, MAPS)),
            _ => Err(Falha::NaoExiste),
        }
    }

    #[test]
    fn a_palavra_que_nao_e_ramo_busca_na_receita_pelas_atividades_marcadas() {
        let (_d, mut db) = banco();
        let pedidos = Arc::new(Mutex::new(vec![]));
        let p = Arc::clone(&pedidos);
        let (mut b, recebe) = preparar(move |e, _| {
            p.lock().unwrap().push(e.to_owned());
            internet(e)
        });
        let marcar = |x: &[&str]| Some(x.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>());
        assert!(b.iniciar_com(&mut db, "Chicotes Elétricos", "Goiânia, GO", true, marcar(&["1"])).is_err());
        assert!(b.iniciar_com(&mut db, "Chicotes Elétricos", "Goiânia, GO", false, None).unwrap_err().to_string().contains("Marque uma"));

        // Sem marcar, é só o Google Maps, e o aviso diz como incluir a Receita.
        let id = b.iniciar_com(&mut db, "Chicotes Elétricos", "Goiânia, GO", true, marcar(&[])).unwrap();
        let busca = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert_eq!(busca.andamento.receita.estado, Estado::Pulada);
        assert!(busca.andamento.receita.mensagem.unwrap().contains("marque as atividades parecidas"));
        assert!(!pedidos.lock().unwrap().iter().any(|e| e.contains("cnae_fiscal")));

        let de_novo = b.iniciar_com(&mut db, "chicotes eletricos", "Goiânia, GO", true, marcar(&["2733300", "2945000"])).unwrap();
        assert_eq!(de_novo, id);
        let busca = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert!(busca.andamento.receita.quantas > 0 && busca.andamento.receita.mensagem.unwrap().contains("a palavra no nome"));

        // Repetir, como na busca acompanhada, usa as mesmas atividades.
        pedidos.lock().unwrap().clear();
        b.iniciar(&mut db, "Chicotes Elétricos", "Goiânia, GO", true).unwrap();
        ate_o_fim(&mut b, &mut db, &recebe, id);
        assert!(pedidos.lock().unwrap().iter().any(|e| e.contains("cnae_fiscal=2733300,2945000")));

        // Quem tem a palavra no nome passa na frente da nota.
        let c = db.conexao();
        c.execute("UPDATE achados SET maps_em = NULL, nome_normal = 'outra', razao_social = NULL", []).unwrap();
        let ids: Vec<i64> = c.prepare("SELECT id FROM achados ORDER BY id").unwrap().query_map([], |l| l.get(0)).unwrap().map(Result::unwrap).collect();
        c.execute("UPDATE achados SET nota = 90 WHERE id = ?1", [ids[0]]).unwrap();
        c.execute("UPDATE achados SET nota = 5, razao_social = 'JPL INDUSTRIA DE CHICOTES ELETRICOS LTDA' WHERE id = ?1", [ids[1]]).unwrap();
        let q = serde_json::from_value(serde_json::json!({ "busca": id, "texto": "", "filtro": "todas", "noMapa": false, "aproximadas": false, "limite": 100 })).unwrap();
        let itens: Vec<i64> = achados::consultar(c, &q, chrono::Local::now().date_naive()).unwrap().1.iter().map(|a| a.id).collect();
        let lugar = |x: i64| itens.iter().position(|i| *i == x).unwrap();
        assert!(lugar(ids[1]) == 0 && lugar(ids[0]) == 1);
        assert_eq!(achados::previa(c, id, Pesos::default(), 5).unwrap()[0].id, ids[1]);
    }

    #[test]
    fn junta_as_fontes_sem_repetir() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| internet(e));
        let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
        assert!(b.iniciar(&mut db, "padaria", "Goiânia, GO", true).is_err(), "uma por vez");
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        // A Clínica Exemplo está nas duas: 2 da Receita + 2 do Maps - 1.
        assert_eq!((r.total, r.rodando, r.andamento.receita.quantas, r.andamento.maps.quantas), (3, false, 2, 2));
        assert_eq!((r.andamento.sites.quantas, r.andamento.sites.total), (1, Some(1)));
        assert_eq!(r.areas, [Posicao { lat: r.centro.lat, lon: r.centro.lon }], "começa no centro da cidade");

        // De novo: mesma busca, sem repetir empresas nem consultas ao Google.
        assert_eq!(b.iniciar(&mut db, "Clínicas odontológicas", "goiania go", true).unwrap(), id);
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert_eq!((r.total, r.andamento.maps.estado), (3, Estado::Pronta));
        assert_eq!(buscas::consultas_na_hora(db.conexao()).unwrap(), 1);
        assert_eq!(buscas::todas(db.conexao()).unwrap().len(), 1);
    }

    #[test]
    fn sem_cidade_busca_no_brasil_inteiro() {
        let (_d, mut db) = banco();
        let mut pagina: serde_json::Value = serde_json::from_str(RECEITA).unwrap();
        for e in pagina["data"].as_array_mut().unwrap() {
            e["codigo_municipio_ibge"] = 5_208_707.into();
        }
        let (mut b, recebe) = preparar(move |e, _| if e.contains("minhareceita") { Ok(resposta(200, e, &pagina.to_string())) } else { internet(e) });
        let id = b.iniciar(&mut db, "dentista", "", true).unwrap();
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        // As duas fontes se juntam pela cidade de cada empresa. A da cidade vizinha também entra.
        assert_eq!((r.total, r.cidade.as_str(), r.pais_inteiro, r.areas.len()), (4, "Brasil inteiro", true, 27));
        let sem: i64 = db.conexao().query_row("SELECT count(*) FROM achados WHERE uf = '' OR cidade = 'Brasil inteiro'", [], |l| l.get(0)).unwrap();
        assert_eq!(sem, 0, "cada uma fica com a cidade dela");

        // "Buscar de novo" manda o nome que está na tela. O resultado do Google é reaproveitado, com o aviso.
        assert_eq!(b.iniciar(&mut db, "dentista", &r.cidade, true).unwrap(), id);
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert!(r.andamento.maps.mensagem.unwrap().starts_with(maps::TETO_NO_PAIS));
        assert_eq!((r.total, buscas::consultas_na_hora(db.conexao()).unwrap()), (4, 27));
        assert_ne!(b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap(), id, "a da cidade é outra busca");
    }

    #[test]
    fn se_o_maps_falhar_a_receita_segue() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| if e.contains("maps.google") { Ok(resposta(429, e, "")) } else { internet(e) });
        let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert_eq!((r.total, r.andamento.receita.estado, r.andamento.maps.estado), (2, Estado::Pronta, Estado::Falhou));
        assert!(r.andamento.maps.mensagem.unwrap().contains("recusou"));
    }

    #[test]
    fn parar_encerra_na_hora_e_ignora_o_que_chega_depois() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| internet(e));
        let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
        b.parar(db.conexao()).unwrap();
        while let Ok(n) = recebe.recv_timeout(Duration::from_millis(500)) {
            b.receber(&mut db, Pesos::default(), n).unwrap();
        }
        let r = buscas::abrir(db.conexao(), id).unwrap();
        assert_eq!((r.total, r.rodando, r.andamento.receita.estado), (0, false, Estado::Parada));
        assert!(b.iniciar(&mut db, "dentista", "Goiânia, GO", true).is_ok());
    }

    #[test]
    fn so_diz_que_o_site_caiu_quando_o_endereco_nao_existe_ou_o_servidor_da_erro() {
        let site = "<html><body>oi</body></html>";
        let ver = |tratar: fn(&str, usize) -> Result<Resposta, Falha>| {
            // "bom" sempre abre, e a internet daqui funciona.
            let rede: Arc<dyn Rede> = Arc::new(RedeFalsa::nova(move |e, vez| if e.contains("caiu") { tratar(e, vez) } else { Ok(resposta(200, e, site)) }));
            let (envia, recebe) = channel();
            let enviar: Enviar = Arc::new(move |n| { let _ = envia.send(n); });
            visitar_todos(&rede, vec![(1, "https://bom.com".into()), (2, "https://caiu.com".into())], &Parada::default(), &enviar, 1);
            drop(enviar);
            recebe.iter().find_map(|n| match n { Novidade::Site { id: 2, analise, .. } => Some(analise.situacao), _ => None }).unwrap()
        };
        use site::Situacao::{ForaDoAr, NaoVerificado, NoAr};
        assert_eq!(ver(|_, _| Err(Falha::NaoExiste)), ForaDoAr);
        assert_eq!(ver(|e, _| Ok(resposta(500, e, ""))), ForaDoAr);
        assert_eq!(ver(|_, _| Err(Falha::Demorou)), NaoVerificado, "a rede daqui pode não alcançar aquela hospedagem");
        assert_eq!(ver(|_, _| Err(Falha::Conexao)), NaoVerificado);
        assert_eq!(ver(|e, vez| if vez == 0 && e.starts_with("https") { Ok(resposta(500, e, "")) } else { Err(Falha::Demorou) }), NaoVerificado, "um erro só não prova");
        assert_eq!(ver(|e, vez| if vez == 0 { Err(Falha::NaoExiste) } else { Ok(resposta(200, e, "<html><body>oi</body></html>")) }), NoAr);
    }

    #[test]
    fn internet_que_cai_no_meio_nao_vira_site_fora_do_ar() {
        // "bom" abre uma vez; depois disso nada mais abre.
        let rede: Arc<dyn Rede> = Arc::new(RedeFalsa::nova(|e, vez| {
            if e.contains("bom") && vez == 0 { Ok(resposta(200, e, "<html><body>oi</body></html>")) } else { Err(Falha::NaoExiste) }
        }));
        let (envia, recebe) = channel();
        let enviar: Enviar = Arc::new(move |n| { let _ = envia.send(n); });
        visitar_todos(&rede, vec![(1, "https://bom.com".into()), (2, "https://outro.com".into())], &Parada::default(), &enviar, 1);
        drop(enviar);
        let s = recebe.iter().find_map(|n| match n { Novidade::Site { id: 2, analise, .. } => Some(analise.situacao), _ => None }).unwrap();
        assert_eq!(s, site::Situacao::NaoVerificado);
    }

    fn cheia() -> String {
        let itens: Vec<serde_json::Value> = (0..20)
            .map(|i| {
                let mut v = vec![serde_json::Value::Null; 184];
                v[11] = format!("Loja {i}").into();
                v[78] = format!("id-{i}").into();
                v[2] = serde_json::json!(["Rua 1", "Goiânia - GO"]);
                let mut fora = vec![serde_json::Value::Null; 14];
                fora.push(v.into());
                fora.into()
            })
            .collect();
        format!("x\n{}", serde_json::json!([["q", itens]]))
    }

    #[test]
    fn corte_pelo_limite_da_hora_nao_vale_sete_dias() {
        let (_d, mut db) = banco();
        db.conexao().execute(
            "INSERT INTO buscas (chave, ramo, cidade, em, andamento, maps_em, maps_consultas) VALUES ('outra', '{}', '{}', ?1, '{}', ?1, 119)",
            [crate::crm::agora()],
        ).unwrap();
        let cheia = cheia();
        let (mut b, recebe) = preparar(move |e, _| if e.contains("maps.google") { Ok(resposta(200, e, &cheia)) } else { internet(e) });
        let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert_eq!(r.andamento.maps.estado, Estado::Limite);
        let (ramo, cidade) = (ramos::entender("dentista").unwrap(), lugares::achar("Goiânia, GO").unwrap());
        assert!(buscas::maps_guardado(db.conexao(), &ramo, &cidade).unwrap().is_none(), "uma consulta só não cobre a cidade");
    }

    #[test]
    fn avisos_que_continuam_valendo_nao_somem() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| internet(e));
        let id = b.iniciar(&mut db, "pizzaria", "Goiânia, GO", true).unwrap();
        let r = ate_o_fim(&mut b, &mut db, &recebe, id);
        assert_eq!(r.andamento.receita.estado, Estado::Pronta);
        assert!(r.andamento.receita.mensagem.unwrap().contains("restaurantes"));
        // O Maps mostrou só uma parte: ao reaproveitar o resultado, isso continua dito, e uma vez só.
        buscas::andar(db.conexao(), id, |a| a.maps.terminar(&Fim::Teto(maps::TETO.into()))).unwrap();
        for _ in 0..2 {
            b.iniciar(&mut db, "pizzaria", "Goiânia, GO", true).unwrap();
            let m = ate_o_fim(&mut b, &mut db, &recebe, id).andamento.maps.mensagem.unwrap();
            assert!(m.starts_with(maps::TETO) && m.matches("7 dias").count() == 1, "{m}");
        }
        assert_eq!(buscas::consultas_na_hora(db.conexao()).unwrap(), 1);
    }

    #[test]
    fn apagar_a_busca_nao_zera_o_limite_do_google() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| internet(e));
        for quantas in 1..=2 {
            let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
            ate_o_fim(&mut b, &mut db, &recebe, id);
            assert_eq!(buscas::consultas_na_hora(db.conexao()).unwrap(), quantas);
            buscas::apagar(db.conexao(), id).unwrap();
            assert_eq!(buscas::consultas_na_hora(db.conexao()).unwrap(), quantas);
        }
    }

    #[test]
    fn apagar_a_busca_mantem_descartadas_e_levadas() {
        let (_d, mut db) = banco();
        let (mut b, recebe) = preparar(|e, _| internet(e));
        let id = b.iniciar(&mut db, "dentista", "Goiânia, GO", true).unwrap();
        ate_o_fim(&mut b, &mut db, &recebe, id);
        let c = db.conexao();
        achados::descartar(c, &[1], true).unwrap();
        achados::adicionar(c, &[2], false, None, chrono::Local::now().date_naive()).unwrap();
        buscas::apagar(c, id).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM achados", [], |l| l.get::<_, i64>(0)).unwrap(), 2);
        assert!(buscas::todas(c).unwrap().is_empty());
    }
}
