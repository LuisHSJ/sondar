import { useContext, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { Erro, Escolha, Formulario, Grupo, Janela, Linha } from "../componentes";
import { semAcento } from "../formato";
import { Avisar, useDados, useTentar } from "../dados";
import { pedir, type AvisoTarefa, type Copia, type Estado, type MudancasDePreferencias, type TamanhoTexto, type Tema } from "../ponte";
import { IconeAchar, IconeAjustes, IconeApagar, IconeAviso, IconeCampanhas, IconeDados, IconeIa, IconeVoltar } from "../Icones";
import { AjustesAparelho, Guardado } from "./Aparelho";
import { AjustesVoz } from "./Audio";
import { AjustesIa } from "./Ia";
import { LigarTeste } from "./Teste";
import { AjustesConversas } from "./Whatsapp";

const TEMAS: readonly { id: Tema; nome: string }[] = [
  { id: "sistema", nome: "Igual ao Windows" },
  { id: "claro", nome: "Claro" },
  { id: "escuro", nome: "Escuro" },
];

const TAMANHOS: readonly { id: TamanhoTexto; nome: string }[] = [
  { id: "normal", nome: "Normal" },
  { id: "grande", nome: "Grande" },
  { id: "muitoGrande", nome: "Muito grande" },
];

const QUANDO = new Intl.DateTimeFormat("pt-BR", { dateStyle: "long", timeStyle: "short" });

/** As páginas aparecem no menu lateral, no lugar das telas. */
export type Pagina = "geral" | "conversas" | "achar" | "ia" | "dados";
export interface Lugar { pagina: Pagina; grupo?: string }

const PAGINAS: readonly { id: Pagina; nome: string; titulo: string; sub: string; palavras: string; Icone: () => ReactNode }[] = [
  { id: "geral", nome: "Geral", titulo: "Geral", sub: "A janela, a aparência, o modo de teste e os atalhos.", palavras: "preferências", Icone: IconeAjustes },
  { id: "conversas", nome: "Conversas", titulo: "Conversas", sub: "O envio das mensagens e o que o app registra por você.", palavras: "whatsapp mensagens", Icone: IconeCampanhas },
  { id: "achar", nome: "Achar empresas", titulo: "Achar empresas", sub: "Onde o app procura empresas novas.", palavras: "busca google maps receita mapa ruas", Icone: IconeAchar },
  { id: "ia", nome: "IA", titulo: "Inteligência artificial", sub: "A ajuda para escrever e conversar, com a IA que você escolher.", palavras: "inteligência artificial claude anthropic chatgpt openai codex gemini google deepseek openrouter ollama grok chave modelo assistente limite tokens", Icone: IconeIa },
  { id: "dados", nome: "Seus dados", titulo: "Seus dados", sub: "Onde ficam, as cópias e como levar para outro lugar.", palavras: "privacidade", Icone: IconeDados },
];

/** O que a busca acha dentro das páginas. O id é o do grupo na tela. */
const GRUPOS: readonly { pagina: Pagina; id: string; nome: string; palavras: string }[] = [
  { pagina: "geral", id: "app", nome: "App", palavras: "bandeja fechar relógio segundo plano" },
  { pagina: "geral", id: "avisos", nome: "Avisos", palavras: "tarefa hora lembrete notificação windows alarme" },
  { pagina: "geral", id: "aparencia", nome: "Aparência", palavras: "tema claro escuro cores tamanho do texto letra fonte zoom" },
  { pagina: "geral", id: "teste", nome: "Teste", palavras: "modo de teste testar treinar simular número" },
  { pagina: "geral", id: "atalhos", nome: "Atalhos de teclado", palavras: "teclas ctrl" },
  { pagina: "geral", id: "versao", nome: "Versão", palavras: "sobre atualização atualizar nova baixar github avisar" },
  { pagina: "conversas", id: "limite", nome: "Mensagens de campanha", palavras: "limite por dia diário envio bloqueio" },
  { pagina: "conversas", id: "envio", nome: "WhatsApp automático", palavras: "conectar qr code enviar sozinho aparelho dias horário intervalo aprovar ritmo modo automático ia responder sozinha atendimento 100%" },
  { pagina: "conversas", id: "registro", nome: "Registrar conversas", palavras: "atalho janela do whatsapp copiar texto resposta" },
  { pagina: "achar", id: "fontes", nome: "Onde procurar", palavras: "google maps receita busca mapa ruas openfreemap" },
  { pagina: "ia", id: "escrita", nome: "O que a IA pode fazer", palavras: "escrita assistente conversar escrever mensagens sugerir respostas clientes" },
  { pagina: "ia", id: "via", nome: "Conta e gasto", palavras: "qual ia claude code chatgpt openai codex gemini google deepseek openrouter grok ollama chave de api anthropic modelo haiku sonnet opus rápido limite gasto dólares custo" },
  { pagina: "ia", id: "limite-ia", nome: "Limite de uso", palavras: "avançado limite tokens franquia gasto" },
  { pagina: "ia", id: "consulta", nome: "Outros programas de IA", palavras: "avançado mcp consultar claude cursor codex ligação senha endereço" },
  { pagina: "dados", id: "pasta", nome: "Neste computador", palavras: "pasta onde ficam arquivos" },
  { pagina: "dados", id: "copias", nome: "Cópias de segurança", palavras: "cópia backup restaurar segunda pasta nuvem pendrive" },
  { pagina: "dados", id: "exportar", nome: "Exportar", palavras: "planilha csv excel json" },
];

const AVISOS: readonly { id: AvisoTarefa; nome: string }[] = [
  { id: "naHora", nome: "Na hora" },
  { id: "dezMinutos", nome: "10 minutos antes" },
  { id: "meiaHora", nome: "30 minutos antes" },
  { id: "umaHora", nome: "1 hora antes" },
  { id: "desligado", nome: "Não avisar" },
];

const ATALHOS_DO_APP: readonly { nome: string; teclas: string[] }[] = [
  { nome: "Trocar de tela, na ordem do menu", teclas: ["Ctrl", "1 a 7"] },
  { nome: "Ir para uma empresa ou tela", teclas: ["Ctrl", "P"] },
  { nome: "Abrir ou fechar o assistente", teclas: ["Ctrl", "K"] },
  { nome: "Recolher ou expandir o menu", teclas: ["Ctrl", "B"] },
  { nome: "Procurar na tela aberta", teclas: ["Ctrl", "F"] },
  { nome: "Próxima empresa e anterior, com o painel aberto", teclas: ["J", "K"] },
  { nome: "Abrir a mensagem no WhatsApp e, na volta, marcar como enviada", teclas: ["Ctrl", "Enter"] },
  { nome: "Texto maior, menor e normal", teclas: ["Ctrl", "+", "−", "0"] },
  { nome: "Fechar o painel ou sair das Configurações", teclas: ["Esc"] },
];

function procurar(busca: string, emTeste: boolean) {
  const termos = semAcento(busca).split(/\s+/).filter(Boolean);
  if (termos.length === 0) return { paginas: PAGINAS, grupos: [] };
  const tem = (...partes: string[]) => termos.every((x) => semAcento(partes.join(" ")).includes(x));
  return {
    paginas: PAGINAS.filter((p) => tem(p.nome, p.titulo, p.palavras)),
    grupos: GRUPOS.filter((g) => !(emTeste && g.id === "teste") && tem(g.nome, g.palavras)),
  };
}

/** O menu lateral dentro de Configurações: voltar, busca e páginas. */
export function MenuConfiguracoes({ pagina, abrir, voltar, voltaPara, recolhido, emTeste, campo }: {
  pagina: Pagina;
  abrir: (lugar: Lugar) => void;
  voltar: () => void;
  voltaPara: string;
  recolhido: boolean;
  emTeste: boolean;
  campo: RefObject<HTMLInputElement | null>;
}) {
  const [busca, setBusca] = useState("");
  // Recolhido não há campo: o menu mostra todas as páginas.
  const { paginas, grupos } = procurar(recolhido ? "" : busca, emTeste);
  const primeiro = () => {
    // Uma página com esse nome vem antes de um grupo, e um grupo, antes de uma palavra parecida.
    const nome = (x: { nome: string }) => semAcento(x.nome).includes(semAcento(busca.trim()));
    const p = paginas.find(nome);
    const g = grupos.find(nome) ?? grupos[0];
    if (p) abrir({ pagina: p.id });
    else if (g) abrir({ pagina: g.pagina, grupo: g.id });
    else if (paginas[0]) abrir({ pagina: paginas[0].id });
  };
  return (
    <div className="lateral-parte entrando">
      <button type="button" className="lateral-item lateral-volta" aria-label={`Voltar para ${voltaPara}`} title={`Voltar para ${voltaPara} (Esc)`} onClick={voltar}>
        <IconeVoltar /><span className="lateral-nome cortar">Voltar para {voltaPara}</span>
      </button>
      {!recolhido && (
        <div className="lateral-busca">
          <IconeAchar />
          <input ref={campo} type="search" aria-label="Buscar nas configurações" placeholder="Buscar" value={busca} onChange={(e) => setBusca(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && busca.trim()) primeiro();
              if (e.key === "Escape" && busca) setBusca("");
            }} />
          {busca
            ? <button type="button" className="botao icone leve" aria-label="Limpar busca" onClick={() => { setBusca(""); campo.current?.focus(); }}><IconeApagar t={12} /></button>
            : <kbd className="tecla" aria-hidden="true">/</kbd>}
        </div>
      )}
      {paginas.map(({ id, nome, Icone }) => (
        <button key={id} type="button" className="lateral-item" aria-label={nome} title={recolhido ? nome : undefined} aria-current={pagina === id ? "page" : undefined}
          onClick={() => abrir({ pagina: id })}>
          <Icone /><span className="lateral-nome">{nome}</span>
        </button>
      ))}
      {grupos.length > 0 && <p className="lateral-titulo">Seções</p>}
      {grupos.map((g) => {
        const onde = PAGINAS.find((p) => p.id === g.pagina)!.nome;
        return (
          <button key={g.id} type="button" className="lateral-item lateral-achado" aria-label={`${g.nome}, em ${onde}`} onClick={() => abrir({ pagina: g.pagina, grupo: g.id })}>
            <span className="cortar">{g.nome}</span><small className="cortar">{onde}</small>
          </button>
        );
      })}
      {!recolhido && busca.trim() && paginas.length + grupos.length === 0 && <p className="lateral-vazio" role="status">Nada com “{busca.trim()}”.</p>}
    </div>
  );
}

interface Props {
  lugar: Lugar;
  estado: Estado;
  mudar: (estado: Estado) => void;
  salvar: (mudancas: MudancasDePreferencias) => Promise<boolean>;
  recarregar: () => void;
  trocouDados: () => void;
}

export function Configuracoes({ lugar, estado, mudar, salvar, recarregar, trocouDados }: Props) {
  const { preferencias, ultimaCopia } = estado;
  const { pagina } = lugar;
  const rolagem = useRef<HTMLDivElement>(null);
  // Cada página começa do alto, e a busca leva até o grupo.
  useEffect(() => {
    if (rolagem.current) rolagem.current.scrollTop = 0;
    const grupo = lugar.grupo ? document.getElementById(`ajuste-${lugar.grupo}`) : null;
    grupo?.closest("details")?.setAttribute("open", "");
    grupo?.scrollIntoView?.({ block: "start" });
  }, [lugar]);
  const [ocupado, setOcupado] = useState<"copia" | "exportar" | null>(null);
  const [restaurando, setRestaurando] = useState(false);
  const [testando, setTestando] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);

  const comEspera = async (qual: "copia" | "exportar", acao: () => Promise<unknown>) => {
    setOcupado(qual);
    await tentar(acao);
    setOcupado(null);
  };

  const { titulo, sub } = PAGINAS.find((p) => p.id === pagina)!;
  return (
    <section className="tela" aria-labelledby="titulo-config">
      <div className="rolar ajustes" ref={rolagem}>
        <header>
          <h1 id="titulo-config">{titulo}</h1>
          <p>{sub}</p>
        </header>

        {pagina === "geral" && (
          <>
            <Grupo id="app" titulo="App" sub="Como a janela abre e fecha.">
              <Linha
                rotulo={<label htmlFor="bandeja">Continuar na bandeja ao fechar</label>}
                ajuda="O app fica no ícone perto do relógio. Para fechar de vez, use Sair no menu desse ícone."
              >
                <input
                  id="bandeja"
                  type="checkbox"
                  role="switch"
                  className="chave"
                  checked={preferencias.manterNaBandeja}
                  onChange={(e) => void salvar({ manterNaBandeja: e.target.checked })}
                />
              </Linha>
            </Grupo>
            <Grupo id="avisos" titulo="Avisos" sub="Do Windows, com o app aberto na janela ou na bandeja.">
              <Linha rotulo="Tarefa com hora marcada" ajuda="O Windows mostra o que você marcou, com o nome da empresa.">
                <select className="campo" aria-label="Avisar da tarefa com hora marcada" value={preferencias.avisoTarefa} onChange={(e) => void salvar({ avisoTarefa: e.target.value as AvisoTarefa })}>
                  {AVISOS.map(({ id, nome }) => <option key={id} value={id}>{nome}</option>)}
                </select>
              </Linha>
            </Grupo>
            <Grupo id="aparencia" titulo="Aparência" sub="As cores e o tamanho do que aparece na janela.">
              <Linha rotulo="Tema">
                <Escolha rotulo="Tema" valor={preferencias.tema} opcoes={TEMAS} mudar={(tema) => void salvar({ tema })} />
              </Linha>
              <Linha rotulo="Tamanho do texto" ajuda="Aumenta tudo dentro do app. Também com Ctrl + e Ctrl −.">
                <Escolha rotulo="Tamanho do texto" valor={preferencias.tamanhoTexto} opcoes={TAMANHOS} mudar={(tamanhoTexto) => void salvar({ tamanhoTexto })} />
              </Linha>
            </Grupo>
            {!estado.teste && (
              <Grupo id="teste" titulo="Teste" sub="Para treinar antes de falar com uma empresa de verdade.">
              <Linha rotulo="Modo de teste" ajuda="Faça a abordagem inteira sem falar com nenhuma empresa: toda conversa abre em um número que você escolhe.">
                <button type="button" className="botao" onClick={() => setTestando(true)}>Ligar</button>
              </Linha>
              </Grupo>
            )}
            <Grupo id="atalhos" titulo="Atalhos de teclado" sub="Valem com a janela do app em foco.">
              {ATALHOS_DO_APP.map(({ nome, teclas }) => (
                <Linha key={nome} rotulo={nome}>
                  <span className="teclas">{teclas.map((x) => <kbd key={x} className="tecla">{x}</kbd>)}</span>
                </Linha>
              ))}
            </Grupo>
            <Grupo id="versao" titulo="Versão">
              <Linha rotulo={`${estado.nome} ${estado.versao}`} ajuda="A versão instalada neste computador." />
              {estado.versaoNova && preferencias.avisarVersao && (
                <Linha rotulo={`A ${estado.versaoNova} já saiu`} ajuda="Baixe o instalador e abra: ele instala por cima desta, e os seus dados continuam.">
                  <button type="button" className="botao principal" onClick={() => void tentar(() => pedir("versao.abrir", {}))}>Abrir a página para baixar</button>
                </Linha>
              )}
              <Linha rotulo={<label htmlFor="avisar-versao">Avisar quando sair versão nova</label>}
                ajuda="O app pergunta ao GitHub uma vez por dia. Ele recebe o seu endereço de internet e a versão instalada, e nada do que está no app.">
                <input id="avisar-versao" type="checkbox" role="switch" className="chave" checked={preferencias.avisarVersao} onChange={(e) => void salvar({ avisarVersao: e.target.checked })} />
              </Linha>
            </Grupo>
          </>
        )}

        {pagina === "conversas" && (
          <>
            <Grupo id="limite" titulo="Mensagens de campanha" sub="Quantas saem por dia, com você ou com o app enviando.">
              <Linha
                rotulo={<label htmlFor="limite">Limite por dia</label>}
                ajuda="Conta as mensagens de campanha que você confirmou e as que o app enviou. Muitas mensagens para quem não conhece você podem fazer o WhatsApp bloquear o número."
              >
                {/* Valor inválido: o app explica, e o campo volta ao que vale. */}
                <Guardado id="limite" valor={String(preferencias.limiteDiario)} guardar={(v) => salvar({ limiteDiario: Number(v) || 0 })} />
              </Linha>
            </Grupo>
            <Grupo id="envio" titulo="WhatsApp automático" sub="O app conectado à sua conta, por QR code. Ele envia as campanhas e, se você quiser, a IA responde sozinha.">
              <AjustesAparelho emTeste={estado.teste !== null} preferencias={preferencias} salvar={salvar} />
            </Grupo>
            <Grupo id="registro" titulo="Registrar conversas" sub="Como o que foi conversado chega à ficha da empresa.">
              <AjustesVoz />
              <AjustesConversas preferencias={preferencias} salvar={salvar} />
            </Grupo>
          </>
        )}

        {pagina === "achar" && (
          <Grupo id="fontes" titulo="Onde procurar" sub="A Receita entra em toda busca.">
            <Linha
              rotulo={<label htmlFor="maps">Procurar também no Google Maps</label>}
              ajuda="O Google não autoriza esse tipo de consulta e pode recusar por um tempo. Desligado, o app usa só a Receita, que não informa o site das empresas."
            >
              <input
                id="maps"
                type="checkbox"
                role="switch"
                className="chave"
                checked={preferencias.buscarNoMaps}
                onChange={(e) => void salvar({ buscarNoMaps: e.target.checked })}
              />
            </Linha>
            <Linha
              rotulo={<label htmlFor="ver-mapa">Ver as empresas em um mapa</label>}
              ajuda="As ruas vêm do OpenFreeMap, que recebe o seu endereço de internet e o pedaço da cidade na tela. Nomes, telefones e a sua busca não vão para ele. Desligar apaga as ruas guardadas neste computador."
            >
              <input id="ver-mapa" type="checkbox" role="switch" className="chave" checked={preferencias.verMapa} onChange={(e) => void salvar({ verMapa: e.target.checked })} />
            </Linha>
          </Grupo>
        )}

        {pagina === "ia" && (
          <AjustesIa preferencias={preferencias} salvar={salvar} />
        )}

        {pagina === "dados" && (
          <>
            <Grupo id="pasta" titulo="Neste computador" sub="Empresas, conversas e campanhas ficam em uma pasta sua.">
              <Linha rotulo="Onde ficam" ajuda={<span className="selecionavel">{estado.pastaDados}</span>}>
                <button type="button" className="botao" onClick={() => void tentar(() => pedir("pasta.abrir", { qual: "dados" }))}>
                  Abrir pasta
                </button>
              </Linha>
              <Linha rotulo="Quem pode ver" ajuda="A pasta e as cópias não têm senha: quem entra na sua conta do Windows consegue ler. O app é para uma pessoa, em um computador, e não junta dados de dois." />
            </Grupo>
            <Grupo id="copias" titulo="Cópias de segurança" sub="Para voltar atrás se algo der errado.">
              <Linha
                rotulo="Cópia de segurança"
                ajuda={
                  <span aria-live="polite">
                    {ultimaCopia ? `Última: ${QUANDO.format(new Date(ultimaCopia.criadaEm))}.` : "Nenhuma cópia feita ainda."}{" "}
                    O app também faz uma por dia e guarda as 14 mais novas.
                  </span>
                }
              >
                <div className="botoes">
                  <button type="button" className="botao" onClick={() => setRestaurando(true)}>Restaurar</button>
                  <button
                    type="button"
                    className="botao"
                    disabled={ocupado !== null}
                    onClick={() => void comEspera("copia", async () => {
                      await pedir("copia.criar", {});
                      mudar(await pedir("app.estado", {}));
                    })}
                  >
                    {ocupado === "copia" ? "Copiando…" : "Fazer cópia"}
                  </button>
                </div>
              </Linha>
              <Linha
                rotulo="Segunda pasta para as cópias"
                ajuda={
                  <>
                    {preferencias.pastaCopias
                      ? <span className="selecionavel">{preferencias.pastaCopias}</span>
                      : "Hoje as cópias ficam só neste computador. Escolha um pendrive ou uma pasta da nuvem que só você abra."}
                    {estado.avisoCopia && <span className="com-icone ruim"><IconeAviso t={14} /><span>{estado.avisoCopia}</span></span>}
                  </>
                }
              >
                <button type="button" className="botao" onClick={() => void tentar(async () => mudar(await pedir("copia.escolherPasta", {})))}>
                  {preferencias.pastaCopias ? "Trocar" : "Escolher pasta"}
                </button>
              </Linha>
            </Grupo>
            <Grupo id="exportar" titulo="Exportar" sub="Para usar seus dados em outro programa.">
              <Linha rotulo="Exportar tudo" ajuda="Planilhas CSV para o Excel e um arquivo JSON completo, em uma pasta nova.">
                <button type="button" className="botao" disabled={ocupado !== null} onClick={() => void comEspera("exportar", () => pedir("dados.exportar", {}))}>
                  {ocupado === "exportar" ? "Exportando…" : "Exportar"}
                </button>
              </Linha>
            </Grupo>
          </>
        )}
      </div>
      {testando && <LigarTeste trocou={trocouDados} aoFechar={() => setTestando(false)} />}
      {restaurando && (
        <Restaurar
          aoFechar={() => setRestaurando(false)}
          pronto={() => {
            setRestaurando(false);
            avisar({ texto: "Dados restaurados. Os que estavam antes ficaram guardados em outra cópia." });
            recarregar();
          }}
        />
      )}
    </section>
  );
}

const ROTULOS: Record<string, string> = {
  manual: "feita por você",
  automatica: "automática",
  "antes-da-importacao": "antes de uma importação",
  "antes-de-restaurar": "antes de restaurar",
};

function Restaurar({ aoFechar, pronto }: { aoFechar: () => void; pronto: () => void }) {
  const { dados: copias, erro } = useDados("copia.listar", {});
  const [escolhida, setEscolhida] = useState<Copia | "arquivo" | null>(null);
  if (escolhida) {
    return (
      <Formulario
        key="confirmar"
        titulo="Trocar os dados atuais pelos da cópia?"
        botao={escolhida === "arquivo" ? "Escolher arquivo e restaurar" : "Restaurar"}
        aoFechar={aoFechar}
        enviar={async () => {
          if (await pedir("copia.restaurar", { arquivo: escolhida === "arquivo" ? null : escolhida.arquivo })) pronto();
        }}
      >
        {escolhida !== "arquivo" && <p>Cópia de {QUANDO.format(new Date(escolhida.criadaEm))}.</p>}
        <p>O que você fez depois dela sai da tela. Antes de trocar, o app guarda os dados de agora em outra cópia, então dá para voltar.</p>
      </Formulario>
    );
  }
  return (
    <Janela key="lista" titulo="Restaurar uma cópia" aoFechar={aoFechar}>
      <div className="janela-corpo">
        {erro && <Erro>{erro}</Erro>}
        {copias?.length === 0 && <p>Nenhuma cópia neste computador.</p>}
        {copias && copias.length > 0 && (
          <ul className="lisa escolhas">
            {copias.map((c) => (
              <li key={c.arquivo} className="linha">
                <span className="crescer">
                  {QUANDO.format(new Date(c.criadaEm))}
                  <small>{ROTULOS[c.rotulo] ?? "antes de uma atualização"}</small>
                </span>
                <button type="button" className="botao" onClick={() => setEscolhida(c)}>Restaurar</button>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div className="janela-fim">
        <button type="button" className="botao na-ponta" onClick={() => setEscolhida("arquivo")}>Usar outro arquivo</button>
        <button type="button" className="botao leve" onClick={aoFechar}>Fechar</button>
      </div>
    </Janela>
  );
}
