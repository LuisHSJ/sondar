import { useContext, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Atencao, Bloco, Campo, Escolha, Falha, Formulario, Menu, Tecla } from "../componentes";
import { Avisar, useDados, useTentar } from "../dados";
import { cnpj, data, dia, diaLocal, dias, dinheiro, plural, quando, telefone } from "../formato";
import {
  IconeApagar, IconeCarta, IconeCerto, IconeDia, IconeEntrou, IconeEtapa, IconeFone, IconeFora, IconeMais, IconeNota, IconePontos, IconeSaiu,
} from "../Icones";
import { pedir, type Canal, type Contato, type EstadoCanal, type Evento, type Ficha, type Negocio, type TipoManual } from "../ponte";
import { Conteudo, useJuntarAudio } from "./Audio";
import { Motivos, motivosCurtos } from "./Achar";
import { FormEmpresa } from "./Empresas";
import { EscolhaEtapa, FormNegocio } from "./Negocios";
import { EscolherPasso, faltaPasso } from "./ProximoPasso";
import { passo } from "./Fila";
import { Chegou, NOMES } from "./Resposta";
import { FormTarefa, ListaTarefas } from "./Tarefas";

const TIPOS: readonly { id: TipoManual; nome: string; dica: string }[] = [
  { id: "nota", nome: "Nota", dica: "O que você quer lembrar sobre esta empresa?" },
  { id: "ligacao", nome: "Ligação", dica: "Como foi a ligação?" },
  { id: "mensagemEnviada", nome: "Enviei mensagem", dica: "Cole ou resuma o que você mandou" },
  { id: "mensagemRecebida", nome: "Recebi mensagem", dica: "Cole ou resuma o que responderam" },
  { id: "email", nome: "E-mail", dica: "O que foi tratado?" },
  { id: "reuniao", nome: "Reunião", dica: "O que ficou combinado?" },
];

const ORIGENS = { manual: "Cadastro manual", planilha: "Planilha", receita: "Receita Federal", maps: "Google Maps" } as const;
/** O que dá para separar no histórico. O que o app anota sozinho só aparece em Tudo. */
const SEPARAR: readonly { nome: string; tipos: readonly Evento["tipo"][] }[] = [
  { nome: "Mensagens", tipos: ["mensagemRecebida", "mensagemEnviada"] },
  { nome: "Ligações", tipos: ["ligacao"] },
  { nome: "Reuniões", tipos: ["reuniao"] },
  { nome: "E-mails", tipos: ["email"] },
  { nome: "Notas", tipos: ["nota"] },
];
/** Até aqui, dá para achar com os olhos. */
const POUCOS_REGISTROS = 10;
const manual = (tipo: Evento["tipo"]) => TIPOS.some((t) => t.id === tipo);

type Aberta =
  | { tipo: "editar" | "apagar" | "tarefa" | "negocio" | "contato" | "canal" }
  | { tipo: "editarNegocio"; negocio: Negocio }
  | { tipo: "editarContato"; contato: Contato }
  | { tipo: "editarCanal"; canal: Canal }
  | { tipo: "juntar"; outra: Ficha["repetidas"][number] }
  | { tipo: "apagarEvento"; evento: Evento }
  | { tipo: "bloquear" };

/** A ficha, em um painel: a tela de onde a pessoa veio continua à vista. */
export function Cliente({ id, daTela, comIa, aoFechar, abrir, mudou, anotando }: {
  id: number;
  /** Muda quando a tela ao lado muda algo desta empresa. */
  daTela: number;
  /** A pessoa deixou a IA ler as conversas. */
  comIa: boolean;
  aoFechar: () => void;
  abrir: (id: number) => void;
  mudou: () => void;
  /** Avisa se há texto escrito e ainda não registrado. */
  anotando: (sim: boolean) => void;
}) {
  const { dados: ficha, erro, recarregar: recarregarFicha } = useDados("empresa.abrir", { id });
  const recarregar = async () => {
    await recarregarFicha();
    mudou();
  };
  const vista = useRef(daTela);
  useEffect(() => {
    if (vista.current === daTela) return;
    vista.current = daTela;
    void recarregarFicha();
  }, [daTela, recarregarFicha]);
  const funil = useDados("funil.abrir", { situacao: "aberto" });
  const [janela, setJanela] = useState<Aberta | null>(null);
  // Cada clique em Ligar deixa o registro pronto para contar como foi a ligação.
  const [ligou, setLigou] = useState(0);
  /** O tipo à mostra no histórico. Sem nenhum, aparece tudo. */
  const [so, setSo] = useState<string | null>(null);
  const [resumindo, setResumindo] = useState(false);
  const tentar = useTentar();
  const fechar = () => setJanela(null);
  const etapas = funil.dados?.etapas ?? [];

  if (!ficha) return <section className="tela">{erro && <Falha erro={erro} tentar={recarregar} />}</section>;

  const d = ficha.dados;
  const bloqueada = ficha.bloqueadaEm !== null;
  const canaisDe = (contatoId: number | null) => ficha.canais.filter((c) => c.contatoId === contatoId);
  const canais = (lista: Canal[]) => lista.map((c) => (
    <LinhaCanal key={c.id} canal={c} bloqueada={bloqueada} ligou={() => setLigou((n) => n + 1)} editar={() => setJanela({ tipo: "editarCanal", canal: c })} />
  ));
  const fones = ficha.canais.filter((c) => c.tipo === "telefone");
  const zap = bloqueada ? undefined : fones.find((c) => c.estado === "confirmado") ?? fones.find((c) => c.estado === "provavel");
  const abrirCanal = (canal: Canal, como: "whatsapp" | "ligacao") => {
    if (como === "ligacao") setLigou((n) => n + 1);
    void tentar(() => pedir("canal.abrir", { id: canal.id, como }));
  };
  const negocio = ficha.negocios.find((n) => n.situacao === "aberto");
  const etapa = etapas.find((e) => e.id === negocio?.etapaId)?.nome;
  const [ultima] = ficha.eventos.filter((e) => e.tipo === "mensagemEnviada" || e.tipo === "mensagemRecebida");
  const situacao = bloqueada ? "Fora das campanhas" : [etapa, ultima?.tipo === "mensagemRecebida" && !ultima.automatica && `${etapa ? "respondeu" : "Respondeu"} ${quando(ultima.em)}`].filter(Boolean).join(", ");

  const parou = ficha.ondeParou;
  const podeResumir = comIa && !bloqueada && ficha.eventos.some((e) => e.tipo === "mensagemRecebida" && !e.automatica);
  const resumir = () => {
    setResumindo(true);
    void tentar(() => pedir("empresa.ondeParou", { id })).then(recarregarFicha).finally(() => setResumindo(false));
  };

  return (
    <section className="tela" aria-labelledby="titulo-cliente">
      <header className="ficha-topo">
        <div>
          <div className="crescer">
            <h2 id="titulo-cliente">{d.nome}</h2>
            <p className="fraco">{[[d.atividade, d.cidade, d.uf].filter(Boolean).join(", "), situacao].filter(Boolean).join(". ")}</p>
          </div>
          <Menu rotulo="Mais ações" opcoes={[
            ...(bloqueada ? [] : [{ nome: "Pediu para parar", acao: () => setJanela({ tipo: "bloquear" }) }]),
            { nome: "Apagar empresa", acao: () => setJanela({ tipo: "apagar" }), tipo: "ruim" },
          ]}><IconePontos /></Menu>
        </div>
        {parou && (
          <div className="onde-parou" role="group" aria-label="Onde a conversa parou">
            <p>{parou.texto}</p>
            <p className="fraco">
              Resumo da IA, {quando(parou.em)}{!parou.atual && ". A conversa mudou depois"}
              {!parou.atual && podeResumir && <button type="button" className="link" disabled={resumindo} onClick={resumir}>{resumindo ? "Atualizando…" : "Atualizar"}</button>}
            </p>
          </div>
        )}
        {!parou && podeResumir && (
          <div><button type="button" className="link" title="A IA escreve em uma linha onde a conversa parou" disabled={resumindo} onClick={resumir}>{resumindo ? "Resumindo a conversa…" : "Resumir conversa"}</button></div>
        )}
        <div className="botoes">
          {zap && <button type="button" className="botao principal" onClick={() => abrirCanal(zap, "whatsapp")}>Abrir no WhatsApp<IconeFora /></button>}
          {fones[0] && <button type="button" className="botao" onClick={() => abrirCanal(zap ?? fones[0]!, "ligacao")}>Ligar<IconeFone /></button>}
        </div>
      </header>
      <div className="rolar">
        <div className="ficha-avisos">
          {erro && <Falha erro={erro} tentar={recarregar} />}
          {ficha.bloqueadaEm && (
            <Atencao acoes={<button type="button" className="botao" onClick={() => void tentar(() => pedir("empresa.bloquear", { id, bloquear: false })).then(recarregar)}>Voltar a permitir</button>}>
              Pediu para não receber mensagens ({quando(ficha.bloqueadaEm)}). Ela não entra em campanhas.
            </Atencao>
          )}
          {ficha.repetidas.map((r) => (
            <Atencao key={r.id} acoes={<button type="button" className="botao" onClick={() => setJanela({ tipo: "juntar", outra: r })}>Juntar</button>}>
              Pode ser repetida: <button type="button" className="link" onClick={() => abrir(r.id)}>{r.nome}{r.cidade && `, ${r.cidade}`}</button>{" "}
              tem o mesmo {r.igual === "email" ? "e-mail" : r.igual}.
            </Atencao>
          ))}
        </div>
        <div className="ficha-blocos">
          {faltaPasso(ficha) ? (
            <EscolherPasso empresaId={id} titulo="Próximo passo" lado={<span className="fraco">Nenhum marcado</span>} mudou={recarregar} />
          ) : (
            <section className="proximo" aria-label="Próximo passo">
              <header>
                <h3 className="crescer">Próximo passo</h3>
                <button type="button" className="botao leve pequeno" onClick={() => setJanela({ tipo: "tarefa" })}>Nova tarefa</button>
              </header>
              {ficha.tarefas.length > 0 ? <ListaTarefas tarefas={ficha.tarefas} mudou={recarregar} /> : <p className="fraco">Nenhuma tarefa marcada.</p>}
            </section>
          )}
          {ficha.campanhas.length > 0 && (
            <Bloco titulo={ficha.campanhas.length === 1 ? "Campanha" : "Campanhas"}>
              {ficha.campanhas.map((c) => <NaCampanha key={c.id} campanha={c} empresa={d.nome} mudou={recarregar} />)}
            </Bloco>
          )}
          <Bloco titulo="Contatos" acao={
            <Menu rotulo="Adicionar contato" className="botao leve no-canto" opcoes={[
              { nome: "Telefone ou e-mail", acao: () => setJanela({ tipo: "canal" }) },
              { nome: "Pessoa", acao: () => setJanela({ tipo: "contato" }) },
            ]}>Adicionar</Menu>
          }>
            {ficha.contatos.length + ficha.canais.length === 0 && <p className="fraco">Nenhum telefone ou e-mail.</p>}
            {canais(canaisDe(null))}
            {ficha.contatos.map((p) => (
              <div key={p.id} className="pessoa">
                <div className="linha pessoa-nome">
                  <span className="crescer"><span className="forte">{p.nome}</span>{p.cargo && <small>{p.cargo}</small>}</span>
                  <button type="button" className="link" aria-label={`Editar ${p.nome}`} onClick={() => setJanela({ tipo: "editarContato", contato: p })}>Editar</button>
                </div>
                {canais(canaisDe(p.id))}
              </div>
            ))}
          </Bloco>
          <Bloco titulo="Negócios" acao={<button type="button" className="botao leve no-canto" onClick={() => setJanela({ tipo: "negocio" })}>Novo negócio</button>}>
            {ficha.negocios.length === 0 && <p className="fraco">Fora do funil.</p>}
            {ficha.negocios.map((n) => (
              <div key={n.id} className="linha">
                <span className="crescer">
                  <span className="forte">{n.titulo ?? "Sem descrição"}</span>
                  <small>{[n.valorCentavos !== null && dinheiro(n.valorCentavos), n.situacao === "aberto" ? n.paradoHa > 0 && `parado há ${dias(n.paradoHa)}` : n.motivoPerda].filter(Boolean).join(", ")}</small>
                </span>
                <button type="button" className="link" aria-label={`Editar negócio ${n.titulo ?? "sem descrição"}`} onClick={() => setJanela({ tipo: "editarNegocio", negocio: n })}>Editar</button>
                {n.situacao === "aberto" ? <EscolhaEtapa negocio={n} etapas={etapas} mudou={recarregar} /> : (
                  <>
                    <span className={n.situacao === "ganho" ? "selo certo" : "selo"}>{n.situacao === "ganho" ? "Ganho" : "Perdido"}</span>
                    <button type="button" className="link" onClick={() => void tentar(() => pedir("negocio.reabrir", { id: n.id })).then(recarregar)}>Reabrir</button>
                  </>
                )}
              </div>
            ))}
          </Bloco>
          {ficha.pesquisa && (
            <Bloco titulo="Prioridade" acao={<span className="forte">{ficha.pesquisa.nota} de 100</span>}>
              <p className="fraco">{motivosCurtos(ficha.pesquisa.motivos) || "Sem motivo que some pontos"}</p>
              {ficha.pesquisa.motivos.length > 0 && (
                <details><summary>Ver {plural(ficha.pesquisa.motivos.length, "motivo", "motivos")}</summary><Motivos achado={ficha.pesquisa} /></details>
              )}
            </Bloco>
          )}
          <Bloco titulo="Dados" acao={<button type="button" className="botao leve no-canto" onClick={() => setJanela({ tipo: "editar" })}>Editar</button>}>
            <dl className="dados">
              {d.site && (
                <div><dt>Site</dt><dd><button type="button" className="link" onClick={() => void tentar(() => pedir("empresa.abrirSite", { id }))}>{d.site.replace(/^https?:\/\//, "")}</button></dd></div>
              )}
              {d.endereco && <div><dt>Endereço</dt><dd>{d.endereco}</dd></div>}
              {d.cnpj && <Cnpj empresa={id} valor={d.cnpj} pesquisa={ficha.pesquisa} mudou={recarregar} />}
              {d.razaoSocial && <div><dt>Razão social</dt><dd>{d.razaoSocial}</dd></div>}
              <div>
                <dt>Origem</dt>
                {ficha.origens.map((o, i) => <dd key={i}>{[ORIGENS[o.fonte], o.detalhe].filter(Boolean).join(" ")}, {quando(o.em)}</dd>)}
              </div>
            </dl>
          </Bloco>
        </div>
        <section aria-label="Histórico">
          <h2 className="ficha-titulo">Histórico</h2>
          {/* O registro novo aparece sempre, mesmo que o filtro fosse de outro tipo. */}
          <Registro empresaId={id} ligou={ligou} mudou={() => { setSo(null); return recarregar(); }} anotando={anotando} />
          <Historico eventos={ficha.eventos} so={so} separar={setSo} linha={(e) => (
            <Registrado key={`${e.tipo}-${e.id}`} evento={e} empresa={d.nome} apagar={() => setJanela({ tipo: "apagarEvento", evento: e })}
              automatica={() => void tentar(() => pedir("evento.marcarAutomatica", { id: e.id, automatica: !e.automatica })).then(recarregar)} />
          )} />
        </section>
      </div>

      {janela?.tipo === "editar" && <FormEmpresa id={id} dados={d} aoSalvar={recarregar} aoFechar={fechar} />}
      {janela?.tipo === "apagar" && (
        <Formulario titulo={`Apagar ${d.nome}?`} botao="Apagar empresa" perigo aoFechar={fechar}
          enviar={async () => { await pedir("empresa.apagar", { id }); anotando(false); aoFechar(); }}>
          <p>Contatos, negócios, tarefas e histórico dela também são apagados. Não dá para desfazer.</p>
          <p className="fraco">As cópias de segurança antigas continuam com esses dados.</p>
        </Formulario>
      )}
      {janela?.tipo === "juntar" && (
        <Formulario titulo="Juntar os dois cadastros?" botao="Juntar" aoFechar={fechar}
          enviar={async () => { await pedir("empresa.juntar", { manter: id, remover: janela.outra.id }); await recarregar(); }}>
          <p>Contatos, negócios, tarefas e histórico de "{janela.outra.nome}" vêm para esta ficha, e o outro cadastro deixa de existir.</p>
          <p>Onde os dois tiverem dados diferentes, fica o desta ficha, e o outro é anotado no histórico.</p>
        </Formulario>
      )}
      {janela?.tipo === "bloquear" && (
        <Formulario titulo={`Parar as mensagens para ${d.nome}?`} botao="Parar mensagens" aoFechar={fechar}
          enviar={async () => { await pedir("empresa.bloquear", { id, bloquear: true }); await recarregar(); }}>
          <p>As mensagens dela saem da fila, e os telefones e e-mails não entram mais em campanhas, mesmo que você apague esta ficha. Outras empresas com o mesmo telefone ou e-mail também param de receber.</p>
          <p className="fraco">Para lembrar disso, o app guarda só um código, e não o telefone.</p>
        </Formulario>
      )}
      {janela?.tipo === "apagarEvento" && (
        <Formulario titulo="Apagar este registro?" botao="Apagar" perigo aoFechar={fechar}
          enviar={async () => { await pedir("evento.apagar", { id: janela.evento.id }); await recarregar(); }}>
          <p className="citado">{janela.evento.texto}</p>
        </Formulario>
      )}
      {janela?.tipo === "tarefa" && <FormTarefa empresaId={id} mudou={recarregar} aoFechar={fechar} />}
      {(janela?.tipo === "negocio" || janela?.tipo === "editarNegocio") && (
        <FormNegocio negocio={janela.tipo === "editarNegocio" ? janela.negocio : undefined} empresaId={id} etapas={etapas} mudou={recarregar} aoFechar={fechar} />
      )}
      {(janela?.tipo === "contato" || janela?.tipo === "editarContato") && (
        <FormContato contato={janela.tipo === "editarContato" ? janela.contato : undefined} empresaId={id} mudou={recarregar} aoFechar={fechar} />
      )}
      {(janela?.tipo === "canal" || janela?.tipo === "editarCanal") && (
        <FormCanal canal={janela.tipo === "editarCanal" ? janela.canal : undefined} empresaId={id} contatos={ficha.contatos} mudou={recarregar} aoFechar={fechar} />
      )}
    </section>
  );
}

/** O que a campanha ainda vai mandar, e como sair dela. */
function NaCampanha({ campanha: c, empresa, mudou }: { campanha: Ficha["campanhas"][number]; empresa: string; mudou: () => Promise<void> }) {
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const tirar = async () => {
    if (await tentar(() => pedir("fila.pular", { id: c.id }))) {
      avisar({ texto: `${empresa} saiu da campanha ${c.campanha}.`, desfazer: () => void tentar(() => pedir("fila.desfazer", { id: c.id })).then(mudou) });
    }
    await mudou();
  };
  const quandoSai = c.aberta ? "aberta no WhatsApp, falta dizer se saiu" : c.pausada ? "parada, a campanha está pausada" : c.dia <= diaLocal() ? "na fila de hoje" : dia(c.dia);
  return (
    <div className="linha">
      <span className="crescer"><span className="forte">{c.campanha}</span><small>{passo(c)}, {quandoSai}</small></span>
      <button type="button" className="link" aria-label={`Tirar da campanha ${c.campanha}`} onClick={() => void tirar()}>Tirar</button>
    </div>
  );
}

function Historico({ eventos, so, separar, linha }: { eventos: Evento[]; so: string | null; separar: (nome: string | null) => void; linha: (e: Evento) => ReactNode }) {
  const grupos = SEPARAR.map(({ nome, tipos }) => ({ nome, quais: eventos.filter((e) => tipos.includes(e.tipo)) })).filter((g) => g.quais.length > 0);
  const filtra = eventos.length > POUCOS_REGISTROS && grupos.length > 1;
  // Se o último do tipo foi apagado, volta a aparecer tudo.
  const atual = filtra ? grupos.find((g) => g.nome === so) : undefined;
  const opcao = (nome: string, quantos: number, valor: string | null) => (
    <button key={nome} type="button" className="botao pequeno" aria-pressed={(atual?.nome ?? null) === valor} onClick={() => separar(valor)}>{nome} <span>{quantos}</span></button>
  );
  return (
    <>
      {filtra && (
        <div className="historico-separar" role="group" aria-label="Mostrar no histórico">
          {opcao("Tudo", eventos.length, null)}
          {grupos.map((g) => opcao(g.nome, g.quais.length, g.nome))}
        </div>
      )}
      <ol className="historico">{(atual?.quais ?? eventos).map(linha)}</ol>
    </>
  );
}

const ICONES: Record<Evento["tipo"], ReactNode> = {
  mensagemRecebida: <IconeEntrou />, mensagemEnviada: <IconeSaiu />, ligacao: <IconeFone />, email: <IconeCarta />,
  reuniao: <IconeDia t={14} />, nota: <IconeNota />, negocio: <IconeEtapa />, etapa: <IconeEtapa />, reaberto: <IconeEtapa />,
  ganho: <IconeCerto t={14} />, tarefa: <IconeCerto t={14} />, perdido: <IconeApagar t={14} />, juncao: <IconeMais t={14} />,
};
/** O texto destes já diz o que houve. */
const DIZ_TUDO: readonly Evento["tipo"][] = ["negocio", "etapa", "reaberto"];

/** Uma linha do tempo: o que a pessoa registrou tem texto e menu, e o que o app anotou é uma linha só. */
function Registrado({ evento: e, empresa, apagar, automatica }: { evento: Evento; empresa: string; apagar: () => void; automatica: () => void }) {
  const icone = <span className="historico-icone" aria-hidden="true">{ICONES[e.tipo]}</span>;
  const hora = <time dateTime={e.em}>{quando(e.em)}</time>;
  if (!manual(e.tipo)) {
    return (
      <li className="do-app">
        {icone}
        <div className="historico-topo"><span>{DIZ_TUDO.includes(e.tipo) ? e.texto : `${NOMES[e.tipo]}: ${e.texto}`}</span>{hora}</div>
      </li>
    );
  }
  const recebida = e.tipo === "mensagemRecebida";
  const titulo = e.tipo === "mensagemEnviada" ? "Você enviou" : !recebida ? NOMES[e.tipo] : e.automatica ? "Resposta automática" : `${empresa} respondeu`;
  return (
    <li className={recebida && !e.automatica ? "respondeu" : undefined}>
      {icone}
      <div>
        <div className="historico-topo">
          <span className="forte">{titulo}</span>
          {hora}
          {(e.lidaEm ?? e.entregueEm) && <span className="fraco"><Chegou evento={e} /></span>}
          <Menu rotulo={`Opções do registro: ${titulo}, ${quando(e.em)}`} opcoes={[
            ...(recebida ? [{ nome: e.automatica ? "Foi uma pessoa" : "Era automática", acao: automatica }] : []),
            { nome: "Apagar registro", acao: apagar, tipo: "ruim" as const, separa: recebida },
          ]}><IconePontos /></Menu>
        </div>
        <Conteudo evento={e} />
      </div>
    </li>
  );
}

function Registro({ empresaId, ligou, mudou, anotando }: { empresaId: number; ligou: number; mudou: () => unknown; anotando: (sim: boolean) => void }) {
  const [tipo, setTipo] = useState<TipoManual>("nota");
  const [texto, setTexto] = useState("");
  const [ocupado, setOcupado] = useState(false);
  const avisar = useContext(Avisar);
  const tentar = useTentar();
  const escreveu = texto.trim() !== "";
  const vistas = useRef(ligou);
  useEffect(() => {
    if (vistas.current === ligou) return;
    vistas.current = ligou;
    if (!escreveu) setTipo("ligacao");
  }, [escreveu, ligou]);
  const { area, botao } = useJuntarAudio(empresaId, mudou);
  const avisarFicha = useRef(anotando);
  useEffect(() => {
    const avisa = avisarFicha.current;
    avisa(escreveu);
    return () => avisa(false);
  }, [escreveu]);
  const enviar = async () => {
    if (ocupado || !texto.trim()) return;
    setOcupado(true);
    if (await tentar(async () => {
      const { automatica } = await pedir("evento.registrar", { empresaId, tipo, texto });
      if (automatica) avisar({ texto: "Parece resposta automática, que não conta como resposta. Se foi uma pessoa, corrija no histórico." });
    })) {
      setTexto("");
      void mudou();
    }
    setOcupado(false);
  };
  const tecla = (e: KeyboardEvent) => {
    if (e.key === "Enter" && e.ctrlKey) void enviar();
  };
  return (
    <div className="registro" {...area}>
      <textarea
        className="campo"
        aria-label="O que aconteceu"
        rows={2}
        maxLength={20_000}
        placeholder={TIPOS.find((t) => t.id === tipo)!.dica}
        value={texto}
        onChange={(e) => setTexto(e.target.value)}
        onKeyDown={tecla}
      />
      <div className="registro-fim">
        <select className="campo" aria-label="Tipo de registro" value={tipo} onChange={(e) => setTipo(e.target.value as TipoManual)}>
          {TIPOS.map((t) => <option key={t.id} value={t.id}>{t.nome}</option>)}
        </select>
        <span className="crescer" />
        {botao}
        <button type="button" className="botao" disabled={ocupado || !texto.trim()} onClick={() => void enviar()}>Registrar<span className="so-com-espaco-nele"><Tecla>Ctrl Enter</Tecla></span></button>
      </div>
    </div>
  );
}

function LinhaCanal({ canal, bloqueada, ligou, editar }: { canal: Canal; bloqueada: boolean; ligou: () => void; editar: () => void }) {
  const tentar = useTentar();
  const abrir = (como: "whatsapp" | "ligacao" | "email") => void tentar(() => pedir("canal.abrir", { id: canal.id, como }));
  const tel = canal.tipo === "telefone";
  const valor = tel ? telefone(canal.valor) : canal.valor;
  const situacao = bloqueada ? "Não recebe mensagens"
    : canal.estado === "semWhatsapp" ? "Sem WhatsApp"
    : canal.estado === "confirmado" ? (tel ? "WhatsApp confirmado" : "Confirmado") : null;
  return (
    <div className="linha">
      <span className="crescer">{valor}{situacao && <small>{situacao}</small>}</span>
      {tel && !bloqueada && canal.estado !== "semWhatsapp" && <button type="button" className="link" onClick={() => abrir("whatsapp")}>WhatsApp</button>}
      {tel && <button type="button" className="link" aria-label={`Ligar para ${valor}`} onClick={() => { ligou(); abrir("ligacao"); }}>Ligar</button>}
      {!tel && !bloqueada && <button type="button" className="link" onClick={() => abrir("email")}>Escrever</button>}
      <button type="button" className="link" aria-label={`Editar ${valor}`} onClick={editar}>Editar</button>
    </div>
  );
}

function FormContato({ contato, empresaId, mudou, aoFechar }: { contato?: Contato; empresaId: number; mudou: () => unknown; aoFechar: () => void }) {
  const [nome, setNome] = useState(contato?.nome ?? "");
  const [cargo, setCargo] = useState(contato?.cargo ?? "");
  const [apagando, setApagando] = useState(false);
  if (apagando && contato) {
    return (
      <Formulario key="apagar" titulo={`Apagar ${contato.nome}?`} botao="Apagar pessoa" perigo aoFechar={aoFechar}
        enviar={async () => { await pedir("contato.apagar", { id: contato.id }); void mudou(); }}>
        <p>Os telefones e e-mails ligados a essa pessoa também são apagados.</p>
      </Formulario>
    );
  }
  return (
    <Formulario key="editar" titulo={contato ? "Editar pessoa" : "Nova pessoa"} botao="Salvar" aoFechar={aoFechar}
      naPonta={contato && <button type="button" className="botao leve na-ponta" onClick={() => setApagando(true)}>Apagar pessoa</button>}
      enviar={async () => { await pedir("contato.salvar", { id: contato?.id ?? null, empresaId, nome, cargo }); void mudou(); }}>
      <Campo rotulo="Nome" valor={nome} mudar={setNome} foco />
      <Campo rotulo="Cargo" valor={cargo} mudar={setCargo} dica="Ex.: Dona" />
    </Formulario>
  );
}

const ESTADOS: readonly { id: EstadoCanal; nome: string }[] = [
  { id: "provavel", nome: "Não testado" },
  { id: "confirmado", nome: "Confirmado" },
  { id: "semWhatsapp", nome: "Sem WhatsApp" },
];

function FormCanal({ canal, empresaId, contatos, mudou, aoFechar }: {
  canal?: Canal;
  empresaId: number;
  contatos: Contato[];
  mudou: () => unknown;
  aoFechar: () => void;
}) {
  const [tipo, setTipo] = useState<Canal["tipo"]>(canal?.tipo ?? "telefone");
  const [valor, setValor] = useState(canal ? (canal.tipo === "telefone" ? telefone(canal.valor) : canal.valor) : "");
  const [pessoa, setPessoa] = useState(String(canal?.contatoId ?? ""));
  const [estado, setEstado] = useState<EstadoCanal>(canal?.estado ?? "provavel");
  const [apagando, setApagando] = useState(false);
  if (apagando && canal) {
    return (
      <Formulario key="apagar" titulo={`Apagar ${canal.tipo === "telefone" ? telefone(canal.valor) : canal.valor}?`} botao="Apagar contato" perigo aoFechar={aoFechar}
        enviar={async () => { await pedir("canal.apagar", { id: canal.id }); void mudou(); }}>
        <p>{canal.tipo === "telefone" ? "O telefone sai da ficha, e as mensagens não vão mais para ele." : "O e-mail sai da ficha."} O histórico continua. Não dá para desfazer.</p>
      </Formulario>
    );
  }
  const estados = tipo === "telefone" ? ESTADOS : ESTADOS.slice(0, 2);
  return (
    <Formulario
      key="editar"
      naPonta={canal && <button type="button" className="botao leve na-ponta" onClick={() => setApagando(true)}>Apagar este contato</button>}
      titulo={canal ? "Editar contato" : "Novo telefone ou e-mail"}
      botao="Salvar"
      aoFechar={aoFechar}
      enviar={async () => {
        await pedir("canal.salvar", {
          id: canal?.id ?? null,
          canal: { empresaId, contatoId: pessoa ? Number(pessoa) : null, tipo, valor, estado: tipo === "email" && estado === "semWhatsapp" ? "provavel" : estado },
        });
        void mudou();
      }}
    >
      <Escolha rotulo="Tipo" valor={tipo} opcoes={[{ id: "telefone", nome: "Telefone" }, { id: "email", nome: "E-mail" }]} mudar={setTipo} />
      <Campo rotulo={tipo === "telefone" ? "Número com DDD" : "E-mail"} tipo={tipo === "telefone" ? "tel" : "email"} valor={valor} foco mudar={(v) => {
        setValor(v);
        // O que se sabia era do número anterior.
        if (estado === "semWhatsapp") setEstado("provavel");
      }} />
      {contatos.length > 0 && (
        <div className="campo-bloco">
          <label htmlFor="pessoa-canal">De quem é</label>
          <select id="pessoa-canal" className="campo" value={pessoa} onChange={(e) => setPessoa(e.target.value)}>
            <option value="">Da empresa</option>
            {contatos.map((p) => <option key={p.id} value={p.id}>{p.nome}</option>)}
          </select>
        </div>
      )}
      {canal && <Escolha rotulo="Situação" valor={estado} opcoes={estados} mudar={setEstado} />}
    </Formulario>
  );
}

/** O CNPJ com o que a Receita disse dele, e o botão para perguntar de novo. */
function Cnpj({ empresa, valor, pesquisa, mudou }: { empresa: number; valor: string; pesquisa: Ficha["pesquisa"]; mudou: () => Promise<void> }) {
  const [ocupado, setOcupado] = useState(false);
  const tentar = useTentar();
  const p = pesquisa?.cnpj === valor ? pesquisa : null;
  const conferir = async () => {
    setOcupado(true);
    await tentar(() => pedir("empresa.conferirCnpj", { id: empresa }));
    await mudou();
    setOcupado(false);
  };
  return (
    <div>
      <dt>CNPJ</dt>
      <dd>{cnpj(valor)}</dd>
      {p?.situacao && p.receitaEm && (
        <dd className={p.situacao === "ativa" ? "" : "ruim"}>Situação na Receita: {p.situacao} ({quando(p.receitaEm)})</dd>
      )}
      {p?.abertura && <dd>Aberta em {data(p.abertura)}</dd>}
      <dd><button type="button" className="link" disabled={ocupado} onClick={() => void conferir()}>{ocupado ? "Conferindo…" : "Conferir na Receita"}</button></dd>
    </div>
  );
}
