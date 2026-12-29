import { useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ComponentProps, type KeyboardEvent, type ReactNode, type Ref, type FormEvent } from "react";
import { createPortal } from "react-dom";
import { Avisar, mensagemDe } from "./dados";
import { parecidas, simples } from "./formato";
import { IconeApagar, IconeAviso, IconeDescer, IconeSubir } from "./Icones";

/** As mesmas larguras de estilo.css, para o que muda de comportamento e não só de lugar. */
export const ESTREITA = "(max-width: 844px)";
export const COM_MENU_RECOLHIDO = "(max-width: 1000px)";

export function useJanela(condicao: string): boolean {
  const [vale, setVale] = useState(() => window.matchMedia?.(condicao).matches ?? false);
  useEffect(() => {
    const m = window.matchMedia?.(condicao);
    if (!m) return;
    const ver = () => setVale(m.matches);
    ver();
    m.addEventListener("change", ver);
    return () => m.removeEventListener("change", ver);
  }, [condicao]);
  return vale;
}

let abertas: readonly HTMLDialogElement[] = [];
const ouvintes = new Set<() => void>();
const trocarAbertas = (novas: readonly HTMLDialogElement[]) => {
  abertas = novas;
  for (const o of ouvintes) o();
};
const ouvirJanelas = (o: () => void) => {
  ouvintes.add(o);
  return () => { ouvintes.delete(o); };
};

/** A janela que está por cima, ou nenhuma. */
export const useUltimaJanela = () => useSyncExternalStore(ouvirJanelas, () => abertas.at(-1) ?? null);

/** Janela sobre a tela. Fecha com Esc e devolve o foco a quem abriu. */
export function Janela({ titulo, aoFechar, larga, classe, children }: {
  titulo: string;
  aoFechar: () => void;
  larga?: boolean;
  classe?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  // Fecha antes de sair da página: é o que devolve o foco para o botão que a abriu.
  useLayoutEffect(() => {
    const d = ref.current!;
    d.showModal();
    // Em uma janela que rola, o navegador escolhe a área de rolagem, e não o primeiro controle.
    if (document.activeElement?.matches(".janela-corpo")) d.querySelector<HTMLElement>(".janela-corpo :is(input:checked, input:not([type=radio]), select, textarea, button)")?.focus();
    trocarAbertas([...abertas, d]);
    return () => {
      d.close();
      trocarAbertas(abertas.filter((x) => x !== d));
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={["janela", larga && "larga", classe].filter(Boolean).join(" ")}
      aria-labelledby={id}
      onCancel={(e) => {
        // O seletor de arquivo também avisa "cancel" ao ser fechado, e isso não é desistir da janela.
        if (e.target !== e.currentTarget) return;
        e.preventDefault();
        aoFechar();
      }}
      // No segundo Esc seguido, o navegador fecha sem perguntar. Volta a abrir, e quem usa a janela decide.
      onClose={(e) => {
        if (e.target !== e.currentTarget || e.currentTarget.open) return;
        e.currentTarget.showModal();
        aoFechar();
      }}
    >
      <h2 id={id}>{titulo}</h2>
      {children}
    </dialog>
  );
}

/** Formulário numa janela: mostra o erro nela, não deixa enviar duas vezes e fecha quando dá certo. */
export function Formulario({ titulo, botao, falta, perigo, larga, naPonta, enviar, aoFechar, children }: {
  titulo: string;
  botao: string;
  /** Ainda não dá para confirmar. */
  falta?: boolean;
  perigo?: boolean;
  larga?: boolean;
  /** Uma ação secundária, do lado oposto aos outros botões. */
  naPonta?: ReactNode;
  enviar: () => Promise<unknown>;
  aoFechar: () => void;
  children?: ReactNode;
}) {
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  // Esc com algo escrito pergunta antes. Cancelar já é uma resposta.
  const [escreveu, setEscreveu] = useState(false);
  const [desistindo, setDesistindo] = useState(false);
  const continuar = useRef<HTMLButtonElement>(null);
  // Depois do Esc, o navegador ainda mexe no foco. Espera ele terminar.
  useEffect(() => {
    if (!desistindo) return;
    const t = setTimeout(() => continuar.current?.focus(), 30);
    return () => clearTimeout(t);
  }, [desistindo]);
  const esc = () => (escreveu ? setDesistindo(!desistindo) : aoFechar());
  const aoEnviar = async (e: FormEvent) => {
    e.preventDefault();
    // Uma janela aberta de dentro de outro formulário não salva o de fora.
    e.stopPropagation();
    if (ocupado) return;
    setOcupado(true);
    setErro(null);
    try {
      await enviar();
      aoFechar();
    } catch (falha) {
      setErro(mensagemDe(falha));
      setOcupado(false);
    }
  };
  return (
    <Janela titulo={titulo} aoFechar={esc} larga={larga}>
      <form onSubmit={(e) => void aoEnviar(e)} noValidate
        onChange={(e) => { if ((e.target as HTMLElement).matches("textarea, input:not([type=checkbox], [type=radio], [type=file], [type=search])")) setEscreveu(true); }}
        onKeyDown={(e) => {
          if (e.key !== "Escape" || !escreveu || e.defaultPrevented) return;
          e.preventDefault();
          esc();
        }}>
        <div className="janela-corpo">{children}</div>
        {erro && <Erro>{erro}</Erro>}
        {desistindo ? (
          <div className="janela-fim" role="group" aria-label="Descartar o que você escreveu?">
            <span className="forte na-ponta">Descartar o que você escreveu?</span>
            <button type="button" className="botao perigo" onClick={aoFechar}>Descartar</button>
            <button type="button" className="botao principal" ref={continuar} autoFocus onClick={() => setDesistindo(false)}>Continuar escrevendo</button>
          </div>
        ) : (
          <div className="janela-fim">
            {naPonta}
            <button type="button" className="botao leve" onClick={aoFechar}>Cancelar</button>
            <button type="submit" className={perigo ? "botao perigo" : "botao principal"} disabled={ocupado || falta}>{botao}</button>
          </div>
        )}
      </form>
    </Janela>
  );
}

export function Campo({ rotulo, valor, mudar, dica, foco, tipo = "text", ajuda, erro, opcoes, nenhuma, descrito, limite = 300 }: {
  rotulo: string;
  valor: string;
  mudar: (valor: string) => void;
  dica?: string;
  foco?: boolean;
  tipo?: "text" | "date" | "time" | "tel" | "email";
  ajuda?: string;
  erro?: string | null;
  /** Sugestões. A pessoa pode escrever outra coisa. */
  opcoes?: readonly string[];
  /** O que dizer quando nenhuma sugestão bate. Sem isto, a lista só não aparece. */
  nenhuma?: string;
  /** O `id` de um texto fora do campo que o explica. */
  descrito?: string;
  limite?: number;
}) {
  const id = useId();
  const sugestoes = useSugestoesDoCampo(`${id}-opcoes`, valor, opcoes, nenhuma);
  return (
    <div className="campo-bloco">
      <label htmlFor={id}>{rotulo}</label>
      <input
        id={id}
        className="campo"
        type={tipo}
        value={valor}
        placeholder={dica}
        autoFocus={foco}
        maxLength={limite}
        autoComplete="off"
        aria-invalid={erro ? true : undefined}
        aria-describedby={[(erro || ajuda) && `${id}-ajuda`, descrito].filter(Boolean).join(" ") || undefined}
        {...sugestoes.campo}
        onChange={(e) => {
          mudar(e.target.value);
          sugestoes.abrir();
        }}
      />
      {sugestoes.lista}
      {erro ? <small id={`${id}-ajuda`} className="ruim" role="alert">{erro}</small> : ajuda && <small id={`${id}-ajuda`}>{ajuda}</small>}
    </div>
  );
}

/** Com o campo vazio, só vale mostrar uma lista que dê para ler. */
const CABE_INTEIRA = 200;

/**
 * As sugestões de um campo de texto, sem depender de acento nem de maiúscula. Nada vem escolhido:
 * Enter só troca o que foi escrito depois que a pessoa anda na lista com as setas.
 */
function useSugestoesDoCampo(id: string, valor: string, opcoes: readonly string[] | undefined, nenhuma: string | undefined) {
  const [aberta, setAberta] = useState(false);
  const [marcada, setMarcada] = useState(-1);
  const campo = useRef<HTMLInputElement>(null);
  const caixa = useRef<HTMLDivElement>(null);
  const prontas = useMemo(() => opcoes?.map((nome) => ({ nome, simples: simples(nome) })) ?? [], [opcoes]);
  const itens = useMemo(() => {
    if (!aberta || prontas.some((o) => o.nome === valor)) return [];
    if (!simples(valor)) return prontas.length <= CABE_INTEIRA ? prontas.map((o) => o.nome) : [];
    return parecidas(prontas, valor);
  }, [aberta, prontas, valor]);
  const recado = aberta && prontas.length > 0 && simples(valor) !== "" && itens.length === 0 && !prontas.some((o) => o.nome === valor) ? nenhuma : undefined;
  const visivel = itens.length > 0 || recado !== undefined;

  useLayoutEffect(() => {
    if (!visivel) return;
    const l = caixa.current!;
    // Na camada de cima, a janela que rola não corta a lista.
    l.showPopover?.();
    const fechar = (e?: Event) => { if (!(e?.target instanceof Node && l.contains(e.target))) setAberta(false); };
    document.addEventListener("scroll", fechar, true);
    window.addEventListener("resize", fechar);
    return () => {
      document.removeEventListener("scroll", fechar, true);
      window.removeEventListener("resize", fechar);
    };
  }, [visivel]);
  useLayoutEffect(() => {
    if (!visivel) return;
    const c = campo.current!.getBoundingClientRect();
    const l = caixa.current!;
    const embaixo = c.bottom + 4 + l.offsetHeight <= window.innerHeight - 8;
    l.style.width = `${c.width}px`;
    l.style.left = `${c.left}px`;
    l.style.top = `${Math.max(8, embaixo ? c.bottom + 4 : c.top - 4 - l.offsetHeight)}px`;
  }, [visivel, itens]);
  useEffect(() => {
    if (marcada >= 0) caixa.current?.querySelector("[aria-selected=true]")?.scrollIntoView?.({ block: "nearest" });
  }, [marcada]);

  const abrir = () => {
    setAberta(true);
    setMarcada(-1);
  };
  const escolher = (nome: string) => {
    // Como se a pessoa tivesse digitado: o formulário em volta também precisa saber que algo mudou.
    const c = campo.current!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(c, nome);
    c.dispatchEvent(new Event("input", { bubbles: true }));
    setAberta(false);
  };
  const tecla = (e: KeyboardEvent) => {
    const passo = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (passo && !e.altKey && !e.ctrlKey) {
      e.preventDefault();
      if (itens.length === 0) return abrir();
      // Uma volta a mais passa pelo que a pessoa escreveu.
      setMarcada((m) => ((m + 1 + passo + itens.length + 1) % (itens.length + 1)) - 1);
    } else if (e.key === "Enter" && itens[marcada] !== undefined) {
      e.preventDefault();
      escolher(itens[marcada]);
    } else if (e.key === "Escape" && visivel) {
      e.preventDefault();
      e.stopPropagation();
      setAberta(false);
    }
  };

  return {
    abrir,
    campo: opcoes && {
      ref: campo,
      role: "combobox",
      "aria-autocomplete": "list" as const,
      "aria-expanded": itens.length > 0,
      "aria-controls": itens.length > 0 ? id : undefined,
      "aria-activedescendant": itens[marcada] === undefined ? undefined : `${id}-${marcada}`,
      onKeyDown: tecla,
      onClick: abrir,
      onBlur: () => setAberta(false),
    },
    lista: visivel && (
      // O clique não tira o foco do campo.
      <div ref={caixa} className="menu sugestoes" popover="manual" onMouseDown={(e) => e.preventDefault()}>
        {itens.length > 0 ? (
          <ul id={id} role="listbox" aria-label="Sugestões">
            {itens.map((o, i) => <li key={o} id={`${id}-${i}`} role="option" aria-selected={i === marcada} onClick={() => escolher(o)}>{o}</li>)}
          </ul>
        ) : <p role="status">{recado}</p>}
      </div>
    ),
  };
}

/**
 * Um botão que ainda não vale, e diz por quê. Continua no caminho do Tab, o leitor de tela lê o motivo,
 * e clicar nele mostra o motivo em vez de agir.
 */
export function BotaoComMotivo({ motivo, onClick, ...resto }: ComponentProps<"button"> & { motivo: string | null | undefined | false }) {
  const avisar = useContext(Avisar);
  return <button type="button" {...resto} title={motivo || resto.title} aria-disabled={motivo ? true : undefined}
    onClick={motivo ? () => avisar({ texto: `${motivo}.`, chave: "motivo" }) : onClick} />;
}

export function Escolha<T extends string>({ rotulo, valor, opcoes, mudar }: {
  rotulo: string;
  valor: T | null;
  opcoes: readonly { id: T; nome: string }[];
  mudar: (valor: T) => void;
}) {
  const nome = useId();
  return (
    <div className="segmentos" role="radiogroup" aria-label={rotulo}>
      {opcoes.map((o) => (
        <label key={o.id}>
          <input type="radio" name={nome} checked={valor === o.id} onChange={() => mudar(o.id)} />
          <span>{o.nome}</span>
        </label>
      ))}
    </div>
  );
}

/** Um aviso que fica na tela enquanto for verdade. */
export function Atencao({ children, acoes }: { children: ReactNode; acoes?: ReactNode }) {
  return <div className="aviso"><IconeAviso /><span>{children}</span>{acoes}</div>;
}

export function Erro({ children, acoes }: { children: ReactNode; acoes?: ReactNode }) {
  return <div className="aviso falha" role="alert"><IconeAviso /><span>{children}</span>{acoes}</div>;
}

export function Falha({ erro, tentar }: { erro: string; tentar: () => unknown }) {
  return (
    <div className="na-tela">
      <Erro acoes={<button type="button" className="botao" onClick={() => void tentar()}>Tentar de novo</button>}>{erro}</Erro>
    </div>
  );
}

export interface OpcaoDeMenu {
  nome: string;
  acao: () => void;
  tipo?: "ruim" | "bom";
  separa?: boolean;
}

/** Botão que abre uma lista de ações. Setas andam, Esc fecha e devolve o foco. */
export function Menu({ rotulo, opcoes, className = "botao icone leve", paraDireita = false, children }: {
  rotulo: string;
  /** A lista começa na esquerda do botão. Sem isso, termina na direita dele. */
  paraDireita?: boolean;
  opcoes: readonly OpcaoDeMenu[];
  className?: string;
  children: ReactNode;
}) {
  const [aberto, setAberto] = useState(false);
  const botao = useRef<HTMLButtonElement>(null);
  const lista = useRef<HTMLDivElement>(null);
  const fechar = useCallback((devolver: boolean) => {
    setAberto(false);
    if (devolver) botao.current?.focus();
  }, []);

  useLayoutEffect(() => {
    if (!aberto) return;
    const b = botao.current!.getBoundingClientRect();
    const l = lista.current!;
    // Sem espaço embaixo, abre para cima.
    const embaixo = b.bottom + 4 + l.offsetHeight <= window.innerHeight - 8;
    l.style.top = `${Math.max(8, embaixo ? b.bottom + 4 : b.top - 4 - l.offsetHeight)}px`;
    l.style.left = `${Math.max(8, paraDireita ? b.left : b.right - l.offsetWidth)}px`;
    l.querySelector("button")?.focus();
    const fora = (e: Event) => {
      if (!l.contains(e.target as Node) && !botao.current?.contains(e.target as Node)) fechar(false);
    };
    const sumir = () => fechar(false);
    document.addEventListener("pointerdown", fora);
    document.addEventListener("scroll", fora, true);
    window.addEventListener("resize", sumir);
    return () => {
      document.removeEventListener("pointerdown", fora);
      document.removeEventListener("scroll", fora, true);
      window.removeEventListener("resize", sumir);
    };
  }, [aberto, fechar, paraDireita]);

  const tecla = (e: KeyboardEvent) => {
    e.stopPropagation();
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      fechar(true);
      return;
    }
    const itens = [...lista.current!.querySelectorAll("button")];
    const i = itens.indexOf(document.activeElement as HTMLButtonElement);
    const para = { ArrowDown: (i + 1) % itens.length, ArrowUp: (i - 1 + itens.length) % itens.length, Home: 0, End: itens.length - 1 }[e.key];
    if (para === undefined) return;
    e.preventDefault();
    itens[para]?.focus();
  };

  return (
    <>
      <button ref={botao} type="button" className={className} aria-label={rotulo} title={rotulo} aria-haspopup="menu" aria-expanded={aberto}
        onClick={(e) => { e.stopPropagation(); setAberto(!aberto); }}>
        {children}
      </button>
      {aberto && createPortal(
        <div ref={lista} className="menu" role="menu" aria-label={rotulo} onKeyDown={tecla} onClick={(e) => e.stopPropagation()}>
          {opcoes.map((o) => (
            <button key={o.nome} type="button" role="menuitem" tabIndex={-1} className={[o.tipo, o.separa && "separa"].filter(Boolean).join(" ")}
              onClick={() => { fechar(true); o.acao(); }}>
              {o.nome}
            </button>
          ))}
        </div>,
        document.body,
      )}
    </>
  );
}

export function Abas<T extends string>({ rotulo, valor, opcoes, mudar, className = "" }: {
  rotulo: string;
  valor: T;
  opcoes: readonly { id: T; nome: string; conta?: number }[];
  mudar: (valor: T) => void;
  className?: string;
}) {
  const tecla = (e: KeyboardEvent<HTMLDivElement>) => {
    const passo = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!passo) return;
    e.preventDefault();
    const i = (opcoes.findIndex((o) => o.id === valor) + passo + opcoes.length) % opcoes.length;
    mudar(opcoes[i]!.id);
    (e.currentTarget.children[i] as HTMLElement).focus();
  };
  return (
    <div className={`abas ${className}`} role="tablist" aria-label={rotulo} onKeyDown={tecla}>
      {opcoes.map((o) => (
        <button key={o.id} type="button" role="tab" className="aba" aria-selected={o.id === valor} tabIndex={o.id === valor ? 0 : -1} onClick={() => mudar(o.id)}>
          {o.nome}
          {o.conta !== undefined && <span className="leve">{o.conta}</span>}
        </button>
      ))}
    </div>
  );
}

/** Setas ou J e K andam pelos itens `data-item` da lista, e X marca a linha. Nunca enquanto a pessoa escreve. */
export function andarNaLista(e: KeyboardEvent<HTMLElement>, abrir = true) {
  if (e.ctrlKey || e.altKey || e.metaKey) return;
  const alvo = e.target as HTMLElement;
  if (alvo.matches("textarea, select, input:not([type=checkbox])")) return;
  const tecla = e.key.toLowerCase();
  const itens = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-item]")];
  const linha = (n: Element) => n.closest("li, tr") ?? n;
  const aqui = itens.findIndex((i) => linha(i).contains(alvo));
  if (tecla === "x" && aqui >= 0) {
    linha(itens[aqui]!).querySelector<HTMLInputElement>("input[type=checkbox]:not(:disabled)")?.click();
    return;
  }
  const passo = tecla === "arrowdown" || tecla === "j" ? 1 : tecla === "arrowup" || tecla === "k" ? -1 : 0;
  const novo = passo && itens[aqui + passo];
  if (!novo) return;
  e.preventDefault();
  novo.focus();
  if (abrir) novo.click();
}

/** Marcada, desmarcada ou só algumas. */
export function MarcarTodas({ rotulo, quantas, total, mudar }: { rotulo: string; quantas: number; total: number; mudar: () => void }) {
  const ref: Ref<HTMLInputElement> = (n) => {
    if (n) n.indeterminate = quantas > 0 && quantas < total;
  };
  return <input ref={ref} type="checkbox" aria-label={rotulo} checked={total > 0 && quantas === total} disabled={total === 0} onChange={mudar} />;
}

export function Tecla({ children }: { children: ReactNode }) {
  return <span className="tecla" aria-hidden="true">{children}</span>;
}

/** Uma empresa entre as que a procura trouxe. */
export function OpcoesDeEmpresa({ itens, escolhida, escolher, vazio }: {
  itens: readonly { id: number; nome: string; detalhe: string | null }[] | undefined;
  escolhida: number | null;
  escolher: (id: number) => void;
  vazio: string;
}) {
  const nome = useId();
  return (
    <ul className="lisa escolhas">
      {itens?.map((e) => (
        <li key={e.id}>
          <label className="linha">
            <input type="radio" name={nome} checked={escolhida === e.id} onChange={() => escolher(e.id)} />
            <span className="crescer">{e.nome}{e.detalhe && <small>{e.detalhe}</small>}</span>
          </label>
        </li>
      ))}
      {itens?.length === 0 && <li className="fraco">{vazio}</li>}
    </ul>
  );
}

/** Uma parte do painel, com título. */
export function Bloco({ titulo, acao, children }: { titulo: string; acao?: ReactNode; children: ReactNode }) {
  return (
    <section className="bloco" aria-label={titulo}>
      <header><h2>{titulo}</h2>{acao}</header>
      {children}
    </section>
  );
}

/** As empresas da lista à vista, na ordem dela. É o que as setas do painel percorrem. */
export interface Vizinhas { ids: number[]; total: number }

/** Conta para o painel quais empresas estão na lista. */
export function useVizinhas(listar: (v: Vizinhas | null) => void, ids: readonly number[], total?: number) {
  // Uma empresa com dois negócios aparece duas vezes na tela, e uma vez no caminho das setas.
  const chave = [...new Set(ids)].join();
  useEffect(() => {
    const unicos = chave ? chave.split(",").map(Number) : [];
    listar({ ids: unicos, total: total ?? unicos.length });
    return () => listar(null);
  }, [chave, listar, total]);
}

/**
 * O painel de uma empresa, igual em todas as telas: à direita, fechado até a pessoa escolher uma.
 * Com espaço, fica ao lado, e a lista continua valendo. Sem espaço, cobre a parte direita dela.
 */
export function ComPainel({ aoLado, painel, atual, vizinhas, abrir, fechar, children }: {
  aoLado: boolean;
  painel: ReactNode;
  atual: number | null;
  vizinhas: Vizinhas | null;
  abrir: (id: number) => void;
  fechar: () => void;
  children: ReactNode;
}) {
  const aberto = atual !== null;
  const tela = useRef<HTMLDivElement>(null);
  const botaoFechar = useRef<HTMLButtonElement>(null);
  const ultimoFoco = useRef<HTMLElement | null>(null);
  const i = aberto && vizinhas ? vizinhas.ids.indexOf(atual) : -1;
  const naLista = i >= 0;
  const antes = naLista ? vizinhas!.ids[i - 1] : undefined;
  const depois = naLista ? vizinhas!.ids[i + 1] : undefined;
  const marcada = () => tela.current?.querySelector<HTMLElement>("[data-item][aria-current]");

  useEffect(() => {
    if (aberto && !aoLado) botaoFechar.current?.focus();
  }, [aberto, aoLado]);
  // A lista acompanha as setas do painel.
  useEffect(() => {
    if (!naLista) return;
    const m = marcada();
    m?.closest("tr, li")?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    if (m) ultimoFoco.current = m;
  }, [atual, naLista]);
  // Ao fechar, o foco volta para a última empresa vista, ou para o botão que abriu.
  useEffect(() => {
    if (!aberto) return;
    return () => {
      requestAnimationFrame(() => {
        if (document.activeElement && document.activeElement !== document.body) return;
        const alvo = ultimoFoco.current?.isConnected ? ultimoFoco.current : marcada();
        alvo?.focus();
      });
    };
  }, [aberto]);
  useEffect(() => {
    if (!aberto) return;
    const tecla = (e: globalThis.KeyboardEvent) => {
      if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || document.querySelector("dialog[open]")) return;
      const alvo = e.target instanceof HTMLElement ? e.target : null;
      if (e.key === "Escape") {
        // Na busca, o primeiro Esc é para limpar o que foi escrito.
        if (alvo instanceof HTMLInputElement && alvo.type === "search" && alvo.value) return;
        return fechar();
      }
      if (alvo?.matches("textarea, select, input:not([type=checkbox])")) return;
      const seta = alvo?.closest(".painel-topo") ? e.key : "";
      const outra = e.key.toLowerCase() === "j" || seta === "ArrowDown" ? depois : e.key.toLowerCase() === "k" || seta === "ArrowUp" ? antes : undefined;
      if (outra === undefined) return;
      e.preventDefault();
      abrir(outra);
    };
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [aberto, abrir, antes, depois, fechar]);

  return (
    <div className={aberto && aoLado ? "com-painel lado" : "com-painel"}>
      <div ref={tela} className="tela-atual" inert={aberto && !aoLado} onFocusCapture={(e) => { ultimoFoco.current = e.target as HTMLElement; }}>{children}</div>
      {aberto && !aoLado && <div className="cobertura" onClick={fechar} />}
      {aberto && (
        <aside className="painel" aria-label="Empresa aberta">
          <div className="painel-topo">
            {naLista && (
              <>
                {/* No fim da lista o botão continua com o foco, para dar para voltar. */}
                <button type="button" className="botao icone leve" aria-label="Empresa anterior" title="Empresa anterior (K)" aria-disabled={antes === undefined}
                  onClick={() => antes !== undefined && abrir(antes)}><IconeSubir /></button>
                <button type="button" className="botao icone leve" aria-label="Próxima empresa" title="Próxima empresa (J)" aria-disabled={depois === undefined}
                  onClick={() => depois !== undefined && abrir(depois)}><IconeDescer /></button>
                <span className="fraco" aria-live="polite">{(i + 1).toLocaleString("pt-BR")} de {vizinhas!.total.toLocaleString("pt-BR")}</span>
              </>
            )}
            <span className="crescer" />
            <button ref={botaoFechar} type="button" className="botao icone leve" aria-label="Fechar painel" title="Fechar painel (Esc)" onClick={fechar}><IconeApagar /></button>
          </div>
          {painel}
        </aside>
      )}
    </div>
  );
}

/** Um bloco de Configurações. A busca leva até ele pelo `id`. */
export function Grupo({ id, titulo, sub, children }: { id: string; titulo: string; sub?: string; children: ReactNode }) {
  return (
    <section id={`ajuste-${id}`} aria-labelledby={`ajuste-${id}-titulo`}>
      <h2 id={`ajuste-${id}-titulo`}>{titulo}</h2>
      {sub && <p>{sub}</p>}
      <div className="grupo">{children}</div>
    </section>
  );
}

export function Linha({ rotulo, ajuda, children }: { rotulo: ReactNode; ajuda?: ReactNode; children?: ReactNode }) {
  return (
    <div className="linha">
      <div className="crescer">
        <div className="linha-rotulo">{rotulo}</div>
        {ajuda && <div className="linha-ajuda">{ajuda}</div>}
      </div>
      {children}
    </div>
  );
}
