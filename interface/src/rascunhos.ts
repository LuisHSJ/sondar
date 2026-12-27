import { createContext, useCallback, useContext, useState } from "react";
import type { Anexo, Escolhido, Metodos } from "./ponte";

export type Respondida = Metodos["resposta.gerar"]["parametros"]["respostas"][number];

/** Um arquivo que vai junto da resposta. */
export interface Junto {
  chave: string;
  anexo: Anexo;
  titulo?: string;
  arquivo: Escolhido | null;
  materialId: number | null;
}

/** O que a pessoa começou a responder a uma empresa. Vive fora do painel, até o app fechar. */
export interface Rascunho {
  /** Nulo enquanto a pessoa não mexe: aí vale o texto da IA. */
  texto: string | null;
  /** O texto foi escrito quando a última palavra já era da pessoa. */
  respondida: boolean;
  escolhidos: Junto[];
  /** O material da IA que a pessoa tirou. */
  recusado: number | null;
  /** As respostas às perguntas da IA. `de`: as perguntas que estavam na tela. */
  duvidas: { de: string; respostas: Respondida[] } | null;
  /** A mensagem está saindo, mesmo que a pessoa tenha ido ver outra conversa. */
  enviando: boolean;
  /** A resposta que já foi aberta no WhatsApp. */
  abertaPara: string | null;
}

type Mudanca = Partial<Rascunho> | ((r: Rascunho) => Partial<Rascunho>);
const VAZIO: Rascunho = { texto: null, respondida: false, escolhidos: [], recusado: null, duvidas: null, enviando: false, abertaPara: null };

/** O que a pessoa mudou em uma tarefa e ainda não salvou. */
export interface TarefaMudada { titulo: string; quando: string; hora: string }

const Rascunhos = createContext<{ todos: Readonly<Record<number, Rascunho>>; mudar: (empresa: number, m: Mudanca) => void; tarefas: Map<number, TarefaMudada> }>({ todos: {}, mudar: () => {}, tarefas: new Map() });
export const ComRascunhos = Rascunhos.Provider;

/** Fica no alto do app, para trocar de conversa e de tela sem perder nada. */
export function useTodosOsRascunhos() {
  const [todos, setTodos] = useState<Readonly<Record<number, Rascunho>>>({});
  const mudar = useCallback((empresa: number, m: Mudanca) => setTodos((antes) => {
    const r = antes[empresa] ?? VAZIO;
    return { ...antes, [empresa]: { ...r, ...(typeof m === "function" ? m(r) : m) } };
  }), []);
  const [tarefas] = useState(() => new Map<number, TarefaMudada>());
  const esquecer = useCallback(() => {
    setTodos({});
    tarefas.clear();
  }, [tarefas]);
  return { todos, mudar, tarefas, esquecer };
}

export const useRascunhos = () => useContext(Rascunhos);

export function useRascunho(empresa: number) {
  const { todos, mudar } = useContext(Rascunhos);
  return [todos[empresa] ?? VAZIO, useCallback((m: Mudanca) => mudar(empresa, m), [mudar, empresa])] as const;
}
