import { useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Atencao, Falha, Formulario, Menu } from "../componentes";
import { Avisar, mensagemDe, useDados, useTentar } from "../dados";
import { IconeApagar, IconeAviso, IconeCerto, IconeIa, IconePontos, IconeSubir } from "../Icones";
import { pedir, type Agora, type Aprovacao, type DoApp, type MudancasDePreferencias, type Preferencias } from "../ponte";
import { LigarAssistente } from "./Ia";

const COMECOS = ["O que faço agora?", "Resuma a minha semana", "O que está travando as minhas vendas?", "Me ajude a montar uma campanha"];

/** Pergunta feita por um botão de outra tela. `vez` muda a cada clique. */
export interface PerguntaPronta { texto: string; vez: number }

/** A conversa com a IA, ao lado de qualquer tela. O que ela propõe só acontece quando a pessoa aprova. */
export function Assistente({ ligado, preferencias, ligar, salvar, tela, empresa, rascunho, mudarRascunho, pronta, usouPronta, abrir, mudou, fechar }: {
  ligado: boolean;
  preferencias: Preferencias;
  ligar: () => Promise<unknown>;
  salvar: (m: MudancasDePreferencias) => Promise<unknown>;
  tela: string;
  empresa: number | null;
  rascunho: string;
  mudarRascunho: (texto: string) => void;
  pronta: PerguntaPronta | null;
  /** A pergunta pronta vale uma vez só, mesmo que o assistente feche e abra. */
  usouPronta: () => void;
  abrir: (empresa: number) => void;
  /** Uma proposta aprovada pode mudar qualquer tela. */
  mudou: () => void;
  fechar: () => void;
}) {
  const { dados, erro, recarregar } = useDados("assistente.abrir", {});
  const [aoVivo, setAoVivo] = useState<Agora | null>(null);
  const [enviando, setEnviando] = useState<string | null>(null);
  const [ligando, setLigando] = useState(false);
  const [limpando, setLimpando] = useState(false);
  const avisar = useContext(Avisar);
  const tentar = useTentar();
  const campo = useRef<HTMLTextAreaElement>(null);
  const rolagem = useRef<HTMLDivElement>(null);
  const noFim = useRef(true);

  useEffect(() => {
    const ouvir = (e: Event) => {
      const d = (e as CustomEvent<DoApp>).detail;
      if (d.evento !== "assistente") return;
      if (d.agora.respondendo) setAoVivo(d.agora);
      // O texto ao vivo só sai quando o guardado já está na tela.
      else void recarregar().then(() => setAoVivo(null));
    };
    window.addEventListener("crm:app", ouvir);
    return () => window.removeEventListener("crm:app", ouvir);
  }, [recarregar]);
  useEffect(() => campo.current?.focus(), [ligado]);

  const mensagens = dados?.mensagens ?? [];
  const agora = aoVivo ?? dados?.agora;
  const respondendo = !!agora?.respondendo || enviando !== null;
  const ultima = mensagens.at(-1);

  /** `doCampo`: é o que a pessoa escreveu, e o campo esvazia quando o pedido é aceito. */
  const dizer = useCallback(async (texto: string, doCampo = false) => {
    noFim.current = true;
    setEnviando(texto);
    try {
      await pedir("assistente.dizer", { texto, tela, empresaId: empresa });
      if (doCampo) mudarRascunho("");
      await recarregar();
    } catch (e) {
      avisar({ texto: mensagemDe(e), erro: true });
    } finally {
      setEnviando(null);
    }
  }, [avisar, empresa, mudarRascunho, recarregar, tela]);

  const enviar = () => {
    if (rascunho.trim() && !respondendo) void dizer(rascunho.trim(), true);
  };

  const jaFeita = useRef(0);
  useEffect(() => {
    if (!pronta || !dados || jaFeita.current === pronta.vez) return;
    jaFeita.current = pronta.vez;
    usouPronta();
    if (ligado && !respondendo) void dizer(pronta.texto);
    // Sem poder perguntar agora, ela fica no campo. O que a pessoa já escreveu ali não se perde.
    else if (!rascunho.trim()) mudarRascunho(pronta.texto);
    else avisar({ texto: "O que você escreveu para o assistente continua no campo. Envie, e depois clique de novo." });
  }, [avisar, dados, dizer, ligado, mudarRascunho, pronta, rascunho, respondendo, usouPronta]);

  const decidir = (id: number, aprovar: boolean) => tentar(async () => {
    const r = await pedir("assistente.decidir", { id, aprovar });
    await recarregar();
    if (r.estado === "aprovada") mudou();
    campo.current?.focus();
  });

  const decididas = ultima?.propostas ?? [];
  const continuar = !respondendo && decididas.some((p) => p.estado === "aprovada") && decididas.every((p) => p.estado !== "pendente");
  // Acompanha a resposta, a não ser que a pessoa tenha subido para reler.
  useLayoutEffect(() => {
    const r = rolagem.current;
    if (r && noFim.current) r.scrollTop = r.scrollHeight;
  }, [mensagens.length, agora?.texto, agora?.passo, enviando, continuar]);
  const anterior = ultima?.falhou ? mensagens.filter((m) => m.quem === "voce").at(-1) : undefined;
  const comecos = empresa !== null ? ["Resuma esta empresa", ...COMECOS.slice(0, 3)] : COMECOS;

  return (
    <aside className="assistente" aria-label="Assistente" onKeyDown={(e) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("dialog[open]")) return;
      // Sem isto, o Esc também fecharia a empresa aberta.
      e.stopPropagation();
      e.nativeEvent.stopImmediatePropagation();
      fechar();
    }}>
      <header className="assistente-topo">
        <h2 className="crescer">Assistente</h2>
        {mensagens.length > 0 && <Menu rotulo="Opções da conversa" opcoes={[{ nome: "Limpar conversa", tipo: "ruim", acao: () => setLimpando(true) }]}><IconePontos /></Menu>}
        <button type="button" className="botao icone leve" aria-label="Fechar assistente" title="Fechar (Esc)" onClick={fechar}><IconeApagar /></button>
      </header>

      {!ligado ? (
        <div className="vazio">
          <h2>Converse com o seu CRM</h2>
          <p>Pergunte o que fazer, peça um diagnóstico ou configure o app escrevendo. Nada muda sem você aprovar.</p>
          <button type="button" className="botao principal" autoFocus onClick={() => setLigando(true)}>Ligar o assistente</button>
        </div>
      ) : (
        <>
          <div className="rolar conversa-ia" ref={rolagem} onScroll={(e) => {
            const r = e.currentTarget;
            noFim.current = r.scrollHeight - r.scrollTop - r.clientHeight < 60;
          }}>
            {erro && <Falha erro={erro} tentar={recarregar} />}
            {dados && mensagens.length === 0 && enviando === null && (
              <div className="comecos">
                <h3>Por onde começar</h3>
                {comecos.map((t) => <button key={t} type="button" className="botao" onClick={() => void dizer(t)}>{t}</button>)}
              </div>
            )}
            {/* Só o que já está pronto é lido em voz alta: a resposta chegando, pedaço por pedaço, seria lida várias vezes. */}
            <div className="ditos" role="log" aria-label="Conversa">
            {mensagens.map((m) => (
              <div key={m.id} className={m.quem === "voce" ? "dito meu" : "dito"}>
                <span className="so-leitor">{m.quem === "voce" ? "Você:" : "Assistente:"}</span>
                {m.falhou ? <p className="com-icone fraco"><IconeAviso t={14} /><span>{m.texto.replace(/^./, (l) => l.toUpperCase())}.</span></p>
                  : m.quem === "voce" ? <p className="selecionavel como-escrito">{m.texto}</p>
                    : <Texto abrir={abrir}>{m.texto}</Texto>}
                {m.propostas.map((p) => <Proposta key={p.id} proposta={p} decidir={(sim) => decidir(p.id, sim)} />)}
              </div>
            ))}
            </div>
            {enviando !== null && <div className="dito meu"><p className="como-escrito">{enviando}</p></div>}
            {respondendo && (
              <div className="dito">
                {agora?.texto && <Texto abrir={abrir}>{agora.texto.replace(/\[[^\]]*(\]\([^)]*)?$/, "")}</Texto>}
                {(!agora?.texto || agora.passo) && <p className="pensando" role="status">{agora?.passo ?? "Pensando"}…</p>}
              </div>
            )}
            {!respondendo && (continuar || (anterior && !ultima?.texto.startsWith("Você parou"))) && (
              <div className="botoes">
                {continuar
                  ? <button type="button" className="botao" onClick={() => void dizer("Aprovei. Pode continuar.")}>Continuar</button>
                  : <button type="button" className="botao" onClick={() => void dizer(anterior!.texto)}>Tentar de novo</button>}
              </div>
            )}
          </div>
          <form className="assistente-campo" onSubmit={(e) => { e.preventDefault(); enviar(); }}>
            <textarea ref={campo} className="campo" rows={1} aria-label="Mensagem para o assistente" placeholder="Pergunte ou peça algo" maxLength={4000} value={rascunho}
              onChange={(e) => mudarRascunho(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                e.preventDefault();
                enviar();
              }} />
            {respondendo
              ? <button type="button" className="botao" onClick={() => void tentar(async () => { await pedir("assistente.parar", {}); await recarregar(); setAoVivo(null); })}>Parar</button>
              : <button type="submit" className="botao principal icone" aria-label="Enviar" title="Enviar (Enter)" disabled={!rascunho.trim()}><IconeSubir /></button>}
          </form>
        </>
      )}
      {ligando && <LigarAssistente preferencias={preferencias} ligar={ligar} salvar={salvar} aoFechar={() => setLigando(false)} />}
      {limpando && (
        <Formulario titulo="Limpar a conversa?" botao="Limpar" perigo aoFechar={() => setLimpando(false)}
          enviar={async () => {
            await pedir("assistente.limpar", {});
            setAoVivo(null);
            await recarregar();
          }}>
          <p>As mensagens e as propostas saem desta conversa. Elas continuam nas cópias de segurança e nos arquivos que você já exportou. O que você aprovou continua valendo.</p>
        </Formulario>
      )}
    </aside>
  );
}

const ESTADOS: Record<Exclude<Aprovacao["estado"], "pendente" | "falhou">, ReactNode> = {
  aprovada: <span className="com-icone bom"><IconeCerto t={14} /><span>Aprovada</span></span>,
  descartada: <span className="fraco">Descartada</span>,
};
const DE_INICIO = 8;

function Proposta({ proposta, decidir }: { proposta: Aprovacao; decidir: (aprovar: boolean) => Promise<boolean> }) {
  const { titulo, mudancas, lista, aviso } = proposta.cartao;
  const [indo, setIndo] = useState(false);
  const [todas, setTodas] = useState(false);
  const visiveis = todas ? lista : lista.slice(0, DE_INICIO);
  const clicar = (aprovar: boolean) => {
    setIndo(true);
    void decidir(aprovar).finally(() => setIndo(false));
  };
  return (
    <section className={proposta.estado === "pendente" ? "proposta" : "proposta decidida"} aria-label={`Proposta: ${titulo}`}>
      <h3>{titulo}</h3>
      {mudancas.length > 0 && (
        <dl>
          {mudancas.map((m) => (
            <div key={m.nome}>
              <dt>{m.nome}</dt>
              <dd className="como-escrito selecionavel">
                {m.antes !== null && <del><span className="so-leitor">Antes: </span>{m.antes}</del>}
                <span>{m.antes !== null && <span className="so-leitor">Depois: </span>}{m.depois}</span>
              </dd>
            </div>
          ))}
        </dl>
      )}
      {lista.length > 0 && (
        <>
          <ul className="nomes">{visiveis.map((nome, i) => <li key={i}>{nome}</li>)}</ul>
          {lista.length > visiveis.length && <button type="button" className="link" onClick={() => setTodas(true)}>Mostrar as {lista.length}</button>}
        </>
      )}
      {aviso && <Atencao>{aviso}.</Atencao>}
      {proposta.estado === "pendente" ? (
        <div className="botoes">
          <button type="button" className="botao principal" disabled={indo} onClick={() => clicar(true)}>Aprovar</button>
          <button type="button" className="botao" disabled={indo} onClick={() => clicar(false)}>Descartar</button>
        </div>
      ) : proposta.estado === "falhou"
        ? <p className="com-icone ruim"><IconeAviso t={14} /><span>{proposta.resultado}</span></p>
        : <p>{ESTADOS[proposta.estado]}</p>}
    </section>
  );
}

const PEDACO = /\*\*(.+?)\*\*|\[([^\]]+)\]\(empresa:(\d+)\)/g;

/** Negrito e empresas viram o que são. O resto aparece como texto: um link que a IA escrever não funciona. */
function linha(texto: string, abrir: (empresa: number) => void): ReactNode[] {
  const partes: ReactNode[] = [];
  let fim = 0;
  for (const m of texto.matchAll(PEDACO)) {
    partes.push(texto.slice(fim, m.index));
    fim = m.index + m[0].length;
    partes.push(m[1] !== undefined
      ? <strong key={m.index}>{linha(m[1], abrir)}</strong>
      : <button key={m.index} type="button" className="link" onClick={() => abrir(Number(m[3]))}>{m[2]}</button>);
  }
  partes.push(texto.slice(fim));
  return partes;
}

function Texto({ children, abrir }: { children: string; abrir: (empresa: number) => void }) {
  const blocos: { tipo: "p" | "ul" | "ol"; linhas: string[] }[] = [];
  let emBranco = true;
  for (const l of children.split("\n")) {
    const texto = l.trim();
    const item = /^(?:([-•*])|(\d+)[.)])\s+(.*)$/.exec(texto);
    const tipo = item ? (item[1] ? "ul" : "ol") : "p";
    const atual = blocos.at(-1);
    if (!texto) {
      emBranco = true;
      continue;
    }
    const conteudo = item ? item[3]! : texto.replace(/^#+\s*/, "");
    if (atual?.tipo === tipo && (item || !emBranco)) atual.linhas.push(conteudo);
    else blocos.push({ tipo, linhas: [conteudo] });
    emBranco = false;
  }
  return (
    <div className="resposta-ia selecionavel">
      {blocos.map(({ tipo: Tipo, linhas }, i) => Tipo === "p"
        ? <p key={i}>{linhas.map((l, j) => <span key={j}>{j > 0 && <br />}{linha(l, abrir)}</span>)}</p>
        : <Tipo key={i}>{linhas.map((l, j) => <li key={j}>{linha(l, abrir)}</li>)}</Tipo>)}
    </div>
  );
}

export const BotaoAssistente = ({ aberto, recolhida, alternar }: { aberto: boolean; recolhida: boolean; alternar: () => void }) => (
  <button type="button" className="lateral-item fim" aria-label="Assistente" aria-expanded={aberto} aria-keyshortcuts="Control+K" title={recolhida ? "Assistente (Ctrl K)" : undefined} onClick={alternar}>
    <IconeIa />
    <span className="lateral-nome">Assistente</span>
    <span className="lateral-nome tecla direita" aria-hidden="true">Ctrl K</span>
  </button>
);
