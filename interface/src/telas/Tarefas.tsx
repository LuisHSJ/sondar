import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Campo, Escolha, Formulario, OpcoesDeEmpresa } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { daquiA, dia, diaLocal } from "../formato";
import { pedir, type Tarefa } from "../ponte";
import type { TarefaMudada } from "../rascunhos";
import { IconeCerto } from "../Icones";
import { EscolherPasso, faltaPasso } from "./ProximoPasso";
import { HistoricoDe, ResumoDaFicha } from "./Resposta";

/** `perguntar`: recebe a tarefa quando a empresa fica sem próximo passo, no lugar do aviso. */
export function useConcluir(mudou: () => unknown, perguntar?: (t: Tarefa) => void) {
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  return async (t: Tarefa) => {
    if (!(await tentar(() => pedir("tarefa.concluir", { id: t.id, feita: true })))) return;
    if (perguntar && t.empresaId !== null) {
      // A tarefa já foi concluída: se a ficha não abrir, só não há pergunta.
      const ficha = await pedir("empresa.abrir", { id: t.empresaId }).catch(() => null);
      if (ficha && faltaPasso(ficha)) {
        perguntar(t);
        void mudou();
        return;
      }
    }
    avisar({
      texto: `"${t.titulo}" concluída.`,
      desfazer: () => void tentar(() => pedir("tarefa.concluir", { id: t.id, feita: false })).then(mudou),
    });
    void mudou();
  };
}

/** Apaga e oferece a volta, com a tarefa como estava. */
function useApagarTarefa(mudou: () => unknown) {
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  return (t: Tarefa) => tentar(async () => {
    const apagada = await pedir("tarefa.apagar", { id: t.id });
    avisar({ texto: `"${t.titulo}" apagada.`, desfazer: () => void tentar(() => pedir("tarefa.voltar", { tarefa: apagada })).then(mudou) });
  });
}

const quandoE = (t: Tarefa) => [dia(t.dia), t.hora, t.porRegra && "criada por uma regra"].filter(Boolean).join(", ");

/** As tarefas de uma empresa, na ficha. */
export function ListaTarefas({ tarefas, mudou }: { tarefas: Tarefa[]; mudou: () => unknown }) {
  const [editando, setEditando] = useState<Tarefa | null>(null);
  const concluir = useConcluir(mudou);
  const hoje = diaLocal();
  return (
    <>
      <ul className="lisa">
        {tarefas.map((t) => (
          <li key={t.id} className="linha">
            <input type="checkbox" checked={false} aria-label={`Concluir: ${t.titulo}`} onChange={() => void concluir(t)} />
            <span className="crescer">{t.titulo}<small className={t.dia < hoje ? "tarde" : undefined}>{t.dia < hoje && "Atrasada, "}{quandoE(t)}</small></span>
            <button type="button" className="link" aria-label={`Editar: ${t.titulo}`} onClick={() => setEditando(t)}>Editar</button>
          </li>
        ))}
      </ul>
      {editando && (
        <FormTarefa tarefa={editando} empresaId={editando.empresaId} mudou={mudou} aoFechar={() => setEditando(null)} />
      )}
    </>
  );
}

function useCampos(tarefa: Tarefa | undefined, mudada?: TarefaMudada) {
  const [titulo, setTitulo] = useState(mudada?.titulo ?? tarefa?.titulo ?? "");
  const [quando, setQuando] = useState(mudada?.quando ?? tarefa?.dia ?? daquiA(1));
  const [hora, setHora] = useState(mudada?.hora ?? tarefa?.hora ?? "");
  const campos = (foco: boolean) => (
    <>
      <Campo rotulo="O que fazer" valor={titulo} mudar={setTitulo} dica="Ex.: Ligar para saber do orçamento" foco={foco} />
      <div className="campo-bloco">
        <span className="rotulo" aria-hidden="true">Quando</span>
        <Escolha rotulo="Quando" valor={quando} mudar={setQuando} opcoes={[
          { id: daquiA(0), nome: "Hoje" }, { id: daquiA(1), nome: "Amanhã" }, { id: daquiA(3), nome: "Em 3 dias" }, { id: daquiA(7), nome: "Em 1 semana" },
        ]} />
      </div>
      <div className="lado-a-lado">
        <Campo rotulo="Dia" tipo="date" valor={quando} mudar={setQuando} />
        <Campo rotulo="Hora (opcional)" tipo="time" valor={hora} mudar={setHora} />
      </div>
    </>
  );
  const mudaram = titulo !== tarefa?.titulo || quando !== tarefa.dia || hora !== (tarefa.hora ?? "");
  const salvar = (empresaId: number | null) =>
    pedir("tarefa.salvar", { id: tarefa?.id ?? null, empresaId, titulo, dia: quando, hora: hora || null });
  return { campos, mudaram, salvar, agora: { titulo, quando, hora } };
}

export function FormTarefa({ tarefa, empresaId, mudou, aoFechar }: {
  tarefa?: Tarefa;
  empresaId: number | null;
  mudou: () => unknown;
  aoFechar: () => void;
}) {
  const { campos, salvar } = useCampos(tarefa);
  const [escolhida, setEscolhida] = useState<number | null>(null);
  const [busca, setBusca] = useState("");
  const apagarTarefa = useApagarTarefa(mudou);
  const apagar = async () => {
    if (!(await apagarTarefa(tarefa!))) return;
    void mudou();
    aoFechar();
  };
  return (
    <Formulario
      titulo={tarefa ? "Editar tarefa" : "Nova tarefa"}
      botao="Salvar"
      aoFechar={aoFechar}
      naPonta={tarefa && <button type="button" className="botao leve na-ponta" onClick={() => void apagar()}>Apagar tarefa</button>}
      enviar={async () => {
        if (busca.trim() && escolhida === null) throw new Error("Escolha o cliente na lista, ou apague o nome para salvar sem cliente.");
        await salvar(empresaId ?? escolhida);
        void mudou();
      }}
    >
      {campos(true)}
      {!tarefa && empresaId === null && <DeQuem busca={busca} buscar={setBusca} escolhida={escolhida} escolher={setEscolhida} />}
    </Formulario>
  );
}

/** De qual empresa é a tarefa nova. Pode ser de nenhuma. */
function DeQuem({ busca, buscar, escolhida, escolher }: { busca: string; buscar: (texto: string) => void; escolhida: number | null; escolher: (id: number | null) => void }) {
  const { dados } = useDados("empresas.listar", { busca: busca.trim(), cidade: null, filtro: "todas", inicio: 0, limite: 5 });
  return (
    <>
      <Campo rotulo="De qual cliente? (opcional)" valor={busca} dica="Procurar por nome, pessoa ou telefone" mudar={(v) => {
        buscar(v);
        escolher(null);
      }} />
      {busca.trim() && <OpcoesDeEmpresa itens={dados?.itens.map((e) => ({ id: e.id, nome: e.nome, detalhe: e.cidade }))} escolhida={escolhida} escolher={escolher} vazio="Nenhuma empresa encontrada." />}
    </>
  );
}

/** A tarefa escolhida em Hoje, para mudar ali mesmo. */
export function PainelTarefa({ tarefa: t, guardadas, mudou, concluir, abrir, voltar }: {
  tarefa: Tarefa;
  /** O que ficou sem salvar em cada tarefa volta quando a pessoa volta a ela. */
  guardadas: Map<number, TarefaMudada>;
  mudou: () => Promise<void>;
  concluir: (t: Tarefa) => Promise<void>;
  abrir: (empresa: number) => void;
  voltar: ReactNode;
}) {
  const { campos, mudaram, salvar, agora } = useCampos(t, guardadas.get(t.id));
  useEffect(() => {
    if (mudaram) guardadas.set(t.id, agora);
    else guardadas.delete(t.id);
  });
  const [ocupado, setOcupado] = useState(false);
  const tentar = useTentar();
  const apagar = useApagarTarefa(mudou);
  const fazer = async (acao: () => Promise<unknown>) => {
    setOcupado(true);
    await tentar(acao);
    await mudou();
    setOcupado(false);
  };
  return (
    <section className="trabalho" aria-label="Tarefa">
      {voltar}
      <header className="trabalho-topo">
        <div className="crescer">
          <h2 className="cortar">{t.titulo}</h2>
          <p className="fraco">{[t.empresa, quandoE(t)].filter(Boolean).join(" · ")}</p>
        </div>
        {t.empresaId !== null && <button type="button" className="botao leve" onClick={() => abrir(t.empresaId!)}>Ver ficha</button>}
      </header>
      <div className="corpo">
        <div className="folha">
          <div className="formulario">{campos(false)}</div>
          {t.empresaId !== null && <HistoricoDe id={t.empresaId} />}
        </div>
        {t.empresaId !== null && <DaEmpresa id={t.empresaId} />}
      </div>
      <footer className="pe">
        <button type="button" className="botao principal" disabled={ocupado} onClick={() => void concluir(t)}>Concluir tarefa</button>
        <button type="button" className="botao" disabled={ocupado || !mudaram} onClick={() => void fazer(async () => { await salvar(t.empresaId); guardadas.delete(t.id); })}>Salvar mudanças</button>
        <button type="button" className="botao leve direita" disabled={ocupado} onClick={() => void fazer(() => apagar(t))}>Apagar tarefa</button>
      </footer>
    </section>
  );
}

/** A tarefa que acabou de ser concluída, em Hoje: a hora de marcar o que vem depois. */
export function PainelConcluida({ tarefa: t, seguir, desfazer, abrir, voltar }: {
  tarefa: Tarefa;
  /** Fecha a pergunta e vai para a próxima tarefa. */
  seguir: () => unknown;
  desfazer: () => unknown;
  abrir: (empresa: number) => void;
  voltar: ReactNode;
}) {
  const titulo = useRef<HTMLHeadingElement>(null);
  // O botão clicado sumiu: o foco vem para cá, e não direto num botão que já marcaria.
  useEffect(() => titulo.current?.focus(), []);
  const empresa = t.empresaId!;
  return (
    <section className="trabalho" aria-label="Tarefa concluída">
      {voltar}
      <header className="trabalho-topo">
        <span className="feita"><IconeCerto /></span>
        <div className="crescer">
          <h2 className="cortar" tabIndex={-1} ref={titulo}>{t.titulo}</h2>
          <p className="fraco">{[t.empresa, "concluída agora"].filter(Boolean).join(" · ")}</p>
        </div>
        <button type="button" className="botao leve" onClick={() => abrir(empresa)}>Ver ficha</button>
      </header>
      <div className="corpo">
        <div className="folha">
          <EscolherPasso empresaId={empresa} titulo="Qual é o próximo passo?" mudou={seguir}
            lado={<button type="button" className="botao leve pequeno" onClick={() => void seguir()}>Nada por agora</button>} />
          <HistoricoDe id={empresa} />
        </div>
        <DaEmpresa id={empresa} />
      </div>
      <footer className="pe">
        <button type="button" className="botao" onClick={() => void seguir()}>Ir para a próxima tarefa</button>
        <button type="button" className="botao leve direita" onClick={() => void desfazer()}>Desfazer</button>
      </footer>
    </section>
  );
}

function DaEmpresa({ id }: { id: number }) {
  return <ResumoDaFicha ficha={useDados("empresa.abrir", { id }).dados} />;
}
