import { memo, useCallback, useContext, useDeferredValue, useEffect, useId, useState, type FormEvent, type ReactNode } from "react";
import { andarNaLista, Atencao, Bloco, BotaoComMotivo, Campo, ComPainel, Erro, Escolha, Falha, Formulario, MarcarTodas, Menu } from "../componentes";
import { Avisar, mensagemDe, useDados, useTentar } from "../dados";
import { data, plural, quando, telefone } from "../formato";
import { IconeFora, IconeMais, IconePontos } from "../Icones";
import { pedir, type Achado, type Atividade, type Busca, type EtapaBusca, type FiltroAchados, type Metodos, type ModeloDaNota, type Motivo, type Pesos, type PreviaDaNota } from "../ponte";
import { useDepoisDeAdicionar } from "./Aparelho";
import { Mapa } from "./Mapa";

const FILTROS: readonly { id: FiltroAchados; nome: string }[] = [
  { id: "todas", nome: "Todas" },
  { id: "semSite", nome: "Sem site no Google" },
  { id: "soRede", nome: "Só rede social ou guia" },
  { id: "comProblema", nome: "Site com problema" },
  { id: "poucasAvaliacoes", nome: "Menos de 10 avaliações" },
  { id: "celular", nome: "Com celular" },
  { id: "recentes30", nome: "Abertas há 30 dias" },
  { id: "recentes90", nome: "Abertas há 90 dias" },
  { id: "recentes180", nome: "Abertas há 180 dias" },
  { id: "semPosicao", nome: "Sem posição no mapa" },
  { id: "novas", nome: "Novas na busca" },
  { id: "descartadas", nome: "Descartadas" },
];
const PAGINA = 100;
const TETO = 500;
/** No mapa, as juntas viram um ponto só: cabe mais. */
const TETO_NO_MAPA = 2_000;
const ENQUANTO_BUSCA = 2_000;
export const MELHORES = 20;

/** As primeiras da lista que dá para chamar: com telefone, e sem repetir o número nem a dúvida de ser outra. */
function melhores(livres: readonly Achado[]): number[] {
  const fones = new Set<string>();
  return livres.filter((a) => {
    const fone = a.telefones[0]?.valor;
    if (!fone || a.talvez || fones.has(fone)) return false;
    fones.add(fone);
    return true;
  }).slice(0, MELHORES).map((a) => a.id);
}

type Abrir = (empresa: number | null) => void;

/** "Padarias em Goiânia, GO" ou "Padarias no Brasil inteiro". */
/** Espera a pessoa parar de digitar. As de um texto antigo não servem para o novo. */
function useParecidas(ramo: string): Atividade[] {
  const [achadas, setAchadas] = useState<{ ramo: string; lista: Atividade[] }>({ ramo: "", lista: [] });
  useEffect(() => {
    if (ramo.trim().length < 3) return;
    let vale = true;
    const espera = setTimeout(() => {
      // Sem a lista, a busca continua funcionando pelo Google Maps.
      pedir("achar.atividades", { ramo }).then((lista) => vale && setAchadas({ ramo, lista }), () => {});
    }, 350);
    return () => {
      vale = false;
      clearTimeout(espera);
    };
  }, [ramo]);
  return achadas.ramo === ramo ? achadas.lista : [];
}

const nomeDa = (b: Busca) => `${b.ramo} ${b.paisInteiro ? "no" : "em"} ${b.cidade}`;

/** Empresas novas que a pessoa ainda não viu. */
const porVer = (b: Busca) => (b.novasVistas ? 0 : b.novas);

type Vista = "lista" | "mapa";
const VISTAS = [{ id: "lista", nome: "Lista" }, { id: "mapa", nome: "Mapa" }] as const;
/** A pessoa volta para onde estava, mesmo depois de fechar o app. */
const ONDE = "achar.vista";

export function Achar({ abrir, verMapa, ligarMapa, visivel, aoLado, verMensagens, viuNovas }: {
  abrir: Abrir;
  /** A pessoa já concordou em baixar as ruas. */
  verMapa: boolean;
  ligarMapa: () => void;
  /** Nenhuma ficha aberta. Com uma aberta, ela ocupa o lugar dos detalhes. */
  visivel: boolean;
  aoLado: boolean;
  verMensagens: () => void;
  /** O número do menu precisa mudar. */
  viuNovas: () => Promise<void>;
}) {
  const { dados, erro, recarregar } = useDados("achar.abrir", {});
  const opcoes = useDados("achar.opcoes", {}).dados;
  const [escolhida, setEscolhida] = useState<number | null>(null);
  const [janela, setJanela] = useState<"pesos" | "apagar" | null>(null);
  const [nova, setNova] = useState(false);
  const [campanha, setCampanha] = useState<number | null>(null);
  const [vista, setVista] = useState<Vista>(() => (localStorage.getItem(ONDE) === "mapa" ? "mapa" : "lista"));
  const verEm = useCallback((v: Vista) => {
    localStorage.setItem(ONDE, v);
    setVista(v);
  }, []);
  const tentar = useTentar();
  // Abre na que tem novidade. Depois, a tela não troca de busca sozinha quando o app repete outra.
  const primeira = dados?.buscas.find((b) => porVer(b) > 0) ?? dados?.buscas[0];
  if (escolhida === null && primeira) setEscolhida(primeira.id);
  const busca = dados?.buscas.find((b) => b.id === escolhida) ?? primeira;
  const emCurso = dados?.buscas.find((b) => b.rodando);
  const rodando = emCurso !== undefined;
  const procurando = dados !== null && (nova || !busca);

  const comecar = useCallback(async (ramo: string, cidade: string, atividades: string[] | null = null) => {
    const id = await pedir("achar.iniciar", { ramo, cidade, atividades });
    setEscolhida(id);
    setNova(false);
    await recarregar();
  }, [recarregar]);
  const deNovo = (b: Busca) => void tentar(() => comecar(b.ramo, b.cidade));

  const abrirPesos = useCallback(() => setJanela("pesos"), []);

  const topo = (
    <header className="barra topo">
      <h1 id="titulo-achar" className="crescer">Achar empresas</h1>
      {busca && !procurando && <Escolha rotulo="Ver em" valor={vista} opcoes={VISTAS} mudar={verEm} />}
      {dados && <button type="button" className="botao leve" onClick={() => setJanela("pesos")}>Nota</button>}
      {busca && !procurando && (rodando
        ? <BotaoComMotivo className="botao" motivo={emCurso === busca ? "Espere a busca atual terminar" : `Espere terminar a busca de ${nomeDa(emCurso!)}`}>Buscar</BotaoComMotivo>
        : <button type="button" className="botao" onClick={() => setNova(true)}><IconeMais t={14} />Nova busca</button>)}
    </header>
  );
  return (
    <section className="tela" aria-labelledby="titulo-achar">
      {(!busca || procurando) && topo}
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {procurando && <NovaBusca opcoes={opcoes} primeiro={dados.primeiro} mudarPesos={abrirPesos} comecar={comecar} desistir={busca ? () => setNova(false) : undefined} />}
      {dados && busca && !procurando && (
        <Resultados key={busca.id} vista={vista} verEm={verEm} verMapa={verMapa} ligarMapa={ligarMapa} aoLado={aoLado} busca={busca} buscas={dados.buscas} topo={topo} trocar={setEscolhida} deNovo={rodando ? undefined : () => deNovo(busca)}
          apagar={() => setJanela("apagar")} abrir={abrir} visivel={visivel} verMensagens={verMensagens} mudou={recarregar} viuNovas={viuNovas} campanha={campanha} setCampanha={setCampanha} />
      )}
      {janela === "pesos" && dados && <Nota pesos={dados.pesos} modelos={dados.modelos} busca={busca} mudou={recarregar} aoFechar={() => setJanela(null)} />}
      {janela === "apagar" && busca && (
        <Formulario titulo="Apagar esta busca?" botao="Apagar busca" perigo aoFechar={() => setJanela(null)}
          enviar={async () => { await pedir("achar.apagarBusca", { id: busca.id }); setEscolhida(null); await recarregar(); }}>
          <p>Os resultados de {nomeDa(busca)} saem da lista. As empresas que você já adicionou continuam em Empresas.</p>
        </Formulario>
      )}
    </section>
  );
}

const NovaBusca = memo(function NovaBusca({ opcoes, primeiro, mudarPesos, comecar, desistir }: {
  opcoes: Metodos["achar.opcoes"]["resultado"] | null;
  /** Quem aparece primeiro com a nota de hoje. */
  primeiro: string;
  mudarPesos: () => void;
  comecar: (ramo: string, cidade: string, atividades: string[] | null) => Promise<void>;
  /** Volta para a busca que já existe. */
  desistir?: () => void;
}) {
  const alcance = useId();
  const [ramo, setRamo] = useState("");
  const [cidade, setCidade] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [marcadas, setMarcadas] = useState<ReadonlySet<string>>(new Set());
  const parecidas = useParecidas(ramo);
  const enviar = async (e: FormEvent) => {
    e.preventDefault();
    if (ocupado) return;
    setOcupado(true);
    setErro(null);
    try {
      // Sem a lista na tela, a pessoa não escolheu: valem as atividades da última vez.
      await comecar(ramo, cidade, parecidas.length > 0 ? parecidas.filter((a) => marcadas.has(a.codigo)).map((a) => a.codigo) : null);
    } catch (falha) {
      setErro(mensagemDe(falha));
      setOcupado(false);
    }
  };
  return (
    <div className="rolar">
      <form className="nova-busca" onSubmit={(e) => void enviar(e)} noValidate>
        <div>
          <div className="titulo">
            <h2>Que empresas você procura?</h2>
            {desistir && <button type="button" className="botao leve" onClick={desistir}>Voltar para a lista</button>}
          </div>
          <p className="fraco">O app busca na Receita Federal e no Google Maps e confere os sites. Nenhuma empresa é avisada.</p>
        </div>
        <div className="onde-buscar">
          <Campo rotulo="Ramo" valor={ramo} mudar={setRamo} dica="Ex.: Padarias" opcoes={opcoes?.ramos} foco />
          <Campo rotulo="Cidade" valor={cidade} mudar={setCidade} dica="Brasil inteiro" opcoes={opcoes?.cidades} nenhuma="Nenhuma cidade com esse nome" descrito={alcance} />
          <button type="submit" className="botao principal" disabled={ocupado}>Buscar</button>
          <p id={alcance}>{cidade.trim()
            ? <><span className="forte">Só nessa cidade.</span> Para buscar no Brasil inteiro, deixe a cidade em branco.</>
            : <><span className="forte">Sem cidade, a busca é no Brasil inteiro</span> e traz só uma parte das empresas. Para ver mais, escolha uma cidade.</>}</p>
        </div>
        {parecidas.length > 0 && (
          <fieldset className="parecidas">
            <legend>Marque o que interessa para buscar também na Receita</legend>
            <p>Ela não tem um ramo com esse nome, mas a palavra aparece nestas atividades. Sem marcar, a busca é só no Google Maps.</p>
            <div>
              {parecidas.map((a) => (
                <label key={a.codigo} className="marcar">
                  <input type="checkbox" checked={marcadas.has(a.codigo)} onChange={(e) => {
                    const novas = new Set(marcadas);
                    if (e.target.checked) novas.add(a.codigo);
                    else novas.delete(a.codigo);
                    setMarcadas(novas);
                  }} />
                  <span>{a.exemplo}{a.nome.toLowerCase() !== a.exemplo.toLowerCase() && <small>{a.nome}</small>}</span>
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {erro && <Erro>{erro}</Erro>}
        <div className="sobre-a-busca">
          <section>
            <h3>Quem vem primeiro</h3>
            <p>Cada empresa ganha uma nota de 0 a 100. {primeiro}</p>
            <button type="button" className="link" onClick={mudarPesos}>Mudar a nota</button>
          </section>
          <section>
            <h3>Procura uma empresa só?</h3>
            <p>Escreva o nome dela no lugar do ramo, com a cidade, e confira se é a certa.</p>
          </section>
          <section>
            <h3>O Google pode recusar</h3>
            <p>Ele não autoriza esse tipo de consulta e pode recusar por um tempo. Se isso acontecer, a Receita continua. Dá para desligar o Maps em Configurações.</p>
          </section>
        </div>
      </form>
    </div>
  );
});

function Resultados({ vista: onde, verEm, verMapa, ligarMapa, aoLado, busca: inicial, buscas, topo, trocar, deNovo, apagar, abrir, visivel, verMensagens, mudou, viuNovas, campanha, setCampanha }: {
  vista: Vista;
  verEm: (v: Vista) => void;
  verMapa: boolean;
  ligarMapa: () => void;
  aoLado: boolean;
  busca: Busca;
  buscas: Busca[];
  topo: ReactNode;
  trocar: (busca: number) => void;
  deNovo?: () => void;
  apagar: () => void;
  abrir: Abrir;
  visivel: boolean;
  verMensagens: () => void;
  mudou: () => Promise<void>;
  viuNovas: () => Promise<void>;
  /** A última escolhida, para não escolher de novo a cada leva. */
  campanha: number | null;
  setCampanha: (id: number | null) => void;
}) {
  const [texto, setTexto] = useState("");
  const [filtro, setFiltro] = useState<FiltroAchados>("todas");
  const [limite, setLimite] = useState(PAGINA);
  const [marcadas, setMarcadas] = useState<ReadonlySet<number>>(new Set());
  const [aberta, setAberta] = useState<number | null>(null);
  const mapa = onde === "mapa";
  /** No mapa, a empresa escolhida abre um cartão. Os detalhes vêm quando a pessoa pede. */
  const [comDetalhes, setComDetalhes] = useState(false);
  /** As que só têm o CEP aparecem no mapa quando a pessoa pede: na Receita vem muita empresa de ramo parecido. */
  const [aproximadas, setAproximadas] = useState(false);
  /** As que estão na janela de adicionar. */
  const [adicionando, setAdicionando] = useState<number[] | null>(null);
  const { dados, de, erro, recarregar } = useDados("achar.listar", { busca: inicial.id, texto: useDeferredValue(texto), filtro, noMapa: mapa && filtro !== "semPosicao", aproximadas: mapa && aproximadas, limite: mapa ? TETO_NO_MAPA : limite });
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const busca = dados?.busca ?? inicial;
  // "Buscar de novo" muda a busca por fora: vale o que disser que está rodando.
  const rodando = busca.rodando || inicial.rodando;
  const baixandoCeps = dados?.ceps.estado === "baixando";
  const doCep = {
    quantas: dados?.peloCep ?? 0,
    ceps: dados?.ceps ?? null,
    mostrando: aproximadas,
    mostrar: setAproximadas,
    baixar: () => void tentar(() => pedir("achar.baixarCeps", { busca: busca.id })).then(() => {
      setAproximadas(true);
      return recarregar();
    }),
    parar: () => void tentar(() => pedir("achar.pararCeps", {})).then(recarregar),
  };

  useEffect(() => {
    if (visivel) void recarregar();
  }, [visivel, recarregar, inicial]);
  useEffect(() => {
    if (!visivel || !(rodando || baixandoCeps)) return;
    const relogio = setInterval(() => void recarregar(), ENQUANTO_BUSCA);
    return () => clearInterval(relogio);
  }, [visivel, rodando, baixandoCeps, recarregar]);
  // Terminou: a lista de buscas precisa saber para liberar o botão.
  // Quem usa leitor de tela ouve só o fim, e não cada número que muda.
  const [terminou, setTerminou] = useState("");
  useEffect(() => {
    if (!dados || dados.busca.rodando || !inicial.rodando) return;
    setTerminou(`A busca terminou: ${plural(dados.busca.total, "empresa", "empresas")}.`);
    void mudou();
  }, [dados, inicial.rodando, mudou]);

  // Enquanto a busca corre, a lista não anda debaixo de quem está escolhendo.
  const [vista, setVista] = useState({ dados, de });
  const segurar = rodando && vista.dados !== null && vista.de === de && (marcadas.size > 0 || aberta !== null);
  if (vista.dados !== dados && !segurar) setVista({ dados, de });
  const mostrados = segurar ? vista.dados : dados;
  const novas = segurar && dados ? Math.max(0, dados.total - vista.dados!.total) : 0;

  const itens = mostrados?.itens ?? [];
  // No mapa, as novas aparecem na hora: elas não tiram as outras do lugar.
  const aVista = mapa ? dados?.itens ?? [] : itens;
  const livres = aVista.filter((a) => a.empresaId === null);
  /** As marcadas que estão à vista. */
  const ids = livres.filter((a) => marcadas.has(a.id)).map((a) => a.id);
  const fora = [...marcadas].filter((id) => !ids.includes(id));
  const boas = melhores(livres);
  const detalhe = aVista.find((a) => a.id === aberta) ?? itens.find((a) => a.id === aberta);
  const marcar = (id: number) => {
    const outras = new Set(marcadas);
    if (!outras.delete(id)) outras.add(id);
    setMarcadas(outras);
  };
  const mudarFiltro = (novo: FiltroAchados) => {
    // Entre os filtros, o que foi marcado fica. Descartada e não descartada não se misturam.
    if ((novo === "descartadas") !== (filtro === "descartadas")) setMarcadas(new Set());
    setFiltro(novo);
    setLimite(PAGINA);
  };
  /** As que já foram tratadas. O resto continua marcado. */
  const desmarcar = (quais: number[]) => setMarcadas((antes) => new Set([...antes].filter((id) => !quais.includes(id))));
  const descartar = async (quais: number[], sim: boolean, proxima: number | null = null) => {
    if (!(await tentar(() => pedir("achar.descartar", { ids: quais, descartar: sim })))) return;
    desmarcar(quais);
    setAberta(proxima);
    await recarregar();
    if (sim) {
      avisar({
        texto: quais.length === 1 ? "Empresa descartada." : `${quais.length} empresas descartadas.`,
        desfazer: () => void descartar(quais, false),
      });
    }
  };
  // `mudou` já traz a lista de novo. Pedir por aqui traria a do filtro anterior.
  const acompanhar = (sim: boolean) => void tentar(async () => {
    await pedir("achar.acompanhar", { id: busca.id, acompanhar: sim });
    if (filtro === "novas") mudarFiltro("todas");
    await Promise.all([mudou(), viuNovas()]);
    avisar({ texto: sim ? "O app repete esta busca uma vez por semana, quando estiver aberto, e mostra as empresas novas aqui." : "O app não repete mais esta busca." });
  });
  const verNovas = () => void tentar(async () => {
    mudarFiltro("novas");
    await pedir("achar.verNovas", { id: busca.id });
    await Promise.all([mudou(), viuNovas()]);
  });
  const resolver = (metodo: "achar.juntar" | "achar.separar", id: number) => void tentar(() => pedir(metodo, { id })).then(() => {
    setAberta(null);
    return recarregar();
  });

  const { receita, maps, sites } = busca.andamento;
  const etapas = [receita, maps, sites];
  const recados = [...new Set(etapas.map((e) => e.mensagem).filter((m) => m !== null))];
  // Só onde buscar de novo pode trazer mais. Um aviso sobre o que a fonte mostra continuaria igual.
  const incompleta = (e: EtapaBusca) => e.estado === "falhou" || e.estado === "limite";
  const semNada = etapas.some((e) => e.estado === "falhou")
    ? "Uma das fontes não respondeu, então ainda não dá para saber se há empresas. Confira a internet e busque de novo."
    : etapas.some((e) => e.estado === "parada" || e.estado === "limite")
      ? "A busca parou antes de terminar. Use Buscar de novo para continuar."
      : "A busca não achou nenhuma empresa. Tente outro nome para o ramo.";
  const conteudo = detalhe && (
    <Detalhes key={detalhe.id} achado={detalhe} abrir={abrir} adicionar={() => setAdicionando([detalhe.id])}
      descartar={() => {
        // Descartar uma já mostra a seguinte, para a pessoa seguir a lista sem voltar a ela.
        const i = itens.findIndex((a) => a.id === detalhe.id);
        void descartar([detalhe.id], !detalhe.descartado, (itens[i + 1] ?? itens[i - 1])?.id ?? null);
      }}
      juntar={() => resolver("achar.juntar", detalhe.id)} separar={() => resolver("achar.separar", detalhe.id)} />
  );

  const mostrar = useCallback((id: number) => {
    setAberta(id);
    // A ficha que estava no lugar dos detalhes dá a vez.
    abrir(null);
  }, [abrir]);
  // Pelas setas, a pessoa chega ao fim do que foi carregado: o resto vem sozinho.
  const noFim = !mapa && detalhe !== undefined && itens.length < mostrados!.total && itens.at(-1) === detalhe;
  useEffect(() => {
    if (noFim) setLimite((l) => Math.min(l + PAGINA, TETO));
  }, [noFim]);

  return (
    <ComPainel aoLado={aoLado} atual={visivel && detalhe && (!mapa || comDetalhes) ? detalhe.id : null} vizinhas={{ ids: itens.map((a) => a.id), total: mostrados?.total ?? 0 }}
      abrir={mostrar} fechar={() => (mapa ? setComDetalhes(false) : setAberta(null))} painel={conteudo}>
      <div className="coluna-lista">
        {topo}
        <span className="so-leitor" role="status">{rodando ? "" : terminou}</span>
        {rodando ? (
          <div className="buscando">
            <p><span className="fraco">Procurando</span> <span className="forte">{nomeDa(busca)}</span></p>
            <Fonte nome="Receita" etapa={receita} />
            <Fonte nome="Google Maps" etapa={maps} />
            <Fonte nome="Sites" etapa={sites} />
            <button type="button" className="botao" onClick={() => void tentar(() => pedir("achar.parar", {})).then(recarregar)}>Parar</button>
          </div>
        ) : (
          <div className="barra busca-atual">
            <select className="campo" aria-label="Busca" value={busca.id} onChange={(e) => trocar(Number(e.target.value))}>
              {buscas.map((b) => <option key={b.id} value={b.id}>{nomeDa(b)}, {porVer(b) > 0 ? plural(b.novas, "nova", "novas") : quando(b.em)}</option>)}
            </select>
            {([["Receita", receita], ["Maps", maps], ["Sites conferidos", sites]] as const).map(([nome, etapa]) => (
              <span key={nome} className="fonte larga-so">{nome} <b>{conta(etapa)}</b></span>
            ))}
            <span className="crescer" />
            {busca.acompanhada
              ? <span className="fraco larga-so">Repete toda semana</span>
              : <button type="button" className="botao leve" title="Repetir toda semana e mostrar as empresas novas" onClick={() => acompanhar(true)}>Acompanhar</button>}
            <Menu rotulo="Mais ações da busca" opcoes={[
              ...(busca.acompanhada ? [{ nome: "Parar de acompanhar", acao: () => acompanhar(false) }] : []),
              ...(deNovo ? [{ nome: "Buscar de novo", acao: deNovo }] : []),
              { nome: "Apagar busca", acao: apagar, tipo: "ruim" as const },
            ]}><IconePontos /></Menu>
          </div>
        )}
        {!rodando && porVer(busca) > 0 && (
          <div className="barra">
            <span className="crescer"><b>{plural(busca.novas, "empresa nova", "empresas novas")}</b> <span className="fraco">desde a última vez que você olhou</span></span>
            <button type="button" className="botao" onClick={verNovas}>{busca.novas === 1 ? "Ver a nova" : "Ver as novas"}</button>
          </div>
        )}
        {recados.map((r) => (
          <div key={r} className="na-tela"><Atencao acoes={deNovo && etapas.some((e) => e.mensagem === r && incompleta(e)) && <button type="button" className="botao" onClick={deNovo}>Buscar de novo</button>}>{maiuscula(r)}.</Atencao></div>
        ))}
        <div className="barra">
          <input type="search" className="campo crescer" aria-label="Procurar nos resultados" placeholder="Procurar pelo nome" value={texto}
            onChange={(e) => { setTexto(e.target.value); setLimite(PAGINA); }} />
          <select className="campo" aria-label="Mostrar" value={filtro}
            onChange={(e) => mudarFiltro(e.target.value as FiltroAchados)}>
            {FILTROS.filter((f) => f.id !== "novas" || busca.novas > 0 || filtro === "novas").map((f) => <option key={f.id} value={f.id}>{f.nome}</option>)}
          </select>
        </div>
        {filtro.startsWith("recentes") && busca.aberturaMaisNova && (
          <p className="fraco na-tela">A Receita publica os dados uma vez por mês. A empresa mais nova desta busca abriu em {data(busca.aberturaMaisNova)}.</p>
        )}
        {erro && <Falha erro={erro} tentar={recarregar} />}
        {mapa && (
          <Mapa ligado={verMapa} ligar={ligarMapa} verLista={() => verEm("lista")} busca={busca} rodando={rodando} pontos={aVista} lista={itens} total={dados?.total ?? 0}
            semPosicao={dados?.semPosicao ?? 0} doCep={doCep} filtro={filtro} filtrar={mudarFiltro} filtrando={texto !== "" || filtro !== "todas"} carregou={dados !== null}
            aberta={detalhe ?? null} escolher={setAberta} verDetalhes={() => setComDetalhes(true)} comDetalhes={comDetalhes} abrir={abrir}
            marcadas={marcadas} foraDaVista={fora.length} marcar={marcar} marcarVarias={(quais) => setMarcadas(new Set([...marcadas, ...quais]))} desmarcarTodas={() => setMarcadas(new Set())}
            melhores={filtro === "descartadas" ? [] : boas} novas={novas} mostrarNovas={() => setVista({ dados, de })} adicionar={() => setAdicionando([...marcadas])} deNovo={deNovo} />
        )}
        {!mapa && mostrados && itens.length === 0 && (
          <div className="vazio"><p>{rodando ? "Procurando…" : busca.total === 0 ? semNada : "Nenhuma empresa com esse filtro."}</p></div>
        )}
        {!mapa && itens.length > 0 && (
          <>
            <div className="barra marcadas">
              <MarcarTodas rotulo="Marcar todas" quantas={ids.length} total={livres.length}
                mudar={() => setMarcadas(new Set(ids.length === livres.length ? fora : [...fora, ...livres.map((a) => a.id)]))} />
              <span className="forte cortar crescer" aria-live="polite">
                {marcadas.size > 0 ? plural(marcadas.size, "marcada", "marcadas") : "Nenhuma marcada"}{fora.length > 0 && `, ${fora.length} fora deste filtro`} <span className="fraco so-largo" style={{ fontWeight: 400 }}>de {mostrados!.total.toLocaleString("pt-BR")}</span>
              </span>
              {novas > 0
                ? <button type="button" className="botao" onClick={() => setVista({ dados, de })}>Mostrar {plural(novas, "nova", "novas")}</button>
                : filtro !== "descartadas" && boas.length > 0 && (
                  <button type="button" className="botao" onClick={() => setMarcadas(new Set([...fora, ...boas]))}>
                    {boas.length < MELHORES ? "Marcar as melhores" : `Marcar as ${MELHORES} melhores`}
                  </button>
                )}
              <button type="button" className="botao leve" disabled={ids.length === 0} onClick={() => void descartar(ids, filtro !== "descartadas")}>
                {filtro === "descartadas" ? "Trazer de volta" : fora.length > 0 && ids.length > 0 ? `Descartar ${ids.length}` : "Descartar"}
              </button>
              <button type="button" className="botao principal" disabled={marcadas.size === 0} onClick={() => setAdicionando([...marcadas])}>Adicionar às empresas</button>
            </div>
            <div className="rolar">
              <table className="tabela">
                <thead>
                  <tr>
                    <th scope="col" style={{ width: 48 }}><span className="so-leitor">Marcar</span></th>
                    <th scope="col" className="numero ordem" style={{ width: 60 }} aria-sort="descending">Nota ↓</th>
                    <th scope="col" style={{ width: "30%" }}>Empresa</th>
                    <th scope="col">Motivos</th>
                    <th scope="col" style={{ width: 132 }}>Telefone</th>
                  </tr>
                </thead>
                <tbody onKeyDown={(e) => andarNaLista(e, aoLado && detalhe !== undefined)}>
                  {itens.map((a) => (
                    <Linha key={a.id} achado={a} marcado={marcadas.has(a.id)} marcar={() => marcar(a.id)} aberto={a === detalhe} comCidade={busca.paisInteiro}
                      mostrar={() => mostrar(a.id)} abrir={abrir} />
                  ))}
                </tbody>
              </table>
              {itens.length < mostrados!.total && limite < TETO && (
                <div className="mais"><button type="button" className="botao" onClick={() => setLimite(limite + PAGINA)}>Mostrar mais</button></div>
              )}
              {itens.length < mostrados!.total && limite >= TETO && <p className="mais">Mostrando as primeiras 500. Use os filtros para ver as outras.</p>}
            </div>
          </>
        )}
      </div>
      {adicionando && (
        <Adicionar ids={adicionando} campanha={campanha} setCampanha={setCampanha} aoFechar={() => setAdicionando(null)} pronto={async (r, nome) => {
          desmarcar(adicionando);
          await recarregar();
          const adicionadas = r.novas === 1 ? "1 empresa adicionada" : `${r.novas} empresas adicionadas`;
          const frases = [`${adicionadas}.`];
          if (r.jaEstavam > 0) frases.push(r.jaEstavam === 1 ? "1 já estava no app e foi completada." : `${r.jaEstavam} já estavam no app e foram completadas.`);
          if (r.naCampanha !== null) {
            const fora = r.novas + r.jaEstavam - r.naCampanha;
            frases.push(`${plural(r.naCampanha, "entrou", "entraram")} na campanha ${nome}.`);
            if (fora > 0) frases.push(`${plural(fora, "ficou", "ficaram")} de fora, por não ter telefone ou já ter sido abordada.`);
          }
          avisar({ texto: frases.join(" "), desfazer: r.naCampanha ? verMensagens : undefined, nomeDesfazer: "Ver mensagens" });
        }} />
      )}
    </ComPainel>
  );
}

const conta = ({ quantas, total }: EtapaBusca) => (total === null ? quantas.toLocaleString("pt-BR") : `${quantas} de ${total}`);

function Fonte({ nome, etapa }: { nome: string; etapa: EtapaBusca }) {
  const { estado, quantas, total } = etapa;
  const texto = {
    esperando: "esperando", rodando: total === null && quantas === 0 ? "procurando…" : total === null ? `${conta(etapa)} achadas` : conta(etapa),
    pronta: `pronta, ${conta(etapa)}`, limite: conta(etapa), parada: `${conta(etapa)}, parou`,
    falhou: quantas > 0 ? `${conta(etapa)}, falhou` : "falhou", pulada: "fora desta busca",
  }[estado];
  const semFim = estado === "rodando" && total === null;
  const parte = estado === "esperando" || estado === "pulada" ? 0 : estado === "rodando" && total ? Math.round((100 * quantas) / total) : 100;
  return (
    <div className="fonte">
      <div><span className="forte inteiro">{nome}</span><span className={estado === "falhou" ? "ruim cortar" : "fraco cortar"} title={texto}>{texto}</span></div>
      <span className={semFim ? "andamento sem-fim" : "andamento"} aria-hidden="true"><i style={semFim ? undefined : { width: `${parte}%` }} /></span>
    </div>
  );
}

const maiuscula = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);

/** Na tabela cabem poucas palavras. A frase inteira está nos detalhes. */
const CURTOS: readonly [RegExp, string][] = [
  [/^Sem site no perfil.*/, "Sem site no Google"],
  [/^Só tem página em guia.*/, "Sem site próprio"],
  [/^Só tem rede social.*/, "Só rede social"],
  [/^O site do perfil não abre/, "Site não abre"],
  [/^O endereço do site está parado.*/, "Site parado"],
  [/^O site tem código de anúncios.*/, "Usa anúncios"],
  [/^Site não se adapta.*/, "Site ruim no celular"],
  [/^Site (com certificado|abre sem).*/, "Site sem segurança"],
  [/^Site sem WhatsApp.*/, "Site sem contato"],
  [/^Site demorou.*/, "Site lento"],
  [/^Tem celular.*/, "Tem celular"],
  [/^Só tem telefone fixo/, "Só fixo"],
  [/^O site tem código de anúncios.*/, "Anuncia"],
  [/^Tem site sem problema aparente/, "Site bom"],
  [/^Aberta em \d+\/(\d+\/\d+)/, "Aberta em $1"],
  [/^Nota ([\d,]+) no Google.*/, "$1 no Google"],
];
export function motivosCurtos(motivos: readonly Motivo[]): string {
  const curtos = motivos.filter((m) => (m.pontos ?? 0) > 0).map((m) => {
    const regra = CURTOS.find(([de]) => de.test(m.texto));
    return regra ? m.texto.replace(...regra) : m.texto;
  });
  return curtos.map((t, i) => (i === 0 ? t : t.charAt(0).toLowerCase() + t.slice(1))).join(", ");
}

function Linha({ achado: a, marcado, marcar, aberto, comCidade, mostrar, abrir }: {
  achado: Achado;
  marcado: boolean;
  marcar: () => void;
  aberto: boolean;
  /** A busca é no Brasil inteiro. */
  comCidade: boolean;
  mostrar: () => void;
  abrir: Abrir;
}) {
  const fone = a.telefones[0];
  return (
    <tr className={aberto ? "aqui" : undefined} onClick={(e) => !(e.target as HTMLElement).closest("button, input, label") && mostrar()}>
      <td className="da-caixa"><label><input type="checkbox" aria-label={`Marcar ${a.nome}`} checked={marcado && a.empresaId === null} disabled={a.empresaId !== null} onChange={marcar} /></label></td>
      <td className="numero nota" aria-label={`Nota ${a.nota} de 100`}>{a.nota}</td>
      <th scope="row"><button type="button" className="nome cortar" data-item aria-current={aberto || undefined} onClick={mostrar}>{a.nome}</button></th>
      <td>
        <div className="cortar fraco">
          {comCidade && <span className="forte">{a.cidade}, {a.uf}. </span>}
          {a.talvez && <span className="tarde">Pode ser repetida. </span>}
          {a.empresaId !== null
            ? <>Já está em Empresas. <button type="button" className="link" onClick={() => abrir(a.empresaId!)}>Ver ficha</button></>
            : motivosCurtos(a.motivos) || "Sem motivo que some pontos"}
        </div>
      </td>
      <td className="cortar">{fone && telefone(fone.valor)}</td>
    </tr>
  );
}

export function Motivos({ achado }: { achado: Achado }) {
  return (
    <ul className="lisa motivos com-pontos">
      {achado.motivos.map((m) => (
        <li key={m.texto}><span>{m.texto}</span><span className={(m.pontos ?? 0) > 0 ? "bom" : "fraco"}>{m.pontos === null ? "não sei" : m.pontos > 0 ? `+${m.pontos}` : String(m.pontos).replace("-", "−")}</span></li>
      ))}
    </ul>
  );
}

const FONTES = { receita: "Receita", maps: "Maps", site: "site" } as const;

/** O que se sabe de uma empresa achada, no mesmo painel e na mesma ordem da ficha. */
function Detalhes({ achado: a, abrir, adicionar, descartar, juntar, separar }: {
  achado: Achado;
  abrir: Abrir;
  adicionar: () => void;
  descartar: () => void;
  juntar: () => void;
  separar: () => void;
}) {
  const tentar = useTentar();
  const irPara = (qual: "site" | "rede" | "maps") => void tentar(() => pedir("achar.abrirLink", { id: a.id, qual }));
  const curto = (e: string) => e.replace(/^https?:\/\/(www\.)?/, "").replace(/\/$/, "");
  const lista = (itens: [string, ReactNode][]) => (
    <dl className="dados">
      {itens.filter(([, v]) => v).map(([nome, v]) => <div key={nome}><dt>{nome}</dt><dd>{v}</dd></div>)}
    </dl>
  );
  const contatos: [string, ReactNode][] = [
    ["Telefone", a.telefones.length > 0 && a.telefones.map((t) => <div key={t.valor}>{telefone(t.valor)} <span className="fraco">({FONTES[t.fonte]})</span></div>)],
    ["E-mail", a.emails.join(", ")],
    ["Quem decide", a.socios.slice(0, 3).join(", ")],
    ["Site", a.site && <button type="button" className="link" onClick={() => irPara("site")}>{curto(a.site)}</button>],
    ["Rede social ou guia", a.rede && <button type="button" className="link" onClick={() => irPara("rede")}>{curto(a.rede)}</button>],
  ];
  return (
    <section className="tela" aria-labelledby="titulo-achado">
      <header className="ficha-topo">
        <div>
          <div className="crescer">
            <h2 id="titulo-achado">{a.nome}</h2>
            <p className="fraco">{[a.atividade, a.cidade].filter(Boolean).join(", ")}{a.empresaId !== null && ". Já está em Empresas"}</p>
          </div>
        </div>
        <div className="botoes">
          {a.empresaId !== null
            ? <button type="button" className="botao principal" onClick={() => abrir(a.empresaId)}>Ver ficha</button>
            : <button type="button" className="botao principal" onClick={adicionar}>Adicionar esta</button>}
          {a.noMaps && <button type="button" className="botao" onClick={() => irPara("maps")}>Abrir no Maps<IconeFora /></button>}
          {a.empresaId === null && <button type="button" className="botao" onClick={descartar}>{a.descartado ? "Trazer esta de volta" : "Descartar esta"}</button>}
        </div>
      </header>
      <div className="rolar">
        {a.talvez && (
          <div className="ficha-avisos">
            <Atencao acoes={<>
              <button type="button" className="botao" onClick={juntar}>Juntar</button>
              <button type="button" className="botao" onClick={separar}>Não é a mesma</button>
            </>}>
              Pode ser a mesma que <b className="forte">{a.talvez.nome}</b>{a.talvez.endereco && `, ${a.talvez.endereco}`}.
            </Atencao>
          </div>
        )}
        <div className="ficha-blocos">
          <Bloco titulo="Por que esta nota" acao={<span className="placar"><span className="destaque">{a.nota}</span><span className="fraco">de 100</span></span>}>
            <Motivos achado={a} />
          </Bloco>
          {contatos.some(([, v]) => v) && <Bloco titulo="Contatos">{lista(contatos)}</Bloco>}
          <Bloco titulo="Dados">
            {lista([
              ["Google", a.notaGoogle !== null && `${a.notaGoogle.toLocaleString("pt-BR")}, com ${plural(a.avaliacoes ?? 0, "avaliação", "avaliações")}`],
              ["No site", a.site && a.analise?.detalhe && maiuscula(a.analise.detalhe)],
              ["Endereço", a.endereco],
              ["Cidade", `${a.cidade}, ${a.uf}`],
              ["Razão social", a.razaoSocial],
              ["Abertura", a.abertura && data(a.abertura)],
              ["Porte", a.porte],
              ["Origem", [a.naReceita && "Receita", a.noMaps && "Maps"].filter(Boolean).join(" e ")],
            ])}
          </Bloco>
        </div>
      </div>
    </section>
  );
}

function Adicionar({ ids, campanha, setCampanha, pronto, aoFechar }: {
  ids: number[];
  campanha: number | null;
  setCampanha: (id: number | null) => void;
  pronto: (r: Metodos["achar.adicionar"]["resultado"], nome: string) => Promise<void>;
  aoFechar: () => void;
}) {
  const campanhas = useDados("campanha.listar", {}).dados;
  // Com uma campanha ativa, ela já vem escolhida. Com várias, a pessoa diz qual, ou que não é nenhuma.
  const ativas = campanhas?.filter((c) => !c.pausada) ?? [];
  const [semCampanha, setSemCampanha] = useState(false);
  const escolhida = semCampanha ? undefined : campanhas?.find((c) => c.id === campanha) ?? (ativas.length === 1 ? ativas[0] : undefined);
  const falta = !escolhida && !semCampanha && ativas.length > 1;
  const depois = useDepoisDeAdicionar();
  const [porNoFunil, setPorNoFunil] = useState(true);
  return (
    <Formulario titulo={`Adicionar ${plural(ids.length, "empresa", "empresas")}?`} botao={escolhida ? "Adicionar à campanha" : "Adicionar"} aoFechar={aoFechar}
      enviar={async () => {
        if (!campanhas) throw new Error("As campanhas ainda estão carregando. Tente de novo.");
        if (falta) throw new Error("Escolha a campanha, ou nenhuma por enquanto.");
        await pronto(await pedir("achar.adicionar", { ids, porNoFunil, campanha: escolhida?.id ?? null }), escolhida?.nome ?? "");
      }}>
      {campanhas && campanhas.length > 0 && (
        <div className="campo-bloco">
          <label htmlFor="para-campanha">Campanha</label>
          <select id="para-campanha" className="campo" value={escolhida?.id ?? (falta ? "" : "nenhuma")} onChange={(e) => {
            const id = Number(e.target.value) || null;
            setSemCampanha(id === null);
            setCampanha(id);
          }}>
            {falta && <option value="">Escolha a campanha</option>}
            <option value="nenhuma">Nenhuma por enquanto</option>
            {campanhas.map((c) => <option key={c.id} value={c.id}>{c.nome}{c.pausada && " (pausada)"}</option>)}
          </select>
        </div>
      )}
      <label className="marcar">
        <input type="checkbox" checked={porNoFunil} onChange={(e) => setPorNoFunil(e.target.checked)} />
        Pôr também no começo do funil
      </label>
      <p className="fraco">
        Telefones, e-mails e sócios vão junto para a ficha de cada uma.
        {escolhida && ` ${depois}`}
      </p>
    </Formulario>
  );
}

const NIVEIS = [
  { id: -1, nome: "Tira pontos" }, { id: 0, nome: "Não conta" }, { id: 1, nome: "Soma pouco" }, { id: 2, nome: "Soma" }, { id: 3, nome: "Soma muito" },
] as const;
const CRITERIOS: readonly { grupo: string; itens: readonly (readonly [keyof Pesos, string])[] }[] = [
  { grupo: "Site", itens: [["semSite", "Não tem site"], ["soRede", "Só tem rede social ou guia"], ["siteRuim", "Tem site com problema"], ["siteBom", "Tem site que funciona bem"]] },
  { grupo: "Google", itens: [["bemAvaliada", "É bem avaliada"], ["poucasAvaliacoes", "Tem menos de 5 avaliações"], ["malAvaliada", "Tem nota abaixo de 4"]] },
  { grupo: "Divulgação", itens: [["anuncia", "O site tem código de anúncios"]] },
  { grupo: "Tempo de vida", itens: [["recente", "Abriu nos últimos 2 anos"], ["antiga", "Tem mais de 5 anos"]] },
  { grupo: "Contato", itens: [["celular", "Tem celular"], ["fixo", "Só tem telefone fixo"], ["email", "Só tem e-mail"]] },
];
const TODOS = CRITERIOS.flatMap((g) => g.itens.map(([id]) => id));
/** Espera a pessoa parar de mexer antes de refazer a conta. */
const CALMA = 120;

function Nota({ pesos, modelos, busca, mudou, aoFechar }: {
  pesos: Pesos;
  modelos: readonly ModeloDaNota[];
  /** A que está na tela: é nela que a prévia mostra o efeito. */
  busca?: Busca;
  mudou: () => Promise<void>;
  aoFechar: () => void;
}) {
  const [p, setP] = useState(pesos);
  const modelo = modelos.find((m) => TODOS.every((id) => m.pesos[id] === p[id]));
  return (
    <Formulario titulo="Como a nota é calculada" botao="Salvar" larga aoFechar={aoFechar}
      enviar={async () => { await pedir("achar.salvarPesos", { pesos: p }); await mudou(); }}>
      <div className="da-nota">
        <div className="campo-bloco">
          <span className="rotulo" aria-hidden="true">O que você vende?</span>
          <Escolha rotulo="O que você vende?" valor={modelo?.nome ?? null} opcoes={modelos.map((m) => ({ id: m.nome, nome: m.nome }))} mudar={(n) => setP(modelos.find((m) => m.nome === n)!.pesos)} />
          <small>{modelo ? "É um ponto de partida. Mude o que quiser abaixo." : "Ajustada por você. Escolher um tipo troca todos os critérios abaixo."}</small>
        </div>
        <div className="nota-e-previa">
          <div className="criterios">
            {CRITERIOS.map((g) => (
              <fieldset key={g.grupo}>
                <legend>{g.grupo}</legend>
                {g.itens.map(([id, nome]) => (
                  <label key={id} className={p[id] === 0 ? "apagado" : undefined}>
                    <span>{nome}</span>
                    <select className="campo" value={p[id]} onChange={(e) => setP({ ...p, [id]: Number(e.target.value) })}>
                      {NIVEIS.map((n) => <option key={n.id} value={n.id}>{n.nome}</option>)}
                    </select>
                  </label>
                ))}
              </fieldset>
            ))}
          </div>
          {busca && <Previa busca={busca} pesos={p} />}
        </div>
        <p className="fraco">A nota vai de 0 a 100 e segue estas regras, sem IA. O que o app não sabe não soma nem tira pontos.</p>
      </div>
    </Formulario>
  );
}

function Previa({ busca, pesos }: { busca: Busca; pesos: Pesos }) {
  const [lista, setLista] = useState<PreviaDaNota[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  useEffect(() => {
    let vale = true;
    const relogio = setTimeout(() => {
      pedir("achar.previaDaNota", { busca: busca.id, pesos }).then(
        (l) => { if (vale) { setLista(l); setErro(null); } },
        (falha: unknown) => { if (vale) setErro(mensagemDe(falha)); },
      );
    }, CALMA);
    return () => { vale = false; clearTimeout(relogio); };
  }, [busca.id, pesos]);
  return (
    <section className="previa-da-nota" aria-label="Quem viria primeiro">
      <h3>Quem viria primeiro</h3>
      <p className="fraco">{nomeDa(busca)}</p>
      {erro ? <p className="ruim" role="alert">{erro}</p> : lista?.length === 0 ? <p className="fraco">Todas desta busca já estão em Empresas ou foram descartadas.</p> : (
        <ol className="lisa">
          {lista?.map((a, i) => {
            const subiu = a.antes - (i + 1);
            return (
              <li key={a.id}>
                <span className="numero">{a.nota}</span>
                <div>
                  <span className="cortar">{a.nome}</span>
                  <span className="cortar fraco">{motivosCurtos(a.motivos) || "Sem motivo que some pontos"}</span>
                </div>
                {subiu !== 0 && <span className={subiu > 0 ? "bom" : "fraco"} title={`Hoje é a ${a.antes}ª`}><span aria-hidden="true">{subiu > 0 ? "↑" : "↓"}{Math.abs(subiu)}</span><span className="so-leitor">{subiu > 0 ? "Sobe" : "Desce"} {Math.abs(subiu)}</span></span>}
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}
