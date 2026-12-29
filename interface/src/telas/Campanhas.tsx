import { Fragment, useContext, useDeferredValue, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Abas, andarNaLista, Atencao, Campo, Erro, Falha, Formulario, MarcarTodas, Menu, useVizinhas, type Vizinhas } from "../componentes";
import { Avisar, mensagemDe, useDados, useNaoSalvo, useTentar } from "../dados";
import { daquiQuanto, dia, diaLocal, plural, telefone } from "../formato";
import { IconeApagar, IconeAviso, IconeCerto, IconeMais, IconeMenos, IconePontos, IconeRelogio, IconeSaiu, IconeVoltar } from "../Icones";
import { MELHORES } from "./Achar";
import { AVISO_SOZINHO, saiSozinho, useDepoisDeAdicionar } from "./Aparelho";
import { Importar } from "./Importar";
import { pedir, type Aparelho, type Campanha, type NaCampanha, type Passo } from "../ponte";

type Abrir = (empresa: number) => void;

/** Um estado só por campanha. */
function situacao(c: Campanha): string {
  if (c.pausada) return "Pausada";
  if (c.empresas === 0) return "Sem empresas";
  return c.naFila > 0 ? "Ativa" : "Sem mensagens na fila";
}

type Parte = "empresas" | "caminho";

/** O que liga a lista ao painel da empresa. */
interface DoPainel {
  /** Muda quando a ficha aberta muda. */
  versao: number;
  aberta: number | null;
  aoLado: boolean;
  listar: (v: Vizinhas | null) => void;
}

export function Campanhas({ negocio, abrir, ir, verMensagens, ...doPainel }: { negocio: string; abrir: Abrir; ir: (tela: "achar") => void; verMensagens: () => void } & DoPainel) {
  const { dados: aparelho } = useDados("aparelho.abrir", {});
  const { dados, erro, recarregar } = useDados("campanha.listar", {});
  const [aberta, setAberta] = useState<number | null>(null);
  const [pagina, setPagina] = useState<"nova" | "editar" | "adicionar" | null>(null);
  const [parte, setParte] = useState<Parte>("empresas");
  // Só em janela muito estreita, onde a lista e a campanha não cabem juntas.
  const [naLista, setNaLista] = useState(false);
  const campanha = dados?.find((c) => c.id === aberta) ?? dados?.[0];
  const fechar = () => setPagina(null);

  if (pagina === "nova" || (pagina === "editar" && campanha)) {
    return <Editor campanha={pagina === "editar" ? campanha : undefined} negocio={negocio} aoFechar={fechar} pronto={async (id) => { await recarregar(); setAberta(id); setNaLista(false); }} />;
  }
  if (pagina === "adicionar" && campanha) return <Adicionar campanha={campanha} achar={() => ir("achar")} verMensagens={verMensagens} aoFechar={fechar} mudou={recarregar} />;

  const nova = <button type="button" className="botao principal" onClick={() => setPagina("nova")}>Nova campanha</button>;
  if (!dados || !campanha) {
    return (
      <section className="tela" aria-labelledby="titulo-campanhas">
        <header className="barra topo"><h1 id="titulo-campanhas" className="crescer">Campanhas</h1>{nova}</header>
        {erro && <Falha erro={erro} tentar={recarregar} />}
        {dados && (
          <div className="vazio">
            <h2>Nenhuma campanha ainda</h2>
            <p>Escreva a primeira mensagem e os retornos. Depois escolha as empresas que vão receber. {saiSozinho(aparelho) ? AVISO_SOZINHO : "Você lê cada uma em Hoje antes de ela sair."}</p>
          </div>
        )}
      </section>
    );
  }
  return (
    <section className="tela" aria-labelledby="titulo-campanhas">
      {erro && <div style={{ paddingTop: 12 }}><Falha erro={erro} tentar={recarregar} /></div>}
      <div className={naLista ? "duas na-lista" : "duas"}>
        <section className="lista" aria-label="Lista de campanhas" onKeyDown={andarNaLista}>
          <div className="lista-topo com-borda">
            <h1 id="titulo-campanhas" className="crescer">Campanhas</h1>
            <button type="button" className="botao principal" aria-label="Nova campanha" title="Nova campanha" onClick={() => setPagina("nova")}>
              <span className="larga-so">Nova campanha</span><span className="so-estreito"><IconeMais /></span>
            </button>
          </div>
          <ul className="lisa rolar" style={{ paddingTop: 6 }}>
            {dados.map((c) => (
              <li key={c.id}>
                <button type="button" className="item" data-item aria-label={c.nome} aria-current={c === campanha || undefined} onClick={() => { setAberta(c.id); setNaLista(false); }}>
                  <span className="forte cortar">{c.nome}</span>
                  <span className="forte numero">{c.abordadas > 0 && `${Math.round((100 * c.responderam) / c.abordadas)}%`}</span>
                  <small className="cortar">{situacao(c)}, {plural(c.abordadas, "abordada", "abordadas")}</small>
                  <small>{c.abordadas > 0 && "responderam"}</small>
                </button>
              </li>
            ))}
          </ul>
        </section>
        <Detalhe key={campanha.id} campanha={campanha} parte={parte} mudarParte={setParte} aparelho={aparelho} verMensagens={verMensagens} abrir={abrir} {...doPainel} mudou={recarregar} ir={setPagina} voltar={() => setNaLista(true)} />
      </div>
    </section>
  );
}

const MOSTRAR = [
  { id: "todas", nome: "Todas", vale: () => true },
  { id: "responderam", nome: "Responderam", vale: (e: NaCampanha) => e.respondeu },
  { id: "fila", nome: "Na fila", vale: (e: NaCampanha) => e.estado === "rascunho" || e.estado === "aberto" },
  { id: "paradas", nome: "Paradas", vale: (e: NaCampanha) => !e.respondeu && (e.estado === "cancelado" || e.estado === "pulado") },
] as const;

function Detalhe({ campanha: c, parte, mudarParte, aparelho, verMensagens, abrir, versao, aberta, aoLado, listar, mudou, ir, voltar }: DoPainel & {
  campanha: Campanha;
  parte: Parte;
  mudarParte: (parte: Parte) => void;
  aparelho: Aparelho | null;
  verMensagens: () => void;
  abrir: Abrir;
  mudou: () => Promise<void>;
  ir: (pagina: "editar" | "adicionar") => void;
  voltar: () => void;
}) {
  const empresas = useDados("campanha.empresas", { id: c.id });
  const [apagando, setApagando] = useState(false);
  const [vendo, setVendo] = useState<Lugar | null>(null);
  const [texto, setTexto] = useState("");
  const [mostrar, setMostrar] = useState<(typeof MOSTRAR)[number]["id"]>("todas");
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const { recarregar } = empresas;
  const fechada = aberta === null;
  const tudo = async () => { await Promise.all([mudou(), recarregar()]); };
  useEffect(() => {
    void recarregar();
  }, [versao, fechada, recarregar]);
  const devolver = (e: NaCampanha) => void tentar(() => pedir("fila.desfazer", { id: e.id })).then(tudo);
  const tirar = async (e: NaCampanha) => {
    if (await tentar(() => pedir("fila.pular", { id: e.id }))) avisar({ texto: `${e.empresa} saiu da campanha.`, desfazer: () => devolver(e) });
    await tudo();
  };

  const vale = MOSTRAR.find((m) => m.id === mostrar)!.vale;
  const procura = simples(texto.trim());
  const lista = empresas.dados?.filter((e) => vale(e) && simples(e.empresa).includes(procura));
  const lugares = empresas.dados && porLugar(empresas.dados, c.passos.length);
  const naTela = parte === "empresas" ? lista : vendo !== null ? lugares?.get(vendo) : undefined;
  useVizinhas(listar, naTela?.map((e) => e.empresaId) ?? []);

  return (
    <section className="trabalho" aria-label={c.nome}>
      <div className="voltar-lista"><button type="button" className="botao leve encostado" onClick={voltar}><IconeVoltar />Voltar para a lista</button></div>
      <header className="trabalho-topo sem-linha">
        <div>
          <h2>{c.nome}</h2>
          <p className="fraco">{[situacao(c), c.oferta].filter(Boolean).join(". ")}</p>
        </div>
        <button type="button" className="botao" onClick={() => void tentar(() => pedir("campanha.pausar", { id: c.id, pausada: !c.pausada })).then(tudo)}>
          {c.pausada ? "Retomar" : "Pausar"}
        </button>
        <button type="button" className="botao" onClick={() => ir("editar")}>Editar</button>
        <Menu rotulo="Mais ações" opcoes={[{ nome: "Apagar campanha", acao: () => setApagando(true), tipo: "ruim" }]}><IconePontos /></Menu>
      </header>
      <Abas rotulo="Partes da campanha" valor={parte} mudar={mudarParte} opcoes={[
        { id: "empresas", nome: "Empresas", conta: c.empresas },
        { id: "caminho", nome: "Caminho" },
      ]} />
      {parte === "empresas" && (
        <div className="rolar">
          <div className="barra">
            <input type="search" className="campo" style={{ maxWidth: 260, minWidth: 150, flex: 1 }} aria-label="Procurar" placeholder="Procurar pelo nome" value={texto} onChange={(e) => setTexto(e.target.value)} />
            <select className="campo" aria-label="Mostrar" value={mostrar} onChange={(e) => setMostrar(e.target.value as typeof mostrar)}>
              {MOSTRAR.map((m) => <option key={m.id} value={m.id}>{m.nome}</option>)}
            </select>
            <span className="crescer" />
            <button type="button" className="botao principal" onClick={() => ir("adicionar")}>Adicionar empresas</button>
          </div>
          {empresas.erro && <Falha erro={empresas.erro} tentar={recarregar} />}
          {lista?.length === 0 && (
            <div className="vazio"><p>{c.empresas === 0 ? "Nenhuma empresa ainda. Adicione as que vão receber as mensagens." : "Nenhuma empresa com esse filtro."}</p></div>
          )}
          {lista && lista.length > 0 && (
            <table className="tabela">
              <thead><tr><th scope="col" style={{ width: "40%" }}>Empresa</th><th scope="col">Andamento</th><th scope="col" style={{ width: 110 }}>Dia</th><th scope="col" style={{ width: 104 }}><span className="so-leitor">Ação</span></th></tr></thead>
              <tbody onKeyDown={(e) => andarNaLista(e, aoLado && aberta !== null)}>
                {lista.map((e) => (
                  <tr key={e.id} className={e.empresaId === aberta ? "aqui" : undefined}>
                    <th scope="row">
                      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                        <button type="button" className="nome cortar" data-item aria-current={e.empresaId === aberta || undefined} onClick={() => abrir(e.empresaId)}>{e.empresa}</button>
                        {e.respondeu && <span className="selo certo">Respondeu</span>}
                      </div>
                    </th>
                    <td className="cortar fraco">{andamento(e)}</td>
                    <td><div className="cortar inicial" title={vaiSair(e) ? dia(e.dia) : undefined}>{diaDe(e, c.pausada)}</div></td>
                    <td className="ao-passar">
                      {vaiSair(e) && <button type="button" className="link" aria-label={`Tirar ${e.empresa} da campanha`} onClick={() => void tirar(e)}>Tirar</button>}
                      {e.estado === "pulado" && <button type="button" className="link" aria-label={`Pôr ${e.empresa} de volta na campanha`} onClick={() => devolver(e)}>Pôr de volta</button>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}
      {parte === "caminho" && (
        <div className="rolar">
          {empresas.erro && <Falha erro={empresas.erro} tentar={recarregar} />}
          {aparelho?.travado && aparelho.conexao !== "desligado" && (
            <div className="trajeto-parado">
              <Atencao acoes={<button type="button" className="link" onClick={verMensagens}>Ver em Hoje</button>}>
                <b className="forte">O envio automático parou.</b> Motivo: {aparelho.travado}. As mensagens continuam na fila.
              </Atencao>
            </div>
          )}
          <Caminho passos={c.passos} lugares={lugares} vendo={vendo} ver={setVendo} aberta={aberta} abrir={abrir} verMensagens={verMensagens} />
        </div>
      )}
      {apagando && (
        <Formulario titulo={`Apagar ${c.nome}?`} botao="Apagar campanha" perigo aoFechar={() => setApagando(false)}
          enviar={async () => { await pedir("campanha.apagar", { id: c.id }); await mudou(); }}>
          <p>As mensagens que ainda não foram enviadas saem da fila. As empresas e o histórico delas continuam.</p>
        </Formulario>
      )}
    </section>
  );
}

const simples = (t: string) => t.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

type Lugar = number | `parou-${number}` | "responderam" | "fim" | "pararam";

/** Onde cada empresa está. Cada uma aparece em um lugar só, e a soma dá o total da campanha. */
function porLugar(empresas: NaCampanha[], passos: number): Map<Lugar, NaCampanha[]> {
  const lugar = (e: NaCampanha): Lugar => {
    const respondeu = e.respondeu || e.motivo === "respondeu";
    // Um rascunho ainda vai sair, mesmo que a empresa já tenha respondido antes.
    const passo = Math.min(e.passo, passos);
    if (e.estado === "rascunho" || (e.estado === "aberto" && !respondeu)) return e.pendencia ? `parou-${passo}` : passo;
    if (respondeu) return "responderam";
    if (e.pendencia) return `parou-${passo}`;
    return e.estado === "enviado" ? "fim" : "pararam";
  };
  const mapa = new Map<Lugar, NaCampanha[]>();
  for (const e of empresas) {
    const onde = lugar(e);
    const juntas = mapa.get(onde);
    if (juntas) juntas.push(e);
    else mapa.set(onde, [e]);
  }
  return mapa;
}

/** A campanha de cima para baixo: o que sai, quanto espera, quem está em cada passo e o que acontece se a empresa responder. */
function Caminho({ passos, lugares, vendo, ver, aberta, abrir, verMensagens }: {
  passos: Passo[];
  /** Vazio enquanto as empresas não chegam. */
  lugares: Map<Lugar, NaCampanha[]> | null;
  /** O lugar com a lista de empresas à mostra. */
  vendo: Lugar | null;
  ver: (l: Lugar | null) => void;
  aberta: number | null;
  abrir: Abrir;
  verMensagens: () => void;
}) {
  const parte = (lugar: Lugar, titulo: string, icone: ReactNode, resto: ReactNode, palavra = "", parou?: Lugar) => {
    const quais = lugares?.get(lugar) ?? [];
    const quantas = `${plural(quais.length, "empresa", "empresas")}${palavra}`;
    const mostrando = vendo === lugar && quais.length > 0;
    const paradas = (parou && lugares?.get(parou)) || [];
    const nasParadas = vendo === parou && paradas.length > 0;
    const pedem = paradas.length === 1 ? "precisa de você" : "precisam de você";
    return (
      <>
        <span className="trajeto-ponto" aria-hidden="true">{icone}</span>
        <div>
          <div className="trajeto-topo">
            <h3>{titulo}</h3>
            <div className="trajeto-quantas">
              {parou && paradas.length > 0 && (
                <button type="button" className="link tarde" aria-expanded={nasParadas} aria-label={`${titulo}: ${plural(paradas.length, "empresa", "empresas")} ${pedem}`} onClick={() => ver(nasParadas ? null : parou)}>
                  <IconeAviso t={14} />{paradas.length} {pedem}
                </button>
              )}
              {lugares && (quais.length > 0
                ? <button type="button" className="link" aria-expanded={mostrando} aria-label={`${titulo}: ${quantas}`} onClick={() => ver(mostrando ? null : lugar)}>{quantas}</button>
                : paradas.length === 0 && <span className="fraco">Nenhuma empresa</span>)}
            </div>
          </div>
          {nasParadas && <Quais empresas={paradas} aberta={aberta} abrir={abrir} verMensagens={verMensagens} />}
          {mostrando && <Quais empresas={quais} aberta={aberta} abrir={abrir} />}
          {resto}
        </div>
      </>
    );
  };
  return (
    <div className="trajeto">
      <ol>
        {passos.map((p, i) => {
          const proximo = passos[i + 1];
          return (
            <li key={i}>
              {parte(i + 1, i === 0 ? "Primeira mensagem" : `Retorno ${i}`, <IconeSaiu />, (
                <>
                  <p className="mensagem-pronta">{p.texto.split(/(\{[^{}]*\})/).map((t, n) => (n % 2 ? <span key={n} className="variavel">{t}</span> : t))}</p>
                  <p className="trajeto-espera"><IconeRelogio t={14} />{proximo ? `Sem resposta em ${plural(proximo.dias, "dia", "dias")}, vem o Retorno ${i + 1}` : "Sem resposta, a campanha termina"}</p>
                  {i === 0 && proximo && <p className="trajeto-regra">Se cair em fim de semana ou feriado nacional, fica para o próximo dia útil.</p>}
                </>
              ), " esperando a vez", `parou-${i + 1}`)}
            </li>
          );
        })}
        <li className="fim">
          {parte("fim", "Fim, sem resposta", <IconeApagar t={14} />, <p className="fraco">Receberam a última mensagem e ainda não responderam.</p>)}
        </li>
      </ol>
      <div className="trajeto-desvio">
        {parte("responderam", "Se responder, em qualquer passo", <IconeCerto t={14} />, <p className="fraco">Os retornos param, e o negócio passa para Conversando, se essa etapa existir no funil.</p>)}
      </div>
      {(lugares?.get("pararam")?.length ?? 0) > 0 && (
        <div className="trajeto-desvio parou">
          {parte("pararam", "Pararam antes do fim", <IconeMenos />, <p className="fraco">Você tirou da campanha, a empresa pediu para parar ou aconteceu outra coisa. O motivo aparece na lista.</p>)}
        </div>
      )}
    </div>
  );
}

const DE_UMA_VEZ = 20;

/** Com `verMensagens`, cada uma diz por que parou e o que fazer. */
function Quais({ empresas, aberta, abrir, verMensagens }: { empresas: NaCampanha[]; aberta: number | null; abrir: Abrir; verMensagens?: () => void }) {
  const [todas, setTodas] = useState(false);
  const lista = todas ? empresas : empresas.slice(0, DE_UMA_VEZ);
  return (
    <ul className="trajeto-quais" onKeyDown={andarNaLista}>
      {lista.map((e) => (
        <li key={e.id} className={e.empresaId === aberta ? "aqui" : undefined}>
          <button type="button" className="nome forte cortar" data-item aria-current={e.empresaId === aberta || undefined} onClick={() => abrir(e.empresaId)}>{e.empresa}</button>
          {verMensagens ? (
            <>
              {e.pendencia === "confirmar"
                ? <button type="button" className="link" aria-label={`Conferir ${e.empresa} em Hoje`} onClick={verMensagens}>Conferir em Hoje</button>
                : <button type="button" className="link" aria-label={`Pôr outro número em ${e.empresa}`} onClick={() => abrir(e.empresaId)}>Pôr outro número</button>}
              <small className="fraco">{e.pendencia === "confirmar" ? "Falta confirmar se a mensagem saiu." : "Nenhum número com WhatsApp para tentar."}</small>
            </>
          ) : <span className="fraco">{[andamento(e), diaDe(e)].filter(Boolean).join(", ")}</span>}
        </li>
      ))}
      {lista.length < empresas.length && <li><button type="button" className="link" onClick={() => setTodas(true)}>Mostrar as {empresas.length}</button></li>}
    </ul>
  );
}

function andamento(e: NaCampanha): string {
  const retorno = e.passo > 1;
  const qual = retorno ? `Retorno ${e.passo - 1}` : "Primeira mensagem";
  switch (e.estado) {
    case "rascunho": return qual;
    case "aberto": return e.pendencia ? `${qual} ${retorno ? "aberto" : "aberta"}, falta confirmar` : `${qual}, enviando`;
    case "enviado": return `${qual} ${retorno ? "enviado" : "enviada"}`;
    case "pulado": return "Tirada da campanha";
    case "cancelado": return e.respondeu && e.motivo === "respondeu" ? "Parou depois da resposta" : `Parou: ${e.motivo}`;
  }
}

const vaiSair = (e: NaCampanha) => e.estado === "rascunho";

function diaDe(e: NaCampanha, pausada = false): string {
  if (e.estado === "enviado") return e.enviadoEm ? dia(diaLocal(new Date(e.enviadoEm))) : "";
  if (vaiSair(e)) return pausada ? "pausada" : daquiQuanto(e.dia);
  return e.estado === "aberto" ? dia(e.dia) : "";
}

// ---------------------------------------------------------------- escrever a campanha

const VARIAVEIS = [
  { nome: "{empresa}", dica: "Nome da empresa" },
  { nome: "{pessoa}", dica: "Primeiro nome de quem atende" },
  { nome: "{cidade}", dica: "Cidade" },
  { nome: "{atividade}", dica: "Ramo da empresa" },
  { nome: "{negocio}", dica: "O nome do seu negócio, em Meu negócio" },
];

const COMECO: Passo[] = [
  { dias: 0, texto: "Olá, tudo bem? Falo com {empresa}?\n\nEscrevo em nome de {negocio}. Atendo empresas de {cidade} e queria mostrar como posso ajudar vocês. Posso explicar por aqui?" },
  { dias: 2, texto: "Oi! Se fizer sentido para vocês, mando mais detalhes e respondo as dúvidas por aqui mesmo, sem compromisso." },
  { dias: 3, texto: "Esta é minha última mensagem, para não incomodar. Se precisarem depois, é só me chamar por aqui." },
];
const MAXIMO_PASSOS = 6;

/** Dados inventados, só para a pessoa ver a mensagem pronta. */
const EXEMPLO: Record<string, string> = { "{empresa}": "Clínica Exemplo", "{pessoa}": "Ana", "{cidade}": "Goiânia", "{atividade}": "clínica odontológica" };

function Editor({ campanha, negocio, pronto, aoFechar }: { campanha?: Campanha; negocio: string; pronto: (id: number) => Promise<void>; aoFechar: () => void }) {
  const [nome, setNome] = useState(campanha?.nome ?? "");
  const [oferta, setOferta] = useState(campanha?.oferta ?? "");
  const proxima = useRef(0);
  const [passos, setPassos] = useState(() => (campanha?.passos ?? COMECO).map((p) => ({ chave: proxima.current++, dias: String(p.dias), texto: p.texto })));
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const mudar = (chave: number, novo: Partial<{ dias: string; texto: string }>) => setPassos((ps) => ps.map((p) => (p.chave === chave ? { ...p, ...novo } : p)));

  const agora = JSON.stringify([nome, oferta, passos]);
  const [comeco] = useState(agora);
  useNaoSalvo(agora !== comeco);

  // As variáveis entram onde o cursor estava.
  const formulario = useRef<HTMLFormElement>(null);
  const ultimo = useRef<HTMLTextAreaElement | null>(null);
  const inserir = (variavel: string) => {
    const caixa = ultimo.current?.isConnected ? ultimo.current : formulario.current!.querySelector("textarea")!;
    caixa.focus();
    caixa.setRangeText(variavel, caixa.selectionStart, caixa.selectionEnd, "end");
    caixa.dispatchEvent(new Event("input", { bubbles: true }));
  };

  const enviar = async (e: FormEvent) => {
    e.preventDefault();
    if (ocupado) return;
    setErro(null);
    setOcupado(true);
    try {
      const lista = passos.map((p, i) => {
        if (!/^\d{1,3}$/.test(p.dias)) throw new Error("Escreva em quantos dias cada retorno acontece.");
        if (!p.texto.trim()) throw new Error(i === 0 ? "Escreva a primeira mensagem." : `Escreva o retorno ${i}, ou retire-o.`);
        return { dias: Number(p.dias), texto: p.texto };
      });
      await pronto(await pedir("campanha.salvar", { id: campanha?.id ?? null, campanha: { nome, oferta, passos: lista } }));
      aoFechar();
    } catch (falha) {
      // O app conta as mensagens, e a tela conta os retornos: o nome tem de ser o do campo.
      setErro(mensagemDe(falha).replace(/\ba (\d+)ª mensagem/i, (_, n) => (n === "1" ? "A primeira mensagem" : `O retorno ${Number(n) - 1}`)));
      setOcupado(false);
    }
  };
  const comoFica = (texto: string) => texto.replace(/\{[^{}]*\}/g, (v) => (v === "{negocio}" ? negocio || v : EXEMPLO[v] ?? v));

  return (
    <section className="tela" aria-labelledby="titulo-editor">
      <header className="barra topo linha-embaixo">
        <h1 id="titulo-editor">{campanha ? "Editar campanha" : "Nova campanha"}</h1>
        {campanha && <span className="fraco cortar">{campanha.nome}</span>}
      </header>
      <form ref={formulario} className="com-lado" id="campanha" noValidate onSubmit={(e) => void enviar(e)}
        onFocus={(e) => { if (e.target instanceof HTMLTextAreaElement) ultimo.current = e.target; }}>
        <div>
          <div className="editor">
            <div className="lado-a-lado">
              <Campo rotulo="Nome" valor={nome} mudar={setNome} dica="Ex.: Clínicas de Goiânia" foco />
              <Campo rotulo="O que você oferece (opcional)" valor={oferta} mudar={setOferta} dica="Ex.: Limpeza semanal, com visita de avaliação grátis" />
            </div>
            {passos.map((p, i) => (
              <Fragment key={p.chave}>
                <div className="campo-bloco">
                  <div className="passo-topo">
                    <label htmlFor={`passo-${p.chave}`}>{i === 0 ? "Primeira mensagem" : `Retorno ${i}`}</label>
                    {i > 0 && (
                      <>
                        <input className="campo" inputMode="numeric" aria-label={`Dias até o retorno ${i}`} value={p.dias} maxLength={2} onChange={(e) => mudar(p.chave, { dias: e.target.value })} />
                        <span className="fraco crescer">dias depois, se não responder</span>
                        <button type="button" className="botao leve" aria-label={`Retirar retorno ${i}`} onClick={() => setPassos(passos.filter((x) => x !== p))}>Retirar</button>
                      </>
                    )}
                  </div>
                  <textarea id={`passo-${p.chave}`} className={i === 0 ? "campo inteira" : "campo"} rows={i === 0 ? 5 : 2} maxLength={1000} value={p.texto} onChange={(e) => mudar(p.chave, { texto: e.target.value })} />
                </div>
                {i === 0 && (
                  <div className="inserir" role="group" aria-label="Inserir dados da empresa">
                    <span className="fraco">Inserir:</span>
                    {VARIAVEIS.map((v) => <button key={v.nome} type="button" className="botao pequeno" title={v.dica} onClick={() => inserir(v.nome)}>{v.nome}</button>)}
                  </div>
                )}
              </Fragment>
            ))}
            {passos.length < MAXIMO_PASSOS && (
              <div><button type="button" className="botao" onClick={() => setPassos([...passos, { chave: proxima.current++, dias: "3", texto: "" }])}>Adicionar retorno</button></div>
            )}
          </div>
        </div>
        <aside className="resumo fundo" aria-label="Como fica">
          <div>
            <h2>Como fica</h2>
            <p className="fraco">Exemplo com dados inventados. O que o app não souber, você completa antes de enviar.</p>
            {!negocio && passos.some((p) => p.texto.includes("{negocio}")) && <p className="tarde">Falta o nome do seu negócio, em Meu negócio. Sem ele, {"{negocio}"} aparece assim na mensagem.</p>}
          </div>
          {passos.map((p, i) => (
            <div key={p.chave}>
              <p className="fraco miudo" style={{ marginBottom: 4 }}>{i === 0 ? "Primeiro dia" : `${i === 1 ? "A partir de" : "Mais"} ${p.dias === "1" ? "1 dia" : `${p.dias || "?"} dias`}, sem resposta`}</p>
              <p className="fala">{comoFica(p.texto) || "…"}</p>
            </div>
          ))}
        </aside>
      </form>
      {erro && <div className="na-tela" style={{ marginTop: 12 }}><Erro>{erro}</Erro></div>}
      <footer className="pe">
        <span className="fraco crescer">{campanha ? "Vale para as mensagens que você ainda não abriu nem ajustou." : "Nada é enviado agora."}</span>
        <button type="button" className="botao leve" disabled={ocupado} onClick={aoFechar}>Cancelar</button>
        <button type="submit" form="campanha" className="botao principal" disabled={ocupado}>Salvar</button>
      </footer>
    </section>
  );
}

// ---------------------------------------------------------------- escolher as empresas

const PAGINA = 100;

function Adicionar({ campanha, achar, verMensagens, mudou, aoFechar }: { campanha: Campanha; achar: () => void; verMensagens: () => void; mudou: () => Promise<void>; aoFechar: () => void }) {
  const [texto, setTexto] = useState("");
  const [cidade, setCidade] = useState("");
  const [filtro, setFiltro] = useState<"novas" | "todas">("novas");
  const [semSite, setSemSite] = useState(false);
  const [limite, setLimite] = useState(PAGINA);
  const [marcadas, setMarcadas] = useState<ReadonlySet<number>>(new Set());
  const [falha, setFalha] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const avisar = useContext(Avisar);
  const { dados, erro, recarregar } = useDados("campanha.candidatas", {
    id: campanha.id, texto: useDeferredValue(texto), cidade: cidade || null, filtro, semSite, limite,
  });
  const itens = dados?.itens ?? [];
  const depois = useDepoisDeAdicionar();
  const [importando, setImportando] = useState(false);
  const semFiltro = !texto.trim() && !cidade && !semSite && filtro === "novas";
  // Vale tudo o que foi marcado, mesmo o que o filtro de agora esconde.
  const ids = [...marcadas];
  const daqui = itens.filter((e) => marcadas.has(e.id)).length;
  // Telefone que se repete pode ser do contador: fica para a pessoa decidir. Sem nota, não há como dizer que é das melhores.
  const boas = itens.filter((e) => e.outras === 0 && e.nota !== null).slice(0, MELHORES).map((e) => e.id);
  const marcar = (id: number) => {
    const novas = new Set(marcadas);
    if (!novas.delete(id)) novas.add(id);
    setMarcadas(novas);
  };

  const adicionar = async () => {
    if (ids.length === 0) return setFalha("Marque as empresas que vão receber as mensagens.");
    setOcupado(true);
    setFalha(null);
    try {
      const n = await pedir("campanha.adicionar", { id: campanha.id, empresas: ids });
      await mudou();
      avisar({ texto: `${plural(n, "empresa entrou", "empresas entraram")} na campanha.`, desfazer: n > 0 ? verMensagens : undefined, nomeDesfazer: "Ver mensagens" });
      aoFechar();
    } catch (e) {
      setFalha(mensagemDe(e));
      setOcupado(false);
    }
  };

  return (
    <section className="tela" aria-labelledby="titulo-adicionar">
      <header className="barra topo">
        <h1 id="titulo-adicionar">Adicionar empresas</h1>
        <span className="fraco cortar">em {campanha.nome}</span>
      </header>
      <div className="barra" style={{ flexWrap: "wrap" }}>
        <input type="search" className="campo" style={{ flex: 1, minWidth: 160 }} aria-label="Procurar" placeholder="Procurar pelo nome" value={texto} autoFocus onChange={(e) => setTexto(e.target.value)} />
        <select className="campo" aria-label="Quais" value={filtro} onChange={(e) => setFiltro(e.target.value as typeof filtro)}>
          <option value="novas">Ainda não abordadas</option>
          <option value="todas">Todas</option>
        </select>
        <select className="campo" aria-label="Cidade" value={cidade} onChange={(e) => setCidade(e.target.value)}>
          <option value="">Todas as cidades</option>
          {dados?.cidades.map((c) => <option key={c}>{c}</option>)}
        </select>
        <label className="marcar"><input type="checkbox" checked={semSite} onChange={(e) => setSemSite(e.target.checked)} /> Sem site no cadastro</label>
      </div>
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {dados && (
        <div className="barra marcadas">
          <MarcarTodas rotulo={itens.length < dados.total ? `Marcar as ${itens.length} mostradas` : "Marcar todas"} quantas={daqui} total={itens.length}
            mudar={() => setMarcadas(daqui === itens.length ? new Set(ids.filter((id) => !itens.some((e) => e.id === id))) : new Set([...ids, ...itens.map((e) => e.id)]))} />
          <span className="crescer cortar" aria-live="polite">
            <b className="forte">{ids.length > 0 ? plural(ids.length, "marcada", "marcadas") : "Nenhuma marcada"}{ids.length > daqui && `, ${ids.length - daqui} fora deste filtro`}</b>{" "}
            <span className="fraco">
              de {dados.total.toLocaleString("pt-BR")} com telefone.
              {dados.semContato > 0 && (dados.semContato === 1 ? " Outra não tem telefone para o WhatsApp." : ` Outras ${dados.semContato} não têm telefone para o WhatsApp.`)}
            </span>
          </span>
          {boas.length > 0 && (
            <button type="button" className="botao" onClick={() => setMarcadas(new Set(boas))}>{boas.length < MELHORES ? "Marcar as melhores" : `Marcar as ${MELHORES} melhores`}</button>
          )}
        </div>
      )}
      {dados && itens.length === 0 && (
        <div className="vazio">
          <p>{semFiltro ? "Nenhuma empresa com telefone para pôr nesta campanha." : "Nenhuma empresa com esse filtro."}</p>
          <div className="botoes">
            <button type="button" className="botao" onClick={achar}>Achar empresas</button>
            <button type="button" className="botao" onClick={() => setImportando(true)}>Importar planilha</button>
          </div>
        </div>
      )}
      {importando && <Importar mudou={recarregar} aoFechar={() => setImportando(false)} />}
      {itens.length > 0 && (
        <div className="rolar">
          <table className="tabela">
            <thead>
              <tr>
                <th scope="col" style={{ width: 48 }}><span className="so-leitor">Marcar</span></th>
                <th scope="col" className="numero ordem" style={{ width: 60 }}>Nota ↓</th>
                <th scope="col" style={{ width: "28%" }}>Empresa</th>
                <th scope="col">Motivos</th>
                <th scope="col" style={{ width: 132 }}>Telefone</th>
              </tr>
            </thead>
            <tbody onKeyDown={(e) => andarNaLista(e, false)}>
              {itens.map((e) => {
                const motivos = e.motivos.filter((m) => (m.pontos ?? 0) > 0).map((m) => m.texto).join(". ") || [e.atividade, e.cidade].filter(Boolean).join(", ");
                const repetido = `Telefone igual ao de ${plural(e.outras, "outra empresa", "outras empresas")}. Pode ser do contador.`;
                return (
                  <tr key={e.id} onClick={(ev) => (ev.target as HTMLElement).tagName !== "INPUT" && marcar(e.id)}>
                    <td><input type="checkbox" data-item aria-label={`Marcar ${e.nome}`} checked={marcadas.has(e.id)} onChange={() => marcar(e.id)} /></td>
                    <td className="numero nota">{e.nota}</td>
                    <th scope="row" className="cortar">{e.nome}</th>
                    <td className={e.outras > 0 ? "cortar tarde" : "cortar fraco"} title={e.outras > 0 ? repetido : motivos}>{e.outras > 0 ? repetido : motivos}</td>
                    <td className="cortar">{telefone(e.telefone)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {itens.length < dados!.total && limite < 500 && (
            <div className="mais"><button type="button" className="botao" onClick={() => setLimite(limite + PAGINA)}>Mostrar mais</button></div>
          )}
          {itens.length < dados!.total && limite >= 500 && <p className="mais">Mostrando as primeiras 500, por nota. Use a busca e os filtros para achar as outras.</p>}
        </div>
      )}
      {falha && <div className="na-tela" style={{ marginTop: 12 }}><Erro>{falha}</Erro></div>}
      <footer className="pe">
        <span className="fraco crescer">{depois}</span>
        <button type="button" className="botao leve" disabled={ocupado} onClick={aoFechar}>Cancelar</button>
        <button type="button" className="botao principal" disabled={ocupado} onClick={() => void adicionar()}>{ids.length > 0 ? `Adicionar ${plural(ids.length, "empresa", "empresas")}` : "Adicionar"}</button>
      </footer>
    </section>
  );
}
