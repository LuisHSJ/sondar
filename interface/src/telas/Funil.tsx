import { useContext, useEffect, useRef, useState } from "react";
import { Abas, Escolha, Falha, Formulario, useVizinhas, type Vizinhas } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { dia, diaLocal, dias, dinheiro, plural, quando } from "../formato";
import { IconeApagar, IconeDescer, IconeDia, IconeRelogio, IconeSubir } from "../Icones";
import { pedir, type Etapa, type Negocio, type Situacao } from "../ponte";
import { MenuEtapa } from "./Negocios";
import { PainelRegras } from "./Regras";

const SITUACOES: readonly { id: Situacao; nome: string }[] = [
  { id: "aberto", nome: "Abertos" },
  { id: "ganho", nome: "Ganhos" },
  { id: "perdido", nome: "Perdidos" },
];

const soma = (negocios: Negocio[]) => negocios.reduce((t, n) => t + (n.valorCentavos ?? 0), 0);

export function Funil({ abrir, versao, aberta, listar, mexeu }: {
  abrir: (empresa: number) => void;
  /** Muda quando a ficha aberta muda. */
  versao: number;
  aberta: number | null;
  listar: (v: Vizinhas | null) => void;
  /** O quadro mudou um negócio, e a ficha aberta pode ser dele. */
  mexeu: () => void;
}) {
  const [situacao, setSituacao] = useState<Situacao>("aberto");
  const { dados, erro, recarregar } = useDados("funil.abrir", { situacao });
  const [editando, setEditando] = useState(false);
  const { dados: regras, erro: erroRegras, recarregar: verRegras } = useDados("regras.abrir", {});
  const [vendoRegras, setVendoRegras] = useState(false);
  const botaoRegras = useRef<HTMLButtonElement>(null);
  const ligadas = regras ? Object.values(regras.regras).filter((r) => r.ligada).length : 0;
  const fechada = aberta === null;
  useEffect(() => {
    void recarregar();
    void verRegras();
  }, [versao, fechada, recarregar, verRegras]);
  const mudou = async () => {
    void verRegras();
    await recarregar();
    mexeu();
  };
  // Ao trocar a aba, os dados antigos ainda estão aqui por um instante.
  const negocios = dados?.negocios.filter((n) => n.situacao === situacao) ?? [];
  // No quadro, as setas descem uma etapa e passam para a seguinte.
  const semPasso = situacao === "aberto" ? negocios.filter((n) => n.proximaTarefa === null && n.proximaMensagem === null) : [];
  const [soSemPasso, setSoSemPasso] = useState(false);
  // Marcou o último: o quadro volta inteiro.
  const filtrando = soSemPasso && semPasso.length > 0;
  const noQuadro = filtrando ? semPasso : negocios;
  const caminho = situacao === "aberto" ? dados?.etapas.flatMap((e) => noQuadro.filter((n) => n.etapaId === e.id)) ?? [] : negocios;
  useVizinhas(listar, caminho.map((n) => n.empresaId));

  const [um, varios] = { aberto: ["negócio aberto", "negócios abertos"], ganho: ["ganho", "ganhos"], perdido: ["perdido", "perdidos"] }[situacao] as [string, string];

  return (
    <section className="tela" aria-labelledby="titulo-funil">
      <header className="barra topo funil-topo">
        <h1 id="titulo-funil">Funil</h1>
        {dados && <span className="fraco">{plural(negocios.length, um, varios)}, {dinheiro(soma(negocios))}</span>}
        {semPasso.length > 0 && (
          <button type="button" className="botao pequeno" aria-pressed={filtrando} title={filtrando ? "Mostrar todos" : "Mostrar só estes"} onClick={() => setSoSemPasso(!filtrando)}>
            <IconeRelogio t={14} />{semPasso.length} sem próximo passo
          </button>
        )}
        <span className="crescer" />
        <Escolha rotulo="Situação" valor={situacao} opcoes={SITUACOES} mudar={setSituacao} />
        <button ref={botaoRegras} type="button" className="botao leve" aria-pressed={vendoRegras && fechada} aria-label={ligadas === 0 ? undefined : `Regras: ${plural(ligadas, "ligada", "ligadas")}`} disabled={!fechada} onClick={() => setVendoRegras(!vendoRegras)}>
          {ligadas === 0 ? "Regras" : `Regras: ${ligadas}`}
        </button>
        <button type="button" className="botao leve" disabled={!dados} onClick={() => setEditando(true)}>Editar etapas</button>
      </header>
      {erro && <Falha erro={erro} tentar={recarregar} />}
      <div className="funil-corpo">
        <div className="funil-meio">
          {dados && situacao === "aberto" && negocios.length === 0 && (
            <p className="na-tela fraco">Nenhum negócio aberto. Abra uma empresa e clique em "Novo negócio" para ela aparecer aqui.</p>
          )}
          {dados && (situacao === "aberto"
            ? <Quadro etapas={dados.etapas} negocios={noQuadro} aberta={aberta} abrir={abrir} mudou={mudou} />
            : <Fechados negocios={negocios} perdidos={situacao === "perdido"} aberta={aberta} abrir={abrir} mudou={mudou} />)}
        </div>
        {vendoRegras && fechada && (
          <PainelRegras painel={regras} erro={erroRegras} tentarDeNovo={verRegras} mudou={mudou} aoFechar={() => {
            setVendoRegras(false);
            botaoRegras.current?.focus();
          }} />
        )}
      </div>
      {editando && dados && (
        <FormEtapas etapas={dados.etapas} mudou={mudou} aoFechar={() => setEditando(false)} />
      )}
    </section>
  );
}

/** Quantos cartões cada etapa mostra de início. */
const POR_ETAPA = 40;
/** Uma semana ou mais sem registro já pede atenção, como em Hoje. */
const PARADO = 7;

function Quadro({ etapas, negocios, aberta, abrir, mudou }: {
  etapas: Etapa[];
  negocios: Negocio[];
  aberta: number | null;
  abrir: (empresa: number) => void;
  mudou: () => unknown;
}) {
  const [arrastando, setArrastando] = useState<number | null>(null);
  const [sobre, setSobre] = useState<number | null>(null);
  const [inteiras, setInteiras] = useState<ReadonlySet<number>>(new Set());
  // Só em janela estreita, onde cabe uma etapa por vez.
  const [escolhida, setEscolhida] = useState<number | null>(null);
  const visivel = etapas.find((e) => e.id === escolhida) ?? etapas.find((e) => negocios.some((n) => n.etapaId === e.id)) ?? etapas[0];
  const tentar = useTentar();
  const hoje = diaLocal();

  const quadro = useRef<HTMLDivElement>(null);
  /** O cartão muda de coluna e perde o foco: ele volta para o mesmo cartão, ou para o primeiro se o negócio fechou. */
  const depoisDeMover = async (id: number) => {
    await mudou();
    requestAnimationFrame(() => {
      if (document.activeElement && document.activeElement !== document.body) return;
      (quadro.current?.querySelector<HTMLElement>(`[data-negocio="${id}"] .nome`) ?? quadro.current?.querySelector<HTMLElement>(".cartao .nome"))?.focus();
    });
  };

  const soltar = async (etapaId: number) => {
    const id = arrastando;
    setArrastando(null);
    setSobre(null);
    if (id === null || negocios.find((n) => n.id === id)?.etapaId === etapaId) return;
    await tentar(() => pedir("negocio.mover", { id, etapaId }));
    void mudou();
  };

  const estado = (n: Negocio) => {
    const atrasada = n.proximaTarefa !== null && n.proximaTarefa < hoje;
    const tarde = n.proximaTarefa ? atrasada : n.proximaMensagem === null && n.paradoHa >= PARADO;
    return (
      <p className={tarde ? "cartao-pe tarde" : "cartao-pe fraco"}>
        {n.proximaTarefa ?? n.proximaMensagem ? <IconeDia t={13} /> : <IconeRelogio t={13} />}
        {n.proximaTarefa ? <span>{atrasada ? "Tarefa atrasada," : "Tarefa"} {dia(n.proximaTarefa)}{n.tarefaDaRegra && <>: {n.tarefaDaRegra}<small>Criada por uma regra</small></>}</span>
          : n.proximaMensagem ? <span>{n.proximaMensagem <= hoje ? "Mensagem na fila" : `Mensagem ${dia(n.proximaMensagem)}`}</span>
          : <span>Sem tarefa, {n.paradoHa === 0 ? "movimentado hoje" : `parado há ${dias(n.paradoHa)}`}</span>}
      </p>
    );
  };

  return (
    <>
      <Abas className="funil-abas" rotulo="Etapa" valor={String(visivel?.id)} mudar={(id) => setEscolhida(Number(id))}
        opcoes={etapas.map((e) => ({ id: String(e.id), nome: e.nome, conta: negocios.filter((n) => n.etapaId === e.id).length }))} />
      <div className="quadro" ref={quadro}>
        {etapas.map((e) => {
          const daqui = negocios.filter((n) => n.etapaId === e.id);
          const mostrados = inteiras.has(e.id) ? daqui : daqui.slice(0, POR_ETAPA);
          return (
            <section
              key={e.id}
              className={["coluna", sobre === e.id && "sobre", e === visivel && "escolhida"].filter(Boolean).join(" ")}
              aria-label={e.nome}
              onDragOver={(ev) => {
                if (arrastando === null) return;
                ev.preventDefault();
                setSobre(e.id);
              }}
              onDragLeave={(ev) => !ev.currentTarget.contains(ev.relatedTarget as Node | null) && setSobre(null)}
              onDrop={(ev) => {
                ev.preventDefault();
                void soltar(e.id);
              }}
            >
              <header>
                <h2>{e.nome} <span className="fraco" style={{ fontWeight: 400 }}>{daqui.length}</span></h2>
                <p>{daqui.length > 0 ? dinheiro(soma(daqui)) : "Nenhum negócio"}</p>
              </header>
              <ul>
                {mostrados.map((n) => (
                  <li
                    key={n.id}
                    className={["cartao", arrastando === n.id && "indo", aberta === n.empresaId && "aqui"].filter(Boolean).join(" ")}
                    data-negocio={n.id}
                    draggable
                    onDragStart={(ev) => {
                      ev.dataTransfer.effectAllowed = "move";
                      ev.dataTransfer.setData("text/plain", n.empresa);
                      setArrastando(n.id);
                    }}
                    onDragEnd={() => {
                      setArrastando(null);
                      setSobre(null);
                    }}
                  >
                    <button type="button" className="nome forte cortar" title={n.empresa} data-item aria-current={aberta === n.empresaId || undefined} onClick={() => abrir(n.empresaId)}>{n.empresa}</button>
                    <MenuEtapa negocio={n} etapas={etapas} mudou={() => depoisDeMover(n.id)} />
                    {n.titulo && <p className="fraco cortar" title={n.titulo}>{n.titulo}</p>}
                    {n.valorCentavos !== null && <p className="cartao-valor">{dinheiro(n.valorCentavos)}</p>}
                    {estado(n)}
                  </li>
                ))}
                {mostrados.length < daqui.length && (
                  <li><button type="button" className="botao leve" onClick={() => setInteiras(new Set(inteiras).add(e.id))}>Mostrar mais {daqui.length - mostrados.length}</button></li>
                )}
              </ul>
            </section>
          );
        })}
      </div>
    </>
  );
}

function Fechados({ negocios, perdidos, aberta, abrir, mudou }: { negocios: Negocio[]; perdidos: boolean; aberta: number | null; abrir: (empresa: number) => void; mudou: () => unknown }) {
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const reabrir = async (n: Negocio) => {
    if (await tentar(() => pedir("negocio.reabrir", { id: n.id }))) avisar({ texto: `${n.empresa} voltou para o funil, em Abertos.` });
    await mudou();
  };
  if (negocios.length === 0) return <div className="vazio"><p>{perdidos ? "Nenhum negócio perdido." : "Nenhum negócio ganho ainda."}</p></div>;
  return (
    <div className="rolar" style={{ borderTop: "1px solid var(--borda)" }}>
      <table className="tabela">
        <thead>
          <tr>
            <th scope="col" style={{ width: "26%" }}>Empresa</th>
            <th scope="col">Negócio</th>
            {perdidos && <th scope="col">Motivo</th>}
            <th scope="col" className="numero" style={{ width: "13%" }}>Valor</th>
            <th scope="col" style={{ width: "18%" }}>Quando</th>
            <th scope="col" style={{ width: 84 }}><span className="so-leitor">Ação</span></th>
          </tr>
        </thead>
        <tbody>
          {negocios.map((n) => (
            <tr key={n.id} className={aberta === n.empresaId ? "aqui" : undefined}>
              <th scope="row"><button type="button" className="nome cortar" data-item aria-current={aberta === n.empresaId || undefined} onClick={() => abrir(n.empresaId)}>{n.empresa}</button></th>
              <td className="cortar">{n.titulo ?? "Sem descrição"}</td>
              {perdidos && <td className="cortar fraco" title={n.motivoPerda ?? undefined}>{n.motivoPerda}</td>}
              <td className="numero">{n.valorCentavos !== null && dinheiro(n.valorCentavos)}</td>
              <td className="cortar">{n.fechadoEm && quando(n.fechadoEm)}</td>
              <td><button type="button" className="link" aria-label={`Reabrir ${n.empresa}`} onClick={() => void reabrir(n)}>Reabrir</button></td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function FormEtapas({ etapas, mudou, aoFechar }: { etapas: Etapa[]; mudou: () => unknown; aoFechar: () => void }) {
  const [lista, setLista] = useState(() => etapas.map((e) => ({ chave: e.id, id: e.id as number | null, nome: e.nome })));
  const trocar = (i: number, j: number) => {
    const nova = [...lista];
    [nova[i], nova[j]] = [nova[j]!, nova[i]!];
    setLista(nova);
  };
  const retirou = etapas.some((e) => !lista.some((l) => l.id === e.id));
  return (
    <Formulario
      titulo="Etapas do funil"
      botao="Salvar"
      aoFechar={aoFechar}
      enviar={async () => {
        await pedir("etapas.salvar", { etapas: lista.map(({ id, nome }) => ({ id, nome })) });
        void mudou();
      }}
    >
      <ol className="lisa etapas">
        {lista.map((e, i) => (
          <li key={e.chave}>
            <input
              className="campo crescer"
              aria-label={`Etapa ${i + 1}`}
              value={e.nome}
              maxLength={40}
              autoFocus={e.id === null}
              onChange={(ev) => setLista(lista.map((l) => (l === e ? { ...e, nome: ev.target.value } : l)))}
            />
            <button type="button" className="botao icone leve" aria-label={`Subir ${e.nome}`} disabled={i === 0} onClick={() => trocar(i, i - 1)}><IconeSubir /></button>
            <button type="button" className="botao icone leve" aria-label={`Descer ${e.nome}`} disabled={i === lista.length - 1} onClick={() => trocar(i, i + 1)}><IconeDescer /></button>
            <button type="button" className="botao icone leve" aria-label={`Retirar ${e.nome}`} disabled={lista.length === 1} onClick={() => setLista(lista.filter((l) => l !== e))}><IconeApagar /></button>
          </li>
        ))}
      </ol>
      <button type="button" className="botao" onClick={() => setLista([...lista, { chave: -Date.now(), id: null, nome: "" }])}>Adicionar etapa</button>
      <p className="fraco">Quando a empresa responde, o negócio dela passa sozinho para a etapa Conversando, se houver uma com esse nome.</p>
      {retirou && <p>Os negócios das etapas retiradas vão para "{lista[0]!.nome || "a primeira etapa"}".</p>}
    </Formulario>
  );
}
