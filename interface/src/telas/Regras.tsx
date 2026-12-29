import { useContext, useEffect, useRef, useState } from "react";
import { Falha } from "../componentes";
import { Avisar, useTentar } from "../dados";
import { dias, plural } from "../formato";
import { IconeApagar } from "../Icones";
import { pedir, type PainelDeRegras, type QualRegra, type Regra } from "../ponte";

const REGRAS: readonly { id: QualRegra; nome: string; antes: string; prazos: readonly number[]; tarefas: readonly string[] }[] = [
  { id: "parado", nome: "Negócio parado", antes: "Quando um negócio ficar parado por", prazos: [3, 7, 15], tarefas: ["Retomar o contato", "Ligar", "Mandar um exemplo"] },
  { id: "proposta", nome: "Proposta sem resposta", antes: "Quando uma proposta ficar sem resposta por", prazos: [2, 3, 5], tarefas: ["Perguntar se ficou dúvida", "Ligar", "Oferecer outro prazo"] },
  { id: "reuniao", nome: "Reunião registrada", antes: "Quando você registrar uma reunião", prazos: [], tarefas: ["Mandar a proposta", "Agradecer a conversa"] },
];
/** Quantos nomes cabem na frase. */
const NOMES = 4;

function nomes(lista: string[]): string {
  if (lista.length > NOMES) return `${lista.slice(0, NOMES).join(", ")} e mais ${lista.length - NOMES}`;
  return lista.length > 1 ? `${lista.slice(0, -1).join(", ")} e ${lista.at(-1)}` : lista[0] ?? "";
}

/** O valor guardado aparece mesmo que não seja um dos oferecidos. */
const com = <T,>(opcoes: readonly T[], atual: T) => (opcoes.includes(atual) ? opcoes : [...opcoes, atual]);

export function PainelRegras({ painel, erro, tentarDeNovo, mudou, aoFechar }: {
  painel: PainelDeRegras | null;
  erro: string | null;
  tentarDeNovo: () => Promise<void>;
  mudou: () => Promise<unknown>;
  aoFechar: () => void;
}) {
  const [salvando, setSalvando] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const titulo = useRef<HTMLHeadingElement>(null);
  useEffect(() => titulo.current?.focus(), []);

  const mudar = async (id: QualRegra, mudanca: Partial<Regra>) => {
    if (!painel || salvando) return;
    const antes = painel.regras;
    setSalvando(true);
    await tentar(async () => {
      const { criadas } = await pedir("regras.salvar", { regras: { ...antes, [id]: { ...antes[id], ...mudanca } }, desfazer: [] });
      if (criadas.length > 0) {
        avisar({
          texto: `${plural(criadas.length, "tarefa criada", "tarefas criadas")} pela regra.`,
          chave: "regras",
          desfazer: () => void tentar(() => pedir("regras.salvar", { regras: antes, desfazer: criadas })).then(mudou),
        });
      }
      await mudou();
    });
    setSalvando(false);
  };

  return (
    <aside className="regras" aria-labelledby="titulo-regras" onKeyDown={(e) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      aoFechar();
    }}>
      <header>
        <h2 id="titulo-regras" ref={titulo} tabIndex={-1}>Regras</h2>
        <button type="button" className="botao icone leve" aria-label="Fechar regras" onClick={aoFechar}><IconeApagar /></button>
      </header>
      <p className="fraco">Criam tarefas em Hoje, só para quem está sem próximo passo. Nenhuma envia mensagem.</p>
      {erro && <Falha erro={erro} tentar={tentarDeNovo} />}
      {painel && REGRAS.map(({ id, nome, antes, prazos, tarefas }) => {
        const r = painel.regras[id];
        const agora = painel.agora[id];
        return (
          <section key={id} className="regra" aria-label={nome}>
            <div>
              <p className="regra-frase">
                {antes}
                {prazos.length > 0 && <>{" "}
                  <select className="campo" aria-label={`${nome}: prazo`} value={r.dias} onChange={(e) => void mudar(id, { dias: Number(e.target.value) })}>
                    {com(prazos, r.dias).map((d) => <option key={d} value={d}>{dias(d)}</option>)}
                  </select></>}
                {", criar a tarefa "}
                <select className="campo" aria-label={`${nome}: tarefa`} value={r.tarefa} onChange={(e) => void mudar(id, { tarefa: e.target.value })}>
                  {com(tarefas, r.tarefa).map((t) => <option key={t}>{t}</option>)}
                </select>
              </p>
              <small>{id === "proposta" && !painel.temProposta ? "O seu funil não tem uma etapa com o nome Proposta."
                : agora.length === 0 ? (r.ligada ? "Ligada. Nenhum negócio esperando tarefa agora." : "Nenhum negócio nessa situação agora.")
                : `Se ligar, cria tarefa agora para ${plural(agora.length, "negócio", "negócios")}: ${nomes(agora)}.`}</small>
            </div>
            <input type="checkbox" role="switch" className="chave" aria-label={`Ligar: ${nome}`} checked={r.ligada} onChange={(e) => void mudar(id, { ligada: e.target.checked })} />
          </section>
        );
      })}
    </aside>
  );
}
