import { useContext, useState } from "react";
import { Formulario, Grupo, Linha } from "../componentes";
import { IconeAviso, IconeCerto } from "../Icones";
import { Avisar, useDados, useTentar } from "../dados";
import { quando } from "../formato";
import { pedir, type ConsultaDeFora } from "../ponte";

const comando = (c: ConsultaDeFora) => `claude mcp add --scope user --transport http sondar ${c.endereco} --header "Authorization: Bearer ${c.senha}"`;
const configuracao = (c: ConsultaDeFora) =>
  JSON.stringify({ mcpServers: { sondar: { type: "http", url: c.endereco, headers: { Authorization: `Bearer ${c.senha}` } } } }, null, 2);

function LigarConsulta({ ligar, aoFechar }: { ligar: () => Promise<unknown>; aoFechar: () => void }) {
  return (
    <Formulario titulo="Deixar outros programas de IA consultarem" botao="Ligar" enviar={ligar} aoFechar={aoFechar}>
      <p>Programas de IA deste computador, como o Claude Code ou o Cursor, vão poder ler:</p>
      <ul className="pontos-lista">
        <li><IconeCerto /><span>empresas, negócios (com o motivo dos perdidos), tarefas, campanhas, buscas e resultados</span></li>
        <li><IconeCerto /><span>as mensagens trocadas com clientes</span></li>
        <li><IconeCerto /><span>o que está em Meu negócio e algumas configurações</span></li>
      </ul>
      <p>Telefones, e-mails, CNPJ, a lista de sócios e suas anotações não aparecem. Eles não mudam nada e não enviam mensagens.</p>
      <p className="com-icone"><IconeAviso t={14} /><span>Uma mensagem de cliente pode trazer um texto que tenta dar ordens à outra IA. Ela não consegue mudar nada aqui, mas pode ter acesso a outras coisas no computador. Não deixe que ela faça algo sem você aprovar.</span></p>
      <p className="fraco">O que cada programa lê vai para a empresa de IA que ele usa. Só entra quem tem a senha que você copiar daqui, e só com o Sondar aberto.</p>
    </Formulario>
  );
}

export function AjustesConsulta() {
  const { dados: c, erro, recarregar } = useDados("consulta.situacao", {});
  const [ligando, setLigando] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const ligar = async (ligada: boolean) => {
    await pedir("consulta.ligar", { ligada });
    await recarregar();
  };
  const copiar = (texto: string, onde: string) => void tentar(async () => {
    await navigator.clipboard.writeText(texto);
    avisar({ texto: `Copiado. ${onde} Tem a senha: não mostre a outras pessoas.` });
  });
  const problema = erro ?? c?.erro;
  return (
    <Grupo id="consulta" titulo="Outros programas de IA" sub="Para perguntar sobre as suas vendas em outro programa de IA deste computador.">
      <Linha
        rotulo={<label htmlFor="consulta">Deixar consultar o Sondar</label>}
        ajuda={problema ? <span className="com-icone ruim"><IconeAviso t={14} /><span>Não está funcionando: {problema}.</span></span>
          : <>Só leitura, sem telefones, e-mails nem anotações.{c?.ultima && ` Última consulta: ${quando(c.ultima)}.`}</>}
      >
        <input id="consulta" type="checkbox" role="switch" className="chave" checked={c?.ligada ?? false} disabled={!c}
          onChange={(e) => (e.target.checked ? setLigando(true) : void tentar(() => ligar(false)))} />
      </Linha>
      {c?.endereco && (
        <>
          {c.trocada && <Linha rotulo="Copie de novo" ajuda={<span className="com-icone ruim"><IconeAviso t={14} /><span>Outro programa ocupou o endereço antigo. O Sondar trocou o endereço e a senha, e os programas que você já tinha ligado deixaram de entrar.</span></span>} />}
          <Linha rotulo="Ligar ao Claude Code" ajuda="Copie o comando, cole no Terminal do Windows e aperte Enter.">
            <button type="button" className="botao" onClick={() => copiar(comando(c), "Cole no Terminal do Windows.")}>Copiar comando</button>
          </Linha>
          <Linha rotulo="Ligar a outro programa" ajuda="Para os que aceitam servidores MCP por endereço, como o Cursor. Cole nas configurações de MCP dele.">
            <button type="button" className="botao" onClick={() => copiar(configuracao(c), "Cole nas configurações de MCP do programa.")}>Copiar configuração</button>
          </Linha>
        </>
      )}
      {c?.ligada && (
        <Linha rotulo="Trocar a senha" ajuda="Os programas que você já ligou deixam de entrar, até você copiar de novo.">
          <button type="button" className="botao" onClick={() => void tentar(() => pedir("consulta.trocar", {})).then(recarregar)}>Trocar senha</button>
        </Linha>
      )}
      {ligando && <LigarConsulta ligar={() => ligar(true)} aoFechar={() => setLigando(false)} />}
    </Grupo>
  );
}
