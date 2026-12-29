import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Abas, andarNaLista, Atencao, Falha } from "../componentes";
import { useDados, useTentar } from "../dados";
import { daquiA, dia, dias, diaLocal, dinheiro, plural, quandoCurto } from "../formato";
import { IconeApagar, IconeCerto, IconeMais, IconeVoltar } from "../Icones";
import { pedir, type Estado, type Metodos, type RespostaDeCliente, type Semana, type Tarefa } from "../ponte";
import { useRascunhos } from "../rascunhos";
import { ListaDaFila, mensagemAtual, PainelMensagem, useFila } from "./Fila";
import { nomeDaOpcao, PainelResposta, useSugestoes } from "./Resposta";
import { FormTarefa, PainelConcluida, PainelTarefa, useConcluir } from "./Tarefas";
import { nomeDoNumero, PainelDesconhecida, PainelNumero } from "./Whatsapp";
import { AVISO_SOZINHO, EstadoDoModo, podeEnviar, saiSozinho } from "./Aparelho";
import type { Pagina } from "./Configuracoes";

type Aba = "conversas" | "mensagens" | "tarefas";
type Destino = "negocio" | "achar" | "campanhas" | "configuracoes";
type DadosDeHoje = Metodos["hoje.abrir"]["resultado"];

export function Hoje({ nasMensagens, estado, mudar, hoje, abrir, ir, perguntar }: {
  estado: Estado;
  mudar: (estado: Estado) => void;
  /** Abre nas mensagens de campanha, e não onde há mais urgência. */
  nasMensagens: boolean;
  hoje: ReturnType<typeof useDados<"hoje.abrir">>;
  abrir: (empresa: number) => void;
  ir: (tela: Destino, pagina?: Pagina) => void;
  perguntar: (texto: string) => void;
}) {
  const { dados, erro, recarregar } = hoje;
  if (!dados) {
    return (
      <section className="tela" aria-label="Hoje">
        <div className="duas">
          <section className="lista"><div className="lista-topo"><h1>Hoje</h1></div>{!erro && <Ossos />}</section>
          {erro ? (
            <section className="vazio" role="alert">
              <h2>Não foi possível carregar o dia</h2>
              <p>{erro}</p>
              <p>Seus dados continuam guardados neste computador.</p>
              <button type="button" className="botao principal" onClick={() => void recarregar()}>Tentar de novo</button>
            </section>
          ) : <section className="trabalho" aria-busy="true" aria-label="Carregando" />}
        </div>
      </section>
    );
  }
  return <Dia nasMensagens={nasMensagens} estado={estado} mudar={mudar} dados={dados} erro={erro} recarregar={recarregar} abrir={abrir} ir={ir} perguntar={perguntar} />;
}

/** As contas são do app. A IA só entra se a pessoa quiser conversar sobre elas. */
function SemanaPassada({ semana: { passada: p, anterior }, perguntar, fechar }: { semana: Semana; perguntar: (texto: string) => void; fechar: () => void }) {
  const partes = [
    p.abordadas > 0 && `${plural(p.abordadas, "empresa abordada", "empresas abordadas")}${anterior.abordadas > 0 ? ` (${anterior.abordadas} na anterior)` : ""}`,
    p.abordadas > 0 && plural(p.responderam, "respondeu", "responderam"),
    p.abordadas === 0 && p.mensagens > 0 && plural(p.mensagens, "mensagem enviada", "mensagens enviadas"),
    p.ligacoes > 0 && plural(p.ligacoes, "ligação", "ligações"),
    p.reunioes > 0 && plural(p.reunioes, "reunião", "reuniões"),
    p.ganhos > 0 && `${plural(p.ganhos, "negócio ganho", "negócios ganhos")}${p.ganhoCentavos > 0 ? `, ${dinheiro(p.ganhoCentavos)}` : ""}`,
    p.perdidos > 0 && plural(p.perdidos, "perdido", "perdidos"),
    p.tarefasFeitas > 0 && plural(p.tarefasFeitas, "tarefa feita", "tarefas feitas"),
  ].filter(Boolean);
  return (
    <section className="semana" aria-label="Semana passada">
      <p className="crescer"><span className="forte">Semana passada: </span>{partes.join(" · ")}</p>
      <button type="button" className="botao pequeno" onClick={() => perguntar("Como foi a minha semana passada, e o que faço nesta?")}>Conversar sobre ela</button>
      <button type="button" className="botao icone leve pequeno" aria-label="Fechar o resumo da semana" title="Fechar" onClick={fechar}><IconeApagar t={14} /></button>
    </section>
  );
}

const resumoDoRobo = ({ opcoes, sugerida, texto }: NonNullable<RespostaDeCliente["robo"]>) => {
  const o = sugerida === null ? undefined : opcoes[sugerida];
  if (o) return `Sugestão: ${nomeDaOpcao(o)}`;
  return opcoes.length > 0 ? `${plural(opcoes.length, "opção", "opções")} para escolher` : texto ? "Uma IA está atendendo" : "O robô espera uma resposta";
};

/** Conversas em que tem gente esperando. As do robô ficam de fora: ninguém está do outro lado. */
export const esperando = ({ respostas, whatsapp, numerosNovos }: DadosDeHoje) => respostas.length + whatsapp.chegaram.length + (whatsapp.desconhecida ? 1 : 0) + numerosNovos.length;

const Ossos = () => (
  <div style={{ display: "grid", gap: 26, padding: "28px 16px" }} aria-hidden="true">
    {[70, 55, 62, 48, 66].map((l) => (
      <div key={l} style={{ display: "grid", gap: 8 }}>
        <i className="osso" style={{ width: `${l}%` }} />
        <i className="osso" style={{ width: `${l - 20}%` }} />
      </div>
    ))}
  </div>
);

function Dia({ nasMensagens, estado, mudar, dados, erro, recarregar, abrir, ir, perguntar }: {
  nasMensagens: boolean;
  estado: Estado;
  mudar: (estado: Estado) => void;
  dados: DadosDeHoje;
  erro: string | null;
  recarregar: () => Promise<void>;
  abrir: (empresa: number) => void;
  ir: (tela: Destino, pagina?: Pagina) => void;
  perguntar: (texto: string) => void;
}) {
  const { respostas, robos, respondidas, numerosNovos, whatsapp, atrasadas, hoje: paraHoje, proximas, depois, parados } = dados;
  const paraResponder = esperando(dados);
  // Acabou de ser concluída e espera a pessoa dizer o próximo passo. Fica riscada no lugar em que estava.
  const [concluida, setConcluida] = useState<Tarefa | null>(null);
  const tarefas = [...atrasadas, ...paraHoje, ...proximas, ...depois].filter((t) => t.id !== concluida?.id);
  const emUmaSemana = daquiA(7, new Date(`${dados.dia}T12:00`));
  const doDia = atrasadas.length + paraHoje.length;
  // Começa pelo que tem gente esperando. Depois, só a pessoa troca de aba.
  const [aba, setAba] = useState<Aba>(() => (nasMensagens ? "mensagens" : paraResponder > 0 ? "conversas" : dados.fila.itens.length > 0 || tarefas.length === 0 ? "mensagens" : "tarefas"));
  const [escolhida, setEscolhida] = useState<string | null>(null);
  const [nova, setNova] = useState(false);
  // Só em janela muito estreita, onde a lista e o trabalho não cabem juntos.
  const [naLista, setNaLista] = useState(false);
  const fila = useFila(estado, mudar, dados.fila, dados.aparelho, recarregar);
  const sugestoes = useSugestoes(estado, mudar, recarregar);
  const tentar = useTentar();
  const area = useRef<HTMLDivElement>(null);
  /** Depois de uma ação que troca o que está aberto, o foco vai para o título do que veio. */
  const mudou = async () => {
    await recarregar();
    requestAnimationFrame(() => {
      if (document.activeElement && document.activeElement !== document.body) return;
      const titulo = [...(area.current?.querySelectorAll<HTMLElement>("h2") ?? [])].find((h) => h.closest(".trabalho, .comecar"));
      if (!titulo) return;
      titulo.tabIndex = -1;
      titulo.focus();
    });
  };
  // Respondeu por outro lugar, como o celular: o que estava começado aqui não serve mais.
  // Confere de novo na hora de apagar: a pessoa pode ter começado outra mensagem neste instante.
  const { todos, mudar: rascunhar, tarefas: tarefasMudadas } = useRascunhos();
  useEffect(() => {
    for (const { empresaId } of respondidas) {
      const r = todos[empresaId];
      if (r && !r.enviando && r.texto !== null && !r.respondida) rascunhar(empresaId, (agora) => (agora.respondida || agora.enviando ? {} : { texto: null }));
    }
  }, [respondidas, todos, rascunhar]);
  const concluir = useConcluir(recarregar, (t) => {
    setConcluida(t);
    setNaLista(false);
  });

  const escolher = (chave: string) => {
    setEscolhida(chave);
    setConcluida(null);
    setNaLista(false);
  };
  const trocar = (nova: Aba) => {
    setAba(nova);
    setConcluida(null);
    setEscolhida(null);
  };

  const doWhatsapp = whatsapp.desconhecida !== null && (escolhida === "desconhecida" || (escolhida === null && respostas.length === 0));
  const numero = doWhatsapp ? undefined : numerosNovos.find((n) => `n${n.id}` === escolhida) ?? (escolhida === null && respostas.length === 0 ? numerosNovos[0] : undefined);
  const resposta = doWhatsapp || numero ? undefined : [...respostas, ...robos, ...respondidas].find((r) => `r${r.empresaId}` === escolhida) ?? respostas[0] ?? robos[0] ?? respondidas[0];
  const respondida = resposta !== undefined && respondidas.includes(resposta);
  const tarefa = tarefas.find((t) => `t${t.id}` === escolhida) ?? tarefas[0];
  // O que apareceu na tela fica nela: se outra mensagem chega, os botões não podem passar a agir em outra empresa.
  // Só confere quando os dados mudam. Entre concluir uma e a lista voltar, a que acabou de ser resolvida ainda está nos dados.
  const naMensagem = mensagemAtual(fila, escolhida);
  const aberta = aba === "mensagens" ? naMensagem && `m${naMensagem.id}`
    : aba === "tarefas" ? tarefa && `t${tarefa.id}`
    : doWhatsapp ? "desconhecida" : numero ? `n${numero.id}` : resposta && `r${resposta.empresaId}`;
  const fixar = useRef(aberta);
  fixar.current = aberta;
  // Antes de aparecer na tela: depois, passaria por cima de um clique que acabou de acontecer.
  useLayoutEffect(() => { if (fixar.current) setEscolhida(fixar.current); }, [dados, aba]);
  const nada = paraResponder + robos.length + respondidas.length + dados.fila.itens.length + dados.fila.enviadas + dados.fila.prontas + tarefas.length + parados.length === 0 && !concluida;

  const voltar = (
    <div className="voltar-lista">
      <button type="button" className="botao leve encostado" onClick={() => setNaLista(true)}><IconeVoltar />Voltar para a lista</button>
    </div>
  );

  const linhaConversa = (r: RespostaDeCliente) => (
    <li key={r.empresaId}>
      <button type="button" className={respondidas.includes(r) ? "item respondida" : "item"} data-item aria-current={r === resposta || undefined} onClick={() => escolher(`r${r.empresaId}`)}>
        <span className="forte cortar">{r.empresa}</span>
        <span className="fraco">{quandoCurto(r.em)}</span>
        <small className="cortar">{r.saindo?.duvida && <span className="forte">Confira se saiu · </span>}{!r.passada && (r.sugestao?.duvidas.length ?? 0) > 0 && <span className="forte">Falta você decidir · </span>}{r.assumiu && <span className="forte">Uma pessoa assumiu · </span>}{r.passada && <span className="forte">A IA deixou com você · </span>}{respondidas.includes(r) ? (r.daIa ? "IA: " : "Você: ") : r.daIa && "A IA vai responder · "}{r.robo ? resumoDoRobo(r.robo) : r.texto}</small>
        {!respondidas.includes(r) && !r.robo && <span className="ponto" aria-hidden="true" />}
      </button>
    </li>
  );
  const linhaTarefa = (t: Tarefa) => t === concluida ? (
    <li key={t.id} className="item tarefa aqui feita-agora">
      <input type="checkbox" checked aria-label={`Desfazer: ${t.titulo}`} onChange={() => void desfazer(t)} />
      <span className="nome"><span className="cortar">{t.titulo}</span><small className="cortar">{t.empresa}</small></span>
      <span className="fraco miudo">feita</span>
    </li>
  ) : (
    <li key={t.id} className={t === tarefa && !concluida ? "item tarefa aqui" : "item tarefa"}>
      <input type="checkbox" checked={false} aria-label={`Concluir: ${t.titulo}`} onChange={() => void concluir(t)} />
      <button type="button" className="nome" data-item aria-current={(t === tarefa && !concluida) || undefined} onClick={() => escolher(`t${t.id}`)}>
        <span className="forte cortar">{t.titulo}</span>
        {t.empresa && <small className="cortar">{t.empresa}</small>}
      </button>
      <span className={t.dia < dados.dia ? "tarde miudo" : "fraco miudo"}>{t.dia === dados.dia ? t.hora ?? "sem hora" : [dia(t.dia), t.hora].filter(Boolean).join(", ")}</span>
    </li>
  );
  const desfazer = async (t: Tarefa) => {
    if (!(await tentar(() => pedir("tarefa.concluir", { id: t.id, feita: false })))) return;
    await recarregar();
    escolher(`t${t.id}`);
  };
  /** Com a que acabou de ser concluída, na mesma ordem do app: dia, hora e quem chegou antes. */
  const comConcluida = (lista: Tarefa[], cabe: (t: Tarefa) => boolean) => {
    if (!concluida || !cabe(concluida)) return lista;
    const chave = (t: Tarefa) => `${t.dia} ${t.hora ?? "99"} ${String(t.id).padStart(12, "0")}`;
    return [...lista.filter((t) => t.id !== concluida.id), concluida].sort((a, b) => (chave(a) < chave(b) ? -1 : 1));
  };
  const grupo = (titulo: string, lista: Tarefa[]) => lista.length > 0 && (
    <><h2 className="titulo-grupo">{titulo}</h2><ul className="lisa">{lista.map(linhaTarefa)}</ul></>
  );

  return (
    <section className="tela" aria-labelledby="titulo-hoje">
      {erro && <div style={{ paddingTop: 12 }}><Falha erro={erro} tentar={recarregar} /></div>}
      {whatsapp.mudou && (
        <div className="na-tela" role="status" style={{ marginTop: 12 }}>
          <Atencao>O WhatsApp Web mudou, e o app não consegue ler as conversas. Registre com o botão Enviei e com o atalho até sair uma atualização.</Atencao>
        </div>
      )}
      {dados.avisoCopia && (
        <div className="na-tela" role="status" style={{ marginTop: 12 }}>
          <Atencao acoes={<button type="button" className="botao" onClick={() => ir("configuracoes", "dados")}>Ver cópias</button>}>{dados.avisoCopia}</Atencao>
        </div>
      )}
      {dados.semana && <SemanaPassada semana={dados.semana} perguntar={perguntar} fechar={() => void tentar(async () => { await pedir("semana.fechar", {}); await recarregar(); })} />}
      <div className={naLista ? "duas na-lista" : "duas"} ref={area}>
        <section className="lista" aria-label="Trabalho de hoje" onKeyDown={andarNaLista}>
          <div className="lista-topo">
            <h1 id="titulo-hoje">Hoje</h1>
            <span className="fraco crescer">{diaLocal().slice(5).split("-").reverse().join("/")}</span>
            {estado.preferencias.janelaWhatsapp && (
              <button type="button" className="botao" onClick={() => void tentar(() => pedir("whatsapp.mostrar", {}))}>Abrir WhatsApp</button>
            )}
            <button type="button" className="botao icone leve" aria-label="Nova tarefa" title="Nova tarefa" onClick={() => setNova(true)}><IconeMais /></button>
          </div>
          <Abas rotulo="O que fazer" valor={aba} mudar={trocar} opcoes={[
            { id: "conversas", nome: "Conversas", conta: paraResponder },
            { id: "mensagens", nome: "Mensagens", conta: dados.fila.itens.length },
            { id: "tarefas", nome: "Tarefas", conta: doDia },
          ]} />
          {aba === "conversas" && <EstadoDoModo aparelho={dados.aparelho} mudou={mudou} />}
          {aba === "conversas" && (
            <div className="rolar">
              {whatsapp.chegaram.length > 0 && (
                <>
                  <h2 className="titulo-grupo">Mandaram mensagem</h2>
                  <ul className="lisa">
                    {whatsapp.chegaram.map((c) => (
                      <li key={c.empresaId} className="item">
                        <button type="button" className="nome" data-item onClick={() => abrir(c.empresaId)}>
                          <span className="forte">{c.empresa}</span>
                          <small style={{ display: "block" }}>Abra a conversa para o app registrar</small>
                        </button>
                        <button type="button" className="botao pequeno" onClick={() => void tentar(() => pedir("whatsapp.mostrar", {}))}>Ver no WhatsApp</button>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {respostas.length > 0 && (
                <>
                  <h2 className="titulo-grupo esperando">Esperando sua resposta</h2>
                  <ul className="lisa">
                    {respostas.map(linhaConversa)}
                  </ul>
                </>
              )}
              {(whatsapp.desconhecida || numerosNovos.length > 0) && (
                <>
                  <h2 className="titulo-grupo">Fora do cadastro</h2>
                  <ul className="lisa">
                    {whatsapp.desconhecida && <li>
                      <button type="button" className="item" data-item aria-current={doWhatsapp || undefined} onClick={() => escolher("desconhecida")}>
                        <span className="forte cortar">“{whatsapp.desconhecida}”</span><span />
                        <small className="cortar">De qual empresa é esta conversa?</small>
                      </button>
                    </li>}
                    {numerosNovos.map((n) => (
                      <li key={n.id}>
                        <button type="button" className="item" data-item aria-current={n === numero || undefined} onClick={() => escolher(`n${n.id}`)}>
                          <span className="forte cortar">{nomeDoNumero(n)}</span>
                          <span className="fraco">{quandoCurto(n.em)}</span>
                          <small className="cortar">Escreveu no WhatsApp. De quem é?</small>
                        </button>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {robos.length > 0 && (
                <>
                  <h2 className="titulo-grupo">Caiu no robô</h2>
                  <ul className="lisa">{robos.map(linhaConversa)}</ul>
                </>
              )}
              {respondidas.length > 0 && (
                <>
                  <h2 className="titulo-grupo com-cliente">Esperando o cliente</h2>
                  <ul className="lisa">{respondidas.map(linhaConversa)}</ul>
                  <p className="lista-nota">Ficam aqui por 14 dias, ou até você tirar da lista.</p>
                </>
              )}
              {paraResponder + robos.length + respondidas.length === 0 && <div className="vazio"><p>Nenhuma conversa em andamento.</p></div>}
            </div>
          )}
          {aba === "mensagens" && <ListaDaFila fila={fila} dados={dados.fila} escolhida={escolhida} escolher={escolher} />}
          {aba === "tarefas" && (
            <div className="rolar">
              {grupo("Atrasadas", comConcluida(atrasadas, (t) => t.dia < dados.dia))}
              {grupo("Para hoje", comConcluida(paraHoje, (t) => t.dia === dados.dia))}
              {grupo("Próximos 7 dias", comConcluida(proximas, (t) => t.dia > dados.dia && t.dia <= emUmaSemana))}
              {grupo("Mais para frente", comConcluida(depois, (t) => t.dia > emUmaSemana))}
              {parados.length > 0 && (
                <>
                  <h2 className="titulo-grupo" title="Há uma semana ou mais sem registro e sem próxima tarefa">Negócios parados</h2>
                  <ul className="lisa">
                    {parados.map((n) => (
                      <li key={n.id}>
                        <button type="button" className="item" data-item onClick={() => abrir(n.empresaId)}>
                          <span className="forte cortar">{n.empresa}</span>
                          <span className="fraco miudo">{dias(n.paradoHa)}</span>
                          <small className="cortar">{[n.titulo, n.valorCentavos !== null && dinheiro(n.valorCentavos)].filter(Boolean).join(", ")}</small>
                        </button>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {!concluida && tarefas.length + parados.length === 0 && <div className="vazio"><p>Nenhuma tarefa marcada.</p></div>}
            </div>
          )}
        </section>

        {concluida ? (
          <PainelConcluida key={concluida.id} tarefa={concluida} abrir={abrir} voltar={voltar} desfazer={() => desfazer(concluida)}
            seguir={async () => {
              setConcluida(null);
              setEscolhida(null);
              await recarregar();
            }} />
        ) : nada ? <SemNada ir={ir} temNome={estado.preferencias.nomeNegocio !== ""} voltar={voltar} />
          : aba === "conversas" ? (
            doWhatsapp ? <PainelDesconhecida key={whatsapp.desconhecida} nome={whatsapp.desconhecida!} mudou={mudou} foi={(e) => escolher(`r${e}`)} voltar={voltar} />
              : numero ? <PainelNumero key={numero.id} numero={numero} mudou={mudou} foi={(e) => escolher(`r${e}`)} voltar={voltar} />
              : resposta ? <PainelResposta key={resposta.empresaId} resposta={resposta} respondida={respondida} ficar={() => setEscolhida(`r${resposta.empresaId}`)} estado={estado} envia={podeEnviar(dados.aparelho)} modo={dados.aparelho.modo.ligado} sugestoes={sugestoes} mudou={mudou} abrir={abrir} voltar={voltar} />
                : <Vago titulo="Nenhuma conversa em andamento" texto="Quando um cliente responder, a conversa aparece aqui." voltar={voltar} />
          ) : aba === "tarefas" ? (
            tarefa ? <PainelTarefa key={`${tarefa.id}-${tarefa.dia}-${tarefa.hora}-${tarefa.titulo}`} tarefa={tarefa} guardadas={tarefasMudadas} mudou={mudou} concluir={concluir} abrir={abrir} voltar={voltar} />
              : <Vago titulo="Nenhuma tarefa por aqui" texto="As tarefas que você marcar nas empresas aparecem no dia certo." voltar={voltar}>
                  <button type="button" className="botao principal" onClick={() => setNova(true)}>Nova tarefa</button>
                </Vago>
          ) : (
            <PainelMensagem fila={fila} estado={estado} escolhida={escolhida} soltar={(para) => setEscolhida((antes) => (para && antes && !antes.startsWith("m") ? antes : para ?? null))} abrir={abrir} mudou={recarregar} voltar={voltar}
              vazio={dados.fila.enviadas > 0 ? (
                <section className="trabalho">
                  {voltar}
                  <div className="vazio">
                  <span className="redondo"><IconeCerto t={22} /></span>
                  <h2>Mensagens de hoje feitas</h2>
                  <p>Você enviou {dados.fila.enviadas}. {restam(paraResponder, doDia)}</p>
                  <div className="botoes">
                    {paraResponder > 0 && <button type="button" className="botao principal" onClick={() => trocar("conversas")}>Ver respostas</button>}
                    {doDia > 0 && <button type="button" className="botao" onClick={() => trocar("tarefas")}>Ver tarefas</button>}
                  </div>
                  </div>
                </section>
              ) : (
                <Vago titulo="Nenhuma mensagem para hoje" texto={dados.fila.prontas > 0 ? "O limite de hoje já foi usado. Dá para mudar em Configurações, Conversas." : "Ponha empresas em uma campanha para o app preparar as próximas."} voltar={voltar}>
                  <button type="button" className="botao" onClick={() => (dados.fila.prontas > 0 ? ir("configuracoes", "conversas") : ir("campanhas"))}>{dados.fila.prontas > 0 ? "Abrir Configurações" : "Abrir Campanhas"}</button>
                </Vago>
              )} />
          )}
      </div>
      {fila.janela}
      {nova && <FormTarefa empresaId={null} mudou={recarregar} aoFechar={() => setNova(false)} />}
    </section>
  );
}

function restam(respostas: number, tarefas: number): string {
  const partes = [respostas > 0 && `${respostas} ${respostas === 1 ? "resposta" : "respostas"}`, tarefas > 0 && `${tarefas} ${tarefas === 1 ? "tarefa" : "tarefas"}`].filter(Boolean);
  return partes.length > 0 ? `Ainda falta: ${partes.join(" e ")}.` : "Não falta mais nada para hoje.";
}

function Vago({ titulo, texto, voltar, children }: { titulo: string; texto: string; voltar: ReactNode; children?: ReactNode }) {
  return (
    <section className="trabalho">
      {voltar}
      <div className="vazio"><h2>{titulo}</h2><p>{texto}</p>{children}</div>
    </section>
  );
}

/** Quem ainda não tem ninguém em campanha vê por onde começar. */
function SemNada({ ir, temNome, voltar }: { ir: (tela: Destino, pagina?: Pagina) => void; temNome: boolean; voltar: ReactNode }) {
  const { dados: campanhas } = useDados("campanha.listar", {});
  const { dados: empresas } = useDados("empresas.listar", { busca: "", cidade: null, filtro: "todas", inicio: 0, limite: 1 });
  const { dados: negocio } = useDados("meuNegocio.abrir", {});
  const sozinho = saiSozinho(useDados("aparelho.abrir", {}).dados);
  if (!campanhas || !empresas || !negocio) return <section className="trabalho" aria-busy="true" aria-label="Carregando" />;
  if (campanhas.some((c) => c.empresas > 0)) {
    return <Vago titulo="Nada marcado para hoje" texto="As tarefas e os retornos que você marcar nas empresas aparecem aqui no dia certo." voltar={voltar} />;
  }
  const temOferta = negocio.produtos.length > 0 || negocio.sobre.trim() !== "";
  const passos: { tela: Destino; nome: string; ajuda: string; feito: boolean }[] = [
    { tela: "achar", nome: "Ache empresas", ajuda: "Diga o ramo e, se quiser, a cidade. O app busca e dá uma nota para cada uma. Se você já tem uma planilha, importe em Empresas.", feito: empresas.total > 0 },
    { tela: "negocio", nome: "Conte o que você vende", ajuda: "O nome do negócio e o que você oferece. É o que a IA usa.", feito: temNome && temOferta },
    campanhas.length > 0
      ? { tela: "campanhas", nome: "Ponha as empresas na campanha", ajuda: `Escolha quem vai receber a mensagem. Elas aparecem aqui${sozinho ? "" : ", para você ler antes"}.`, feito: false }
      : { tela: "campanhas", nome: "Escreva a primeira mensagem", ajuda: "A mensagem e os retornos formam uma campanha. O app já traz um modelo.", feito: false },
  ];
  const proximo = passos.findIndex((p) => !p.feito);
  return (
    <section className="rolar comecar" aria-labelledby="titulo-comecar">
      <div>
        <h2 id="titulo-comecar" className="destaque">Para começar</h2>
        <p className="fraco" style={{ margin: "8px 0 28px", fontSize: 15 }}>Três passos até a primeira mensagem.{sozinho ? ` ${AVISO_SOZINHO}` : " Nada é enviado sem você."}</p>
        <ol className="lisa">
          {passos.map((p, i) => (
            <li key={p.tela} className="linha">
              <span className={p.feito ? "ordem bom" : "ordem"} aria-hidden="true">{p.feito ? <IconeCerto /> : i + 1}</span>
              <div className="crescer"><span className="forte">{p.nome}</span><small>{p.ajuda}</small></div>
              {p.feito && <span className="bom forte">Feito</span>}
              <button type="button" className={p.feito ? "botao leve" : i === proximo ? "botao principal" : "botao"} aria-label={`${p.feito ? "Ver" : "Abrir"}: ${p.nome}`} onClick={() => ir(p.tela)}>{p.feito ? "Ver" : "Abrir"}</button>
            </li>
          ))}
        </ol>
        <p className="fraco" style={{ marginTop: 20 }}>Quer treinar antes? O <button type="button" className="link" onClick={() => ir("configuracoes", "geral")}>modo de teste</button> manda tudo para um número seu.</p>
      </div>
    </section>
  );
}
