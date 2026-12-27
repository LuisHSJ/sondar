import { useContext, useState, type ReactNode } from "react";
import { Campo } from "../componentes";
import { Avisar, useTentar } from "../dados";
import { daquiA, dia, diaCurto } from "../formato";
import { pedir, type Ficha } from "../ponte";

const DIAS = [{ nome: "Amanhã", n: 1 }, { nome: "3 dias", n: 3 }, { nome: "1 semana", n: 7 }] as const;

/** Só vale perguntar por quem ainda está em negociação e não tem nada marcado, nem a mensagem de uma campanha. */
export const faltaPasso = (f: Ficha) => f.tarefas.length === 0 && f.campanhas.every((c) => c.pausada) && f.bloqueadaEm === null && f.negocios.some((n) => n.situacao === "aberto");

/** Marca a próxima tarefa da empresa em um clique. */
export function EscolherPasso({ empresaId, titulo, lado, mudou }: { empresaId: number; titulo: string; lado: ReactNode; mudou: () => unknown }) {
  const [oQue, setOQue] = useState("Retomar o contato");
  const [outro, setOutro] = useState(false);
  const [quando, setQuando] = useState(daquiA(2));
  const [hora, setHora] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const marcar = async (em: string, as: string | null) => {
    setOcupado(true);
    if (await tentar(() => pedir("tarefa.salvar", { id: null, empresaId, titulo: oQue, dia: em, hora: as }))) {
      avisar({ texto: `"${oQue.trim()}" marcado para ${dia(em)}.` });
      await mudou();
    }
    setOcupado(false);
  };
  const vazio = ocupado || !oQue.trim();
  return (
    <section className="proximo" aria-label={titulo}>
      <header><h3 className="crescer">{titulo}</h3>{lado}</header>
      <input className="campo" aria-label="O que fazer" maxLength={300} value={oQue} onChange={(e) => setOQue(e.target.value)} />
      <div className="dias">
        {DIAS.map(({ nome, n }) => (
          <button key={n} type="button" className="botao" disabled={vazio} onClick={() => void marcar(daquiA(n), null)}>
            <span className="forte">{nome}</span>{" "}<small>{diaCurto(daquiA(n))}</small>
          </button>
        ))}
        <button type="button" className="botao" disabled={ocupado} aria-expanded={outro} onClick={() => setOutro(!outro)}>
          <span className="forte">Outro dia</span>{" "}<small>escolher</small>
        </button>
      </div>
      {outro && (
        <div className="outro-dia">
          <Campo rotulo="Dia" tipo="date" valor={quando} mudar={setQuando} />
          <Campo rotulo="Hora (opcional)" tipo="time" valor={hora} mudar={setHora} />
          <button type="button" className="botao principal" disabled={vazio || !quando} onClick={() => void marcar(quando, hora || null)}>Marcar</button>
        </div>
      )}
    </section>
  );
}
