import { useContext, useState } from "react";
import { Campo, Escolha, Formulario, Menu } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { centavos, dinheiro, dinheiroParaCampo } from "../formato";
import { IconePontos } from "../Icones";
import { pedir, type Etapa, type Negocio } from "../ponte";

const MOTIVOS = ["Preço", "Já tem quem faça", "Sem interesse agora", "Parou de responder", "Fechou com outro"] as const;

interface DoNegocio {
  negocio: Negocio;
  etapas: Etapa[];
  mudou: () => unknown;
}

/** Mudar de etapa, ganhar e perder. Ganhar pergunta o valor antes, e perder, o motivo. */
function useEtapa({ negocio, mudou }: Omit<DoNegocio, "etapas">) {
  const [fechando, setFechando] = useState<"ganho" | "perda" | null>(null);
  const tentar = useTentar();
  const mover = async (etapaId: number) => {
    await tentar(() => pedir("negocio.mover", { id: negocio.id, etapaId }));
    void mudou();
  };
  const Janela = fechando === "ganho" ? FormGanho : FormPerda;
  const janela = fechando && <Janela negocio={negocio} mudou={mudou} aoFechar={() => setFechando(null)} />;
  return { mover, ganhar: () => setFechando("ganho"), perder: () => setFechando("perda"), janela };
}

/** Na ficha. Fechar o negócio fica fora da lista de etapas, para não acontecer ao passar por ela com as setas. */
export function EscolhaEtapa({ negocio, etapas, mudou }: DoNegocio) {
  const { mover, ganhar, perder, janela } = useEtapa({ negocio, mudou });
  return (
    <span className="etapa-e-fim">
      <select
        className="campo"
        aria-label={`Etapa de ${negocio.titulo ?? negocio.empresa}`}
        value={negocio.etapaId}
        onChange={(e) => void mover(Number(e.target.value))}
      >
        {etapas.map((e) => <option key={e.id} value={e.id}>{e.nome}</option>)}
      </select>
      <Menu rotulo={`Fechar ${negocio.titulo ?? negocio.empresa}`} opcoes={[
        { nome: "Ganhei", acao: ganhar, tipo: "bom" },
        { nome: "Perdi", acao: perder },
      ]}><IconePontos /></Menu>
      {janela}
    </span>
  );
}

/** No cartão do funil. */
export function MenuEtapa({ negocio, etapas, mudou }: DoNegocio) {
  const { mover, ganhar, perder, janela } = useEtapa({ negocio, mudou });
  return (
    <>
      <Menu rotulo={`Mover ${negocio.empresa}`} opcoes={[
        ...etapas.filter((e) => e.id !== negocio.etapaId).map((e) => ({ nome: `Mover para ${e.nome}`, acao: () => void mover(e.id) })),
        { nome: "Ganhei", acao: ganhar, tipo: "bom", separa: true },
        { nome: "Perdi", acao: perder },
      ]}><IconePontos /></Menu>
      {janela}
    </>
  );
}

const DEPOIS_DE_GANHAR = [{ id: "0", nome: "Não" }, { id: "1", nome: "1 mês" }, { id: "6", nome: "6 meses" }, { id: "12", nome: "1 ano" }] as const;
const DEPOIS_DE_PERDER = [{ id: "0", nome: "Não" }, { id: "3", nome: "3 meses" }, { id: "6", nome: "6 meses" }, { id: "12", nome: "1 ano" }] as const;

function FalarDeNovo<T extends string>({ valor, opcoes, mudar }: { valor: T; opcoes: readonly { id: T; nome: string }[]; mudar: (v: T) => void }) {
  return (
    <div className="campo-bloco">
      <span aria-hidden="true">Marcar uma tarefa para falar de novo?</span>
      <Escolha rotulo="Marcar uma tarefa para falar de novo?" valor={valor} opcoes={opcoes} mudar={mudar} />
    </div>
  );
}

function FormGanho({ negocio, mudou, aoFechar }: { negocio: Negocio; mudou: () => unknown; aoFechar: () => void }) {
  const [valor, setValor] = useState(dinheiroParaCampo(negocio.valorCentavos));
  const [meses, setMeses] = useState<(typeof DEPOIS_DE_GANHAR)[number]["id"]>("0");
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  return (
    <Formulario
      titulo={`${negocio.empresa} fechou`}
      botao="Marcar como ganho"
      aoFechar={aoFechar}
      enviar={async () => {
        const valorCentavos = centavos(valor);
        if (valorCentavos === undefined) throw new Error("Escreva o valor como 1.500,00.");
        await pedir("negocio.fechar", { id: negocio.id, ganho: true, motivo: "", valorCentavos, falarEmMeses: Number(meses) || null });
        avisar({
          texto: `${negocio.empresa} foi para Ganhos. As mensagens dela saíram da fila.`,
          desfazer: () => void tentar(() => pedir("negocio.reabrir", { id: negocio.id })).then(mudou),
          nomeDesfazer: "Reabrir",
        });
        void mudou();
      }}
    >
      <Campo rotulo="Valor da venda (R$)" valor={valor} mudar={setValor} dica="1.500,00" foco />
      <FalarDeNovo valor={meses} opcoes={DEPOIS_DE_GANHAR} mudar={setMeses} />
    </Formulario>
  );
}

function FormPerda({ negocio, mudou, aoFechar }: { negocio: Negocio; mudou: () => unknown; aoFechar: () => void }) {
  const [motivo, setMotivo] = useState("");
  const [meses, setMeses] = useState<(typeof DEPOIS_DE_PERDER)[number]["id"]>("0");
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  return (
    <Formulario
      titulo={`Por que ${negocio.empresa} não fechou?`}
      botao="Marcar como perdido"
      aoFechar={aoFechar}
      enviar={async () => {
        await pedir("negocio.fechar", { id: negocio.id, ganho: false, motivo, valorCentavos: null, falarEmMeses: Number(meses) || null });
        avisar({
          texto: `${negocio.empresa} foi para Perdidos. As mensagens dela saíram da fila.`,
          desfazer: () => void tentar(() => pedir("negocio.reabrir", { id: negocio.id })).then(mudou),
          nomeDesfazer: "Reabrir",
        });
        void mudou();
      }}
    >
      <div className="botoes" role="group" aria-label="Motivos comuns">
        {MOTIVOS.map((m) => (
          <button key={m} type="button" className="botao" aria-pressed={motivo === m} onClick={() => setMotivo(m)}>{m}</button>
        ))}
      </div>
      <Campo rotulo="Motivo" valor={motivo} mudar={setMotivo} foco />
      <FalarDeNovo valor={meses} opcoes={DEPOIS_DE_PERDER} mudar={setMeses} />
    </Formulario>
  );
}

export function FormNegocio({ negocio, empresaId, etapas, mudou, aoFechar }: {
  negocio?: Negocio;
  empresaId: number;
  etapas: Etapa[];
  mudou: () => unknown;
  aoFechar: () => void;
}) {
  const [titulo, setTitulo] = useState(negocio?.titulo ?? "");
  const [valor, setValor] = useState(dinheiroParaCampo(negocio?.valorCentavos ?? null));
  const [etapa, setEtapa] = useState(String(negocio?.etapaId ?? etapas[0]?.id ?? ""));
  const [apagando, setApagando] = useState(false);
  const aberto = !negocio || negocio.situacao === "aberto";
  // O que está em Meu negócio aparece como sugestão, e o preço vem junto se o valor estiver vazio.
  const produtos = useDados("meuNegocio.abrir", {}).dados?.produtos ?? [];
  const escolherTitulo = (novo: string) => {
    setTitulo(novo);
    const preco = produtos.find((p) => p.nome === novo)?.precoCentavos;
    if (preco && !valor.trim()) setValor(dinheiroParaCampo(preco));
  };
  if (apagando && negocio) {
    return (
      <Formulario key="apagar" titulo="Apagar este negócio?" botao="Apagar negócio" perigo aoFechar={aoFechar}
        enviar={async () => { await pedir("negocio.apagar", { id: negocio.id }); void mudou(); }}>
        <p>{[negocio.titulo ?? "Sem descrição", negocio.valorCentavos !== null && dinheiro(negocio.valorCentavos)].filter(Boolean).join(", ")}. O histórico da empresa fica. Não dá para desfazer.</p>
      </Formulario>
    );
  }
  return (
    <Formulario
      key="editar"
      naPonta={negocio && <button type="button" className="botao leve na-ponta" onClick={() => setApagando(true)}>Apagar negócio</button>}
      titulo={negocio ? "Editar negócio" : "Novo negócio"}
      botao="Salvar"
      aoFechar={aoFechar}
      enviar={async () => {
        const valorCentavos = centavos(valor);
        if (valorCentavos === undefined) throw new Error("Escreva o valor como 1.500,00.");
        await pedir("negocio.salvar", {
          id: negocio?.id ?? null,
          negocio: { empresaId, titulo, valorCentavos, etapaId: aberto ? Number(etapa) : null },
        });
        void mudou();
      }}
    >
      <Campo rotulo="O que está vendendo" valor={titulo} mudar={escolherTitulo} opcoes={produtos.map((p) => p.nome)} dica="Ex.: Manutenção mensal" foco />
      <div className="lado-a-lado">
        <Campo rotulo="Valor (R$)" valor={valor} mudar={setValor} dica="1.500,00" />
        {aberto && (
          <div className="campo-bloco">
            <label htmlFor="etapa-negocio">Etapa</label>
            <select id="etapa-negocio" className="campo" value={etapa} onChange={(e) => setEtapa(e.target.value)}>
              {etapas.map((e) => <option key={e.id} value={e.id}>{e.nome}</option>)}
            </select>
          </div>
        )}
      </div>
    </Formulario>
  );
}
