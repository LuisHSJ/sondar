import { memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { andarNaLista, Atencao } from "../componentes";
import { Avisar, useTentar } from "../dados";
import { plural, telefone } from "../formato";
import { IconeApagar, IconeArea, IconeEnquadrar, IconeMais, IconeMenos } from "../Icones";
import { agrupar, enquadrar, paraMundo, quilometros, tamanho, vizinho, PERTO, type Grupo, type Ponto, type Vista } from "../mapa/conta";
import { Desenho } from "../mapa/desenho";
import { pedir, type Achado, type Busca, type CepsDaCidade, type FiltroAchados } from "../ponte";
import { MELHORES, motivosCurtos } from "./Achar";

/** O que a lista cobre do mapa, com a margem. */
const FOLGA = 336;
/** Sem espaço para os dois, a tela mostra um de cada vez. */
const CABE_A_LISTA = 760;
/** O alcance de cada consulta ao Google Maps. Os passos de maps.rs têm 4 km. */
const RAIO_KM = 2.48;
/** Com a área maior que isto na tela, a onda passaria quase toda fora dela, e pesaria. */
const ONDA_MAIOR = 2_400;
const SETAS: Record<string, readonly [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

type NoMapa = Achado & Ponto;
const chaveDo = (g: Grupo<NoMapa>) => `${g.itens.length > 1 ? "g" : "e"}${g.itens[0]!.id}`;

interface Props {
  /** A pessoa já concordou em baixar as ruas. */
  ligado: boolean;
  ligar: () => void;
  verLista: () => void;
  busca: Busca;
  rodando: boolean;
  /** As mais novas. A lista pode estar parada enquanto a pessoa escolhe. */
  pontos: readonly Achado[];
  lista: readonly Achado[];
  total: number;
  semPosicao: number;
  /** As que só têm a posição do CEP. */
  doCep: { quantas: number; ceps: CepsDaCidade | null; mostrando: boolean; mostrar: (sim: boolean) => void; baixar: () => void; parar: () => void };
  filtro: FiltroAchados;
  filtrar: (f: FiltroAchados) => void;
  filtrando: boolean;
  carregou: boolean;
  aberta: Achado | null;
  escolher: (id: number | null) => void;
  verDetalhes: () => void;
  comDetalhes: boolean;
  abrir: (empresa: number) => void;
  marcadas: ReadonlySet<number>;
  foraDaVista: number;
  marcar: (id: number) => void;
  marcarVarias: (ids: number[]) => void;
  desmarcarTodas: () => void;
  melhores: readonly number[];
  novas: number;
  mostrarNovas: () => void;
  adicionar: () => void;
  deNovo?: () => void;
}

export function Mapa(p: Props) {
  if (p.ligado) return <MapaLigado {...p} />;
  return (
    <div className="vazio">
      <section className="recado" aria-labelledby="titulo-mapa">
        <h2 id="titulo-mapa">Ver as empresas no mapa?</h2>
        <p>As ruas vêm do OpenFreeMap, um serviço gratuito. Ele recebe o seu endereço de internet e o pedaço da cidade que aparece na tela.</p>
        <p>Nomes, telefones e a sua busca não vão para ele. O que você já viu fica guardado no computador.</p>
        <div className="botoes">
          <button type="button" className="botao principal" onClick={p.ligar}>Ligar o mapa</button>
          <button type="button" className="botao leve" onClick={p.verLista}>Continuar na lista</button>
        </div>
      </section>
    </div>
  );
}

function MapaLigado({
  verLista, busca, rodando, pontos, lista, total, semPosicao, doCep, filtro, filtrar, filtrando, carregou, aberta, escolher, verDetalhes, comDetalhes, abrir,
  marcadas, foraDaVista, marcar, marcarVarias, desmarcarTodas, melhores, novas, mostrarNovas, adicionar, deNovo,
}: Props) {
  const raiz = useRef<HTMLDivElement>(null);
  const tela = useRef<HTMLCanvasElement>(null);
  const camada = useRef<HTMLDivElement>(null);
  const onda = useRef<HTMLDivElement>(null);
  const cartao = useRef<HTMLElement>(null);
  const linhas = useRef<HTMLUListElement>(null);
  const botoes = useRef(new Map<string, HTMLButtonElement>());
  const desenho = useRef<Desenho | null>(null);
  /** A pessoa já mexeu no mapa: ele não anda mais sozinho. */
  const mexeu = useRef(false);
  const [medida, setMedida] = useState({ l: 0, a: 0 });
  const [z, setZ] = useState(12);
  const [comLista, setComLista] = useState(true);
  const [perto, setPerto] = useState<number | null>(null);
  const [focado, setFocado] = useState<string | null>(null);
  const [area, setArea] = useState(false);
  /** A pergunta antes de baixar os endereços da cidade. */
  const [convite, setConvite] = useState(false);
  const [semRuas, setSemRuas] = useState(false);
  const avisar = useContext(Avisar);
  const tentar = useTentar();

  const cabe = medida.l >= CABE_A_LISTA;
  const listaAberta = cabe && comLista && (lista.length > 0 || !carregou);
  const folga = listaAberta ? FOLGA : 0;

  const itens = useMemo(() => pontos.filter((a) => a.posicao !== null).map((a): NoMapa => ({ ...a, ...paraMundo(a.posicao!) })), [pontos]);
  const idAberta = aberta?.id ?? null;
  const grupos = useMemo(() => agrupar(itens, z, idAberta), [itens, z, idAberta]);
  const areas = useMemo(() => busca.areas.map(paraMundo), [busca.areas]);
  const raio = quilometros(RAIO_KM, busca.centro.lat);
  /** A área que está sendo consultada agora: a última. */
  const consultando = rodando && busca.andamento.maps.estado === "rodando" ? areas.at(-1) ?? null : null;

  // ---------------------------------------------------------------- o desenho e o lugar de cada ponto
  /** Onde os botões foram postos. Arrastar move a camada inteira, sem mexer em cada um. */
  const base = useRef<Vista | null>(null);
  const atuais = useRef(grupos);
  const agora = useRef({ ponto: consultando, raio, lado: 1 });
  const colocar = useCallback((todos: boolean) => {
    const d = desenho.current;
    const c = camada.current;
    if (!d || !c) return;
    if (todos || base.current?.z !== d.vista.z) {
      base.current = d.vista;
      for (const g of atuais.current) {
        const p = d.naTela(g);
        const b = botoes.current.get(chaveDo(g));
        if (b) b.style.transform = `translate(${p.x.toFixed(1)}px, ${p.y.toFixed(1)}px) translate(-50%, -50%)`;
      }
    }
    const s = tamanho(d.vista.z);
    const { ponto, raio } = agora.current;
    if (onda.current && ponto) {
      const lado = 2 * raio * s;
      // Com o mapa andando ela só estica: mudar a medida a cada quadro faria a página refazer as contas.
      if (todos) {
        agora.current.lado = lado;
        onda.current.style.width = onda.current.style.height = `${lado.toFixed(1)}px`;
        onda.current.classList.toggle("parada", lado > ONDA_MAIOR);
      }
      const p = d.naTela(ponto);
      onda.current.style.transform = `translate(${p.x.toFixed(1)}px, ${p.y.toFixed(1)}px) translate(-50%, -50%) scale(${lado / agora.current.lado})`;
    }
    c.style.transform = `translate(${(base.current.x - d.vista.x) * s}px, ${(base.current.y - d.vista.y) * s}px)`;
  }, []);
  useLayoutEffect(() => {
    atuais.current = grupos;
    agora.current = { ...agora.current, ponto: consultando, raio };
    colocar(true);
  }, [grupos, consultando, raio, colocar]);

  const comeco = useRef({ ...paraMundo(busca.centro), z: busca.paisInteiro ? 4 : 12 });
  useLayoutEffect(() => {
    const r = raiz.current!;
    const d = desenho.current = new Desenho(tela.current!, comeco.current, true, (parou) => {
      colocar(false);
      if (parou) setZ(d.vista.z);
    }, setSemRuas);
    const medir = () => {
      d.medir(r.clientWidth, r.clientHeight);
      setMedida({ l: r.clientWidth, a: r.clientHeight });
      colocar(true);
    };
    medir();
    const olho = new ResizeObserver(medir);
    olho.observe(r);
    // O React ouve a roda sem poder segurar a página.
    const roda = (e: WheelEvent) => {
      if ((e.target as Element).closest(".solto")) return;
      e.preventDefault();
      mexeu.current = true;
      const onde = r.getBoundingClientRect();
      const passo = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaY;
      d.aproximar(-Math.max(-300, Math.min(300, passo)) * (e.ctrlKey ? 0.01 : 0.0023), { x: e.clientX - onde.left, y: e.clientY - onde.top }, false);
    };
    r.addEventListener("wheel", roda, { passive: false });
    return () => {
      r.removeEventListener("wheel", roda);
      olho.disconnect();
      d.fechar();
      desenho.current = null;
    };
  }, [colocar]);

  useEffect(() => {
    const d = desenho.current!;
    d.areas = rodando ? { pontos: consultando ? areas.slice(0, -1) : areas, raio } : null;
    d.pintar();
  }, [areas, raio, rodando, consultando]);

  const mostrarTodas = useCallback((suave: boolean) => {
    const d = desenho.current!;
    const alcance = rodando ? areas.flatMap((q) => [{ x: q.x - raio, y: q.y - raio }, { x: q.x + raio, y: q.y + raio }]) : [];
    // Uma ou outra com o endereço errado, longe da cidade, não pode afastar o mapa inteiro.
    const v = alcance.length > 0 ? enquadrar(alcance, d.largura, d.altura, folga) : enquadrar(itens, d.largura, d.altura, folga, 15.5, itens.length > 20 ? 0.02 : 0);
    if (v) d.ir(v, suave);
    return v !== null;
  }, [areas, itens, folga, raio, rodando]);
  // Até a pessoa mexer, o mapa mostra tudo: a cidade, as áreas que a busca vai olhando e as empresas.
  const enquadrou = useRef(false);
  useEffect(() => {
    if (medida.l === 0 || mexeu.current) return;
    if (mostrarTodas(enquadrou.current)) enquadrou.current = true;
  }, [medida, mostrarTodas]);

  const mexer = (fazer: (d: Desenho) => void) => {
    mexeu.current = true;
    fazer(desenho.current!);
  };
  /** Os botões e as teclas aproximam da empresa escolhida, se ela estiver à vista, ou do meio. */
  const meio = (): Ponto => {
    const a = itens.find((i) => i.id === idAberta);
    const e = a && desenho.current!.naTela(a);
    return e && e.x > folga && e.x < medida.l && e.y > 0 && e.y < medida.a ? e : { x: medida.l / 2 + folga / 2, y: medida.a / 2 };
  };
  const aproximar = (quanto: number) => mexer((d) => d.aproximar(quanto, meio()));

  // ---------------------------------------------------------------- escolher
  /** Traz o ponto para onde nada o cobre. */
  const trazer = useCallback((p: Ponto, aoMenos = 0) => {
    const d = desenho.current;
    if (!d) return;
    const e = d.naTela(p);
    const c = cartao.current;
    const r = raiz.current!.getBoundingClientRect();
    const fora = e.x < folga + 30 || e.x > d.largura - 30 || e.y < 70 || e.y > d.altura - 40;
    const cobre = c !== null && e.x > c.getBoundingClientRect().left - r.left - 24 && e.y > c.getBoundingClientRect().top - r.top - 24;
    if (!fora && !cobre && d.vista.z >= aoMenos) return;
    mexeu.current = true;
    const zoom = Math.max(d.vista.z, aoMenos);
    const s = tamanho(zoom);
    // No meio do espaço livre, e um pouco acima, por causa do cartão.
    d.ir({ x: p.x - folga / 2 / s, y: p.y + Math.min(80, d.altura / 6) / s, z: zoom });
  }, [folga]);
  const daLista = useRef(false);
  const itensAgora = useRef(itens);
  useLayoutEffect(() => { itensAgora.current = itens; });
  useEffect(() => {
    if (idAberta === null) return;
    const a = itensAgora.current.find((i) => i.id === idAberta);
    if (a) trazer(a, daLista.current ? 14 : 0);
    daLista.current = false;
    linhas.current?.querySelector(`[data-id="${idAberta}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [idAberta, trazer]);

  const escolherNaLista = useCallback((id: number) => {
    daLista.current = true;
    escolher(id);
  }, [escolher]);
  const clicarPonto = (g: Grupo<NoMapa>, peloTeclado: boolean) => {
    if (g.itens.length > 1) {
      const d = desenho.current!;
      const v = enquadrar(g.itens, d.largura, d.altura, folga, PERTO);
      // Sempre anda ao menos um pouco: um grupo muito junto só abre bem de perto.
      if (v) mexer(() => d.ir({ ...v, z: Math.min(PERTO, Math.max(v.z, d.vista.z + 1)) }));
      return;
    }
    escolher(g.itens[0]!.id);
    if (peloTeclado) requestAnimationFrame(() => cartao.current?.querySelector("button")?.focus());
  };
  const fechar = () => {
    if (idAberta === null) return;
    escolher(null);
    // Sozinha ou dentro de um grupo, a empresa continua no mapa: o foco volta para ela.
    requestAnimationFrame(() => {
      const g = atuais.current.find((q) => q.itens.some((i) => i.id === idAberta));
      (g && botoes.current.get(chaveDo(g)) || raiz.current)?.focus({ preventScroll: true });
    });
  };

  // ---------------------------------------------------------------- mouse
  const pega = useRef<{ x: number; y: number; v: Vista; area: boolean; foi: boolean; noPonto: boolean } | null>(null);
  const [selecao, setSelecao] = useState<{ x: number; y: number; l: number; a: number } | null>(null);
  const noMapa = (e: PointerEvent): Ponto => {
    const r = raiz.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  // Dá para arrastar começando em cima de uma empresa: onde há muitas, quase não sobra rua livre.
  const pegar = (e: PointerEvent<HTMLDivElement>) => {
    const alvo = e.target as Element;
    if (e.button !== 0 || !alvo.closest("canvas, .p")) return;
    const d = desenho.current!;
    d.parar();
    pega.current = { ...noMapa(e), v: d.vista, area: area || e.shiftKey, foi: false, noPonto: alvo.closest(".p") !== null };
  };
  const arrastar = (e: PointerEvent) => {
    const q = pega.current;
    if (!q) return;
    // Soltou fora da janela.
    if (e.buttons === 0) return largar();
    const { x, y } = noMapa(e);
    if (!q.foi && Math.hypot(x - q.x, y - q.y) < 4) return;
    if (!q.foi) raiz.current!.setPointerCapture(e.pointerId);
    q.foi = true;
    if (q.area) return setSelecao({ x: Math.min(x, q.x), y: Math.min(y, q.y), l: Math.abs(x - q.x), a: Math.abs(y - q.y) });
    raiz.current!.classList.add("pegando");
    const s = tamanho(q.v.z);
    mexer((d) => d.ir({ x: q.v.x - (x - q.x) / s, y: q.v.y - (y - q.y) / s, z: q.v.z }, false));
  };
  const soltar = () => {
    const q = pega.current;
    pega.current = null;
    raiz.current!.classList.remove("pegando");
    setSelecao(null);
    if (!q) return;
    if (!q.foi) return q.noPonto ? undefined : fechar();
    if (!q.area || !selecao) return;
    const d = desenho.current!;
    const de = d.noMundo(selecao);
    const ate = d.noMundo({ x: selecao.x + selecao.l, y: selecao.y + selecao.a });
    const dentro = itens.filter((i) => i.empresaId === null && i.x >= de.x && i.x <= ate.x && i.y >= de.y && i.y <= ate.y).map((i) => i.id);
    setArea(false);
    marcarVarias(dentro);
    // Com alguma marcada, a barra de baixo já diz quantas são.
    if (dentro.length === 0) avisar({ texto: "Nenhuma empresa para marcar nessa área." });
  };
  const largar = () => {
    pega.current = null;
    setSelecao(null);
    raiz.current!.classList.remove("pegando");
  };

  // ---------------------------------------------------------------- teclado
  const tecla = (e: KeyboardEvent<HTMLDivElement>) => {
    const alvo = e.target as HTMLElement;
    if (e.key === "Escape" && (area || idAberta !== null) && !comDetalhes) {
      if (area) setArea(false);
      else fechar();
      return e.preventDefault();
    }
    if (e.ctrlKey || e.altKey || e.metaKey || alvo.closest(".solto")) return;
    const g = grupos.find((q) => chaveDo(q) === alvo.dataset.g);
    const seta = SETAS[e.key];
    if (e.key === "+" || e.key === "=") aproximar(0.7);
    else if (e.key === "-") aproximar(-0.7);
    else if (e.key === "0") mexer(() => mostrarTodas(true));
    else if (e.key === " " && g?.itens.length === 1) {
      if (g.itens[0]!.empresaId === null) marcar(g.itens[0]!.id);
    } else if (seta && g) {
      const v = vizinho(grupos, g, seta);
      if (v) {
        setFocado(chaveDo(v));
        botoes.current.get(chaveDo(v))?.focus({ preventScroll: true });
        trazer(v);
      }
    } else if (seta && alvo === raiz.current) {
      mexer((d) => d.ir({ x: d.vista.x + (seta[0] * 90) / tamanho(d.vista.z), y: d.vista.y + (seta[1] * 90) / tamanho(d.vista.z), z: d.vista.z }));
    } else return;
    e.preventDefault();
  };
  /** Os pontos são uma parada só do Tab. */
  const parada = [focado, `e${idAberta}`].find((k) => grupos.some((g) => chaveDo(g) === k)) ?? (grupos[0] && chaveDo(grupos[0]));

  const soSemPosicao = filtro === "semPosicao";
  const ceps = doCep.ceps;
  const sobreCeps = ceps !== null && (ceps.estado === "baixando" || (ceps.estado === "falta" && (convite || ceps.erro !== null)));
  const vazio = !carregou || rodando || itens.length > 0 || sobreCeps ? null
    : soSemPosicao ? "O mapa não sabe onde estas empresas ficam. Elas estão na lista."
      : filtrando ? "Nenhuma empresa com esse filtro no mapa."
        : semPosicao + doCep.quantas === 0 ? "A busca não achou nenhuma empresa."
          : busca.andamento.maps.estado === "pulada"
            ? "Esta busca não usou o Google Maps, que é quem diz onde as empresas ficam. Use o CEP, no botão acima, ou ligue o Maps em Configurações e busque de novo."
            : "Esta busca não guardou onde as empresas ficam. Use o CEP, no botão acima, ou busque de novo.";
  const n = marcadas.size;
  const acoes = n > 0 && (
    <div className="leva solto">
      <span className="forte" aria-live="polite">{plural(n, "marcada", "marcadas")}{foraDaVista > 0 && <span className="fraco">, {foraDaVista} fora desta vista</span>}</span>
      <button type="button" className="botao leve" onClick={desmarcarTodas}>Desmarcar</button>
      <button type="button" className="botao principal" onClick={adicionar}>{cabe ? "Adicionar às empresas" : "Adicionar"}</button>
    </div>
  );

  return (
    <div ref={raiz} className={`mapa${listaAberta ? " com-lista" : ""}${area ? " por-area" : ""}`} tabIndex={0} role="application"
      aria-label="Mapa das empresas. As setas movem o mapa, mais e menos aproximam e afastam, e zero mostra todas. As mesmas empresas estão na lista." onKeyDown={tecla}
      onPointerDown={pegar} onPointerMove={arrastar} onPointerUp={soltar} onPointerCancel={largar}>
      <canvas ref={tela} aria-hidden="true"
        onDoubleClick={(e) => {
          const r = raiz.current!.getBoundingClientRect();
          mexer((d) => d.aproximar(1, { x: e.clientX - r.left, y: e.clientY - r.top }));
        }} />
      {/* Só ela se mexe durante a busca, sem redesenhar o mapa. A cada área nova, começa outra. */}
      {consultando && <div key={areas.length} ref={onda} className="onda" aria-hidden="true"><svg><circle cx="50%" cy="50%" r="50%" /></svg><i /><i /></div>}
      <div ref={camada} className="pontos">
        {grupos.map((g) => {
          const k = chaveDo(g);
          return (
            <PontoDoMapa key={k} ref={(b) => { if (b) botoes.current.set(k, b); else botoes.current.delete(k); }} chave={k} itens={g.itens} marcadas={marcadas} aberta={idAberta}
              perto={perto !== null && g.itens.some((i) => i.id === perto)} parada={k === parada} chegando={rodando}
              focar={() => setFocado(k)} passar={(sim) => setPerto(sim && g.itens.length === 1 ? g.itens[0]!.id : null)} clicar={(teclado) => clicarPonto(g, teclado)} />
          );
        })}
      </div>
      {selecao && <div className="selecao" style={{ left: selecao.x, top: selecao.y, width: selecao.l, height: selecao.a }} />}

      {listaAberta && (
        <section className="lista-do-mapa solto" aria-label="Empresas">
          <header>
            <span className="crescer cortar">
              <b className="forte">{soSemPosicao ? `${total.toLocaleString("pt-BR")} sem posição` : total.toLocaleString("pt-BR")}</b> <span className="fraco">{soSemPosicao ? "no mapa" : "no mapa, por nota"}</span>
            </span>
            {novas > 0 && <button type="button" className="botao pequeno" onClick={mostrarNovas}>Mostrar {plural(novas, "nova", "novas")}</button>}
            <button type="button" className="botao leve pequeno" onClick={() => setComLista(false)}>Esconder</button>
          </header>
          <ul ref={linhas} className="rolar" onKeyDown={(e) => andarNaLista(e, idAberta !== null)}>
            {lista.map((a) => (
              <Linha key={a.id} achado={a} marcada={marcadas.has(a.id)} aberta={a.id === idAberta} perto={a.id === perto} marcar={marcar} escolher={escolherNaLista} passar={setPerto} />
            ))}
            {lista.length < total && <li className="mais">Mostrando as primeiras {lista.length.toLocaleString("pt-BR")}. Use os filtros para ver as outras.</li>}
          </ul>
        </section>
      )}

      <div className="alto-do-mapa">
        <div className="acoes-do-mapa">
          {cabe && !comLista && <button type="button" className="botao" onClick={() => setComLista(true)}>Mostrar a lista</button>}
          {itens.length > 0 && <button type="button" className="botao" aria-pressed={area} onClick={() => setArea(!area)}><IconeArea />{area ? "Arraste para marcar" : "Marcar por área"}</button>}
          {melhores.length > 0 && !soSemPosicao && (
            <button type="button" className="botao" onClick={() => marcarVarias([...melhores])}>{melhores.length < MELHORES ? "Marcar as melhores" : `Marcar as ${MELHORES} melhores`}</button>
          )}
          {ceps?.estado === "falta" && semPosicao > 0 && !soSemPosicao && (
            <button type="button" className="botao" aria-expanded={sobreCeps} title="Põe no mapa, pelo CEP, as empresas que o Google não mostrou." onClick={() => setConvite(!convite)}>Mostrar mais pelo CEP</button>
          )}
          {ceps?.estado === "pronto" && doCep.quantas > 0 && !soSemPosicao && (
            <button type="button" className="botao" title="Quase todas só estão na Receita, que mistura ramos parecidos. A posição é aproximada." onClick={() => doCep.mostrar(!doCep.mostrando)}>
              {doCep.mostrando ? "Esconder as do CEP" : `Mostrar ${doCep.quantas.toLocaleString("pt-BR")} pelo CEP`}
            </button>
          )}
          {(semPosicao > 0 || soSemPosicao) && (
            <button type="button" className="botao" aria-pressed={soSemPosicao} title="Empresas que o app não sabe onde ficam. Elas continuam na lista."
              onClick={() => {
                filtrar(soSemPosicao ? "todas" : "semPosicao");
                if (soSemPosicao) return;
                setComLista(true);
                if (!cabe) verLista();
              }}>{semPosicao.toLocaleString("pt-BR")} sem posição</button>
          )}
        </div>

        <div className="avisos-do-mapa">
          {semRuas && <Atencao acoes={<button type="button" className="botao" onClick={() => desenho.current?.tentar()}>Tentar de novo</button>}>As ruas não carregaram. As empresas estão no lugar certo.</Atencao>}
          {sobreCeps && (
            <section className="recado solto" aria-label="Posição pelo CEP">
              {ceps.estado === "baixando" ? (
                <>
                  <p className="forte">Baixando os endereços de {busca.cidade}</p>
                  <p className="fraco">{ceps.bytes > 0 ? <><progress max={ceps.bytes} value={ceps.baixados} aria-label="Download" /> {megas(ceps.baixados)} de {megas(ceps.bytes)} MB</> : "Falando com o IBGE…"}</p>
                  <div className="botoes"><button type="button" className="botao" onClick={() => { setConvite(false); doCep.parar(); }}>Parar</button></div>
                </>
              ) : (
                <>
                  {ceps.erro && <p role="alert">Os endereços não vieram: {ceps.erro}.</p>}
                  <p className="forte">Mostrar mais empresas, pelo CEP?</p>
                  <p>O app baixa uma vez os endereços de {busca.cidade} no site do IBGE. São poucos MB na maioria das cidades, e quase 190 em São Paulo.</p>
                  <p>O IBGE recebe o seu endereço de internet e a cidade. Nada das empresas vai para ele.</p>
                  <div className="botoes">
                    <button type="button" className="botao principal" onClick={doCep.baixar}>{ceps.erro ? "Tentar de novo" : "Baixar"}</button>
                    {!ceps.erro && <button type="button" className="botao leve" onClick={() => setConvite(false)}>Agora não</button>}
                  </div>
                </>
              )}
            </section>
          )}
          {vazio && (
            <div className="recado solto">
              <p>{vazio}</p>
              {!filtrando && semPosicao + doCep.quantas > 0 && (
                <div className="botoes">
                  {deNovo && busca.andamento.maps.estado !== "pulada" && <button type="button" className="botao principal" onClick={deNovo}>Buscar de novo</button>}
                  <button type="button" className="botao" onClick={verLista}>Ver na lista</button>
                </div>
              )}
              {soSemPosicao && <div className="botoes"><button type="button" className="botao" onClick={() => filtrar("todas")}>Voltar ao mapa</button></div>}
            </div>
          )}
        </div>
      </div>

      <div className="zoom solto">
        <button type="button" aria-label="Aproximar" title="Aproximar (+)" onClick={() => aproximar(0.7)}><IconeMais /></button>
        <button type="button" aria-label="Afastar" title="Afastar (-)" onClick={() => aproximar(-0.7)}><IconeMenos /></button>
        <button type="button" aria-label="Mostrar todas" title="Mostrar todas (0)" onClick={() => mexer(() => mostrarTodas(true))}><IconeEnquadrar /></button>
      </div>

      <div className="embaixo">
        {aberta && !comDetalhes && (
          <section ref={cartao} className="cartao-do-mapa solto" aria-label={aberta.nome}>
            <header>
              <span className="destaque" aria-label={`Nota ${aberta.nota} de 100`}>{aberta.nota}</span>
              <div className="crescer">
                <h2>{aberta.nome}</h2>
                <p className="fraco">{aberta.empresaId !== null ? "Já está em Empresas" : motivosCurtos(aberta.motivos) || "Sem motivo que some pontos"}</p>
              </div>
            </header>
            <p>
              {aberta.telefones[0] ? telefone(aberta.telefones[0].valor) : "Sem telefone"}
              {aberta.notaGoogle !== null && <span className="fraco">, {aberta.notaGoogle.toLocaleString("pt-BR")} no Google</span>}
            </p>
            {aberta.aproximada && <p className="fraco">Posição aproximada, pelo CEP.{aberta.endereco && ` ${aberta.endereco}`}</p>}
            {!aberta.posicao && <p className="fraco">Sem posição no mapa.{aberta.endereco && ` ${aberta.endereco}`}</p>}
            <div className="botoes">
              {aberta.empresaId !== null
                ? <button type="button" className="botao principal" onClick={() => abrir(aberta.empresaId!)}>Ver ficha</button>
                : <button type="button" className={marcadas.has(aberta.id) ? "botao" : "botao principal"} onClick={() => marcar(aberta.id)}>{marcadas.has(aberta.id) ? "Desmarcar" : "Marcar"}</button>}
              <button type="button" className="botao" onClick={verDetalhes}>Ver detalhes</button>
            </div>
            <button type="button" className="botao icone leve fechar" aria-label="Fechar" title="Fechar (Esc)" onClick={fechar}><IconeApagar /></button>
          </section>
        )}
        {acoes || (cabe && !aberta && itens.length > 0 && <Legenda doCep={doCep.mostrando && doCep.quantas > 0} />)}
        <button type="button" className="credito" onClick={() => void tentar(() => pedir("achar.abrirCredito", {}))}>OpenFreeMap © OpenMapTiles, dados do OpenStreetMap</button>
      </div>
    </div>
  );
}

const megas = (bytes: number) => (bytes / 1e6).toLocaleString("pt-BR", { maximumFractionDigits: 1, minimumFractionDigits: 1 });

const Legenda = memo(function Legenda({ doCep }: { doCep: boolean }) {
  return (
    <ul className="legenda solto" aria-label="O que cada ponto quer dizer">
      <li><i className="alta" />Nota 70 ou mais</li>
      <li><i />Abaixo de 70</li>
      <li><i className="juntas" />Várias juntas</li>
      <li><i className="ja" />Já em Empresas</li>
      {doCep && <li><i className="cep" />Lugar aproximado</li>}
    </ul>
  );
});

function PontoDoMapa({ ref, chave, itens, marcadas, aberta, perto, parada, chegando, focar, passar, clicar }: {
  ref: (b: HTMLButtonElement | null) => void;
  chave: string;
  itens: readonly NoMapa[];
  marcadas: ReadonlySet<number>;
  aberta: number | null;
  perto: boolean;
  parada: boolean;
  /** Durante a busca, cada uma aparece crescendo. */
  chegando: boolean;
  focar: () => void;
  passar: (sim: boolean) => void;
  clicar: (peloTeclado: boolean) => void;
}) {
  const a = itens[0]!;
  const so = itens.length === 1;
  const ja = so && a.empresaId !== null;
  const quantas = itens.filter((i) => i.empresaId === null && marcadas.has(i.id)).length;
  const classe = ["p", so ? (ja ? "ja" : a.nota >= 70 ? "alta" : a.nota < 40 ? "baixa" : "") : "juntas", so && !ja && a.aproximada && "cep", a.id === aberta && "aqui", perto && "perto", chegando && "nova"].filter(Boolean).join(" ");
  const descricao = so
    ? `${a.nome}, nota ${a.nota}. ${ja ? "Já está em Empresas" : motivosCurtos(a.motivos) || "Sem motivo que some pontos"}${a.aproximada ? ". Posição aproximada" : ""}${quantas ? ". Marcada" : ""}`
    : `${itens.length} empresas juntas, a maior nota é ${a.nota}${quantas ? `, ${plural(quantas, "marcada", "marcadas")}` : ""}. Aproximar`;
  return (
    <button ref={ref} type="button" className={classe} data-g={chave} tabIndex={parada ? 0 : -1} aria-label={descricao} aria-current={a.id === aberta || undefined}
      title={so ? a.nome : `${itens.length} empresas, a maior nota é ${a.nota}. Clique para aproximar.`}
      onFocus={focar} onPointerEnter={() => passar(true)} onPointerLeave={() => passar(false)} onClick={(e) => clicar(e.detail === 0)}>
      <span>{so ? (ja ? "" : a.nota) : itens.length}</span>
      {quantas > 0 && <b aria-hidden="true">{so || quantas === itens.length ? "✓" : quantas}</b>}
    </button>
  );
}

const Linha = memo(function Linha({ achado: a, marcada, aberta, perto, marcar, escolher, passar }: {
  achado: Achado;
  marcada: boolean;
  aberta: boolean;
  perto: boolean;
  marcar: (id: number) => void;
  escolher: (id: number) => void;
  passar: (id: number | null) => void;
}) {
  const ja = a.empresaId !== null;
  return (
    <li className={aberta ? "aqui" : perto ? "perto" : undefined} data-id={a.id} onPointerEnter={() => passar(a.id)} onPointerLeave={() => passar(null)}>
      <label><input type="checkbox" aria-label={`Marcar ${a.nome}`} checked={marcada && !ja} disabled={ja} onChange={() => marcar(a.id)} /></label>
      <span className="nota" aria-label={`Nota ${a.nota} de 100`}>{a.nota}</span>
      <button type="button" data-item aria-current={aberta || undefined} onClick={() => escolher(a.id)}>
        <span className="cortar">{a.nome}</span>
        <small className="cortar">{ja ? "Já está em Empresas" : motivosCurtos(a.motivos) || "Sem motivo que some pontos"}</small>
      </button>
    </li>
  );
});
