import { useId, useState, type ReactNode } from "react";
import { Atencao, Formulario, OpcoesDeEmpresa } from "../componentes";
import { IconeAviso, IconeCerto } from "../Icones";
import { useDados, useTentar } from "../dados";
import { quando, telefone } from "../formato";
import { pedir, type Estado, type Metodos, type Preferencias } from "../ponte";
import { FormEmpresa } from "./Empresas";

/** Alguém que o app não sabe de qual empresa é: escolher uma, cadastrar outra ou dispensar. */
function DeQuem({ titulo, sub, children, fone, dispensar, nota, ligar, mudou, foi, voltar }: {
  titulo: string;
  sub: string;
  children: ReactNode;
  /** Entra no cadastro novo. */
  fone: string;
  dispensar: string;
  nota?: string;
  /** Sem empresa: dispensa. */
  ligar: (empresa: number | null) => Promise<unknown>;
  mudou: () => Promise<void>;
  /** Abre a conversa da empresa. */
  foi: (empresa: number) => void;
  voltar: ReactNode;
}) {
  const [busca, setBusca] = useState("");
  const [empresa, setEmpresa] = useState<number | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [nova, setNova] = useState(false);
  const { dados } = useDados("empresas.listar", { busca: busca.trim(), cidade: null, filtro: "todas", inicio: 0, limite: 8 });
  const tentar = useTentar();
  const id = useId();
  const resolver = async (empresaId: number | null) => {
    setOcupado(true);
    if (await tentar(() => ligar(empresaId)) && empresaId !== null) foi(empresaId);
    await mudou();
    setOcupado(false);
  };
  return (
    <section className="trabalho" aria-label="Conversa sem empresa">
      {voltar}
      <header className="trabalho-topo">
        <div className="crescer">
          <h2 className="cortar">{titulo}</h2>
          <p className="fraco">{sub}</p>
        </div>
      </header>
      <div className="folha rolar">
        <div className="formulario">
          <p>{children}</p>
          <div className="campo-bloco">
            <label htmlFor={id}>De qual empresa é?</label>
            <input id={id} className="campo" type="search" placeholder="Procurar por nome, pessoa ou telefone" value={busca} autoComplete="off"
              onChange={(e) => {
                setBusca(e.target.value);
                setEmpresa(null);
              }}
            />
          </div>
          <OpcoesDeEmpresa itens={dados?.itens.map((e) => ({ id: e.id, nome: e.nome, detalhe: e.cidade }))} escolhida={empresa} escolher={setEmpresa} vazio="Nenhuma empresa encontrada." />
        </div>
      </div>
      <footer className="pe">
        <button type="button" className="botao principal" disabled={ocupado || empresa === null} onClick={() => void resolver(empresa)}>Usar esta empresa</button>
        <button type="button" className="botao" disabled={ocupado} onClick={() => setNova(true)}>Cadastrar empresa</button>
        <button type="button" className="botao" disabled={ocupado} onClick={() => void resolver(null)}>{dispensar}</button>
        {nota && <span className="fraco direita so-largo">{nota}</span>}
      </footer>
      {nova && <FormEmpresa contato={{ nome: "", telefone: fone, email: "" }} aoFechar={() => setNova(false)} aoSalvar={(criada) => resolver(criada)} />}
    </section>
  );
}

/** Uma conversa aberta no WhatsApp que o app não sabe de quem é. */
export const PainelDesconhecida = ({ nome, ...resto }: { nome: string; mudou: () => Promise<void>; foi: (empresa: number) => void; voltar: ReactNode }) => (
  <DeQuem {...resto} titulo={`“${nome}”`} sub="Conversa aberta na janela do WhatsApp" fone="" dispensar="Ignorar esta conversa" nota="Ignorar vale até fechar o app"
    ligar={(empresaId) => pedir("conversa.ligar", { nome, empresaId })}>
    O app não sabe de qual empresa é esta conversa, e por isso ainda não guardou nada dela.
  </DeQuem>
);

type Numero = Metodos["hoje.abrir"]["resultado"]["numerosNovos"][number];
export const nomeDoNumero = (n: Numero) => (n.numero ? telefone(n.numero) : "Número não informado");

/** Escreveu para o WhatsApp conectado e não está no cadastro. */
export const PainelNumero = ({ numero: n, ...resto }: { numero: Numero; mudou: () => Promise<void>; foi: (empresa: number) => void; voltar: ReactNode }) => (
  <DeQuem {...resto} titulo={nomeDoNumero(n)} sub={`Escreveu no WhatsApp, ${quando(n.em)}`} fone={n.numero ? telefone(n.numero) : ""} dispensar="Não é cliente"
    nota="O app não avisa mais deste número" ligar={(empresaId) => pedir("numero.resolver", { id: n.id, empresaId })}>
    Este número não está no cadastro, e o app não guardou o que foi escrito: leia no celular. {n.numero ? "" : "O WhatsApp não informou o telefone. "}Se for de uma empresa, as próximas mensagens entram no histórico dela.
  </DeQuem>
);

const ATALHOS: readonly { id: Preferencias["atalho"]; nome: string }[] = [
  { id: "ctrlAltR", nome: "Ctrl + Alt + R" },
  { id: "ctrlAltC", nome: "Ctrl + Alt + C" },
  { id: "ctrlShiftF8", nome: "Ctrl + Shift + F8" },
  { id: "desligado", nome: "Desligado" },
];

type Salvar = (m: Partial<Preferencias>) => Promise<boolean>;

export function AjustesConversas({ preferencias, salvar }: { preferencias: Estado["preferencias"]; salvar: Salvar }) {
  const [ligando, setLigando] = useState(false);
  return (
    <>
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="atalho">Atalho para registrar uma conversa</label>
          <div className="linha-ajuda">Selecione um texto em qualquer programa e aperte. O app copia o texto e pergunta de qual empresa é.</div>
        </div>
        <select id="atalho" className="campo" value={preferencias.atalho} onChange={(e) => void salvar({ atalho: e.target.value as Preferencias["atalho"] })}>
          {ATALHOS.map((a) => <option key={a.id} value={a.id}>{a.nome}</option>)}
        </select>
      </div>
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="janela-whatsapp">Janela do WhatsApp dentro do app</label>
          <div className="linha-ajuda">
            Para quem envia à mão: o app marca os envios e registra as respostas. Com o WhatsApp automático conectado, ela não é usada para isso.
            <span className="com-icone tarde"><IconeAviso t={14} /><span>O WhatsApp não autoriza esse uso e pode bloquear o número.</span></span>
          </div>
        </div>
        <input
          id="janela-whatsapp"
          type="checkbox"
          role="switch"
          className="chave"
          checked={preferencias.janelaWhatsapp}
          onChange={(e) => (e.target.checked ? setLigando(true) : void salvar({ janelaWhatsapp: false }))}
        />
      </div>
      {ligando && (
        <Formulario
          titulo="Ligar a janela do WhatsApp?"
          botao="Entendi o risco, ligar"
          aoFechar={() => setLigando(false)}
          enviar={async () => {
            if (await salvar({ janelaWhatsapp: true })) await pedir("whatsapp.mostrar", {});
          }}
        >
          <Atencao><b className="forte">Você pode perder o número.</b> Os termos do WhatsApp restringem programas que leem o WhatsApp Web. Prefira um número que não seja o seu principal.</Atencao>
          <p>A janela abre o WhatsApp Web oficial, e você entra com o QR code. Nela, o app:</p>
          <ul className="pontos-lista">
            <li><IconeCerto /><span>Lê só a conversa que está aberta na tela, e guarda só as de empresas cadastradas</span></li>
            <li><IconeCerto /><span>Ignora grupos</span></li>
            <li><IconeCerto /><span>Nunca clica, digita nem envia. Quem envia é você</span></li>
          </ul>
          <p>O login fica neste computador. Para sair, use o menu do próprio WhatsApp ou remova o aparelho no celular.</p>
        </Formulario>
      )}
    </>
  );
}
