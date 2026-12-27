import { useContext, useId, useState } from "react";
import { Escolha, Formulario, OpcoesDeEmpresa } from "../componentes";
import { Avisar, useDados } from "../dados";
import { quando, telefone } from "../formato";
import { pedir } from "../ponte";
import { FormEmpresa } from "./Empresas";

const TIPOS = [
  { id: "mensagemRecebida", nome: "Recebi" },
  { id: "mensagemEnviada", nome: "Enviei" },
  { id: "nota", nome: "Nota" },
] as const;

/** Registra numa empresa o texto trazido pelo atalho. */
export function Captura({ inicial, abrir, aoFechar }: { inicial: string; abrir: (empresa: number) => void; aoFechar: () => void }) {
  const [texto, setTexto] = useState(inicial);
  const [veio, setVeio] = useState(inicial);
  const [tipo, setTipo] = useState<(typeof TIPOS)[number]["id"]>("mensagemRecebida");
  const [busca, setBusca] = useState("");
  const [escolhida, setEscolhida] = useState<number | null>(null);
  const [nova, setNova] = useState(false);
  // O atalho de novo, com a janela aberta: o texto novo entra, a não ser que a pessoa já tenha mexido no anterior.
  if (inicial !== veio) {
    setVeio(inicial);
    if (texto === veio) {
      setTexto(inicial);
      setEscolhida(null);
    }
  }
  const { dados } = useDados("captura.sugerir", { texto: inicial });
  const { dados: achadas } = useDados("empresas.listar", { busca: busca.trim(), cidade: null, filtro: "todas", inicio: 0, limite: 8 });
  const avisar = useContext(Avisar);
  const id = useId();

  const buscando = busca.trim().length > 1;
  const lista = buscando
    ? (achadas?.itens ?? []).map((e) => ({ id: e.id, nome: e.nome, detalhe: e.cidade }))
    : (dados?.empresas ?? []).map((e) => ({
        id: e.id,
        nome: e.nome,
        detalhe: e.certa ? "o contato dela está no texto" : e.em && `mensagem enviada: ${quando(e.em)}`,
      }));
  // Só vem escolhida quando há uma única empresa com o telefone ou e-mail do texto.
  const certas = dados?.empresas.filter((e) => e.certa) ?? [];
  const empresa = escolhida ?? (!buscando && certas.length === 1 ? certas[0]!.id : null);

  const registrar = async (empresaId: number) => {
    if (!texto.trim()) throw new Error("Escreva ou cole o texto.");
    const { automatica } = await pedir("evento.registrar", { empresaId, tipo, texto });
    avisar({
      texto: automatica
        ? "Registrada como resposta automática, que não conta como resposta. Dá para corrigir no histórico da empresa."
        : "Registrado no histórico da empresa.",
    });
    window.dispatchEvent(new Event("crm:mudou"));
  };

  if (nova) {
    return (
      <FormEmpresa
        contato={{ nome: "", telefone: dados?.telefone ? telefone(dados.telefone) : "", email: dados?.email ?? "" }}
        aoFechar={aoFechar}
        aoSalvar={async (criada) => {
          if (texto.trim()) await registrar(criada);
          abrir(criada);
        }}
      />
    );
  }
  return (
    <Formulario
      titulo="Registrar conversa"
      botao="Registrar"
      aoFechar={aoFechar}
      enviar={async () => {
        if (empresa === null) throw new Error("Escolha a empresa.");
        await registrar(empresa);
      }}
    >
      <div className="campo-bloco">
        <label htmlFor={id}>De qual empresa?</label>
        <input id={id} className="campo" type="search" value={busca} placeholder="Procurar por nome, pessoa ou telefone" autoFocus={!!inicial} autoComplete="off"
          onChange={(e) => {
            setBusca(e.target.value);
            setEscolhida(null);
          }}
        />
      </div>
      <OpcoesDeEmpresa itens={lista} escolhida={empresa} escolher={setEscolhida} vazio={buscando ? "Nenhuma empresa encontrada." : "Procure a empresa pelo nome."} />
      <button type="button" className="botao leve encostado" onClick={() => setNova(true)}>Cadastrar empresa nova</button>
      <div className="campo-bloco">
        <span className="rotulo" aria-hidden="true">O que é</span>
        <Escolha rotulo="O que é" valor={tipo} opcoes={TIPOS} mudar={setTipo} />
      </div>
      <div className="campo-bloco">
        <label htmlFor={`${id}-texto`}>Texto</label>
        <textarea id={`${id}-texto`} className="campo" rows={3} maxLength={20_000} value={texto} autoFocus={!inicial} onChange={(e) => setTexto(e.target.value)} />
        {!inicial && <small>Nada estava selecionado. Escreva ou cole o texto aqui.</small>}
      </div>
    </Formulario>
  );
}
