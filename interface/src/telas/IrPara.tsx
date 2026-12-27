import { useEffect, useId, useState, type ComponentType, type KeyboardEvent } from "react";
import { Janela, Tecla } from "../componentes";
import { useDados } from "../dados";
import { simples } from "../formato";

interface Destino {
  chave: string;
  grupo: "Empresas" | "Telas" | "Ações";
  nome: string;
  detalhe?: string | null;
  Icone?: ComponentType;
  abrir: () => void;
}

/** Ctrl P: acha uma empresa, uma tela ou uma ação sem sair de onde a pessoa está. */
export function IrPara<T extends string>({ telas, ir, abrir, nova, aoFechar }: {
  telas: readonly { id: T; nome: string; Icone: ComponentType }[];
  ir: (tela: T) => void;
  abrir: (empresa: number) => void;
  nova: (o: "empresa" | "tarefa") => void;
  aoFechar: () => void;
}) {
  const id = useId();
  const [texto, setTexto] = useState("");
  const [marcado, setMarcado] = useState(0);
  const [comEnter, setComEnter] = useState(false);
  const busca = texto.trim();
  const parametros = { busca, cidade: null, filtro: "todas" as const, inicio: 0, limite: 6 };
  const { dados, de, erro } = useDados("empresas.listar", parametros);
  // As empresas de antes ficam à vista enquanto as novas não chegam, mas Enter espera por elas.
  const chegou = erro !== null || de === JSON.stringify(parametros);

  const palavras = simples(texto).split(" ").filter(Boolean);
  const bate = (nome: string) => palavras.every((p) => ` ${simples(nome)}`.includes(` ${p}`));
  const destinos: Destino[] = [
    ...(busca ? dados?.itens ?? [] : []).map((e) => ({ chave: `e${e.id}`, grupo: "Empresas" as const, nome: e.nome, detalhe: e.cidade, abrir: () => abrir(e.id) })),
    ...telas.filter((t) => bate(t.nome)).map((t) => ({ chave: t.id, grupo: "Telas" as const, nome: t.nome, Icone: t.Icone, abrir: () => ir(t.id) })),
    ...([["empresa", "Nova empresa"], ["tarefa", "Nova tarefa"]] as const).filter(([, nome]) => bate(nome))
      .map(([qual, nome]) => ({ chave: `nova-${qual}`, grupo: "Ações" as const, nome, abrir: () => nova(qual) })),
  ];
  const atual = Math.min(marcado, destinos.length - 1);
  const escolher = (d: Destino) => {
    aoFechar();
    d.abrir();
  };
  useEffect(() => {
    if (!comEnter || !chegou) return;
    setComEnter(false);
    if (destinos[atual]) escolher(destinos[atual]);
  });
  useEffect(() => {
    document.getElementById(`${id}-${atual}`)?.scrollIntoView?.({ block: "nearest" });
  }, [atual, id]);

  const tecla = (e: KeyboardEvent) => {
    const passo = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (passo && destinos.length > 0) {
      e.preventDefault();
      setMarcado((atual + passo + destinos.length) % destinos.length);
    } else if (e.key === "Enter" && !e.repeat) {
      e.preventDefault();
      setComEnter(true);
    }
  };
  return (
    <Janela titulo="Ir para" classe="ir-para" aoFechar={aoFechar}>
      <input type="text" role="combobox" aria-label="Ir para" aria-expanded={destinos.length > 0} aria-controls={`${id}-lista`} aria-autocomplete="list"
        aria-activedescendant={destinos.length > 0 ? `${id}-${atual}` : undefined} placeholder="Empresa, tela ou ação" autoComplete="off" autoFocus maxLength={200}
        value={texto} onKeyDown={tecla} onChange={(e) => {
          setTexto(e.target.value);
          setMarcado(0);
          setComEnter(false);
        }} />
      <ul id={`${id}-lista`} role="listbox" aria-label="Resultados" onMouseDown={(e) => e.preventDefault()}>
        {destinos.map((d, i) => (
          <li key={d.chave} role="presentation">
            {destinos[i - 1]?.grupo !== d.grupo && <div className="fraco miudo" aria-hidden="true">{d.grupo}</div>}
            <div id={`${id}-${i}`} role="option" aria-selected={i === atual} onMouseMove={() => i !== atual && setMarcado(i)} onClick={() => escolher(d)}>
              {d.Icone && <d.Icone />}
              <span className="cortar">{d.nome}</span>
              {d.detalhe && <span className="fraco direita inteiro">{d.detalhe}</span>}
            </div>
          </li>
        ))}
      </ul>
      {erro && <p className="ruim" role="alert">{erro}</p>}
      {destinos.length === 0 && chegou && !erro && <p className="fraco" role="status">Nada com esse nome.</p>}
      <footer className="fraco miudo" aria-hidden="true"><Tecla>↑</Tecla><Tecla>↓</Tecla> escolher <Tecla>Enter</Tecla> abrir <Tecla>Esc</Tecla> fechar</footer>
    </Janela>
  );
}
