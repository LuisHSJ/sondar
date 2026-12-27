import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { pedir, type Metodo, type Metodos } from "./ponte";

export function mensagemDe(erro: unknown): string {
  return erro instanceof Error ? erro.message : String(erro);
}

/** Busca ao abrir, quando os parâmetros mudam e quando a janela volta a ser usada. */
export function useDados<M extends Metodo>(metodo: M, parametros: Metodos[M]["parametros"]) {
  const [chegou, setChegou] = useState<{ dados: Metodos[M]["resultado"]; de: string } | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const chave = JSON.stringify(parametros);
  const vez = useRef(0);

  const recarregar = useCallback(async () => {
    const minha = ++vez.current;
    try {
      const novos = await pedir(metodo, JSON.parse(chave) as Metodos[M]["parametros"]);
      // Uma resposta atrasada não pode cobrir a mais nova.
      if (minha !== vez.current) return;
      setChegou({ dados: novos, de: chave });
      setErro(null);
    } catch (e) {
      if (minha === vez.current) setErro(mensagemDe(e));
    }
  }, [metodo, chave]);

  useEffect(() => {
    void recarregar();
    const voltar = () => void recarregar();
    window.addEventListener("focus", voltar);
    window.addEventListener("crm:mudou", voltar);
    return () => {
      window.removeEventListener("crm:mudou", voltar);
      window.removeEventListener("focus", voltar);
      vez.current++;
    };
  }, [recarregar]);

  /** `de`: os parâmetros que esses dados respondem. Ao trocar de filtro, os antigos ainda valem por um instante. */
  return { dados: chegou?.dados ?? null, de: chegou?.de, erro, recarregar };
}

export interface Aviso {
  texto: string;
  erro?: boolean;
  desfazer?: () => void;
  /** Quando o botão não é bem desfazer: "Reabrir", "Ver mensagens". */
  nomeDesfazer?: string;
  /** Um aviso novo com a mesma chave toma o lugar do antigo: só a última volta ainda faz sentido. */
  chave?: string;
}

export const Avisar = createContext<(aviso: Aviso) => void>(() => {});

/** Para ações de um clique: se falhar, o motivo aparece no aviso do rodapé. Devolve se deu certo. */
export function useTentar() {
  const avisar = useContext(Avisar);
  return useCallback(
    async (acao: () => Promise<unknown>): Promise<boolean> => {
      try {
        await acao();
        return true;
      } catch (e) {
        avisar({ texto: mensagemDe(e), erro: true });
        return false;
      }
    },
    [avisar],
  );
}

let naoSalvos = 0;

/** Marca que há texto por salvar nesta tela. Trocar de tela pergunta antes. */
export function useNaoSalvo(sim: boolean) {
  useEffect(() => {
    if (!sim) return;
    naoSalvos++;
    return () => { naoSalvos--; };
  }, [sim]);
}
export const temNaoSalvo = () => naoSalvos > 0;

/** O conteúdo em base64. */
export const lerArquivo = (arquivo: File) => new Promise<string>((resolver, rejeitar) => {
  const leitor = new FileReader();
  leitor.onload = () => resolver((leitor.result as string).replace(/^[^,]*,?/, ""));
  leitor.onerror = () => rejeitar(new Error("Não foi possível ler o arquivo."));
  leitor.readAsDataURL(arquivo);
});
