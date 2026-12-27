import { useState } from "react";
import { Campo, Formulario } from "../componentes";
import { telefone } from "../formato";
import { IconeAviso } from "../Icones";
import { pedir } from "../ponte";

/** Fica em todas as telas enquanto o teste durar. */
export function FaixaDeTeste({ numero, trocou }: { numero: string; trocou: () => void }) {
  const [saindo, setSaindo] = useState(false);
  return (
    <div className="faixa-teste" role="region" aria-label="Modo de teste">
      <IconeAviso />
      <span><b className="forte">Modo de teste.</b> Toda conversa abre em {telefone(numero)}. Nenhuma empresa recebe nada.</span>
      <button type="button" className="botao" onClick={() => setSaindo(true)}>Sair do teste</button>
      {saindo && (
        <Formulario
          titulo="Sair do modo de teste?"
          botao="Apagar o teste e sair"
          perigo
          aoFechar={() => setSaindo(false)}
          enviar={async () => {
            await pedir("teste.sair", {});
            trocou();
          }}
        >
          <p>Tudo que foi feito no teste é apagado, inclusive empresas, campanhas e ajustes novos. Seus dados voltam como estavam antes.</p>
        </Formulario>
      )}
    </div>
  );
}

export function LigarTeste({ trocou, aoFechar }: { trocou: () => void; aoFechar: () => void }) {
  const [numero, setNumero] = useState("");
  return (
    <Formulario
      titulo="Ligar o modo de teste?"
      botao="Ligar o teste"
      aoFechar={aoFechar}
      enviar={async () => {
        await pedir("teste.entrar", { numero });
        trocou();
      }}
    >
      <Campo rotulo="WhatsApp que vai receber as mensagens" valor={numero} mudar={setNumero} tipo="tel" dica="(11) 95555-4444" foco
        ajuda="Use outro número seu ou o de alguém que saiba do teste. As mensagens que você enviar chegam de verdade nele." />
      <p className="fraco">O app trabalha em uma cópia dos seus dados. Ao sair, a cópia é apagada, com tudo que você fez nela.</p>
    </Formulario>
  );
}
