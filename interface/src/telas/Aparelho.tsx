import { useContext, useEffect, useRef, useState } from "react";
import { Atencao, Janela } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { telefone } from "../formato";
import { IconeAviso, IconeCerto } from "../Icones";
import { pedir, type Aparelho, type ModoAutomatico, type MudancasDePreferencias, type Preferencias, type RitmoDoEnvio } from "../ponte";
import { LigarIa, LigarModo } from "./Ia";

/** O app pode enviar agora. Parado por um problema, a pessoa ainda abre a conversa e envia. O freio para só o que sai sozinho. */
export const podeEnviar = (a: Aparelho | null | undefined) => a?.conexao === "conectado" && (a.travado === null || a.freio);

/** Ligado e sem aprovação, as campanhas saem sem ninguém ler antes. */
export const saiSozinho = (a: Aparelho | null | undefined) => podeEnviar(a) && a!.ligado && !a!.ajustes.aprovar;
export const AVISO_SOZINHO = "O envio automático está ligado sem aprovação: as mensagens podem sair sozinhas, no horário escolhido.";
/** O que acontece com as mensagens depois que as empresas entram em uma campanha. */
export const useDepoisDeAdicionar = () => (saiSozinho(useDados("aparelho.abrir", {}).dados) ? AVISO_SOZINHO : "Nada é enviado agora: as mensagens aparecem em Hoje para você ler.");

const DIAS = [["seg", "segunda"], ["ter", "terça"], ["qua", "quarta"], ["qui", "quinta"], ["sex", "sexta"], ["sáb", "sábado"], ["dom", "domingo"]] as const;

function situacao(a: Aparelho): string {
  switch (a.conexao) {
    case "conectado": return a.numero ? `Conectado com ${telefone(a.numero)}.` : "Conectado.";
    case "conectando": return "Conectando…";
    case "semConexao": return "Sem conexão com o WhatsApp. O app tenta de novo sozinho.";
    default: return "O app envia as mensagens e registra as respostas dos clientes, com a sua conta.";
  }
}

/** Conectar, ligar o envio e escolher o ritmo, em Configurações. */
export function AjustesAparelho({ emTeste, preferencias, salvar }: { emTeste: boolean; preferencias: Preferencias; salvar: (m: MudancasDePreferencias) => Promise<boolean> }) {
  const { dados: a, recarregar } = useDados("aparelho.abrir", {});
  const [conectando, setConectando] = useState(false);
  const tentar = useTentar();
  const fazer = (acao: () => Promise<unknown>) => tentar(acao).then(recarregar);
  if (!a) return null;
  const dentro = a.conexao === "conectado" || a.conexao === "semConexao" || a.conexao === "conectando";
  const ajustar = (m: Partial<RitmoDoEnvio>) => fazer(() => pedir("aparelho.ajustar", { ajustes: { ...a.ajustes, ...m } }));
  return (
    <>
      <div className="linha">
        <div className="crescer">
          <div className="linha-rotulo">WhatsApp conectado ao app</div>
          <div className="linha-ajuda" aria-live="polite">
            {situacao(a)}{" "}
            {emTeste && dentro && "No modo de teste, tudo vai para o número do teste."}
            {!dentro && <span className="com-icone tarde"><IconeAviso t={14} /><span>O WhatsApp não autoriza esse uso e pode bloquear o número.</span></span>}
            {a.aviso && <span className="com-icone ruim"><IconeAviso t={14} /><span>{a.aviso}.</span></span>}
          </div>
        </div>
        {dentro
          ? <button type="button" className="botao" onClick={() => void fazer(() => pedir("aparelho.desconectar", {}))}>Desconectar</button>
          : <button type="button" className="botao" onClick={() => setConectando(true)}>Conectar</button>}
      </div>
      {dentro && (
        <>
          <div className="linha">
            <div className="crescer">
              <label className="linha-rotulo" htmlFor="envio-ligado">Enviar as campanhas sozinho</label>
              <div className="linha-ajuda">
                {a.agora ?? "O app envia uma mensagem de cada vez, no ritmo abaixo, e para de escrever a quem responde"}. O app precisa estar aberto, na janela ou na bandeja.
                {a.travado && <span className="com-icone ruim"><IconeAviso t={14} /><span>O envio parou: {a.travado}.</span></span>}
                {a.alerta && <span className="com-icone tarde"><IconeAviso t={14} /><span>{NAO_VAI_BEM}: {a.alerta}.</span></span>}
              </div>
            </div>
            {a.travado && <button type="button" className="botao" title={SO_EU} onClick={() => void fazer(() => pedir("aparelho.ligarEnvio", { ligar: false }))}>Só eu envio</button>}
            <input id="envio-ligado" type="checkbox" role="switch" className="chave" checked={a.ligado}
              onChange={(e) => { const ligar = e.target.checked; void fazer(() => pedir("aparelho.ligarEnvio", { ligar })); }} />
          </div>
          <div className="linha">
            <div className="crescer">
              <label className="linha-rotulo" htmlFor="envio-aprovar">Só enviar o que eu aprovar</label>
              <div className="linha-ajuda">Você lê e aprova em Hoje. Desligado, as mensagens saem sem você ler antes, {a.modo.ligado && a.modo.campanhas ? "também as escritas pela IA." : "menos as escritas pela IA, que esperam você."}</div>
            </div>
            <input id="envio-aprovar" type="checkbox" role="switch" className="chave" checked={a.ajustes.aprovar} onChange={(e) => void ajustar({ aprovar: e.target.checked })} />
          </div>
          <div className="linha">
            <div className="crescer"><div className="linha-rotulo">Dias</div><div className="linha-ajuda">Nos feriados nacionais, o app não envia.</div></div>
            <div className="dias" role="group" aria-label="Dias de envio">
              {DIAS.map(([curto, nome], i) => (
                <button key={nome} type="button" className="botao pequeno" aria-label={nome} aria-pressed={a.ajustes.dias[i]}
                  onClick={() => void ajustar({ dias: a.ajustes.dias.map((d, n) => (n === i ? !d : d)) })}>{curto}</button>
              ))}
            </div>
          </div>
          <div className="linha">
            <div className="crescer"><div className="linha-rotulo">Horário</div></div>
            <div className="horario">
              <Guardado rotulo="Das" tipo="time" valor={a.ajustes.de} guardar={(de) => ajustar({ de })} />
              <span className="fraco">até</span>
              <Guardado rotulo="Até" tipo="time" valor={a.ajustes.ate} guardar={(ate) => ajustar({ ate })} />
            </div>
          </div>
          <div className="linha">
            <div className="crescer">
              <div className="linha-rotulo">Minutos entre as mensagens</div>
              <div className="linha-ajuda">Muitas mensagens em pouco tempo aumentam o risco de bloqueio.</div>
            </div>
            <Guardado rotulo="Minutos entre as mensagens" valor={String(a.ajustes.intervalo)} guardar={(v) => ajustar({ intervalo: Number(v) || 0 })} />
          </div>
          <div className="linha">
            <div className="crescer">
              <div className="linha-rotulo">Mensagens por dia</div>
              <div className="linha-ajuda">Comece com poucas. O limite por dia de cima também vale aqui.</div>
            </div>
            <Guardado rotulo="Mensagens por dia" valor={String(a.ajustes.porDia)} guardar={(v) => ajustar({ porDia: Number(v) || 0 })} />
          </div>
          <div className="linha">
            <div className="crescer">
              <label className="linha-rotulo" htmlFor="envio-devagar">Começar devagar, com um número novo</label>
              <div className="linha-ajuda">
                Começa com 3 mensagens por dia e sobe 1 a cada dia com envio, até o seu limite. {a.ajustes.devagarDesde && <span className="forte">Hoje, até {a.limiteDeHoje}. </span>}
                É um cuidado, e não uma garantia de que o número não será bloqueado.
              </div>
            </div>
            <input id="envio-devagar" type="checkbox" role="switch" className="chave" checked={a.ajustes.devagarDesde !== null}
              onChange={(e) => void ajustar({ devagarDesde: e.target.checked ? new Date().toISOString() : null })} />
          </div>
          <Modo aparelho={a} preferencias={preferencias} salvar={salvar} recarregar={recarregar} />
        </>
      )}
      {conectando && <Conectar aparelho={a} recarregar={recarregar} aoFechar={() => setConectando(false)} />}
    </>
  );
}

/** A IA responde sem a pessoa ler. Começa desligado, e explica antes de ligar. */
function Modo({ aparelho: { modo: m }, preferencias, salvar, recarregar }: { aparelho: Aparelho; preferencias: Preferencias; salvar: (m: MudancasDePreferencias) => Promise<boolean>; recarregar: () => Promise<void> }) {
  const [janela, setJanela] = useState<"modo" | "escrita" | null>(null);
  const tentar = useTentar();
  const ajustar = (muda: Partial<ModoAutomatico>) => {
    const { porConversa, porDia, aQualquerHora, campanhas } = { ...m, ...muda };
    return pedir("aparelho.ajustarModo", { modo: { porConversa, porDia, aQualquerHora, campanhas } });
  };
  const fazer = (acao: () => Promise<unknown>) => tentar(acao).then(recarregar);
  const guardar = async (muda: MudancasDePreferencias) => { if (!(await salvar(muda))) throw new Error("Não foi salvo. Confira os campos."); };
  return (
    <>
      <div className="linha">
        <div className="crescer">
          <label className="linha-rotulo" htmlFor="modo-ligado">A IA responde os clientes sozinha</label>
          <div className="linha-ajuda">
            {m.ligado ? <>{m.agora}. {m.hoje > 0 && `Hoje, ela já respondeu ${m.hoje === 1 ? "1 vez" : `${m.hoje} vezes`}. `}O que ela não sabe fica com você, em Hoje.</> : "Quem escreve recebe a resposta sem você ler antes. O que a IA não sabe fica com você."}
          </div>
        </div>
        <input id="modo-ligado" type="checkbox" role="switch" className="chave" checked={m.ligado}
          onChange={(e) => (e.target.checked ? setJanela("modo") : void fazer(() => pedir("aparelho.ligarModo", { ligar: false })))} />
      </div>
      {m.ligado && (
        <>
          <div className="linha">
            <div className="crescer">
              <label className="linha-rotulo" htmlFor="modo-hora">Responder a qualquer hora</label>
              <div className="linha-ajuda">Desligado, ela responde só nos dias e no horário de envio acima.</div>
            </div>
            <input id="modo-hora" type="checkbox" role="switch" className="chave" checked={m.aQualquerHora} onChange={(e) => { const sim = e.target.checked; void fazer(() => ajustar({ aQualquerHora: sim })); }} />
          </div>
          <div className="linha">
            <div className="crescer">
              <div className="linha-rotulo">Respostas da IA por dia em cada conversa</div>
              <div className="linha-ajuda">Depois disso, a conversa fica com você.</div>
            </div>
            <Guardado rotulo="Respostas da IA por dia em cada conversa" valor={String(m.porConversa)} guardar={(v) => fazer(() => ajustar({ porConversa: Number(v) || 0 }))} />
          </div>
          <div className="linha">
            <div className="crescer"><div className="linha-rotulo">Respostas da IA por dia no total</div></div>
            <Guardado rotulo="Respostas da IA por dia no total" valor={String(m.porDia)} guardar={(v) => fazer(() => ajustar({ porDia: Number(v) || 0 }))} />
          </div>
          <div className="linha">
            <div className="crescer">
              <label className="linha-rotulo" htmlFor="modo-campanhas">A IA também escreve as campanhas</label>
              <div className="linha-ajuda">Cada empresa recebe um texto próprio, que você não lê antes. Para isso, ligue o envio das campanhas e desligue a aprovação.</div>
            </div>
            <input id="modo-campanhas" type="checkbox" role="switch" className="chave" checked={m.campanhas}
              onChange={(e) => { const sim = e.target.checked; if (sim && !preferencias.escreverComIa) setJanela("escrita"); else void fazer(() => ajustar({ campanhas: sim })); }} />
          </div>
        </>
      )}
      {janela === "modo" && <LigarModo preferencias={preferencias} salvar={guardar} aoFechar={() => setJanela(null)} ligar={async () => {
        if (!preferencias.responderComIa) await guardar({ responderComIa: true });
        await pedir("aparelho.ligarModo", { ligar: true });
        await recarregar();
      }} />}
      {janela === "escrita" && <LigarIa preferencias={preferencias} salvar={guardar} aoFechar={() => setJanela(null)} ligar={async () => {
        await guardar({ escreverComIa: true });
        await ajustar({ campanhas: true });
        await recarregar();
      }} />}
    </>
  );
}

/** Em Hoje, enquanto a IA responde sozinha. */
export function EstadoDoModo({ aparelho: { modo: m }, mudou }: { aparelho: Aparelho; mudou: () => Promise<void> }) {
  const tentar = useTentar();
  if (!m.ligado) return null;
  return (
    <div className="lista-estado">
      <div className="junto" role="status">
        <span><span className="forte">IA respondendo sozinha.</span> {m.agora}</span>
        <button type="button" className="botao" onClick={() => void tentar(() => pedir("aparelho.ligarModo", { ligar: false })).then(mudou)}>Desligar</button>
      </div>
    </div>
  );
}

/** Vale ao sair do campo. Fora da digitação, mostra sempre o que está valendo: se o app recusa, volta sozinho. */
export function Guardado({ id, rotulo, tipo, valor, guardar }: { id?: string; rotulo?: string; tipo?: "time"; valor: string; guardar: (v: string) => Promise<unknown> }) {
  const [digitado, setDigitado] = useState<string | null>(null);
  const texto = digitado ?? valor;
  const sair = async () => {
    if (texto !== valor) await guardar(texto);
    // Se a pessoa já voltou a escrever, o que ela escreve fica.
    setDigitado((agora) => (agora === texto ? null : agora));
  };
  return (
    <input id={id} className={tipo ? "campo" : "campo curto"} type={tipo ?? "text"} inputMode={tipo ? undefined : "numeric"} maxLength={3} aria-label={rotulo}
      value={texto}
      onChange={(e) => setDigitado(e.target.value.replace(tipo ? "" : /\D/g, ""))}
      onBlur={() => void sair()}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}

function Conectar({ aparelho: a, recarregar, aoFechar }: { aparelho: Aparelho; recarregar: () => Promise<void>; aoFechar: () => void }) {
  const [pediu, setPediu] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const conectar = async () => {
    if (await tentar(() => pedir("aparelho.conectar", {}))) setPediu(true);
    await recarregar();
  };
  const fechar = () => {
    // Desistiu antes de ler: o app não fica esperando um QR code.
    if (pediu && a.conexao !== "conectado") void tentar(() => pedir("aparelho.desconectar", {})).then(recarregar);
    aoFechar();
  };
  const pronto = pediu && a.conexao === "conectado";
  const encerrar = useRef(aoFechar);
  encerrar.current = aoFechar;
  useEffect(() => {
    if (!pronto) return;
    avisar({ texto: "WhatsApp conectado. O envio das campanhas continua desligado até você ligar." });
    encerrar.current();
  }, [pronto, avisar]);

  const venceu = pediu && (a.conexao === "qrVenceu" || a.conexao === "desligado");
  return (
    <Janela titulo="Conectar o WhatsApp" aoFechar={fechar}>
      <div className="janela-corpo">
        {!pediu ? (
          <>
            <Atencao><b className="forte">Você pode perder o número.</b> Os termos do WhatsApp não permitem programas como este, e muitas mensagens para quem não conhece você aumentam o risco. Prefira um número que não seja o seu principal.</Atencao>
            <p>Conectado, o app:</p>
            <ul className="pontos-lista">
              <li><IconeCerto /><span>Aparece no seu celular, em Aparelhos conectados, com o nome Sondar</span></li>
              <li><IconeCerto /><span>Envia o que você mandar enviar, e as campanhas só depois que você ligar</span></li>
              <li><IconeCerto /><span>Registra só as mensagens das empresas cadastradas. Grupos e outras conversas não entram no histórico</span></li>
              <li><IconeCerto /><span>Guarda neste computador os números e códigos que a conexão usa, inclusive de quem fala com você e não é cliente</span></li>
              <li><IconeCerto /><span>Para de enviar se o WhatsApp recusar ou restringir</span></li>
            </ul>
            <p>O login fica só neste computador e não entra nas cópias de segurança.</p>
          </>
        ) : venceu ? (
          <p>{a.aviso ?? "O QR code venceu"}. Gere outro para continuar.</p>
        ) : (
          <div className="qr">
            {a.qr ? <img src={`data:image/svg+xml,${encodeURIComponent(a.qr)}`} alt="QR code para conectar o WhatsApp" /> : <p className="fraco" role="status">{a.conexao === "conectando" ? "Conectando…" : "Preparando o QR code…"}</p>}
            <ol>
              <li>Abra o WhatsApp no celular</li>
              <li>Toque em Aparelhos conectados e em Conectar um aparelho</li>
              <li>Aponte para este código</li>
            </ol>
          </div>
        )}
      </div>
      <div className="janela-fim">
        <button type="button" className="botao leve" onClick={fechar}>Cancelar</button>
        {!pediu && <button type="button" className="botao principal" onClick={() => void conectar()}>Entendi o risco, conectar</button>}
        {venceu && <button type="button" className="botao principal" onClick={() => void conectar()}>Gerar outro</button>}
      </div>
    </Janela>
  );
}

const SO_EU = "O envio automático fica desligado, e o que você mandar enviar sai pelo app";

const NAO_VAI_BEM = "As mensagens não estão dando certo";

/** Uma linha em Hoje: o que o envio está fazendo, e o botão que liga ou para. */
export function EstadoDoEnvio({ aparelho: a, mudou }: { aparelho: Aparelho; mudou: () => Promise<void> }) {
  const tentar = useTentar();
  const alerta = a.alerta && (
    <Atencao acoes={<button type="button" className="botao" onClick={() => void tentar(() => pedir("aparelho.entendi", {})).then(mudou)}>Entendi</button>}>{NAO_VAI_BEM}: {a.alerta}.</Atencao>
  );
  if (a.conexao === "desligado" || a.conexao === "esperandoQr" || a.conexao === "qrVenceu") return <>{a.aviso && <Atencao>{a.aviso}.</Atencao>}{alerta}</>;
  const ligar = (sim: boolean) => void tentar(() => pedir("aparelho.ligarEnvio", { ligar: sim })).then(mudou);
  if (a.travado) {
    return (
      <>
        <Atencao>O envio parou: {a.travado}.</Atencao>
        <div className="junto">
          <button type="button" className="botao" onClick={() => ligar(true)}>Ligar de novo</button>
          <button type="button" className="botao" title={SO_EU} onClick={() => ligar(false)}>Só eu envio</button>
        </div>
      </>
    );
  }
  return (
    <>
    {alerta}
    <div className="junto" role="status">
      <span>{a.ligado ? a.agora : a.conexao === "conectado" ? "Envio automático desligado" : "WhatsApp sem conexão"}</span>
      <button type="button" className="botao" onClick={() => ligar(!a.ligado)}>{a.ligado ? "Pausar" : "Ligar"}</button>
    </div>
    </>
  );
}
