import { useCallback, useContext, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { COM_MENU_RECOLHIDO, ComPainel, Formulario, useJanela, useUltimaJanela, type Vizinhas } from "./componentes";
import { IrPara } from "./telas/IrPara";
import { ComRascunhos, useTodosOsRascunhos } from "./rascunhos";
import { Avisar, mensagemDe, temNaoSalvo, useDados, useTentar, type Aviso } from "./dados";
import { IconeAchar, IconeAjustes, IconeApagar, IconeAviso, IconeBaixar, IconeCampanhas, IconeEmpresas, IconeFunil, IconeHoje, IconeMenu, IconeNegocio, IconeResultados, Simbolo } from "./Icones";
import { plural } from "./formato";
import { pedir, type DoApp, type Estado, type Preferencias, type TamanhoTexto } from "./ponte";
import { Achar } from "./telas/Achar";
import { Assistente, BotaoAssistente, type PerguntaPronta } from "./telas/Assistente";
import { Captura } from "./telas/Captura";
import { Campanhas } from "./telas/Campanhas";
import { Cliente } from "./telas/Cliente";
import { Configuracoes, MenuConfiguracoes, type Lugar, type Pagina } from "./telas/Configuracoes";
import { Empresas, FormEmpresa } from "./telas/Empresas";
import { Funil } from "./telas/Funil";
import { esperando, Hoje } from "./telas/Hoje";
import { MeuNegocio } from "./telas/MeuNegocio";
import { Resultados } from "./telas/Resultados";
import { FormTarefa } from "./telas/Tarefas";
import { FaixaDeTeste } from "./telas/Teste";

type Tela = "hoje" | "achar" | "empresas" | "campanhas" | "funil" | "resultados" | "negocio" | "configuracoes";

const TELAS = [
  { id: "hoje", nome: "Hoje", Icone: IconeHoje },
  { id: "achar", nome: "Achar empresas", Icone: IconeAchar },
  { id: "empresas", nome: "Empresas", Icone: IconeEmpresas },
  { id: "campanhas", nome: "Campanhas", Icone: IconeCampanhas },
  { id: "funil", nome: "Funil", Icone: IconeFunil },
  { id: "resultados", nome: "Resultados", Icone: IconeResultados },
  { id: "negocio", nome: "Meu negócio", Icone: IconeNegocio },
] as const;

const TODAS = [...TELAS, { id: "configuracoes", nome: "Configurações", Icone: IconeAjustes }] as const;

const TAMANHOS: readonly TamanhoTexto[] = ["normal", "grande", "muitoGrande"];

export function App() {
  const [estado, setEstado] = useState<Estado | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [avisos, setAvisos] = useState<readonly AvisoNaTela[]>([]);
  const vez = useRef(0);
  const avisar = useCallback((a: Aviso) => {
    const novo = { ...a, vez: ++vez.current };
    setAvisos((antes) => cabem([...antes.filter((x) => !mesmo(x, a)), novo]));
  }, []);
  const fecharAviso = useCallback((qual: number) => setAvisos((antes) => antes.filter((a) => a.vez !== qual)), []);

  const [captura, setCaptura] = useState<{ texto: string; vez: number } | null>(null);

  useEffect(() => {
    const ouvir = (e: Event) => {
      const d = (e as CustomEvent<DoApp>).detail;
      // Outro atalho com a janela aberta traz o texto novo.
      if (d.evento === "captura") setCaptura((antes) => ({ texto: d.texto, vez: (antes?.vez ?? 0) + 1 }));
      if (d.evento === "aviso") avisar({ texto: d.texto, erro: true });
      if (d.evento === "versao") setEstado((antes) => antes && { ...antes, versaoNova: d.nova });
    };
    window.addEventListener("crm:app", ouvir);
    return () => window.removeEventListener("crm:app", ouvir);
  }, [avisar]);

  const carregar = useCallback(() => {
    setErro(null);
    pedir("app.estado", {}).then(setEstado, (e: unknown) => setErro(mensagemDe(e)));
  }, []);
  useEffect(carregar, [carregar]);

  const rascunhos = useTodosOsRascunhos();

  // Outros dados: nada do que estava aberto continua valendo.
  const trocouDados = () => {
    rascunhos.esquecer();
    setCaptura(null);
    setAvisos([]);
    carregar();
  };

  if (erro) {
    return (
      <main className="aviso-inteiro" role="alert">
        <h1>Não foi possível carregar seus dados</h1>
        <p>{erro}</p>
        <button type="button" className="botao principal" onClick={carregar}>Tentar de novo</button>
      </main>
    );
  }
  if (!estado) return <main className="aviso-inteiro" aria-busy="true" />;

  return (
    <Avisar value={avisar}>
      {/* A chave recomeça tudo quando os dados trocam, ao entrar e ao sair do teste. */}
      <ComRascunhos value={rascunhos}>
        <Casca key={estado.teste} estado={estado} mudar={setEstado} recarregar={carregar} trocouDados={trocouDados}
          captura={captura} fecharCaptura={() => setCaptura(null)} />
      </ComRascunhos>
      <AvisosDoRodape avisos={avisos} fechar={fecharAviso} />
    </Avisar>
  );
}

function Casca({ estado, mudar, recarregar, trocouDados, captura, fecharCaptura }: {
  estado: Estado;
  mudar: (estado: Estado) => void;
  recarregar: () => void;
  trocouDados: () => void;
  captura: { texto: string; vez: number } | null;
  fecharCaptura: () => void;
}) {
  const [tela, setTela] = useState<Tela>("hoje");
  /** A empresa cuja ficha está aberta no painel. */
  const [empresa, setEmpresa] = useState<number | null>(null);
  /** Hoje abre direto nas mensagens quando a pessoa pediu para ver as que acabou de preparar. */
  const [nasMensagens, setNasMensagens] = useState(false);
  // Muda quando algo da ficha muda, para a lista ao lado acompanhar.
  const [versao, setVersao] = useState(0);
  const hoje = useDados("hoje.abrir", {});
  const recarregarHoje = hoje.recarregar;
  const conteudo = useRef<HTMLElement>(null);
  const semEspaco = useJanela(COM_MENU_RECOLHIDO);
  const tentar = useTentar();
  const { barraRecolhida, tamanhoTexto } = estado.preferencias;
  const recolhida = barraRecolhida || semEspaco;
  const respostas = hoje.dados ? esperando(hoje.dados) : 0;
  const nomeDaTela = tela === "configuracoes" ? "Configurações" : TELAS.find((t) => t.id === tela)!.nome;

  // Em Configurações, o menu lateral vira o delas. Voltar leva à tela de onde a pessoa veio.
  const [lugar, setLugar] = useState<Lugar>({ pagina: "geral" });
  const [anterior, setAnterior] = useState<(typeof TELAS)[number]>(TELAS[0]);
  const buscaAjustes = useRef<HTMLInputElement>(null);
  const lateral = useRef<HTMLElement>(null);
  const voltou = useRef(false);
  useEffect(() => {
    if (tela === "configuracoes") {
      voltou.current = true;
      return;
    }
    setAnterior(TELAS.find((t) => t.id === tela)!);
    // O botão de voltar sumiu: o foco fica na tela que abriu.
    if (voltou.current && (!document.activeElement || document.activeElement === document.body)) {
      lateral.current?.querySelector<HTMLElement>("[aria-current]")?.focus();
    }
    voltou.current = false;
  }, [tela]);

  // O número do menu acompanha o que foi feito em outra tela.
  const abriu = useRef(true);
  useEffect(() => {
    if (!abriu.current) void recarregarHoje();
    abriu.current = false;
  }, [tela, empresa, versao, recarregarHoje]);

  // Sem espaço ao lado, o assistente cobre a direita da tela, que continua valendo.
  const [assistente, setAssistente] = useState(false);
  const [rascunho, setRascunho] = useState("");
  const [pronta, setPronta] = useState<PerguntaPronta | null>(null);
  const semAssistenteAoLado = useJanela(`(max-width: ${1232 + (recolhida ? 72 : 228)}px)`);
  const assistenteAoLado = assistente && !semAssistenteAoLado;
  const antesDoAssistente = useRef<Element | null>(null);
  const alternarAssistente = useCallback((abrir?: boolean) => {
    setAssistente((aberto) => {
      const vai = abrir ?? !aberto;
      if (vai && !aberto) antesDoAssistente.current = document.activeElement;
      if (!vai && aberto) requestAnimationFrame(() => antesDoAssistente.current instanceof HTMLElement && antesDoAssistente.current.focus());
      return vai;
    });
  }, []);
  const perguntar = useCallback((texto: string) => {
    setPronta((antes) => ({ texto, vez: (antes?.vez ?? 0) + 1 }));
    alternarAssistente(true);
  }, [alternarAssistente]);

  // Com o painel ao lado, a lista precisa continuar legível. Campanhas já tem duas colunas e pede mais espaço.
  // Em Hoje ele sempre cobre: ali se cuida de uma empresa por vez, e Ctrl Enter confirma o envio dela.
  const semLado = useJanela(`(max-width: ${(tela === "campanhas" ? 1480 : 1040) + (recolhida ? 72 : 228) + (assistenteAoLado ? 400 : 0)}px)`);
  const aoLado = tela !== "hoje" && !semLado;
  const [vizinhas, setVizinhas] = useState<Vizinhas | null>(null);
  // Muda quando a tela muda algo que a ficha aberta mostra.
  const [daTela, setDaTela] = useState(0);

  const [irPara, setIrPara] = useState(false);
  const [nova, setNova] = useState<"empresa" | "tarefa" | null>(null);
  const avisar = useContext(Avisar);
  const mudouPorFora = () => window.dispatchEvent(new Event("crm:mudou"));

  const [saindo, setSaindo] = useState<{ tela: Tela; empresa: number | null; pagina?: Pagina; grupo?: string } | null>(null);
  const anotando = useRef(false);
  const mudarPara = useCallback((destino: { tela: Tela; empresa: number | null; pagina?: Pagina; grupo?: string }) => {
    setTela(destino.tela);
    if (destino.tela === "configuracoes") setLugar({ pagina: destino.pagina ?? "geral", grupo: destino.grupo });
    setEmpresa(destino.empresa);
  }, []);
  const ir = useCallback((nova: Tela, pagina?: Pagina, grupo?: string) => {
    // Fechar a ficha não perde o que está por baixo: a tela continua montada.
    if (anotando.current || (nova !== tela && temNaoSalvo())) return setSaindo({ tela: nova, empresa: null, pagina, grupo });
    mudarPara({ tela: nova, empresa: null, pagina, grupo });
  }, [mudarPara, tela]);
  const verMensagens = useCallback(() => {
    setNasMensagens(true);
    ir("hoje");
  }, [ir]);
  useEffect(() => {
    if (tela !== "hoje") setNasMensagens(false);
  }, [tela]);
  const abrir = useCallback((nova: number | null) => {
    if (nova === empresa) return;
    if (anotando.current) return setSaindo({ tela, empresa: nova });
    setEmpresa(nova);
  }, [empresa, tela]);
  const fecharFicha = useCallback(() => abrir(null), [abrir]);
  const salvar = useCallback(
    (mudancas: Partial<Omit<Preferencias, "pastaCopias">>) =>
      tentar(async () => mudar({ ...estado, preferencias: await pedir("preferencias.salvar", mudancas) })),
    [estado, mudar, tentar],
  );

  useEffect(() => {
    const tecla = (e: KeyboardEvent) => {
      if (tela === "configuracoes" && !e.ctrlKey && !e.altKey && !e.metaKey && !document.querySelector("dialog[open]")
        && !(e.target instanceof Element && e.target.closest("textarea, select, input:not([type=checkbox], [type=radio])"))) {
        if (e.key === "Escape") return ir(anterior.id);
        if (e.key === "/" && buscaAjustes.current) {
          e.preventDefault();
          return buscaAjustes.current.focus();
        }
      }
      if (!e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
      const passo = e.key === "+" || e.key === "=" ? 1 : e.key === "-" ? -1 : 0;
      if (passo || e.key === "0") {
        e.preventDefault();
        const novo = passo ? TAMANHOS[TAMANHOS.indexOf(tamanhoTexto) + passo] : "normal";
        if (novo && novo !== tamanhoTexto) void salvar({ tamanhoTexto: novo });
        return;
      }
      // Com uma janela aberta, o que está por baixo não muda.
      if (e.shiftKey || document.querySelector("dialog[open]")) return;
      const destino = e.key === String(TELAS.length + 1) ? "configuracoes" : TELAS[Number(e.key) - 1]?.id;
      if (destino) {
        e.preventDefault();
        ir(destino);
      } else if (e.key.toLowerCase() === "k") {
        e.preventDefault();
        alternarAssistente();
      } else if (e.key.toLowerCase() === "p") {
        e.preventDefault();
        setIrPara(true);
      } else if (e.key.toLowerCase() === "b") {
        e.preventDefault();
        if (!semEspaco) void salvar({ barraRecolhida: !barraRecolhida });
      } else if (e.key.toLowerCase() === "f") {
        const campo = [...(conteudo.current?.querySelectorAll<HTMLInputElement>("input[type=search]") ?? [])].find((c) => c.offsetParent !== null && !c.closest("[inert]")) ?? buscaAjustes.current;
        if (!campo) return;
        e.preventDefault();
        campo.focus();
        campo.select();
      }
    };
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [alternarAssistente, anterior, barraRecolhida, ir, salvar, semEspaco, tamanhoTexto, tela]);

  const nomeDoBotao = recolhida ? "Expandir menu" : "Recolher menu";
  return (
    <div className={["app", estado.teste && "em-teste", recolhida && "recolhida", assistenteAoLado && "com-assistente"].filter(Boolean).join(" ")}>
      {estado.teste && <FaixaDeTeste numero={estado.teste} trocou={trocouDados} />}
      <nav className="lateral" aria-label={tela === "configuracoes" ? "Configurações" : "Telas"} ref={lateral}>
        {/* Sem espaço para expandir, o botão não aparece. */}
        {!semEspaco && (
          <div className="lateral-topo">
            <Simbolo />
            <p className="lateral-negocio">{estado.preferencias.nomeNegocio || estado.nome}</p>
            <button type="button" className="botao icone leve" aria-label={nomeDoBotao} title={`${nomeDoBotao} (Ctrl B)`} aria-expanded={!recolhida}
              onClick={() => void salvar({ barraRecolhida: !barraRecolhida })}>
              <IconeMenu />
            </button>
          </div>
        )}
        {tela === "configuracoes" ? (
          <MenuConfiguracoes pagina={lugar.pagina} abrir={setLugar} voltar={() => ir(anterior.id)} voltaPara={anterior.nome} recolhido={recolhida}
            emTeste={!!estado.teste} campo={buscaAjustes} />
        ) : (
          <div className={voltou.current ? "lateral-parte voltando" : "lateral-parte"}>
            {TELAS.map(({ id, nome, Icone }) => {
              const quantas = id === "hoje" ? respostas : id === "achar" ? hoje.dados?.empresasNovas ?? 0 : 0;
              const espera = quantas === 0 ? null : id === "hoje" ? plural(quantas, "resposta esperando", "respostas esperando") : plural(quantas, "empresa nova", "empresas novas");
              return (
                <button
                  key={id}
                  type="button"
                  className="lateral-item"
                  aria-label={nome}
                  aria-description={espera ?? undefined}
                  title={recolhida ? [nome, espera].filter(Boolean).join(", ") : undefined}
                  aria-current={tela === id ? "page" : undefined}
                  onClick={() => ir(id)}
                >
                  <Icone />
                  <span className="lateral-nome">{nome}</span>
                  {espera && <span className="lateral-conta" aria-hidden="true"><span className="ponto" />{quantas}</span>}
                </button>
              );
            })}
          </div>
        )}
        {estado.versaoNova && estado.preferencias.avisarVersao && (
          <button type="button" className="lateral-item versao-nova" aria-label={`Versão nova: ${estado.versaoNova}`} title={recolhida ? `Versão nova: ${estado.versaoNova}` : undefined}
            onClick={() => ir("configuracoes", "geral", "versao")}>
            <IconeBaixar />
            <span className="lateral-nome">Versão nova</span>
          </button>
        )}
        {/* Fica no lugar nos dois menus. */}
        <BotaoAssistente aberto={assistente} recolhida={recolhida} alternar={() => alternarAssistente()} />
        <button type="button" className="lateral-item" aria-label="Configurações" title={recolhida ? "Configurações" : undefined}
          aria-current={tela === "configuracoes" ? "page" : undefined} onClick={() => ir("configuracoes")}>
          <IconeAjustes />
          <span className="lateral-nome">Configurações</span>
        </button>
      </nav>
      <main className="conteudo" ref={conteudo}>
        <ComPainel aoLado={aoLado} atual={empresa} vizinhas={vizinhas} abrir={abrir} fechar={fecharFicha} painel={empresa !== null && (
          <Cliente key={empresa} id={empresa} aoFechar={fecharFicha} abrir={abrir} daTela={daTela} comIa={estado.preferencias.responderComIa}
            mudou={() => setVersao((v) => v + 1)} anotando={(sim) => { anotando.current = sim; }} />
        )}>
          {tela === "hoje" && <Hoje key={String(nasMensagens)} nasMensagens={nasMensagens} estado={estado} mudar={mudar} hoje={hoje} abrir={abrir} ir={ir} perguntar={perguntar} />}
          {tela === "achar" && <Achar abrir={abrir} verMapa={estado.preferencias.verMapa} ligarMapa={() => void salvar({ verMapa: true })} visivel={empresa === null} aoLado={aoLado} verMensagens={verMensagens} viuNovas={recarregarHoje} />}
          {tela === "empresas" && <Empresas abrir={abrir} ir={ir} versao={versao} aberta={empresa} aoLado={aoLado} listar={setVizinhas} />}
          {tela === "campanhas" && <Campanhas ir={ir} verMensagens={verMensagens} negocio={estado.preferencias.nomeNegocio} abrir={abrir} versao={versao} aberta={empresa} aoLado={aoLado} listar={setVizinhas} />}
          {tela === "funil" && <Funil abrir={abrir} versao={versao} aberta={empresa} listar={setVizinhas} mexeu={() => setDaTela((v) => v + 1)} />}
          {tela === "resultados" && <Resultados perguntar={perguntar} verMensagens={verMensagens} meta={estado.preferencias.metaMes} salvarMeta={(metaMes) => salvar({ metaMes })} />}
          {tela === "negocio" && <MeuNegocio estado={estado} mudar={mudar} />}
          {tela === "configuracoes" && <Configuracoes lugar={lugar} estado={estado} mudar={mudar} salvar={salvar} recarregar={recarregar} trocouDados={trocouDados} />}
        </ComPainel>
      </main>
      {assistente && (
        <Assistente ligado={estado.preferencias.assistenteComIa} preferencias={estado.preferencias} ligar={async () => mudar({ ...estado, preferencias: await pedir("preferencias.salvar", { assistenteComIa: true }) })}
          salvar={async (m) => mudar({ ...estado, preferencias: await pedir("preferencias.salvar", m) })}
          tela={nomeDaTela} empresa={empresa} rascunho={rascunho} mudarRascunho={setRascunho} pronta={pronta} usouPronta={() => setPronta(null)} abrir={abrir}
          mudou={() => {
            window.dispatchEvent(new Event("crm:mudou"));
            recarregar();
          }}
          fechar={() => alternarAssistente(false)} />
      )}
      {saindo && (
        <Formulario titulo="Sair sem salvar?" botao="Sair sem salvar" perigo aoFechar={() => setSaindo(null)}
          enviar={async () => {
            anotando.current = false;
            mudarPara(saindo);
          }}>
          <p>{anotando.current ? "O que você escreveu na ficha ainda não foi registrado e se perde." : `O que você mudou em ${nomeDaTela} ainda não foi salvo e se perde.`}</p>
        </Formulario>
      )}
      {irPara && <IrPara telas={TODAS} ir={ir} abrir={abrir} nova={setNova} aoFechar={() => setIrPara(false)} />}
      {nova === "empresa" && (
        <FormEmpresa aoFechar={() => setNova(null)} aoSalvar={(id) => {
          mudouPorFora();
          abrir(id);
        }} />
      )}
      {nova === "tarefa" && (
        <FormTarefa empresaId={null} aoFechar={() => setNova(null)} mudou={() => {
          mudouPorFora();
          avisar({ texto: "Tarefa salva." });
        }} />
      )}
      {captura && <Captura inicial={captura.texto} abrir={abrir} aoFechar={fecharCaptura} />}
    </div>
  );
}

type AvisoNaTela = Aviso & { vez: number };
const NO_MAXIMO = 3;

/** Repetir a mesma notícia não empilha. Duas ações com volta são duas, mesmo com o texto igual. */
const mesmo = (a: Aviso, b: Aviso) => (a.chave !== undefined && a.chave === b.chave) || (a.texto === b.texto && !a.desfazer && !b.desfazer);

/** Sem lugar, sai primeiro a notícia, depois a volta mais antiga e, por último, a falha. O que acabou de chegar fica. */
function cabem(avisos: AvisoNaTela[]): AvisoNaTela[] {
  if (avisos.length <= NO_MAXIMO) return avisos;
  const antigos = avisos.slice(0, -1);
  const sai = antigos.find((a) => !a.desfazer && !a.erro) ?? antigos.find((a) => !a.erro) ?? antigos[0];
  return avisos.filter((a) => a !== sai);
}

function AvisosDoRodape({ avisos, fechar }: { avisos: readonly AvisoNaTela[]; fechar: (vez: number) => void }) {
  // Quem foi para o WhatsApp ainda encontra o aviso quando volta.
  const [fora, setFora] = useState(false);
  useEffect(() => {
    const saiu = () => setFora(true);
    const voltou = () => setFora(false);
    window.addEventListener("blur", saiu);
    window.addEventListener("focus", voltou);
    return () => {
      window.removeEventListener("blur", saiu);
      window.removeEventListener("focus", voltou);
    };
  }, []);
  // Com uma janela aberta, o que está fora dela fica coberto e não pode ser clicado: os avisos entram nela.
  // Ali só cabe o último. Os outros esperam a janela fechar, com o tempo parado.
  const janela = useUltimaJanela();
  const caixa = (
    <div className="aviso-rodape" role="status" aria-atomic="false">
      {avisos.map((a, i) => <UmAviso key={a.vez} aviso={a} parado={fora || (janela !== null && i < avisos.length - 1)} fechar={fechar} />)}
    </div>
  );
  return janela ? createPortal(caixa, janela) : caixa;
}

/** Some sozinho, mas não enquanto a pessoa está com o mouse ou o foco nele, nem quando é uma falha. */
function UmAviso({ aviso: a, parado, fechar }: { aviso: AvisoNaTela; parado: boolean; fechar: (vez: number) => void }) {
  const [segurando, setSegurando] = useState(false);
  useEffect(() => {
    if (a.erro || parado || segurando) return;
    const relogio = setTimeout(() => fechar(a.vez), a.desfazer ? 15_000 : 7_000);
    return () => clearTimeout(relogio);
  }, [a, fechar, parado, segurando]);
  return (
    <div className="aviso-caixa" role={a.erro ? "alert" : undefined} onMouseEnter={() => setSegurando(true)} onMouseLeave={() => setSegurando(false)}
      onFocus={() => setSegurando(true)} onBlur={() => setSegurando(false)}>
      {a.erro && <IconeAviso />}
      <span>{a.texto}</span>
      {a.desfazer && (
        <button type="button" onClick={() => {
          a.desfazer!();
          fechar(a.vez);
        }}>
          {a.nomeDesfazer ?? "Desfazer"}
        </button>
      )}
      <button type="button" className="fechar" aria-label="Fechar aviso" onClick={() => fechar(a.vez)}><IconeApagar t={14} /></button>
    </div>
  );
}
