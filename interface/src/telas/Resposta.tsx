import { useContext, useEffect, useId, useRef, useState, type ReactNode, type Ref } from "react";
import { Atencao, BotaoComMotivo, Menu, type OpcaoDeMenu } from "../componentes";
import { Avisar, mensagemDe, useDados, useTentar } from "../dados";
import { dia, dinheiro, quando, telefone } from "../formato";
import { IconeFora, IconeMais, IconePontos } from "../Icones";
import { pedir, type Estado, type Evento, type Ficha, type RespostaDeCliente, type Sugestao } from "../ponte";
import { useRascunho, useRascunhos, type Respondida } from "../rascunhos";
import { useAnexos } from "./Arquivos";
import { Conteudo, useJuntarAudio, useVaiVirarTexto } from "./Audio";
import { useIa } from "./Ia";
import { FormTarefa } from "./Tarefas";

export const NOMES: Record<Evento["tipo"], string> = {
  nota: "Nota", ligacao: "Ligação", mensagemEnviada: "Mensagem enviada", mensagemRecebida: "Mensagem recebida",
  email: "E-mail", reuniao: "Reunião", negocio: "Novo negócio", etapa: "Mudou de etapa", ganho: "Negócio ganho",
  perdido: "Negócio perdido", reaberto: "Negócio reaberto", juncao: "Cadastros juntados", tarefa: "Tarefa concluída",
};

export function Balao({ evento: e, empresa, area }: { area?: Ref<HTMLDivElement>; evento: Pick<Evento, "id" | "tipo" | "texto" | "em" | "automatica" | "audio" | "anexo" | "entregueEm" | "lidaEm" | "porIa">; empresa: string }) {
  const eu = e.tipo === "mensagemEnviada";
  return (
    <div ref={area} className={eu ? "balao eu" : "balao ela"}>
      <Conteudo evento={e} />
      <small>{eu ? (e.porIa ? "A IA, por você" : "Você") : e.automatica ? "Resposta automática" : empresa}, {quando(e.em)}<Chegou evento={e} /></small>
    </div>
  );
}

/** O que o WhatsApp contou da mensagem enviada. Sem notícia, não diz nada. */
export function Chegou({ evento: e }: { evento: Pick<Evento, "entregueEm" | "lidaEm"> }) {
  const em = e.lidaEm ?? e.entregueEm;
  return em && <span title={quando(em)}>{e.lidaEm ? "Lida" : "Entregue"}</span>;
}

const palavras = (t: string) => new Set(t.toLocaleLowerCase("pt-BR").match(/[\p{L}\p{N}]+/gu) ?? []);

/** Trocar uma vírgula ou uma palavra não ensina nada. */
export function ensina(daIa: string, enviada: string) {
  const [a, b] = [palavras(daIa), palavras(enviada)];
  const mudou = [...a].filter((p) => !b.has(p)).length + [...b].filter((p) => !a.has(p)).length;
  return a.size > 0 && b.size >= 4 && mudou >= 4;
}

const REGISTROS = 5;

/** O que já aconteceu com a empresa, do mais novo para o mais antigo. Sem nada para contar, não aparece. */
export function Registros({ titulo, eventos }: { titulo: string; eventos: readonly Evento[] | undefined }) {
  if (!eventos?.length) return null;
  return (
    <section className="registros" aria-label={titulo}>
      <h3>{titulo}</h3>
      <ul className="lisa">
        {eventos.slice(0, REGISTROS).map((e) => (
          <li key={`${e.tipo}-${e.id}`}>
            <p>{e.texto}</p>
            <small>{NOMES[e.tipo]}, {quando(e.em)}</small>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function HistoricoDe({ id }: { id: number }) {
  return <Registros titulo="O que já aconteceu" eventos={useDados("empresa.abrir", { id }).dados?.eventos} />;
}

const eMensagem = (e: Evento) => e.tipo === "mensagemEnviada" || e.tipo === "mensagemRecebida";

/** O que ajuda a responder, ao lado da conversa. */
export function ResumoDaFicha({ ficha, comAnotacoes }: { ficha: Ficha | null; comAnotacoes?: boolean }) {
  if (!ficha) return <aside className="resumo" aria-label="Resumo da empresa" />;
  const negocio = ficha.negocios.find((n) => n.situacao === "aberto");
  const [pessoa] = ficha.contatos;
  const socio = ficha.pesquisa?.socios[0];
  const fone = ficha.canais.find((c) => c.tipo === "telefone");
  const [tarefa] = ficha.tarefas;
  return (
    <aside className="resumo" aria-label="Resumo da empresa">
      <div>
        <p className="fraco">Negócio</p>
        {negocio ? <p className="forte">{[negocio.titulo ?? "Sem descrição", negocio.valorCentavos !== null && dinheiro(negocio.valorCentavos)].filter(Boolean).join(", ")}</p> : <p>Fora do funil</p>}
      </div>
      {(pessoa || socio) && (
        <div><p className="fraco">Quem decide</p><p>{pessoa ? [pessoa.nome, pessoa.cargo].filter(Boolean).join(", ") : `${socio}, no quadro de sócios`}</p></div>
      )}
      {fone && <div><p className="fraco">Telefone</p><p>{telefone(fone.valor)}</p></div>}
      <div><p className="fraco">Próxima tarefa</p><p>{tarefa ? [tarefa.titulo, dia(tarefa.dia), tarefa.hora].filter(Boolean).join(", ") : "Nenhuma"}</p></div>
      {comAnotacoes && <Registros titulo="O que já foi registrado" eventos={ficha.eventos.filter((e) => !eMensagem(e))} />}
    </aside>
  );
}

const ULTIMAS = 8;
type Robo = NonNullable<RespostaDeCliente["robo"]>;
/** "3 - Falar com atendente". No botão do WhatsApp, só o nome. */
export const nomeDaOpcao = (o: Robo["opcoes"][number]) => (o.enviar === o.nome ? o.nome : `${o.enviar} - ${o.nome}`);

/** As opções do menu. Escolher só escreve na caixa: quem envia é a pessoa. */
function OpcoesDoRobo({ robo, texto, parado, escolher }: { robo: Robo; texto: string; parado: boolean; escolher: (texto: string) => void }) {
  const { opcoes, sugerida, botoes } = robo;
  return (
    <section className="do-robo" aria-label="Quem respondeu foi um robô">
      <h3>{opcoes.length > 0 ? "Caiu no menu de um robô" : robo.texto ? "Quem respondeu parece ser uma IA" : "Um robô espera uma resposta"}</h3>
      <p className="fraco">{opcoes.length > 0
        ? sugerida === null ? "Nenhuma opção diz que leva a uma pessoa. Escolha uma e envie." : "A opção marcada parece levar a uma pessoa. Confira e envie, ou escolha outra."
        : robo.texto ? "O app já escreveu um pedido para falar com a pessoa responsável. Confira e envie." : "Leia a mensagem acima e escreva o que ele pede."} Os retornos da campanha continuam valendo.</p>
      {opcoes.length > 0 && (
        <div className="opcoes">
          {opcoes.map((o) => <button key={o.enviar} type="button" className="botao" aria-pressed={texto.trim() === o.enviar} disabled={parado} onClick={() => escolher(o.enviar)}>{nomeDaOpcao(o)}</button>)}
        </div>
      )}
      {botoes && <p className="fraco">No WhatsApp, são botões. O app envia o nome escrito, e alguns robôs só aceitam o toque. Se ele não entender, toque na opção pelo celular.</p>}
    </section>
  );
}

const ESPERE_A_IA = "Espere a IA terminar de escrever";

/** Fica fora do painel: a pessoa pode ver outro cliente enquanto a IA escreve. */
export function useSugestoes(estado: Estado, mudar: (estado: Estado) => void, mudou: () => Promise<void>) {
  const [ids, setIds] = useState<ReadonlySet<number>>(new Set());
  const { comIa, janela } = useIa(estado, mudar, "responderComIa");
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const { todos, mudar: rascunhar } = useRascunhos();
  // Presa pela empresa: se o cliente escreve de novo enquanto a IA pensa, a caixa continua esperando.
  const gerar = ({ id, empresaId, empresa }: RespostaDeCliente, respostas: Respondida[] = []) => comIa(() => {
    setIds((antes) => new Set(antes).add(empresaId));
    const antes = todos[empresaId]?.texto;
    void tentar(async () => {
      await pedir("resposta.gerar", { id, respostas });
      // Só agora o texto da pessoa sai da caixa: se a IA falhar, ele continua lá.
      // O que ela escreveu nesse meio-tempo fica.
      rascunhar(empresaId, (r) => ({ texto: r.texto === (antes ?? null) ? null : r.texto, recusado: null, duvidas: null }));
      if (antes?.trim()) avisar({ texto: `A IA escreveu outra resposta para ${empresa}.`, desfazer: () => rascunhar(empresaId, { texto: antes }), chave: `resposta-${empresaId}` });
    }).then(mudou).finally(() =>
      setIds((antes) => new Set([...antes].filter((x) => x !== empresaId))));
  });
  return { ids, gerar, janela };
}

/** O que a IA não sabe. A pessoa responde uma vez, e o que serve para todos vira pergunta frequente. */
function Duvidas({ empresa, duvidas, parado, responder }: { empresa: number; duvidas: Sugestao["duvidas"]; parado: boolean; responder: (r: Respondida[]) => void }) {
  const id = useId();
  const [rascunho, mudar] = useRascunho(empresa);
  const de = JSON.stringify(duvidas);
  const respostas = rascunho.duvidas?.de === de ? rascunho.duvidas.respostas : duvidas.map((d) => ({ pergunta: d.pergunta, resposta: "", guardar: !d.decisao }));
  const trocar = (i: number, m: Partial<Respondida>) => mudar({ duvidas: { de, respostas: respostas.map((r, j) => (j === i ? { ...r, ...m } : r)) } });
  const prontas = respostas.filter((r) => r.resposta.trim());
  return (
    <section className="duvidas" aria-label="O que falta você responder">
      <h3>{duvidas.length === 1 ? "A IA precisa de você" : `A IA precisa de você em ${duvidas.length} pontos`}</h3>
      {respostas.map((r, i) => (
        <div key={r.pergunta} className="campo-bloco">
          <label htmlFor={`${id}-${i}`}>{r.pergunta}</label>
          <textarea id={`${id}-${i}`} className="campo" rows={2} maxLength={2000} placeholder="Diga do seu jeito. A IA ajusta a resposta com isso." value={r.resposta} disabled={parado} onChange={(e) => trocar(i, { resposta: e.target.value })} />
          <label className="marcar fraco"><input type="checkbox" checked={r.guardar} disabled={parado} onChange={(e) => trocar(i, { guardar: e.target.checked })} /> Usar com outros clientes também</label>
        </div>
      ))}
      <div><button type="button" className="botao" disabled={parado || prontas.length === 0} onClick={() => responder(prontas)}>Ajustar a resposta</button></div>
    </section>
  );
}

export function PainelResposta({ resposta: r, respondida, ficar, estado, envia, modo, sugestoes, mudou: mudouFora, abrir, voltar }: {
  resposta: RespostaDeCliente;
  /** A pessoa já respondeu, e agora espera o cliente. */
  respondida: boolean;
  /** Mantém esta conversa aberta, mesmo que ela mude de grupo ou chegue outra. */
  ficar: () => void;
  estado: Estado;
  /** O WhatsApp está conectado ao app. */
  envia: boolean;
  /** A IA responde sozinha. */
  modo: boolean;
  sugestoes: ReturnType<typeof useSugestoes>;
  mudou: () => Promise<void>;
  abrir: (empresa: number) => void;
  voltar: ReactNode;
}) {
  const { dados: ficha, recarregar: relerFicha } = useDados("empresa.abrir", { id: r.empresaId });
  // A conversa e a próxima tarefa ficam nesta tela: elas também precisam mostrar o que acabou de mudar.
  const mudou = async () => { await Promise.all([mudouFora(), relerFicha()]); };
  const [marcando, setMarcando] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);

  const s = r.pediuParar ? null : r.sugestao;
  const escrevendo = sugestoes.ids.has(r.empresaId);
  const doApp = r.robo?.texto ?? s?.texto ?? "";
  const [rascunho, rascunhar] = useRascunho(r.empresaId);
  const { enviando } = rascunho;
  // O app mandou e o WhatsApp ainda não confirmou. Até saber, não dá para mandar outra.
  const presa = envia ? r.saindo : null;
  const duvida = r.saindo?.duvida ? r.saindo : null;
  // A sugestão só entra na caixa enquanto a pessoa não mexe nela.
  const texto = rascunho.texto ?? doApp;
  const setTexto = (m: string | ((t: string) => string)) => rascunhar((antes) => ({ texto: typeof m === "string" ? m : m(antes.texto ?? doApp), respondida }));
  // Vale só para a mensagem que estava na tela: a próxima do cliente começa de novo.
  const momento = `${r.id}-${respondida}`;
  const aberta = rascunho.abertaPara === momento;
  const anexos = useAnexos(r.empresaId, s?.material ?? null, setTexto);
  const sugerir = (respostas?: Respondida[]) => sugestoes.gerar(r, respostas);
  const abrirNoWhatsapp = () => tentar(async () => {
    if (texto.trim()) await pedir("resposta.abrir", { id: r.id, texto });
    else await pedir("canal.abrir", { id: r.canalId!, como: "whatsapp" });
    rascunhar({ abertaPara: momento });
  });
  const daIa = s?.original ?? s?.texto ?? "";
  /** Só depois de mandada, e só se a pessoa quiser. */
  const oferecerExemplo = (mandada: string, inicio = "") => {
    if (!ensina(daIa, mandada)) return false;
    avisar({
      texto: `${inicio}Você mudou o texto da IA. Quer guardar o seu como exemplo para as próximas?`,
      nomeDesfazer: "Guardar",
      desfazer: () => void tentar(() => pedir("meuNegocio.guardarExemplo", { texto: mandada })).then((certo) => { if (certo) avisar({ texto: "Guardado em Meu negócio, em Exemplos de resposta." }); }),
    });
    return true;
  };
  const enviei = () => fazer(async () => {
    ficar();
    await pedir("evento.registrar", { empresaId: r.empresaId, tipo: "mensagemEnviada", texto: anexos.registro(texto) });
    setTexto("");
    anexos.esvaziar();
    if (!oferecerExemplo(texto, `Resposta para ${r.empresa} registrada. `)) avisar({ texto: `Resposta para ${r.empresa} registrada.` });
  });

  const naTela = useRef(true);
  useEffect(() => {
    naTela.current = true;
    return () => { naTela.current = false; };
  }, []);
  const enviar = async () => {
    ficar();
    rascunhar({ enviando: true });
    let falha: unknown;
    await anexos.enviar(r.id, texto, () => setTexto("")).catch((e: unknown) => { falha = e; });
    await mudou();
    // O robô pode já ter mandado outro menu, e ele vem com a sugestão dele.
    rascunhar(!falha && r.robo ? { enviando: false, texto: null } : { enviando: false });
    // Na dúvida, a própria conversa pergunta se saiu. O aviso só faz falta para quem já foi para outra.
    if (falha && !(naTela.current && mensagemDe(falha).startsWith("O app não sabe se a mensagem saiu"))) avisar({ texto: mensagemDe(falha), erro: true });
    if (!falha) oferecerExemplo(texto);
  };
  const conferir = (id: number, saiu: boolean) => fazer(async () => {
    ficar();
    await pedir("resposta.conferir", { id, saiu });
    if (!duvida) return;
    // O que saiu some da caixa, para não ir de novo. O que não saiu continua nela, ou volta.
    if (saiu) anexos.saiu(duvida.texto, texto, () => setTexto(""));
    else if (!texto.trim() && !/^\((Imagem|Documento)\)/.test(duvida.texto)) setTexto(duvida.texto);
  });
  const encerrar = () => fazer(async () => {
    await pedir("evento.encerrar", { id: r.id, encerrar: true });
    avisar({ texto: `${r.empresa} saiu da lista.`, desfazer: () => fazer(() => pedir("evento.encerrar", { id: r.id, encerrar: false })) });
  });

  const parar = async () => {
    const mudar = (bloquear: boolean) => tentar(() => pedir("empresa.bloquear", { id: r.empresaId, bloquear })).then(async (certo) => {
      await mudou();
      return certo;
    });
    if (await mudar(true)) avisar({ texto: `${r.empresa} não entra mais em campanhas.`, desfazer: () => void mudar(false) });
  };
  const fazer = (acao: () => Promise<unknown>) => void tentar(acao).then(mudou);

  // A resposta aparece mesmo antes de a ficha chegar.
  const conversa = (ficha?.eventos ?? []).filter(eMensagem).slice(0, ULTIMAS).reverse();
  if (!respondida && !conversa.some((e) => e.id === r.id)) conversa.push({ id: r.id, tipo: "mensagemRecebida", texto: r.texto, em: r.em, automatica: r.robo !== null, audio: null, anexo: null, entregueEm: null, lidaEm: null, porIa: false });
  const d = ficha?.dados;
  const audio = useJuntarAudio(r.empresaId, mudou, envia && !enviando && !escrevendo ? (a) => { ficar(); void anexos.por(a); } : undefined);
  const ouvindo = useVaiVirarTexto(conversa.find((e) => e.id === r.id)?.audio);
  // A conversa abre na última fala do cliente, com a caixa de resposta logo abaixo.
  const fala = useRef<HTMLDivElement>(null);
  const ultimaFala = [...conversa].reverse().find((e) => e.tipo === "mensagemRecebida")?.id;
  const temFicha = ficha !== null;
  useEffect(() => { fala.current?.scrollIntoView?.({ block: "start" }); }, [ultimaFala, temFicha]);
  const semTelefone = r.canalId === null;
  const saindo = enviando || (presa !== null && !presa.duvida);
  const vazia = !texto.trim() && !anexos.tem;
  const assumir = (sim: boolean) => fazer(() => pedir("conversa.assumir", { empresaId: r.empresaId, assumir: sim }));
  // Enquanto a IA cuida, não há o que escrever. O que a pessoa já tinha começado continua à vista.
  const cuida = r.daIa && !respondida && vazia && !enviando && presa === null;
  const mais: OpcaoDeMenu[] = [
    ...(modo && respondida && !r.assumida ? [{ nome: "Assumir a conversa", acao: () => assumir(true) }] : []),
    { nome: "Marcar tarefa", acao: () => setMarcando(true) },
    { nome: "Tirar da lista", acao: encerrar },
    // Conectado, quem envia é o app. Estes dois são para quem respondeu por fora.
    ...(envia && !semTelefone ? [{ nome: "Abrir no WhatsApp", acao: () => void abrirNoWhatsapp() }] : []),
    ...(envia && (texto.trim() || anexos.tem) ? [{ nome: "Enviei", acao: enviei }] : []),
    ...(respondida ? [] : [{ nome: r.robo ? "Era uma pessoa" : "Era automática", acao: () => fazer(() => pedir("evento.marcarAutomatica", { id: r.id, automatica: !r.robo })) }]),
  ];

  return (
    <section className="trabalho" aria-label="Resposta" {...audio.area}>
      {voltar}
      <header className="trabalho-topo">
        <div className="crescer">
          <h2 className="cortar">{r.empresa}</h2>
          <p className="fraco">{[d?.atividade, d?.cidade].filter(Boolean).join(" · ") || "\u00a0"}</p>
        </div>
        <button type="button" className="botao leve" onClick={() => abrir(r.empresaId)}>Ver ficha</button>
        <Menu rotulo="Mais ações" opcoes={mais}><IconePontos /></Menu>
      </header>
      <div className="corpo com-caixa">
        <div className="folha da-conversa">
          {r.pediuParar && (
            <div style={{ marginBottom: 18 }}>
              <Atencao acoes={<button type="button" className="botao" onClick={() => void parar()}>Parar mensagens</button>}>Parece que ela pediu para não receber mensagens. Pare as mensagens para o app não preparar outras.</Atencao>
            </div>
          )}
          <div className="conversa">{conversa.map((e) => <Balao key={e.id} evento={e} empresa={r.empresa} area={e.id === ultimaFala ? fala : undefined} />)}</div>
          {duvida && (
            <div className="conferir">
              <Atencao acoes={<>
                <button type="button" className="botao" onClick={() => conferir(duvida.id, true)}>Ela saiu</button>
                <button type="button" className="botao" onClick={() => conferir(duvida.id, false)}>Não saiu</button>
              </>}>O app não sabe se esta mensagem saiu. Confira no WhatsApp: “{duvida.texto}”</Atencao>
            </div>
          )}
          <section className="sugestao" aria-label="Sua resposta">
            {s?.parar && <Atencao acoes={<button type="button" className="botao" onClick={() => void parar()}>Parar mensagens</button>}>A IA entendeu que o cliente não quer mais mensagens.</Atencao>}
            {r.robo && <OpcoesDoRobo robo={r.robo} texto={texto} parado={enviando} escolher={setTexto} />}
            {r.assumiu && <p className="assumiu"><span className="forte">Parece que uma pessoa assumiu a conversa.</span> Antes, quem respondia era um robô.</p>}
            {r.passada && !(s && s.duvidas.length > 0) && <div className="assumiu"><Atencao>A IA deixou com você: {r.passada}{/[.?!]$/.test(r.passada) ? "" : "."}</Atencao></div>}
            {s && !escrevendo && (s.material !== null || conversa.some((e) => e.anexo)) && <p className="fraco nao-ve">A IA não vê fotos nem o conteúdo de documentos. Confira o arquivo antes de enviar.</p>}
            {s && s.duvidas.length > 0 && <Duvidas empresa={r.empresaId} duvidas={s.duvidas} parado={escrevendo} responder={sugerir} />}
            {s && !escrevendo && s.fatos.length + s.decisoes.length > 0 && (
              <div className="fatos">
                <h3>A IA se baseou em</h3>
                <ul className="lisa">
                  {s.decisoes.map((d) => <li key={d.pergunta}><span>{d.resposta}</span><span className="fraco">Você, sobre “{d.pergunta}”</span></li>)}
                  {s.fatos.map((f) => <li key={f.texto}><span>{f.texto}</span><span className="fraco">{f.fonte}</span></li>)}
                </ul>
              </div>
            )}
          </section>
        </div>
        <ResumoDaFicha ficha={ficha} comAnotacoes />
        <footer className="pe escrever">
          {cuida ? (
            <div className="junto linha-toda"><span><span className="forte">A IA vai responder.</span> Ela espera um pouco, para o caso de o cliente ainda estar escrevendo.</span><button type="button" className="botao" onClick={() => assumir(true)}>Assumir a conversa</button></div>
          ) : (
            <>
              {modo && r.assumida && <div className="junto linha-toda"><span><span className="forte">Você cuida desta conversa.</span> A IA não responde aqui.</span><button type="button" className="link" onClick={() => assumir(false)}>Devolver para a IA</button></div>}
              {!envia && aberta && !escrevendo && estado.preferencias.janelaWhatsapp && <span className="forte linha-toda">Envie na janela do WhatsApp. O app registra quando a mensagem aparecer.</span>}
              {!envia && aberta && !escrevendo && anexos.tem && <span className="forte linha-toda">Falta anexar: {anexos.nomes.join(", ")}.</span>}
              {semTelefone && <span className="fraco linha-toda">Esta empresa não tem telefone no cadastro. Se você respondeu por outro lugar, escreva o que mandou e clique em Enviei.</span>}
              {(escrevendo || s?.texto) && <span className="fraco linha-toda">{escrevendo ? "A IA está lendo a conversa" : rascunho.texto === null ? "Sugerida pela IA. Leia antes de enviar." : "Ajustada por você."}</span>}
              <div className="caixa linha-toda">
                <textarea
                  className="campo mensagem"
                  aria-label={`Resposta para ${r.empresa}`}
                  rows={2}
                  maxLength={1500}
                  value={escrevendo ? "" : texto}
                  placeholder={escrevendo ? "Escrevendo…" : respondida ? "Escreva outra mensagem." : r.pediuParar || r.robo ? "Escreva sua resposta." : !s ? "Escreva, ou peça uma sugestão para a IA." : "O texto da IA dependia do que falta acima. Responda, ou escreva aqui."}
                  readOnly={escrevendo || enviando}
                  aria-busy={escrevendo}
                  onFocus={ficar}
                  onPaste={envia ? anexos.colar : undefined}
                  onChange={(e) => setTexto(e.target.value)}
                  onBlur={() => { if (s && texto !== s.texto) void tentar(() => pedir("resposta.escrever", { id: r.id, texto })).then(mudou); }}
                />
                {!escrevendo && (envia ? anexos.barra(enviando) : anexos.aMao)}
                {audio.entrada}
                <div className="caixa-fim">
                  {!escrevendo && !enviando && (
                    <Menu rotulo="Juntar" paraDireita opcoes={[...(envia ? [anexos.arquivo] : []), anexos.material, { nome: "Áudio que o cliente mandou", acao: audio.escolher }]}><IconeMais /></Menu>
                  )}
                  {!respondida && !r.pediuParar && !r.robo && <BotaoComMotivo className="botao leve" disabled={escrevendo || enviando} motivo={ouvindo && !escrevendo && !enviando && "Espere o áudio virar texto"} onClick={() => sugerir()}>{escrevendo ? "Escrevendo…" : s ? "Escrever outra" : "Sugerir resposta"}</BotaoComMotivo>}
                  <span className="crescer fraco cortar">{audio.lendo ? "Lendo o áudio…" : anexos.lendo ? "Preparando o arquivo…" : envia && r.telefone && !estado.teste ? `para ${telefone(r.telefone)}` : ""}</span>
                  {envia ? (
                    <BotaoComMotivo className={r.pediuParar ? "botao" : "botao principal"} disabled={saindo}
                      motivo={!saindo && (escrevendo ? ESPERE_A_IA : presa ? "Diga antes se a mensagem anterior saiu" : anexos.lendo ? "Espere o anexo carregar" : vazia && "Escreva a mensagem ou junte um arquivo")}
                      onClick={() => void enviar()}>{saindo ? "Enviando…" : "Enviar"}</BotaoComMotivo>
                  ) : (
                    <>
                      {!semTelefone && <button type="button" className={aberta || r.pediuParar ? "botao" : "botao principal"} disabled={escrevendo} onClick={() => void abrirNoWhatsapp()}>{aberta ? "Abrir de novo" : <>Abrir no WhatsApp<IconeFora /></>}</button>}
                      <BotaoComMotivo className={(aberta || semTelefone) && !r.pediuParar ? "botao principal" : "botao"} motivo={escrevendo ? ESPERE_A_IA : vazia && "Escreva acima o que você mandou"} onClick={enviei}>Enviei</BotaoComMotivo>
                    </>
                  )}
                </div>
              </div>
            </>
          )}
        </footer>
      </div>
      {sugestoes.janela}
      {anexos.janela}
      {marcando && <FormTarefa empresaId={r.empresaId} mudou={mudou} aoFechar={() => setMarcando(false)} />}
    </section>
  );
}
