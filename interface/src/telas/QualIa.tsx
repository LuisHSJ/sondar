import { useState } from "react";
import { Formulario } from "../componentes";
import { IconeAviso } from "../Icones";
import { useTentar } from "../dados";
import { pedir, type CondicaoIa, type MudancasDePreferencias, type Preferencias, type ViaIa } from "../ponte";

interface Ia {
  nome: string;
  /** A empresa que recebe os dados, com o artigo: "a OpenAI". */
  quem: string;
  /** Como a pessoa paga. */
  tipo: "plano" | "chave" | "servidor";
  /** O programa e o plano, quando é por um. */
  programa?: string;
  plano?: string;
  para: string;
  aviso?: string;
  /** O que cada tamanho custa. */
  tamanhos: string;
}

export const IAS: Record<ViaIa, Ia> = {
  claudeCode: {
    nome: "Claude, pelo seu plano", quem: "a Anthropic", tipo: "plano", programa: "Claude Code", plano: "Claude",
    para: "Para quem já paga um plano do Claude, como o Pro ou o Max. Usa a franquia dele, pelo Claude Code, um programa grátis da Anthropic.",
    tamanhos: "O mais rápido (Haiku) gasta menos da franquia. O equilibrado (Sonnet) gasta mais, e o melhor (Opus), mais ainda.",
  },
  codex: {
    nome: "ChatGPT, pelo seu plano", quem: "a OpenAI", tipo: "plano", programa: "Codex", plano: "ChatGPT",
    para: "Para quem já paga um plano do ChatGPT, como o Plus ou o Pro. Usa a franquia dele, pelo Codex, um programa grátis da OpenAI.",
    tamanhos: "O mais rápido gasta menos da franquia. O melhor é o mesmo modelo do equilibrado, pensando mais antes de escrever.",
  },
  chave: {
    nome: "Claude, por chave de API", quem: "a Anthropic", tipo: "chave",
    para: "Sem mensalidade: você compra créditos no site da Anthropic e paga por pedido. É uma conta separada do plano do Claude.",
    tamanhos: "O mais rápido (Haiku) é o mais barato. O equilibrado (Sonnet) custa cerca de 20 vezes mais, e o melhor (Opus), 40 vezes.",
  },
  openai: {
    nome: "ChatGPT, por chave de API", quem: "a OpenAI", tipo: "chave",
    para: "Sem mensalidade: você compra créditos no site da OpenAI e paga por pedido. É uma conta separada do plano do ChatGPT.",
    tamanhos: "O mais rápido é o mais barato. O equilibrado custa cerca de 20 vezes mais, e o melhor, 80 vezes.",
  },
  gemini: {
    nome: "Gemini, por chave de API", quem: "o Google", tipo: "chave",
    para: "Você cria a chave no site do Google e paga por pedido. Alguns modelos têm uma cota grátis.",
    aviso: "Na cota grátis, o Google usa o que recebe para melhorar os produtos dele. Para enviar dados de clientes, ative o pagamento na conta do Google.",
    tamanhos: "O mais rápido é o mais barato. O equilibrado custa até 5 vezes mais, e o melhor, até 13 vezes.",
  },
  deepseek: {
    nome: "DeepSeek, por chave de API", quem: "a DeepSeek", tipo: "chave",
    para: "Você coloca créditos no site da DeepSeek e paga por pedido. É uma empresa da China.",
    tamanhos: "O mais rápido e o equilibrado são o mesmo modelo. O melhor custa cerca de 4 vezes mais.",
  },
  compativel: {
    nome: "Outra IA, pelo endereço", quem: "o servidor que você escolheu", tipo: "servidor",
    para: "Para serviços que funcionam como o da OpenAI, como o OpenRouter e o Grok, e para programas neste computador, como o Ollama e o LM Studio.",
    tamanhos: "",
  },
};
const ORDEM = Object.keys(IAS) as ViaIa[];

export const FUNCIONAM: readonly CondicaoIa[] = ["pronto", "porUso", "comChave"];

/** O que está valendo, em palavras. O segundo diz se é um problema. */
export function condicaoEmPalavras(condicao: CondicaoIa, via: ViaIa): [string, boolean] {
  const { quem, tipo, programa, plano } = IAS[via];
  const Quem = quem.charAt(0).toUpperCase() + quem.slice(1);
  switch (condicao) {
    case "pronto": return [`${programa} pronto. Usa a franquia do seu plano. Se você ligou os créditos de uso na conta do ${plano}, o que passar da franquia pode ser cobrado.`, false];
    case "porUso": return [`O ${programa} está em uma conta que cobra por uso: cada mensagem tem custo.`, true];
    case "semEntrar": return [`Falta entrar na sua conta do ${plano}.`, true];
    case "naoInstalado": return [`O ${programa} não está instalado neste computador.`, true];
    case "comChave": return [tipo === "servidor" ? "O servidor respondeu. Se ele cobra por uso, o app não sabe quanto: acompanhe no site dele." : `Chave de API funcionando. Cada pedido é cobrado na sua conta d${quem}.`, false];
    case "semChave": return ["Falta colocar a chave de API.", true];
    case "chaveRecusada": return [`${Quem} não aceitou a chave de API. Confira se ela foi copiada inteira e se ainda está ativa.`, true];
    case "semResposta": return [tipo === "servidor" ? "O servidor não respondeu. Confira o endereço, e se ele está ligado." : `${Quem} não respondeu. Confira a internet.`, true];
    case "incompleto": return ["Falta dizer o endereço e o modelo.", true];
  }
}

export function Condicao({ condicao, via }: { condicao: CondicaoIa; via: ViaIa }) {
  const [texto, ruim] = condicaoEmPalavras(condicao, via);
  return ruim ? <span className="com-icone ruim"><IconeAviso t={14} /><span>{texto}</span></span> : <>{texto}</>;
}

/** Escolher outra IA, ou mudar a chave e o modelo da que está em uso. Diz para onde os dados passam a ir. */
export function EscolherIa({ preferencias: p, chaves, salvar, aoFechar }: {
  preferencias: Preferencias;
  /** As IAs que já têm uma chave guardada. */
  chaves: readonly ViaIa[];
  salvar: (m: MudancasDePreferencias) => Promise<unknown>;
  aoFechar: () => void;
}) {
  const [via, setVia] = useState(p.viaIa);
  const [chave, setChave] = useState("");
  const [endereco, setEndereco] = useState(p.enderecoIa);
  const [modelo, setModelo] = useState(p.modelosIa[p.viaIa] ?? "");
  const tentar = useTentar();
  const ia = IAS[via];
  const servidor = ia.tipo === "servidor";
  const temChave = chaves.includes(via) && (!servidor || endereco.trim() === p.enderecoIa);
  const faltaChave = ia.tipo === "chave" && !temChave && !chave.trim();
  const doClaude = via === "claudeCode" || via === "chave";
  const trocar = (nova: ViaIa) => {
    setVia(nova);
    setChave("");
    setModelo(p.modelosIa[nova] ?? "");
  };
  const enviar = async () => {
    const guardar = () => (chave.trim() ? pedir("ia.guardarChave", { via, chave }) : Promise.resolve(null));
    const mudancas: MudancasDePreferencias = {
      // Por uma chave, tudo é pago: começa pelo mais barato.
      ...(via !== p.viaIa && { viaIa: via, ...(ia.tipo === "chave" && { modeloIa: "haiku" as const }) }),
      ...(modelo.trim() !== (p.modelosIa[via] ?? "") && { modeloEscrito: modelo.trim() }),
      ...(servidor && endereco.trim() !== p.enderecoIa && { enderecoIa: endereco.trim() }),
    };
    // Um endereço novo apaga a chave do antigo: a nova vem depois dele.
    if (!servidor) await guardar();
    if (Object.keys(mudancas).length > 0) await salvar(mudancas);
    if (servidor) await guardar();
  };
  return (
    <Formulario titulo="Qual IA usar" botao="Usar esta" falta={faltaChave || (servidor && !(endereco.trim() && modelo.trim()))} enviar={enviar} aoFechar={aoFechar}>
      <div className="campo-bloco">
        <label htmlFor="qual-ia">IA</label>
        <select id="qual-ia" className="campo" value={via} onChange={(e) => trocar(e.target.value as ViaIa)}>
          {ORDEM.map((id) => <option key={id} value={id}>{IAS[id].nome}</option>)}
        </select>
        <small>{ia.para}</small>
      </div>
      {ia.aviso && <p className="com-icone tarde"><IconeAviso t={14} /><span>{ia.aviso}</span></p>}
      {servidor && (
        <div className="campo-bloco">
          <label htmlFor="endereco-ia">Endereço</label>
          <input id="endereco-ia" className="campo" type="url" autoComplete="off" spellCheck={false} maxLength={300} placeholder="http://localhost:11434/v1" value={endereco} onChange={(e) => setEndereco(e.target.value)} />
          <small>O do Ollama já é o exemplo. O do OpenRouter é https://openrouter.ai/api/v1.</small>
        </div>
      )}
      {ia.tipo !== "plano" && (
        <div className="campo-bloco">
          <label htmlFor="chave-api">{servidor ? "Chave, se ele pedir" : "Chave de API"}</label>
          <input id="chave-api" className="campo" type="password" autoComplete="off" spellCheck={false} maxLength={400} placeholder={temChave ? "Guardada. Escreva só para trocar" : via === "chave" ? "sk-ant-…" : ""} value={chave} onChange={(e) => setChave(e.target.value)} />
          <small>Fica só neste computador, protegida pela sua conta do Windows. Não entra nas cópias de segurança e não aparece de novo na tela.</small>
        </div>
      )}
      {ia.tipo === "chave" && <p><button type="button" className="botao" onClick={() => void tentar(() => pedir("ia.abrirPagina", { via, qual: "chaves" }))}>Criar uma chave no site</button></p>}
      {!doClaude && (
        <div className="campo-bloco">
          <label htmlFor="modelo-ia">{servidor ? "Modelo" : "Modelo, se quiser escolher pelo nome"}</label>
          <input id="modelo-ia" className="campo" autoComplete="off" spellCheck={false} maxLength={100} placeholder={servidor ? "llama3.3" : "O app escolhe"} value={modelo} onChange={(e) => setModelo(e.target.value)} />
          {servidor && <small>O nome exato, como aparece no programa ou no site. Modelos pequenos erram mais: leia os textos com atenção.</small>}
        </div>
      )}
      <p className="fraco">{endereco.includes("//localhost") && servidor ? "Com um programa neste computador, os dados não saem dele." : `O que você deixou a IA ver passa a ir para ${ia.quem}.`}</p>
    </Formulario>
  );
}
