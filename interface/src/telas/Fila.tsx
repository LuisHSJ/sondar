import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Atencao, Formulario, Tecla } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { plural, telefone } from "../formato";
import { IconeFora } from "../Icones";
import { pedir, type Aparelho, type Estado, type FilaDoDia, type Linha, type Mensagem } from "../ponte";
import { EstadoDoEnvio, podeEnviar, saiSozinho } from "./Aparelho";
import { useEscrita, useIa } from "./Ia";
import { HistoricoDe } from "./Resposta";

/** O que a lista e a mensagem aberta têm em comum. */
export function useFila(estado: Estado, mudar: (estado: Estado) => void, dados: FilaDoDia, aparelho: Aparelho, mudou: () => Promise<void>) {
  const { comIa, janela } = useIa(estado, mudar);
  const escrita = useEscrita(mudou);
  // Depois de registrar uma, o foco vai para o botão da próxima.
  const focar = useRef(false);
  const retornos = dados.itens.filter((m) => m.passo > 1);
  const primeiras = dados.itens.filter((m) => m.passo === 1);
  // Fica aqui, e não na mensagem: quem sai e volta durante um envio não pode enviar de novo.
  const [ocupadas, setOcupadas] = useState<ReadonlySet<number>>(new Set());
  const ocupar = (id: number, sim: boolean) => setOcupadas((antes) => new Set([...antes].filter((x) => x !== id).concat(sim ? id : [])));
  return { dados, aparelho, mudou, comIa, janela, escrita, focar, retornos, primeiras, ocupadas, ocupar };
}
type FilaAberta = ReturnType<typeof useFila>;

const chave = (m: Mensagem) => `m${m.id}`;

/** A que falta confirmar vem antes: o app não sabe se ela saiu. Depois, a que ainda espera a pessoa. */
export function mensagemAtual({ retornos, primeiras }: Pick<FilaAberta, "retornos" | "primeiras">, escolhida: string | null): Mensagem | undefined {
  const todas = [...retornos, ...primeiras];
  return todas.find((m) => chave(m) === escolhida) ?? todas.find((m) => m.aberto && m.saida !== "enviando") ?? todas.find((m) => !m.aberto && !m.aprovada) ?? todas[0];
}

export const passo = (m: Pick<Mensagem, "passo" | "passos">) => (m.passo === 1 ? "Primeira mensagem" : `Retorno ${m.passo - 1} de ${m.passos - 1}`);

export function ListaDaFila({ fila, dados, escolhida, escolher }: {
  fila: FilaAberta;
  dados: FilaDoDia;
  escolhida: string | null;
  escolher: (chave: string) => void;
}) {
  const { escrita, comIa, retornos, primeiras, aparelho } = fila;
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const atual = mensagemAtual(fila, escolhida);
  // Só as que ainda têm o texto da campanha: o que a pessoa mexeu fica como está.
  const porEscrever = dados.itens.filter((i) => i.origem === "campanha" && !i.aberto);
  const porAprovar = podeEnviar(aparelho) && aparelho.ajustes.aprovar ? dados.itens.filter((m) => !m.aberto && !m.aprovada && !m.impedimento) : [];
  const aprovar = (ids: number[], sim: boolean) => tentar(async () => {
    const quantas = await pedir("fila.aprovar", { ids, aprovar: sim });
    if (sim) avisar({ texto: `${plural(quantas, "mensagem aprovada", "mensagens aprovadas")}.`, desfazer: () => void aprovar(ids, false) });
  }).then(fila.mudou);
  const [conferindo, setConferindo] = useState(false);
  const alemDoLimite = dados.prontas - dados.itens.length;
  const detalhe = (m: Mensagem) => {
    if (m.saida === "enviando") return "Enviando…";
    if (m.saida === "duvida") return "Confira se esta saiu";
    if (m.aberto) return "Aberta, falta confirmar";
    if (escrita.ids.has(m.id)) return "Escrevendo…";
    if (escrita.lote && m.origem === "campanha") return "Falta escrever";
    if (podeEnviar(aparelho) && m.impedimento && !m.aprovada) return m.impedimento.texto;
    if (saiSozinho(aparelho) && m.origem === "ia" && !m.aprovada) return "Escrita pela IA: leia e aprove";
    const onde = m.passo > 1 ? passo(m) : m.campanha;
    return m.aprovada ? `Aprovada · ${onde}` : onde;
  };
  const grupo = (titulo: string, itens: Mensagem[]) => itens.length > 0 && (
    <>
      <h2 className="titulo-grupo">{titulo}</h2>
      <ul className="lisa">
        {itens.map((m) => (
          <li key={m.id}>
            <button type="button" className="item" data-item aria-current={m === atual || undefined} onClick={() => escolher(chave(m))}>
              <span className="forte cortar">{m.empresa}</span>
              {m.nota !== null ? <span className="fraco" aria-label={`Nota ${m.nota}`}>{m.nota}</span> : <span />}
              <small className="cortar">{detalhe(m)}</small>
            </button>
          </li>
        ))}
      </ul>
    </>
  );
  return (
    <>
      <div className="lista-estado">
        <span>{dados.enviadas} de {dados.limite} enviadas hoje</span>
        <span className="andamento" aria-hidden="true"><i style={{ width: `${Math.min(100, (100 * dados.enviadas) / dados.limite)}%` }} /></span>
        <EstadoDoEnvio aparelho={aparelho} mudou={fila.mudou} />
        {podeEnviar(aparelho) && aparelho.ligado && !aparelho.ajustes.aprovar && dados.itens.length > 0 && (
          <Atencao>O envio automático está ligado sem aprovação. Estas mensagens podem sair sozinhas, no horário escolhido.</Atencao>
        )}
        {porAprovar.length > 1 && !escrita.lote && (
          <button type="button" className="botao" onClick={() => setConferindo(true)}>Aprovar as {porAprovar.length}</button>
        )}
        {escrita.lote ? (
          <div className="junto" role="status">
            <span>Escrevendo: {escrita.lote.feitas} de {escrita.lote.total} prontas</span>
            <button type="button" className="botao" onClick={escrita.parar}>Parar</button>
          </div>
        ) : porEscrever.length > 1 && (
          <button type="button" className="botao" disabled={escrita.ids.size > 0} onClick={() => comIa(() => void escrita.todas(porEscrever))}>
            Escrever as {porEscrever.length} com IA
          </button>
        )}
      </div>
      <div className="rolar">
        {grupo("Retornos", retornos)}
        {grupo("Primeiras mensagens", primeiras)}
        {alemDoLimite > 0 && (
          <p className="lista-nota">
            {plural(alemDoLimite, "mensagem fica", "mensagens ficam")} para outro dia, por causa do limite. Dá para mudar em Configurações, Conversas.
          </p>
        )}
      </div>
      {conferindo && <AprovarVarias mensagens={porAprovar} aprovar={(ids) => aprovar(ids, true)} aoFechar={() => setConferindo(false)} />}
    </>
  );
}

/** Aprovar é dizer que leu: os textos aparecem inteiros antes do botão. */
function AprovarVarias({ mensagens, aprovar, aoFechar }: { mensagens: Mensagem[]; aprovar: (ids: number[]) => Promise<unknown>; aoFechar: () => void }) {
  // A lista não muda enquanto a pessoa lê: só é aprovado o que ela viu.
  const [lidas] = useState(mensagens);
  return (
    <Formulario titulo={`Aprovar ${plural(lidas.length, "mensagem", "mensagens")}`} botao={`Aprovar as ${lidas.length}`} larga aoFechar={aoFechar} enviar={() => aprovar(lidas.map((m) => m.id))}>
      <p>Leia cada uma. Depois de aprovadas, elas saem sozinhas quando o envio automático estiver ligado.</p>
      <ul className="lisa por-aprovar" tabIndex={0} aria-label="Mensagens para aprovar">
        {lidas.map((m) => (
          <li key={m.id}>
            <p><span className="forte">{m.empresa}</span>{m.telefone && <span className="fraco inteiro"> · {telefone(m.telefone)}</span>}</p>
            <p className="texto-lido">{m.texto}</p>
            {m.origem === "ia" && <small className="fraco">Escrita pela IA</small>}
          </li>
        ))}
      </ul>
    </Formulario>
  );
}

const PARTES = [
  { id: "quem", titulo: "Quem é", vazio: "Sem dados." },
  { id: "decide", titulo: "Quem decide", vazio: "Não sei." },
  { id: "presenca", titulo: "Na internet", vazio: "Nada encontrado." },
  { id: "ganchos", titulo: "Assunto para puxar", vazio: "Nada verificado nos últimos 60 dias." },
  { id: "riscos", titulo: "Cuidados", vazio: null },
] as const;

/** O que ler antes de abordar. */
function Resumo({ mensagem: m }: { mensagem: Mensagem }) {
  const { dados, erro } = useDados("empresa.resumo", { id: m.empresaId });
  const motivos = m.motivos.filter((x) => (x.pontos ?? 0) > 0);
  const linha = (l: Linha) => <li key={l.texto}>{l.texto} {l.fonte && <span className="fraco">({l.fonte})</span>}</li>;
  return (
    <aside className="resumo" aria-label="Resumo da empresa">
      {m.nota !== null && (
        <div>
          <p className="fraco">Prioridade</p>
          <p className="destaque">{m.nota}</p>
          <ul className="motivos com-pontos fraco">{motivos.map((x) => <li key={x.texto}>{x.texto}</li>)}</ul>
        </div>
      )}
      {erro && <p className="ruim">{erro}</p>}
      {dados && PARTES.filter((p) => p.vazio !== null || dados[p.id].length > 0).map((p) => (
        <div key={p.id}>
          <p className="fraco">{p.titulo}</p>
          {dados[p.id].length > 0 ? <ul>{dados[p.id].map(linha)}</ul> : <p>{p.vazio}</p>}
        </div>
      ))}
    </aside>
  );
}

const ORIGENS = {
  ia: "Escrita pela IA. Leia antes de enviar.",
  campanha: "Texto da campanha.",
  pessoa: "Texto ajustado por você.",
} as const;

interface Painel {
  fila: FilaAberta;
  estado: Estado;
  escolhida: string | null;
  soltar: (para?: string) => void;
  abrir: (empresa: number) => void;
  mudou: () => Promise<void>;
  voltar: ReactNode;
  vazio: ReactNode;
}

/** Uma mensagem de cada vez. Sem o WhatsApp conectado, o app abre a conversa com o texto pronto, e quem envia é a pessoa. */
export function PainelMensagem({ vazio, escolhida, ...resto }: Painel) {
  const atual = mensagemAtual(resto.fila, escolhida);
  // Resolvida uma, vem a de baixo, e não a do topo, que pode estar presa. A que falta confirmar continua vindo antes.
  const todas = [...resto.fila.retornos, ...resto.fila.primeiras];
  const falta = todas.some((m) => m !== atual && m.aberto && m.saida !== "enviando");
  const seguinte = falta || !atual ? undefined : todas.slice(todas.indexOf(atual) + 1).find((m) => !m.aberto && !m.aprovada);
  return atual ? <Aberta key={atual.id} mensagem={atual} seguinte={seguinte && chave(seguinte)} {...resto} /> : vazio;
}

function Aberta({ mensagem: m, seguinte, fila, estado, soltar, abrir, mudou: atualizar, voltar }: Omit<Painel, "vazio" | "escolhida"> & { mensagem: Mensagem; seguinte: string | undefined }) {
  const [texto, setTexto] = useState(m.texto);
  const [guardado, setGuardado] = useState(m.texto);
  // O texto novo entra na caixa, a não ser que a pessoa tenha mexido nela.
  if (m.texto !== guardado) {
    setGuardado(m.texto);
    if (texto === guardado) setTexto(m.texto);
  }
  const ocupado = fila.ocupadas.has(m.id);
  const setOcupado = (sim: boolean) => fila.ocupar(m.id, sim);
  const painel = useRef<HTMLElement>(null);
  const principal = useRef<HTMLButtonElement>(null);
  // Ctrl Enter só confirma depois que a pessoa saiu para o WhatsApp e voltou.
  const voltou = useRef(m.aberto);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const { escrita, comIa, focar, aparelho } = fila;
  const envia = podeEnviar(aparelho);
  // O texto da IA espera a leitura da pessoa mesmo quando os outros saem sem aprovação.
  const aprovando = envia && (aparelho.ajustes.aprovar || m.origem === "ia" || !!m.impedimento?.aprovavel) && (aparelho.ligado || m.aprovada);
  const escrevendo = escrita.ids.has(m.id);
  const parado = ocupado || escrevendo;
  const faltam = [...new Set(texto.match(/\{[^{}]*\}/g))];

  // Ao voltar do WhatsApp, o próximo passo já está com o foco.
  useEffect(() => {
    if (m.aberto) principal.current?.focus();
  }, [m.aberto]);
  useEffect(() => {
    if (focar.current) {
      principal.current?.focus();
      // Sem um botão pronto para usar, o foco vai para o nome da empresa, e não some.
      const nome = painel.current?.querySelector("h2");
      if (nome && !painel.current!.contains(document.activeElement)) {
        nome.tabIndex = -1;
        nome.focus();
      }
    }
    focar.current = false;
    const voltei = () => { voltou.current = true; };
    window.addEventListener("focus", voltei);
    return () => window.removeEventListener("focus", voltei);
  }, [focar]);

  const naTela = useRef(true);
  // O que a pessoa escreveu é guardado mesmo se ela sair por um atalho, sem passar por outro campo.
  const porGuardar = useRef<string | null>(null);
  porGuardar.current = !ocupado && texto !== m.texto && texto.trim() ? texto : null;
  const pedido = useRef<string | null>(null);
  const guardar = async () => {
    const novo = porGuardar.current;
    if (novo === null || novo === pedido.current) return;
    pedido.current = novo;
    if (await tentar(() => pedir("fila.escrever", { id: m.id, texto: novo }))) await atualizar();
    else pedido.current = null;
  };
  const aoSair = useRef(guardar);
  aoSair.current = guardar;
  const resolvida = useRef(false);
  useEffect(() => {
    naTela.current = true;
    return () => {
      naTela.current = false;
      if (!resolvida.current) void aoSair.current();
    };
  }, []);

  const mudou = async () => {
    resolvida.current = true;
    // Se a pessoa já foi para outra mensagem, ela continua onde está.
    if (naTela.current) {
      focar.current = true;
      soltar(seguinte);
    }
    await atualizar();
  };
  const fazer = async (acao: () => Promise<unknown>, depois: () => Promise<void> = mudou) => {
    if (ocupado) return;
    setOcupado(true);
    if (await tentar(acao)) await depois();
    setOcupado(false);
  };
  const desfazer = () => void tentar(() => pedir("fila.desfazer", { id: m.id })).then(async (certo) => {
    // A que voltou é a que a pessoa quer ver.
    if (certo) soltar(chave(m));
    await atualizar();
  });

  const abrirNoWhatsapp = () => fazer(() => {
    voltou.current = false;
    return pedir("fila.abrir", { id: m.id, texto });
  }, atualizar);
  const enviei = () => fazer(async () => {
    await pedir("fila.enviei", { id: m.id });
    avisar({ texto: `Envio para ${m.empresa} registrado.`, desfazer });
  });
  const enviar = () => fazer(async () => {
    await pedir("fila.enviar", { id: m.id, texto });
    avisar({ texto: `Mensagem enviada para ${m.empresa}.` });
  });
  const aprovar = (sim: boolean) => fazer(async () => {
    if (sim && texto !== m.texto) await pedir("fila.escrever", { id: m.id, texto });
    await pedir("fila.aprovar", { ids: [m.id], aprovar: sim });
  }, sim ? mudou : atualizar);
  const naoSaiu = () => fazer(() => pedir("fila.naoSaiu", { id: m.id }), atualizar);
  const semWhatsapp = () => fazer(async () => {
    const outro = await pedir("fila.semWhatsapp", { id: m.id });
    avisar(outro ? { texto: `${m.empresa} tem outro número. A mensagem voltou para a fila com ele.` } : { texto: `${m.empresa} saiu da fila.`, desfazer });
  });
  const adiar = () => fazer(async () => {
    await pedir("fila.adiar", { id: m.id });
    avisar({ texto: `${m.empresa} ficou para o próximo dia útil.` });
  });
  const pular = () => fazer(async () => {
    await pedir("fila.pular", { id: m.id });
    avisar({ texto: `${m.empresa} saiu desta campanha.`, desfazer });
  });

  const escrever = () => {
    const antes = m.origem === "campanha" && texto === m.texto ? "" : texto;
    const desfazerTexto = () => void tentar(async () => {
      await pedir("fila.escrever", { id: m.id, texto: antes });
      setTexto(texto);
    }).then(atualizar);
    return fazer(async () => {
      setTexto((await escrita.uma(m)).texto);
      avisar({ texto: `Nova mensagem para ${m.empresa}. Leia antes de enviar.`, desfazer: desfazerTexto, chave: `mensagem-${m.id}` });
    }, atualizar);
  };

  const tecla = useRef<(e: KeyboardEvent) => void>(() => {});
  tecla.current = (e) => {
    if (e.key !== "Enter" || !e.ctrlKey || e.repeat) return;
    // Por baixo da ficha ou de uma janela, o atalho não vale.
    if (painel.current?.closest("[inert]") || document.querySelector("dialog[open]")) return;
    // No assistente, ele envia a pergunta.
    if (e.target instanceof Element && e.target.closest(".assistente")) return;
    e.preventDefault();
    if (parado) return;
    if (!m.aberto) {
      if (faltam.length > 0 || m.aprovada) return;
      // Enviar na hora é só pelo botão: um toque a mais mandaria a próxima.
      if (aprovando) void aprovar(true);
      else if (!envia) void abrirNoWhatsapp();
    } else if (voltou.current && !m.saida) void enviei();
  };
  useEffect(() => {
    const ouvir = (e: KeyboardEvent) => tecla.current(e);
    window.addEventListener("keydown", ouvir);
    return () => window.removeEventListener("keydown", ouvir);
  }, []);

  return (
    <section ref={painel} className="trabalho" aria-label="Mensagem">
      {voltar}
      <header className="trabalho-topo">
        <div className="crescer">
          <h2 className="cortar">{m.empresa}</h2>
          <p className="fraco">
            {[m.atividade, m.cidade].filter(Boolean).join(" · ")}
            {m.telefone && <>{(m.atividade || m.cidade) && " · "}<span className="inteiro">{telefone(m.telefone)}</span></>}
          </p>
        </div>
        <button type="button" className="botao leve" onClick={() => abrir(m.empresaId)}>Ver ficha</button>
      </header>
      <div className="corpo">
        <div className="folha">
          <div className="mensagem-topo">
            <h3>{passo(m)}</h3>
            <span className="fraco">{escrevendo ? "A IA está escrevendo" : `${m.aprovada ? "Aprovada por você." : ORIGENS[m.origem]}${envia ? "" : " Quem envia é você."}`}</span>
          </div>
          <textarea
            className="campo mensagem"
            aria-label={`Mensagem para ${m.empresa}`}
            rows={5}
            maxLength={1500}
            value={texto}
            readOnly={escrevendo}
            aria-busy={escrevendo}
            onChange={(e) => setTexto(e.target.value)}
            onBlur={() => void guardar()}
          />
          {faltam.length > 0 && !escrevendo && <Atencao>Troque ou apague {faltam.join(", ")} antes de enviar.</Atencao>}
          {m.outras > 0 && <Atencao>Este telefone também está em {plural(m.outras, "outra empresa", "outras empresas")}. Pode ser do contador.</Atencao>}
          {m.origem === "ia" && m.fatos.length > 0 && !escrevendo && (
            <div className="fatos">
              <h3>A IA se baseou em</h3>
              <ul className="lisa">{m.fatos.map((f) => <li key={f.texto}><span>{f.texto}</span><span className="fraco">{f.fonte}</span></li>)}</ul>
            </div>
          )}
          <HistoricoDe id={m.empresaId} />
        </div>
        <Resumo mensagem={m} />
      </div>
      <footer className="pe">
        {m.saida === "enviando" ? <span className="forte" role="status">Enviando…</span> : m.saida === "duvida" ? (
          <>
            <span className="forte linha-toda">O app não sabe se esta saiu. Olhe a conversa no WhatsApp antes de continuar.</span>
            <button type="button" className="botao principal" disabled={parado} onClick={() => void enviei()}>Ela saiu</button>
            <button type="button" className="botao" disabled={parado} onClick={() => void naoSaiu()}>Não saiu</button>
          </>
        ) : m.aberto ? (
          <>
            {estado.preferencias.janelaWhatsapp
              ? <span className="forte linha-toda">Envie na janela do WhatsApp. O app marca quando a mensagem aparecer.</span>
              : <span className="forte">Você enviou?</span>}
            <button ref={principal} type="button" className="botao principal" disabled={parado} onClick={() => void enviei()}>Enviei<Tecla>Ctrl Enter</Tecla></button>
            <button type="button" className="botao" disabled={parado} onClick={() => void abrirNoWhatsapp()}>Abrir de novo</button>
            <button type="button" className="botao leve" disabled={parado} onClick={() => void semWhatsapp()}>Não tem WhatsApp</button>
          </>
        ) : (
          <>
            {aprovando && (m.aprovada
              ? <button type="button" className="botao" disabled={parado} onClick={() => void aprovar(false)}>Tirar aprovação</button>
              : (
                <button ref={principal} type="button" className="botao principal" disabled={parado || faltam.length > 0} onClick={() => void aprovar(true)}>
                  Aprovar<Tecla>Ctrl Enter</Tecla>
                </button>
              ))}
            {envia ? (
              <button type="button" className={aprovando ? "botao" : "botao principal"} disabled={parado || faltam.length > 0} onClick={() => void enviar()}>
                {ocupado ? "Aguarde…" : "Enviar agora"}
              </button>
            ) : (
              <button ref={principal} type="button" className="botao principal" disabled={parado || faltam.length > 0} onClick={() => void abrirNoWhatsapp()}>
                Abrir no WhatsApp<IconeFora /><Tecla>Ctrl Enter</Tecla>
              </button>
            )}
            <button type="button" className="botao" disabled={parado} onClick={() => comIa(() => void escrever())}>
              {escrevendo ? "Escrevendo…" : m.origem === "ia" ? "Escrever outra" : "Escrever com IA"}
            </button>
          </>
        )}
        {!m.saida && <button type="button" className="botao leve" disabled={parado} onClick={() => void adiar()}>Deixar para depois</button>}
        {!m.aberto && <button type="button" className="botao leve" disabled={parado} onClick={() => void pular()}>Tirar da campanha</button>}
      </footer>
    </section>
  );
}
