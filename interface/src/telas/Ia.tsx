import { useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { Atencao, Escolha, Formulario, Grupo, Linha } from "../componentes";
import { IconeCerto } from "../Icones";
import { Avisar, mensagemDe, useDados, useTentar } from "../dados";
import { plural } from "../formato";
import { pedir, type CondicaoIa, type Estado, type GastoIa, type Mensagem, type ModeloIa, type MudancasDePreferencias, type Preferencias, type ViaIa } from "../ponte";
import { AjustesConsulta } from "./Consulta";
import { Condicao, EscolherIa, FUNCIONAM, IAS, condicaoEmPalavras } from "./QualIa";

const DOLARES = [
  { id: "5", nome: "US$ 5" },
  { id: "20", nome: "US$ 20" },
  { id: "50", nome: "US$ 50" },
  { id: "0", nome: "Sem limite" },
] as const;

const MODELOS: readonly { id: ModeloIa; nome: string }[] = [
  { id: "haiku", nome: "Mais rápido" },
  { id: "sonnet", nome: "Equilibrado" },
  { id: "opus", nome: "Melhor" },
];

const LIMITES = [
  { id: "0", nome: "Sem limite" },
  { id: "500000", nome: "500 mil" },
  { id: "2000000", nome: "2 milhões" },
  { id: "5000000", nome: "5 milhões" },
] as const;

type Permissao = "escreverComIa" | "responderComIa" | "assistenteComIa";

/** `salvar` falha com o motivo. */
interface PropsLigar { preferencias: Preferencias; ligar: () => Promise<unknown>; salvar: (m: MudancasDePreferencias) => Promise<unknown>; aoFechar: () => void }

const comQue = (via: ViaIa) => {
  const { quem, tipo, programa } = IAS[via];
  if (tipo === "plano") return `O app usa o ${programa} neste computador, com a sua conta.`;
  return tipo === "chave" ? `O app usa a sua chave de API, e cada pedido é cobrado na sua conta d${quem}.` : "O app usa a IA do endereço que você escolheu.";
};

const reler = () => window.dispatchEvent(new Event("crm:mudou"));

/** O que falta para o plano funcionar, com o botão que resolve. */
function BotaoDoPlano({ condicao, via }: { condicao: CondicaoIa; via: ViaIa }) {
  const tentar = useTentar();
  if (condicao === "naoInstalado") return <button type="button" className="botao" onClick={() => void tentar(() => pedir("ia.abrirPagina", { via, qual: "instalar" }))}>Ver como instalar</button>;
  if (condicao === "semEntrar") return <button type="button" className="botao" onClick={() => void tentar(() => pedir("ia.entrar", {}))}>Entrar</button>;
  return null;
}

/** Diz o que sai do computador e confere, sem gastar nada, se a IA vai funcionar. */
function Ligar({ titulo, preferencias, ligar, salvar, aoFechar, children }: PropsLigar & { titulo: string; children: ReactNode }) {
  const via = preferencias.viaIa;
  const { dados, erro, recarregar } = useDados("ia.situacao", {});
  const [escolhendo, setEscolhendo] = useState(false);
  const condicao = dados?.via === via ? dados.condicao : undefined;
  const falta = condicao !== undefined && !FUNCIONAM.includes(condicao);
  // No lugar desta janela, e não por cima: um formulário não pode ficar dentro do outro.
  if (escolhendo) return <EscolherIa preferencias={preferencias} chaves={dados?.chaves ?? []} salvar={salvar} aoFechar={() => { setEscolhendo(false); reler(); }} />;
  return (
    <Formulario titulo={titulo} botao="Ligar" aoFechar={aoFechar} enviar={async () => {
      const agora = (await pedir("ia.situacao", {})).condicao;
      if (!FUNCIONAM.includes(agora)) {
        await recarregar();
        throw new Error(`A IA ainda não vai funcionar. ${condicaoEmPalavras(agora, via)[0]}`);
      }
      await ligar();
    }}>
      {children}
      <div role="status">{erro ?? (condicao ? <><span className="forte">{IAS[via].nome}.</span> <Condicao condicao={condicao} via={via} /></> : "Conferindo se a IA vai funcionar…")}</div>
      {falta && (
        <div className="grupo">
          {(condicao === "naoInstalado" || condicao === "semEntrar") && (
            <Linha rotulo={condicao === "semEntrar" ? "Entrar na conta" : `Instalar o ${IAS[via].programa}`} ajuda={IAS[via].para}><BotaoDoPlano condicao={condicao} via={via} /></Linha>
          )}
          <Linha rotulo={IAS[via].tipo === "plano" ? "Usar outra IA" : "Completar, ou usar outra IA"} ajuda="Claude, ChatGPT, Gemini, DeepSeek e outras, pelo seu plano ou por uma chave de API.">
            <button type="button" className="botao" onClick={() => setEscolhendo(true)}>Escolher a IA</button>
          </Linha>
          <Linha rotulo="Já resolveu?" ajuda="Conferir não gasta nada.">
            <button type="button" className="botao" onClick={() => void recarregar()}>Conferir de novo</button>
          </Linha>
        </div>
      )}
      <p className="fraco">O app funciona sem IA. Você pode ligar depois, em Configurações.</p>
    </Formulario>
  );
}

/** O que sai do computador, antes de sair pela primeira vez. */
export function LigarIa(props: PropsLigar) {
  return (
    <Ligar titulo="Escrever mensagens com IA" {...props}>
      <p>{comQue(props.preferencias.viaIa)} A cada mensagem, ele envia para {IAS[props.preferencias.viaIa].quem}:</p>
      <ul className="pontos-lista">
        <li><IconeCerto /><span>nome, cidade e ramo da empresa, e o primeiro nome e o cargo do contato</span></li>
        <li><IconeCerto /><span>o que o app verificou no Google, no site dela e na Receita</span></li>
        <li><IconeCerto /><span>o que está em Meu negócio, o texto da campanha e as mensagens dela que você já enviou</span></li>
      </ul>
      <p>Telefone, e-mail, CNPJ, a lista de sócios, suas anotações e as respostas dos clientes não são enviados.</p>
      <p className="fraco">A IA só escreve, e não envia nada. Leia cada texto antes de enviar ou aprovar.</p>
    </Ligar>
  );
}

/** A conversa com o cliente só sai do computador com esta permissão, separada da outra. */
export function LigarRespostas(props: PropsLigar) {
  return (
    <Ligar titulo="Sugerir respostas com IA" {...props}>
      <p>{comQue(props.preferencias.viaIa)} Quando você pede uma sugestão ou o resumo da conversa, ele envia para {IAS[props.preferencias.viaIa].quem}:</p>
      <ul className="pontos-lista">
        <li><IconeCerto /><span>as últimas 12 mensagens da conversa, com os nomes que aparecem nelas</span></li>
        <li><IconeCerto /><span>nome, cidade e ramo da empresa, o primeiro nome e o cargo do contato, e o que o app verificou sobre ela</span></li>
        <li><IconeCerto /><span>o que está em Meu negócio, com as perguntas frequentes e os exemplos de resposta, e a oferta da campanha</span></li>
      </ul>
      <p>Telefones, e-mails e CNPJ são retirados, também das mensagens. A lista de sócios, suas anotações, as fotos e os arquivos não são enviados.</p>
      <p className="fraco">O que o cliente escreve não muda preço, prazo nem desconto: o que não estiver no seu cadastro vira uma pergunta para você. Quem envia é você.</p>
    </Ligar>
  );
}

/** A única vez em que a IA fala com um cliente sem a pessoa ler antes. */
export function LigarModo(props: PropsLigar) {
  return (
    <Ligar titulo="Deixar a IA responder sozinha" {...props}>
      <Atencao><b className="forte">Ninguém lê antes de sair.</b> A IA pode errar, e o cliente recebe a mensagem como sua. O WhatsApp não permite esse uso, e o risco de perder o número aumenta.</Atencao>
      <ul className="pontos-lista">
        <li><IconeCerto /><span>Ela responde só às empresas cadastradas que escreverem depois que você ligar, com o que está em Meu negócio</span></li>
        <li><IconeCerto /><span>Desconto, fechamento, reclamação e o que ela não sabe ficam com você, e o app avisa</span></li>
        <li><IconeCerto /><span>Quem pede para parar recebe uma despedida e nenhuma mensagem depois</span></li>
        <li><IconeCerto /><span>Se perguntarem, ela diz que é um assistente automático</span></li>
        <li><IconeCerto /><span>Se você escrever para o cliente pelo celular, ela sai daquela conversa</span></li>
      </ul>
      <p>{comQue(props.preferencias.viaIa)} A cada resposta, ele envia para {IAS[props.preferencias.viaIa].quem} as últimas 12 mensagens da conversa, os dados públicos da empresa e o que está em Meu negócio, sem telefones, e-mails nem CNPJ.</p>
      <p className="fraco">Antes de ligar, preencha preços, prazos e perguntas frequentes em Meu negócio, e teste no modo de teste.</p>
    </Ligar>
  );
}

/** O assistente consulta o que precisa. A pessoa sabe antes o que ele pode ver. */
export function LigarAssistente(props: PropsLigar) {
  return (
    <Ligar titulo="Ligar o assistente" {...props}>
      <p>{comQue(props.preferencias.viaIa)} Para responder, a IA consulta o que precisa, e isso vai para {IAS[props.preferencias.viaIa].quem}:</p>
      <ul className="pontos-lista">
        <li><IconeCerto /><span>o que você escreve para o assistente</span></li>
        <li><IconeCerto /><span>empresas, negócios (com o motivo dos perdidos), tarefas, campanhas, buscas e resultados</span></li>
        <li><IconeCerto /><span>as mensagens trocadas com clientes, quando a pergunta é sobre eles</span></li>
        <li><IconeCerto /><span>o que está em Meu negócio e algumas configurações</span></li>
      </ul>
      <p>Telefones, e-mails, CNPJ, a lista de sócios e suas anotações não são enviados.</p>
      <p className="fraco">O assistente só propõe. Cada mudança mostra o antes e o depois, e só vale quando você aprova. Ele não envia mensagens nem apaga nada.</p>
    </Ligar>
  );
}

const JANELAS = { escreverComIa: LigarIa, responderComIa: LigarRespostas, assistenteComIa: LigarAssistente };

const gastou = (g: GastoIa | undefined) => g && g.pedidos > 0 && <> Neste mês: {plural(g.pedidos, "pedido", "pedidos")}, {plural(g.tokens, "token", "tokens")}.</>;

const dolares = (micros: number) => (micros / 1_000_000).toLocaleString("pt-BR", { style: "currency", currency: "USD" });

type Salvar = (m: MudancasDePreferencias) => Promise<boolean>;
const ouFalhar = (salvar: Salvar) => async (m: MudancasDePreferencias) => {
  if (!(await salvar(m))) throw new Error("Não foi salvo. Confira os campos.");
};

/** Com qual IA o app funciona, e quanto ela pode gastar. */
function ContaDaIa({ preferencias: p, salvar, situacao }: { preferencias: Preferencias; salvar: Salvar; situacao: Situacao }) {
  const { dados, erro, recarregar } = situacao;
  const [escolhendo, setEscolhendo] = useState(false);
  const tentar = useTentar();
  const ia = IAS[p.viaIa];
  const condicao = dados?.via === p.viaIa ? dados.condicao : null;
  const temChave = dados?.chaves.includes(p.viaIa) ?? false;
  const escrito = p.modelosIa[p.viaIa];
  return (
    <Grupo id="via" titulo="Conta e gasto" sub="Qual IA o app usa, com qual conta, e até quanto ela pode gastar.">
      <Linha rotulo={ia.nome} ajuda={<span aria-live="polite">{erro ?? (condicao ? <Condicao condicao={condicao} via={p.viaIa} /> : "Conferindo…")}</span>}>
        <button type="button" className={condicao === "semChave" || condicao === "incompleto" ? "botao principal" : "botao"} onClick={() => setEscolhendo(true)}>{ia.tipo === "plano" ? "Trocar a IA" : "Trocar a IA ou a chave"}</button>
      </Linha>
      {(condicao === "naoInstalado" || condicao === "semEntrar") && (
        <Linha rotulo={condicao === "semEntrar" ? "Entrar na conta" : `Instalar o ${ia.programa}`} ajuda="Depois, volte para esta janela. O app confere sozinho.">
          <BotaoDoPlano condicao={condicao} via={p.viaIa} />
        </Linha>
      )}
      {temChave && (
        <Linha rotulo="Chave de API" ajuda="Guardada neste computador, protegida pela sua conta do Windows. Apagar aqui não cancela a chave: para isso, apague também no site da IA.">
          <button type="button" className="botao" onClick={() => void tentar(() => pedir("ia.apagarChave", { via: p.viaIa })).then(recarregar)}>Apagar chave</button>
        </Linha>
      )}
      {escrito ? <Linha rotulo="Modelo" ajuda="Você escolheu pelo nome. Para mudar, use o botão de trocar a IA."><span className="fraco">{escrito}</span></Linha> : ia.tamanhos && (
        <Linha rotulo="Modelo" ajuda={ia.tamanhos}>
          <Escolha rotulo="Modelo" valor={p.modeloIa} opcoes={MODELOS} mudar={(modeloIa) => void salvar({ modeloIa })} />
        </Linha>
      )}
      {ia.tipo === "chave" && (
        <Linha rotulo="Limite de gasto por mês" ajuda={<>Ao chegar nele, a IA para até o mês virar, e o resto do app continua. {dados && <>Neste mês: {dolares(dados.cobrado)}, pela conta do app. </>}O valor exato está na sua conta d{ia.quem}.</>}>
          <Escolha rotulo="Limite de gasto por mês" valor={DOLARES.find((l) => l.id === String(p.limiteDolares))?.id ?? null} opcoes={DOLARES} mudar={(l) => void salvar({ limiteDolares: Number(l) })} />
        </Linha>
      )}
      {escolhendo && <EscolherIa preferencias={p} chaves={dados?.chaves ?? []} salvar={ouFalhar(salvar)} aoFechar={() => { setEscolhendo(false); void recarregar(); }} />}
    </Grupo>
  );
}

/** O que quase ninguém precisa mudar. A busca das configurações abre este bloco quando leva até ele. */
function Avancado({ preferencias: p, salvar, situacao: { dados } }: { preferencias: Preferencias; salvar: Salvar; situacao: Situacao }) {
  const usados = dados ? dados.gasto.tokens + dados.gastoRespostas.tokens + dados.gastoAssistente.tokens : 0;
  return (
    <details>
      <summary>Avançado</summary>
      <Grupo id="limite-ia" titulo="Limite de uso" sub="Para a IA do app não gastar toda a franquia do seu plano.">
        {IAS[p.viaIa].tipo === "chave" ? <Linha rotulo="Limite por mês" ajuda="Com a chave de API, o limite é em dinheiro e fica em Conta e gasto." /> : (
          <Linha rotulo="Limite de tokens por mês" ajuda={<>Token é um pedaço de palavra: é assim que as IAs medem o uso. Ao chegar no limite, a IA para até o mês virar, e o resto do app continua.{usados > 0 && <> Usados neste mês: {usados.toLocaleString("pt-BR")}.</>}</>}>
            <Escolha rotulo="Limite de tokens por mês" valor={LIMITES.find((l) => l.id === String(p.limiteIa))?.id ?? null} opcoes={LIMITES} mudar={(l) => void salvar({ limiteIa: Number(l) })} />
          </Linha>
        )}
      </Grupo>
      <AjustesConsulta />
    </details>
  );
}

type Situacao = ReturnType<typeof useDados<"ia.situacao">>;

export function AjustesIa({ preferencias, salvar }: { preferencias: Preferencias; salvar: Salvar }) {
  const situacao = useDados("ia.situacao", {});
  const { dados } = situacao;
  const [ligando, setLigando] = useState<Permissao | null>(null);
  const JanelaLigar = JANELAS[ligando ?? "escreverComIa"];
  return (
    <>
      <Grupo id="escrita" titulo="O que a IA pode fazer" sub="Ela sugere, e você lê e envia. Só envia sozinha se você ligar isso em Conversas.">
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="ia">Escrever mensagens com IA</label>
          <div className="linha-ajuda">Para as mensagens de campanha, com o que o app verificou de cada empresa.{gastou(dados?.gasto)}</div>
        </div>
        <input
          id="ia"
          type="checkbox"
          role="switch"
          className="chave"
          checked={preferencias.escreverComIa}
          onChange={(e) => (e.target.checked ? setLigando("escreverComIa") : void salvar({ escreverComIa: false }))}
        />
      </div>
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="ia-respostas">Sugerir respostas aos clientes</label>
          <div className="linha-ajuda">A IA lê a conversa e propõe o texto. Você lê, muda e envia.{gastou(dados?.gastoRespostas)}</div>
        </div>
        <input
          id="ia-respostas"
          type="checkbox"
          role="switch"
          className="chave"
          checked={preferencias.responderComIa}
          onChange={(e) => (e.target.checked ? setLigando("responderComIa") : void salvar({ responderComIa: false }))}
        />
      </div>
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="ia-assistente">Assistente</label>
          <div className="linha-ajuda">Conversa com você em qualquer tela, com Ctrl K. Só muda algo quando você aprova.{gastou(dados?.gastoAssistente)}</div>
        </div>
        <input
          id="ia-assistente"
          type="checkbox"
          role="switch"
          className="chave"
          checked={preferencias.assistenteComIa}
          onChange={(e) => (e.target.checked ? setLigando("assistenteComIa") : void salvar({ assistenteComIa: false }))}
        />
      </div>
      </Grupo>
      <ContaDaIa preferencias={preferencias} salvar={salvar} situacao={situacao} />
      <Avancado preferencias={preferencias} salvar={salvar} situacao={situacao} />
      {ligando && <JanelaLigar preferencias={preferencias} ligar={() => salvar({ [ligando]: true })} salvar={ouFalhar(salvar)} aoFechar={() => setLigando(null)} />}
    </>
  );
}

/** Liga a IA a partir de qualquer tela. */
export function useIa(estado: Estado, mudar: (estado: Estado) => void, permissao: Permissao = "escreverComIa") {
  const [depois, setDepois] = useState<(() => void) | null>(null);
  const ligada = estado.preferencias[permissao];
  /** Faz já, ou explica primeiro o que é enviado. */
  const comIa = useCallback((acao: () => void) => (ligada ? acao() : setDepois(() => acao)), [ligada]);
  const JanelaLigar = JANELAS[permissao];
  const janela = depois && (
    <JanelaLigar
      preferencias={estado.preferencias}
      ligar={async () => {
        mudar({ ...estado, preferencias: await pedir("preferencias.salvar", { [permissao]: true }) });
        depois();
      }}
      salvar={async (m) => mudar({ ...estado, preferencias: await pedir("preferencias.salvar", m) })}
      aoFechar={() => setDepois(null)}
    />
  );
  return { comIa, janela };
}

const JUNTAS = 3;

/** Escreve várias, algumas ao mesmo tempo. Para na primeira falha: quase sempre é a franquia ou o login. */
export function useEscrita(mudou: () => Promise<void>) {
  const [ids, setIds] = useState<ReadonlySet<number>>(new Set());
  const [lote, setLote] = useState<{ feitas: number; total: number } | null>(null);
  const parar = useRef(false);
  const avisar = useContext(Avisar);
  useEffect(() => () => { parar.current = true; }, []);

  const marcar = (id: number, escrevendo: boolean) => setIds((antes) => {
    const novos = new Set(antes);
    if (escrevendo) novos.add(id);
    else novos.delete(id);
    return novos;
  });

  const uma = async (m: Mensagem) => {
    marcar(m.id, true);
    try {
      return await pedir("fila.gerar", { id: m.id });
    } finally {
      marcar(m.id, false);
    }
  };

  const todas = async (mensagens: Mensagem[]) => {
    parar.current = false;
    const faltam = [...mensagens];
    let feitas = 0;
    const erros: { empresa: string; texto: string }[] = [];
    setLote({ feitas, total: mensagens.length });
    const trabalhar = async () => {
      while (!parar.current) {
        const m = faltam.shift();
        if (!m) return;
        try {
          await uma(m);
          setLote({ feitas: ++feitas, total: mensagens.length });
          await mudou();
        } catch (e) {
          const texto = mensagemDe(e);
          erros.push({ empresa: m.empresa, texto });
          // Um texto recusado é só desta empresa. O resto vale para todas.
          if (!texto.includes("recusou")) parar.current = true;
        }
      }
    };
    await Promise.all(Array.from({ length: JUNTAS }, trabalhar));
    setLote(null);
    const [primeiro] = erros;
    if (primeiro) avisar({ texto: `${plural(feitas, "mensagem escrita", "mensagens escritas")}. ${primeiro.empresa}: ${primeiro.texto}`, erro: true });
    else avisar({ texto: `${plural(feitas, "mensagem escrita", "mensagens escritas")}. Leia cada uma antes de abrir.` });
  };

  return { ids, lote, uma, todas, parar: () => { parar.current = true; } };
}
