import { useState, type FocusEvent } from "react";
import { Escolha, Falha } from "../componentes";
import { useDados, useTentar } from "../dados";
import { centavos, data, diaLocal, dinheiro, plural } from "../formato";
import type { Caminho, Grupo, PainelDeResultados } from "../ponte";

const PERIODOS = [
  { id: "7", nome: "7 dias", fala: "dos últimos 7 dias" },
  { id: "30", nome: "30 dias", fala: "dos últimos 30 dias" },
  { id: "90", nome: "90 dias", fala: "dos últimos 90 dias" },
  { id: "tudo", nome: "Tudo", fala: "do último ano" },
] as const;
const POR = [{ id: "ramos", nome: "Ramo" }, { id: "cidades", nome: "Cidade" }, { id: "campanhas", nome: "Campanha" }] as const;
const ETAPAS: readonly { id: Exclude<keyof Caminho, "vendidoCentavos">; nome: string }[] = [
  { id: "abordadas", nome: "Abordadas" }, { id: "responderam", nome: "Responderam" },
  { id: "reuniao", nome: "Marcaram reunião" }, { id: "compraram", nome: "Compraram" },
];
/** Abaixo disto, uma resposta a mais muda muito a conta. O mesmo número está em resultados.rs. */
const POUCAS = 30;

export function Resultados({ perguntar, verMensagens, meta, salvarMeta }: {
  perguntar: (texto: string) => void;
  verMensagens: () => void;
  /** Em centavos. Zero: sem meta. */
  meta: number;
  salvarMeta: (centavos: number) => Promise<boolean>;
}) {
  const [definindo, setDefinindo] = useState(false);
  const [periodo, setPeriodo] = useState<(typeof PERIODOS)[number]["id"]>("30");
  const { dados, erro, recarregar } = useDados("resultados.abrir", { dias: periodo === "tudo" ? null : Number(periodo) });
  // Sem nenhuma mensagem enviada, só há o que mostrar se algum negócio foi perdido.
  const nada = dados !== null && dados.primeira === null && dados.perdidos === 0;
  return (
    <section className="tela" aria-labelledby="titulo-resultados">
      <header className="barra topo linha-embaixo funil-topo">
        <h1 id="titulo-resultados">Resultados</h1>
        {dados && !nada && <span className="fraco">{intervalo(dados.de, dados.ate)}</span>}
        {dados && meta === 0 && !definindo && <button type="button" className="link" onClick={() => setDefinindo(true)}>Definir meta do mês</button>}
        <span className="crescer" />
        {dados && !nada && (
          <>
            <button type="button" className="botao leve larga-so"
              onClick={() => perguntar(`Como foram os meus resultados ${PERIODOS.find((p) => p.id === periodo)!.fala}, e o que eu deveria mudar?`)}>Conversar sobre isso</button>
            <Escolha rotulo="Período" valor={periodo} opcoes={PERIODOS} mudar={setPeriodo} />
          </>
        )}
      </header>
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {dados && (meta > 0 || definindo) && (
        <Meta vendido={dados.vendidoNoMes} mes={dados.ate} meta={meta} salvar={salvarMeta} aoSair={() => setDefinindo(false)} />
      )}
      {nada && (
        <div className="vazio">
          <h2>Os resultados começam na primeira mensagem</h2>
          <p>Quando você enviar mensagens de uma campanha, aqui aparece quantas empresas responderam, marcaram reunião e compraram.</p>
          <div className="botoes"><button type="button" className="botao principal" onClick={verMensagens}>Ver mensagens de hoje</button></div>
        </div>
      )}
      {dados && !nada && <Numeros d={dados} />}
    </section>
  );
}

/** O ano só aparece quando o período começa em outro. */
function intervalo(de: string, ate: string): string {
  const curto = de.slice(0, 4) === ate.slice(0, 4);
  return [de, ate].map((d) => (curto ? data(d).slice(0, 5) : data(d))).join(" a ");
}

/** "1 em cada 4". A partir de um terço, em dez: 40% é "4 em cada 10", e não "1 em cada 3". */
const emCada = (parte: number, de: number) => (parte * 3 >= de ? `${Math.min(9, Math.round((10 * parte) / de))} em cada 10` : `1 em cada ${Math.round(de / parte)}`);

const Faixa = ({ parte, de }: { parte: number; de: number }) => (
  <span className="faixa" aria-hidden="true"><i style={{ width: `${de === 0 ? 0 : (100 * parte) / de}%` }} /></span>
);

const MES = new Intl.DateTimeFormat("pt-BR", { month: "long", timeZone: "UTC" });
const semCifrao = (c: number) => (c / 100).toLocaleString("pt-BR", { minimumFractionDigits: c % 100 === 0 ? 0 : 2 });

/** Quanto falta para a meta. Quem apaga o valor fica sem a linha. */
function Meta({ vendido, mes, meta, salvar, aoSair }: { vendido: number; mes: string; meta: number; salvar: (centavos: number) => Promise<boolean>; aoSair: () => void }) {
  const [digitado, setDigitado] = useState<string | null>(null);
  const tentar = useTentar();
  const sair = async (e: FocusEvent<HTMLInputElement>) => {
    const novo = centavos(e.target.value);
    if (novo === undefined) await tentar(() => Promise.reject(new Error("Escreva a meta em reais, como 10.000.")));
    else if ((novo ?? 0) !== meta) await salvar(novo ?? 0);
    // Valor inválido: o app explica, e o campo volta ao que vale.
    setDigitado(null);
    aoSair();
  };
  const nome = MES.format(new Date(mes));
  return (
    <section className="meta" aria-label="Meta do mês">
      <p>
        <span className="forte">{vendido > 0 ? `${dinheiro(vendido)} vendidos em ${nome}.` : `Nada vendido em ${nome} ainda.`}</span>
        {meta > 0 && <span className="fraco"> {vendido >= meta ? "Meta batida." : `Faltam ${dinheiro(meta - vendido)}.`}</span>}
      </p>
      <label>
        Meta: R$
        <input className="campo" inputMode="decimal" aria-label="Meta do mês, em reais" maxLength={15} autoFocus={meta === 0}
          value={digitado ?? (meta > 0 ? semCifrao(meta) : "")} onChange={(e) => setDigitado(e.target.value)}
          onBlur={(e) => void sair(e)} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
      </label>
      {meta > 0 && <Faixa parte={Math.min(vendido, meta)} de={meta} />}
    </section>
  );
}

function Numeros({ d }: { d: PainelDeResultados }) {
  const [por, setPor] = useState<(typeof POR)[number]["id"]>("ramos");
  const { caminho, anterior, motivos, semanas } = d;
  // Quem tem poucas abordagens fica embaixo: a taxa dela ainda não quer dizer muito.
  const taxa = (g: Grupo) => g.responderam / g.abordadas;
  const grupos = [...d[por]].sort((a, b) => Number(b.abordadas >= POUCAS) - Number(a.abordadas >= POUCAS) || taxa(b) - taxa(a) || b.abordadas - a.abordadas);
  const maiorMotivo = Math.max(...motivos.map((m) => m.vezes));
  const maiorSemana = Math.max(1, ...semanas.map((s) => s.abordadas));
  const hoje = diaLocal();
  return (
    <div className="rolar">
      <div className="resultados">
        <section className="parte" aria-labelledby="r-caminho">
          <header>
            <h2 id="r-caminho">Até onde cada empresa chegou</h2>
            {caminho.vendidoCentavos > 0 && <p><span className="forte">{dinheiro(caminho.vendidoCentavos)}</span> <span className="fraco">vendidos</span></p>}
          </header>
          <p className="fraco">Das empresas que receberam a primeira mensagem neste período.</p>
          <ol className="caminho">
            {ETAPAS.map(({ id, nome }) => (
              <li key={id}>
                <p className="caminho-nome"><span>{nome}</span>{anterior && anterior.abordadas > 0 && <span className="larga-so" title="No período anterior, do mesmo tamanho">antes {anterior[id]}</span>}</p>
                <p className="caminho-conta">
                  <b>{caminho[id].toLocaleString("pt-BR")}</b>
                  {id !== "abordadas" && caminho[id] > 0 && caminho[id] < caminho.abordadas && <span className="fraco">{emCada(caminho[id], caminho.abordadas)}</span>}
                </p>
                <span className="caminho-barra" aria-hidden="true"><i style={{ height: `${caminho.abordadas === 0 ? 0 : (100 * caminho[id]) / caminho.abordadas}%` }} /></span>
              </li>
            ))}
          </ol>
        </section>
        <div className="resultados-grade">
          <section className="parte" aria-labelledby="r-quem">
            <header><h2 id="r-quem">Quem mais responde</h2><Escolha rotulo="Separar por" valor={por} opcoes={POR} mudar={setPor} /></header>
            {grupos.length === 0 ? <p className="fraco">Nenhuma empresa abordada neste período.</p> : (
              <ul className="medidas">
                {grupos.map((g) => (
                  <li key={g.nome} className={g.abordadas < POUCAS ? "poucas" : undefined}>
                    <span><span className="forte cortar" title={g.nome}>{g.nome}</span>{g.abordadas < POUCAS && <small>Poucas ainda</small>}</span>
                    <Faixa parte={g.responderam} de={g.abordadas} />
                    <span>{g.responderam} de {g.abordadas}</span>
                  </li>
                ))}
              </ul>
            )}
            {grupos.some((g) => g.abordadas < POUCAS) && <p className="medidas-nota">Com menos de {POUCAS} abordagens, uma resposta a mais já muda muito a conta.</p>}
          </section>
          <section className="parte" aria-labelledby="r-motivos">
            <header><h2 id="r-motivos">Por que não fechou</h2>{d.perdidos > 0 && <span className="fraco">{plural(d.perdidos, "perdido", "perdidos")}</span>}</header>
            {motivos.length === 0 ? <p className="fraco">Nenhum negócio perdido neste período.</p> : (
              <ul className="medidas curta">
                {motivos.map((m) => (
                  <li key={m.motivo}><span className="cortar" title={m.motivo ?? undefined}>{m.motivo ?? "Sem motivo"}</span><Faixa parte={m.vezes} de={maiorMotivo} /><span>{m.vezes}</span></li>
                ))}
              </ul>
            )}
          </section>
          <section className="parte inteira" aria-labelledby="r-semanas">
            <header><h2 id="r-semanas">Primeiras mensagens por semana</h2></header>
            <ol className="semanas">
              {semanas.map((s, i) => {
                const atual = i === semanas.length - 1 && s.segunda <= hoje;
                const inicio = s.segunda < d.de ? d.de : s.segunda;
                return (
                  <li key={s.segunda} className={atual ? "agora" : undefined}>
                    <span className="semana-barra">{s.abordadas}<i aria-hidden="true" style={{ height: `max(2px, ${Math.round((70 * s.abordadas) / maiorSemana)}%)` }} /></span>
                    <span>{atual ? "esta semana" : data(inicio).slice(0, 5)}</span>
                  </li>
                );
              })}
            </ol>
          </section>
        </div>
      </div>
    </div>
  );
}
