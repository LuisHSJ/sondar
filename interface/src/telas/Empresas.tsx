import { useDeferredValue, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { andarNaLista, Campo, ESTREITA, Falha, Formulario, useJanela, useVizinhas, type Vizinhas } from "../componentes";
import { useDados } from "../dados";
import { IconeDescer, IconeSubir } from "../Icones";
import { dia, diaLocal, plural, telefone } from "../formato";
import { pedir, type DadosEmpresa, type EmpresaNaLista, type FiltroEmpresas, type OrdemEmpresas } from "../ponte";
import { Importar } from "./Importar";

const FILTROS: readonly { id: FiltroEmpresas; nome: string }[] = [
  { id: "todas", nome: "Todas" },
  { id: "semNegocio", nome: "Fora do funil" },
  { id: "emAndamento", nome: "Em andamento" },
  { id: "clientes", nome: "Clientes" },
];
const PAGINA = 100;

export function Empresas({ abrir, ir, versao, aberta, aoLado, listar }: {
  abrir: (id: number) => void;
  ir: (tela: "achar" | "campanhas") => void;
  /** Muda quando a ficha aberta muda. */
  versao: number;
  aberta: number | null;
  /** A ficha fica ao lado da lista, e as setas trocam de empresa. */
  aoLado: boolean;
  listar: (v: Vizinhas | null) => void;
}) {
  const [busca, setBusca] = useState("");
  const [cidade, setCidade] = useState("");
  const [filtro, setFiltro] = useState<FiltroEmpresas>("todas");
  const [limite, setLimite] = useState(PAGINA);
  const [ordem, setOrdem] = useState<Ordem>({ por: "nome", descendente: false });
  const ordenar = (nova: Ordem) => {
    setOrdem(nova);
    setLimite(PAGINA);
  };
  const [janela, setJanela] = useState<"nova" | "importar" | null>(null);
  const buscaAdiada = useDeferredValue(busca);
  const { dados, erro, recarregar } = useDados("empresas.listar", {
    busca: buscaAdiada, cidade: cidade || null, filtro, inicio: 0, limite, ordem: ordem.por, descendente: ordem.descendente,
  });
  // A lista só traz a etapa de negócio aberto. Quem já fechou vem do funil.
  const { dados: ganhos, recarregar: verGanhos } = useDados("funil.abrir", { situacao: "ganho" });
  const { dados: perdidos, recarregar: verPerdidos } = useDados("funil.abrir", { situacao: "perdido" });
  const clientes = new Set(ganhos?.negocios.filter((n) => n.situacao === "ganho").map((n) => n.empresaId));
  const perdidas = new Set(perdidos?.negocios.filter((n) => n.situacao === "perdido").map((n) => n.empresaId));
  const estreita = useJanela(ESTREITA);
  const fechada = aberta === null;
  useEffect(() => {
    void Promise.all([recarregar(), verGanhos(), verPerdidos()]);
  }, [versao, fechada, recarregar, verGanhos, verPerdidos]);
  useVizinhas(listar, dados?.itens.map((e) => e.id) ?? [], dados?.total);
  // Pelas setas, a pessoa chega ao fim do que foi carregado: o resto vem sozinho.
  const noFim = aberta !== null && dados !== null && dados.itens.length < dados.total && dados.itens.at(-1)?.id === aberta;
  useEffect(() => {
    if (noFim) setLimite((l) => Math.min(l + PAGINA, 500));
  }, [noFim]);

  const filtrando = busca.trim() !== "" || cidade !== "" || filtro !== "todas";
  const vazio = dados?.total === 0;

  const linha = (e: EmpresaNaLista) => (
    <tr key={e.id} className={e.id === aberta ? "aqui" : undefined} onClick={() => abrir(e.id)}>
      <th scope="row">
        <button type="button" className="nome" data-item aria-current={e.id === aberta || undefined} onClick={(ev) => { ev.stopPropagation(); abrir(e.id); }}>
          <span className="cortar" style={{ display: "block" }}>{e.nome}</span>
        </button>
        <small className="cortar">{[e.atividade, estreita && e.cidade].filter(Boolean).join(", ")}</small>
      </th>
      <td className="larga-so so-com-espaco cortar">{[e.cidade, e.uf].filter(Boolean).join(", ")}</td>
      <td className="cortar">{e.telefone && telefone(e.telefone)}</td>
      <td className="cortar">{e.etapa ?? (clientes.has(e.id) ? <span className="selo certo">Cliente</span> : perdidas.has(e.id) ? "Perdido" : <span className="leve">Fora do funil</span>)}</td>
      <td>
        <div className="cortar inicial">{e.proximaTarefa
          ? e.proximaTarefa < diaLocal() ? <span className="tarde">Atrasada, {dia(e.proximaTarefa)}</span> : dia(e.proximaTarefa)
          : <span className="leve">Nenhuma</span>}</div>
      </td>
    </tr>
  );

  return (
    <section className="tela" aria-labelledby="titulo-empresas">
      <header className="barra topo">
        <h1 id="titulo-empresas">Empresas</h1>
        {dados && !(vazio && !filtrando) && (
          <span className="fraco" aria-live="polite">{filtrando ? plural(dados.total, "encontrada", "encontradas") : plural(dados.total, "cadastrada", "cadastradas")}</span>
        )}
        <span className="crescer" />
        {!(vazio && !filtrando) && <button type="button" className="botao leve" onClick={() => setJanela("importar")}>Importar planilha</button>}
        <button type="button" className={vazio && !filtrando ? "botao" : "botao principal"} onClick={() => setJanela("nova")}>Nova empresa</button>
      </header>
      {!(vazio && !filtrando) && (
        <div className="barra linha-embaixo">
          <input
            type="search"
            className="campo"
            style={{ maxWidth: 420, flex: 1 }}
            aria-label="Buscar empresas"
            placeholder="Nome, pessoa, telefone, CNPJ ou cidade"
            value={busca}
            autoFocus
            onChange={(e) => {
              setBusca(e.target.value);
              setLimite(PAGINA);
            }}
          />
          <select className="campo" aria-label="Situação" value={filtro} onChange={(e) => setFiltro(e.target.value as FiltroEmpresas)}>
            {FILTROS.map((f) => <option key={f.id} value={f.id}>{f.nome}</option>)}
          </select>
          <select className="campo" aria-label="Cidade" value={cidade} onChange={(e) => setCidade(e.target.value)}>
            <option value="">Todas as cidades</option>
            {dados?.cidades.map((c) => <option key={c}>{c}</option>)}
          </select>
        </div>
      )}
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {vazio && filtrando && (
        <div className="vazio">
          <h2>Nenhuma empresa encontrada</h2>
          <p>{busca.trim() ? `Nada bate com “${busca.trim()}”.` : "Nada bate com esses filtros."}</p>
          <button type="button" className="botao" onClick={() => { setBusca(""); setCidade(""); setFiltro("todas"); }}>Limpar busca e filtros</button>
        </div>
      )}
      {vazio && !filtrando && (
        <div className="vazio">
          <h2>Comece pelo que você já tem</h2>
          <p>Traga uma planilha do Excel ou CSV. Você confere tudo antes de gravar.</p>
          <div className="botoes">
            <button type="button" className="botao principal" onClick={() => setJanela("importar")}>Importar planilha</button>
            <button type="button" className="botao" onClick={() => ir("achar")}>Achar empresas na internet</button>
          </div>
        </div>
      )}
      {dados && dados.itens.length > 0 && (
        <div className="rolar">
          <table className="tabela alta">
            <thead>
              <tr>
                <Coluna por="nome" ordem={ordem} ordenar={ordenar} style={{ width: estreita ? "34%" : "31%" }}>Empresa</Coluna>
                <Coluna por="cidade" ordem={ordem} ordenar={ordenar} className="larga-so so-com-espaco" style={{ width: "17%" }}>Cidade</Coluna>
                <th scope="col" style={{ width: 132 }}>Telefone</th>
                <Coluna por="etapa" ordem={ordem} ordenar={ordenar}>Etapa</Coluna>
                <Coluna por="proximaTarefa" ordem={ordem} ordenar={ordenar}>Próxima tarefa</Coluna>
              </tr>
            </thead>
            <tbody onKeyDown={(e) => andarNaLista(e, aoLado && aberta !== null)}>{dados.itens.map(linha)}</tbody>
          </table>
          {dados.itens.length < dados.total && dados.itens.length >= limite && limite < 500 && (
            <div className="mais"><button type="button" className="botao" onClick={() => setLimite(limite + PAGINA)}>Mostrar mais</button></div>
          )}
          {dados.itens.length < dados.total && limite >= 500 && (
            <p className="mais">Mostrando as primeiras 500. Use a busca para achar as outras.</p>
          )}
        </div>
      )}
      {janela === "nova" && (
        <FormEmpresa cidades={dados?.cidades ?? []} aoFechar={() => setJanela(null)} aoSalvar={abrir} />
      )}
      {janela === "importar" && <Importar porEmCampanha={() => ir("campanhas")} aoFechar={() => setJanela(null)} mudou={recarregar} />}
    </section>
  );
}

interface Ordem { por: OrdemEmpresas; descendente: boolean }

/** O título de uma coluna que ordena a lista. Clicar de novo inverte. */
function Coluna({ por, ordem, ordenar, className, style, children }: {
  por: OrdemEmpresas;
  ordem: Ordem;
  ordenar: (nova: Ordem) => void;
  className?: string;
  style?: CSSProperties;
  children: ReactNode;
}) {
  const nesta = ordem.por === por;
  return (
    <th scope="col" className={[nesta && "ordem", className].filter(Boolean).join(" ")} style={style} aria-sort={nesta ? (ordem.descendente ? "descending" : "ascending") : undefined}>
      <button type="button" className="ordenar" onClick={() => ordenar({ por, descendente: nesta && !ordem.descendente })}>
        {children}{nesta && (ordem.descendente ? <IconeDescer t={12} /> : <IconeSubir t={12} />)}
      </button>
    </th>
  );
}

const VAZIA: DadosEmpresa = { nome: "", razaoSocial: "", cnpj: "", atividade: "", cidade: "", uf: "", endereco: "", site: "" };

const SEM_CONTATO = { nome: "", telefone: "", email: "" };

export function FormEmpresa({ id = null, dados = VAZIA, contato: primeiro = SEM_CONTATO, cidades = [], aoSalvar, aoFechar }: {
  id?: number | null;
  dados?: DadosEmpresa;
  contato?: typeof SEM_CONTATO;
  cidades?: readonly string[];
  aoSalvar: (id: number) => unknown;
  aoFechar: () => void;
}) {
  const [d, setD] = useState(dados);
  const [contato, setContato] = useState(primeiro);
  const campo = (nome: keyof DadosEmpresa) => ({ valor: d[nome], mudar: (v: string) => setD({ ...d, [nome]: v }) });
  const doContato = (nome: keyof typeof contato) => ({ valor: contato[nome], mudar: (v: string) => setContato({ ...contato, [nome]: v }) });
  return (
    <Formulario
      titulo={id === null ? "Nova empresa" : "Editar empresa"}
      botao="Salvar"
      larga
      aoFechar={aoFechar}
      enviar={async () => {
        await aoSalvar(await pedir("empresa.salvar", { id, dados: d, contato: id === null ? contato : null }));
      }}
    >
      <Campo rotulo="Nome" {...campo("nome")} foco />
      {id === null && (
        <div className="lado-a-lado tres">
          <Campo rotulo="Telefone" tipo="tel" {...doContato("telefone")} dica="(62) 99999-1234" />
          <Campo rotulo="E-mail" tipo="email" {...doContato("email")} />
          <Campo rotulo="Quem atende" {...doContato("nome")} />
        </div>
      )}
      <div className="lado-a-lado cidade">
        <Campo rotulo="Cidade" {...campo("cidade")} opcoes={cidades} />
        <Campo rotulo="Estado" {...campo("uf")} dica="GO" limite={2} />
      </div>
      <Campo rotulo="Atividade" {...campo("atividade")} dica="Ex.: Padaria" />
      <Campo rotulo="Endereço" {...campo("endereco")} />
      <div className="lado-a-lado">
        <Campo rotulo="Site" {...campo("site")} />
        <Campo rotulo="CNPJ" {...campo("cnpj")} />
      </div>
      <Campo rotulo="Razão social" {...campo("razaoSocial")} />
    </Formulario>
  );
}
