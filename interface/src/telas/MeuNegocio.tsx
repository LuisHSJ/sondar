import { useCallback, useContext, useEffect, useId, useState } from "react";
import { Atencao, Campo, Erro, Falha, Formulario, Janela } from "../componentes";
import { Avisar, mensagemDe, useDados, useNaoSalvo } from "../dados";
import { centavos, dinheiro, dinheiroParaCampo } from "../formato";
import { IconeAviso, IconeDescer, IconeInforma } from "../Icones";
import { pedir, type Estado, type MeuNegocio as Dados } from "../ponte";
import { Materiais } from "./Arquivos";

/** O preço fica como a pessoa digitou até salvar. */
type Editado = Omit<Dados["produtos"][number], "precoCentavos"> & { preco: string; chave: number };

type Pergunta = Dados["perguntas"][number] & { chave: number };
type Exemplo = { texto: string; chave: number };
const MAXIMO_EXEMPLOS = 10;

const VAZIO: Omit<Editado, "chave"> = { nome: "", descricao: "", preco: "", aPartir: false, prazo: "", citar: false };

export function MeuNegocio({ estado, mudar }: { estado: Estado; mudar: (estado: Estado) => void }) {
  const [vez, setVez] = useState(0);
  const { dados, erro, recarregar } = useDados("meuNegocio.abrir", {});
  const recomecar = useCallback(() => setVez((v) => v + 1), []);
  return (
    <section className="tela" aria-labelledby="titulo-negocio">
      <header className="barra topo linha-embaixo">
        <h1 id="titulo-negocio">Meu negócio</h1>
      </header>
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {dados && <Editor key={vez} dados={dados} estado={estado} mudar={mudar} recomecar={recomecar} recarregar={recarregar} />}
    </section>
  );
}

function Editor({ dados, estado, mudar, recomecar, recarregar }: {
  dados: Dados;
  estado: Estado;
  mudar: (estado: Estado) => void;
  recomecar: () => void;
  recarregar: () => Promise<void>;
}) {
  const [nome, setNome] = useState(estado.preferencias.nomeNegocio);
  const [pessoa, setPessoa] = useState(dados.pessoa);
  const [sobre, setSobre] = useState(dados.sobre);
  const [estilo, setEstilo] = useState(dados.estilo);
  const [produtos, setProdutos] = useState<Editado[]>(() =>
    dados.produtos.map(({ precoCentavos, ...p }, chave) => ({ ...p, preco: dinheiroParaCampo(precoCentavos), chave })));
  const [perguntas, setPerguntas] = useState<Pergunta[]>(() => dados.perguntas.map((p, chave) => ({ ...p, chave })));
  const [exemplos, setExemplos] = useState<Exemplo[]>(() => dados.exemplos.map((texto, chave) => ({ texto, chave })));
  const [erro, setErro] = useState<string | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [vendoIa, setVendoIa] = useState(false);
  const [abertos, setAbertos] = useState<ReadonlySet<number>>(new Set([0]));
  // Os preços só são cobrados ao salvar, e não enquanto a pessoa digita.
  const [conferir, setConferir] = useState(false);
  const avisar = useContext(Avisar);
  const avisoDoPreco = (p: Editado) =>
    conferir && centavos(p.preco) === undefined ? `Não entendi o preço de ${p.nome || "um dos produtos"}. Escreva como 1.500 ou 99,90.` : null;
  const errados = produtos.filter((p) => avisoDoPreco(p));

  const agora = JSON.stringify([nome, pessoa, sobre, estilo, produtos, perguntas, exemplos]);
  const [comeco] = useState(agora);
  const mudaram = agora !== comeco;
  useNaoSalvo(mudaram);

  // O assistente e as respostas às dúvidas da IA também cadastram aqui. Sem edição, a tela acompanha. Com edição, avisa antes de salvar por cima.
  const veio = JSON.stringify([dados, estado.preferencias.nomeNegocio]);
  const [base] = useState(veio);
  const mudouFora = veio !== base && !ocupado;
  const [porCima, setPorCima] = useState(false);
  useEffect(() => {
    if (mudouFora && !mudaram) recomecar();
  }, [mudouFora, mudaram, recomecar]);

  const trocar = (chave: number, mudanca: Partial<Editado>) =>
    setProdutos((lista) => lista.map((p) => (p.chave === chave ? { ...p, ...mudanca } : p)));

  const alternar = (chave: number) => {
    const novos = new Set(abertos);
    if (!novos.delete(chave)) novos.add(chave);
    setAbertos(novos);
  };

  const salvar = async () => {
    if (ocupado) return;
    setErro(null);
    setConferir(true);
    const ruins = produtos.filter((p) => centavos(p.preco) === undefined);
    if (ruins.length > 0) return setAbertos(new Set([...abertos, ...ruins.map((p) => p.chave)]));
    setOcupado(true);
    try {
      const prontos = produtos.map(({ nome, descricao, preco, aPartir, prazo, citar }) => ({ nome, descricao, precoCentavos: centavos(preco) ?? null, aPartir, prazo, citar }));
      await pedir("meuNegocio.salvar", { negocio: { pessoa, sobre, estilo, produtos: prontos, perguntas: perguntas.map(({ pergunta, resposta }) => ({ pergunta, resposta })), exemplos: exemplos.map((e) => e.texto) } });
      if (nome.trim() !== estado.preferencias.nomeNegocio) {
        mudar({ ...estado, preferencias: await pedir("preferencias.salvar", { nomeNegocio: nome.trim() }) });
      }
      avisar({ texto: "Meu negócio salvo." });
      await recarregar();
      recomecar();
    } catch (e) {
      setErro(mensagemDe(e));
      setOcupado(false);
    }
  };
  const adicionar = () => {
    const chave = Math.max(-1, ...produtos.map((x) => x.chave)) + 1;
    setProdutos([...produtos, { ...VAZIO, chave }]);
    setAbertos(new Set(abertos).add(chave));
  };
  const mudarPergunta = (chave: number, mudanca: Partial<Pergunta>) => setPerguntas((l) => l.map((p) => (p.chave === chave ? { ...p, ...mudanca } : p)));
  const le = estado.preferencias.responderComIa;
  const pergunta = estado.preferencias.assistenteComIa;
  const conversas = le && pergunta ? "As conversas vão quando você pede uma sugestão ou pergunta ao Assistente."
    : le ? "As conversas vão quando você pede uma sugestão de resposta."
    : pergunta ? "As conversas vão quando você pergunta ao Assistente sobre elas."
    : "As conversas com os clientes também não.";
  const preco = (p: Editado) => {
    const valor = centavos(p.preco);
    return typeof valor === "number" ? `${p.aPartir ? "a partir de " : ""}${dinheiro(valor)}` : "";
  };
  const liberados = produtos.filter((p) => p.citar).map((p) => p.nome || "sem nome");

  return (
    <>
      <form id="negocio" className="rolar" noValidate onSubmit={(e) => { e.preventDefault(); if (mudouFora && mudaram) setPorCima(true); else void salvar(); }}>
        <div className="negocio">
          <div className="aviso neutro">
            <IconeInforma />
            <span>A IA escreve com o que estiver aqui e na campanha. Os telefones e e-mails do cadastro e as suas notas não vão para ela. {conversas}</span>
            <button type="button" className="link" onClick={() => setVendoIa(true)}>Ver o que ela recebe</button>
          </div>
          <section aria-label="Sobre você">
            <h2>Sobre você</h2>
            <div className="lado-a-lado">
              <Campo rotulo="Nome do negócio" valor={nome} mudar={setNome} dica="Ex.: Ana Fotografia" limite={120} ajuda="Aparece no topo do menu e onde a campanha usa {negocio}." />
              <Campo rotulo="Seu nome" valor={pessoa} mudar={setPessoa} dica="Ex.: Ana" limite={120} ajuda="É assim que a IA apresenta você. Nas mensagens que você escreve, use o que preferir." />
            </div>
            <Texto rotulo="O que você faz" valor={sobre} mudar={setSobre} dica="Ex.: Cuido da limpeza de clínicas e escritórios de Goiânia há 3 anos." />
            <Texto rotulo="Seu jeito de escrever" valor={estilo} mudar={setEstilo} dica="Ex.: Direto e simpático. Uso “vocês” e nunca emoji." ajuda="Cole aqui uma mensagem sua. Ajuda a IA a escrever do seu jeito." />
          </section>
          <section aria-label="Produtos e serviços">
            <header>
              <h2 className="crescer">Produtos e serviços</h2>
              <button type="button" className="botao" aria-label="Adicionar produto ou serviço" onClick={adicionar}>Adicionar</button>
            </header>
            {produtos.length === 0 && <p className="fraco">Nenhum ainda. Sem eles, a IA fala só do que estiver na campanha.</p>}
            {produtos.map((p, i) => (
              <div key={p.chave} className="produto">
                <button type="button" aria-expanded={abertos.has(p.chave)} onClick={() => alternar(p.chave)}>
                  <IconeDescer /><span className="forte crescer cortar">{p.nome || `Produto ${i + 1}`}</span><span className="fraco">{preco(p)}</span>
                </button>
                {abertos.has(p.chave) && (
                  <div>
                    <Campo rotulo="Nome" valor={p.nome} mudar={(v) => trocar(p.chave, { nome: v })} limite={120} foco={p.nome === ""} />
                    <Texto rotulo="O que inclui" valor={p.descricao} mudar={(v) => trocar(p.chave, { descricao: v })} />
                    <div className="lado-a-lado">
                      <Campo rotulo="Preço (R$)" valor={p.preco} mudar={(v) => trocar(p.chave, { preco: v })} limite={20} erro={avisoDoPreco(p)} />
                      <Campo rotulo="Prazo" valor={p.prazo} mudar={(v) => trocar(p.chave, { prazo: v })} dica="Ex.: 10 dias úteis" limite={60} />
                    </div>
                    <label className="marcar"><input type="checkbox" checked={p.aPartir} onChange={(e) => trocar(p.chave, { aPartir: e.target.checked })} /> O preço é “a partir de”</label>
                    <div className="linha">
                      <label htmlFor={`citar-${p.chave}`} className="crescer"><span className="forte">A IA pode falar do preço e do prazo</span><small>Desligado, ela convida para conversar e não cita valores.</small></label>
                      <input id={`citar-${p.chave}`} type="checkbox" role="switch" className="chave" checked={p.citar} onChange={(e) => trocar(p.chave, { citar: e.target.checked })} />
                    </div>
                    <div><button type="button" className="botao leve encostado" onClick={() => setProdutos((l) => l.filter((x) => x.chave !== p.chave))}>Retirar produto</button></div>
                  </div>
                )}
              </div>
            ))}
          </section>
          <Materiais />
          <section aria-label="Perguntas frequentes" className="na-largura">
            <header>
              <h2 className="crescer">Perguntas frequentes</h2>
              <button type="button" className="botao" aria-label="Adicionar pergunta" onClick={() => setPerguntas([...perguntas, { pergunta: "", resposta: "", chave: Math.max(-1, ...perguntas.map((x) => x.chave)) + 1 }])}>Adicionar</button>
            </header>
            <p className="fraco">O que os clientes perguntam e você já respondeu. {perguntas.length === 0 && "Quando a IA não souber algo, ela pergunta a você, e a sua resposta entra aqui."}</p>
            {perguntas.map((p, i) => (
              <div key={p.chave} className="pergunta">
                <Campo rotulo={`Pergunta ${i + 1}`} valor={p.pergunta} mudar={(pergunta) => mudarPergunta(p.chave, { pergunta })} dica="Ex.: Dá nota fiscal?" foco={p.pergunta === ""} />
                <Texto rotulo={`Resposta ${i + 1}`} valor={p.resposta} mudar={(resposta) => mudarPergunta(p.chave, { resposta })} dica="Ex.: Sim, em todos os serviços." />
                <button type="button" className="botao leve" aria-label={`Retirar a pergunta ${i + 1}`} onClick={() => setPerguntas((l) => l.filter((x) => x.chave !== p.chave))}>Retirar</button>
              </div>
            ))}
          </section>
          <section aria-label="Exemplos de resposta" className="na-largura">
            <header>
              <h2 className="crescer">Exemplos de resposta</h2>
              <button type="button" className="botao" aria-label="Adicionar exemplo" disabled={exemplos.length >= MAXIMO_EXEMPLOS}
                onClick={() => setExemplos([...exemplos, { texto: "", chave: Math.max(-1, ...exemplos.map((x) => x.chave)) + 1 }])}>Adicionar</button>
            </header>
            <p className="fraco">A IA imita o jeito destas respostas, e não usa os preços nem os nomes delas. {exemplos.length === 0 ? "Quando você mudar uma sugestão da IA e enviar, o app oferece guardar o seu texto aqui." : `Cabem ${MAXIMO_EXEMPLOS}: ao guardar mais um pela conversa, o mais antigo sai.`}</p>
            {exemplos.map((e, i) => (
              <div key={e.chave} className="pergunta">
                <Texto rotulo={`Exemplo ${i + 1}`} valor={e.texto} mudar={(texto) => setExemplos((l) => l.map((x) => (x.chave === e.chave ? { ...x, texto } : x)))} />
                <button type="button" className="botao leve" aria-label={`Retirar o exemplo ${i + 1}`} onClick={() => setExemplos((l) => l.filter((x) => x.chave !== e.chave))}>Retirar</button>
              </div>
            ))}
          </section>
        </div>
      </form>
      {erro && <div className="na-tela" style={{ marginTop: 12 }}><Erro>{erro}</Erro></div>}
      {mudouFora && mudaram && (
        <div className="na-tela" style={{ marginTop: 12 }}>
          <Atencao acoes={<button type="button" className="botao" onClick={recomecar}>Ver o que mudou</button>}>Estes dados mudaram em outro lugar, como no Assistente, depois que você começou a editar. Ver o que mudou descarta a sua edição.</Atencao>
        </div>
      )}
      {porCima && (
        <Formulario titulo="Salvar por cima?" botao="Salvar por cima" perigo aoFechar={() => setPorCima(false)} enviar={async () => { void salvar(); }}>
          <p>Meu negócio mudou em outro lugar depois que você começou a editar. Se você salvar agora, vale só o que está nesta tela.</p>
        </Formulario>
      )}
      {vendoIa && (
        <Janela titulo="O que a IA recebe" aoFechar={() => setVendoIa(false)}>
          <dl className="janela-corpo dados">
            <div><dt>Sobre você</dt><dd>Seu nome, seu negócio e o que cada produto inclui</dd></div>
            <div><dt>Sobre a empresa</dt><dd>Nome, dados públicos e o primeiro nome de quem atende</dd></div>
            <div><dt>Preço e prazo</dt><dd>{liberados.length > 0 ? `Só de: ${liberados.join(", ")}` : "De nenhum produto. Dá para liberar em cada um."}</dd></div>
            <div><dt>Nunca recebe</dt><dd>Telefone e e-mail do cadastro, CNPJ, lista de sócios e o que você registra como Nota{!le && !pergunta && ". As conversas com os clientes também não"}</dd></div>
            {le && <div><dt>Para sugerir resposta</dt><dd>As últimas 12 mensagens da conversa, as perguntas frequentes, os exemplos de resposta e o nome dos materiais prontos, sem os arquivos. Telefones, e-mails e CNPJ escritos na conversa são escondidos antes</dd></div>}
            {pergunta && <div><dt>Para o Assistente</dt><dd>O que ele consulta para responder: empresas, negócios, tarefas, campanhas, conversas e o que você registrou como ligação, reunião ou e-mail</dd></div>}
          </dl>
          <div className="janela-fim"><button type="button" className="botao" onClick={() => setVendoIa(false)}>Fechar</button></div>
        </Janela>
      )}
      <footer className="pe">
        {errados.length > 0
          ? <span className="ruim crescer" style={{ display: "flex", gap: 8 }}><IconeAviso />{errados.length === 1 ? "Falta corrigir 1 campo" : `Falta corrigir ${errados.length} campos`}</span>
          : <span className="fraco crescer">{mudaram ? "Há mudanças não salvas" : "Tudo salvo"}</span>}
        <button type="button" className="botao leve" disabled={!mudaram || ocupado} onClick={recomecar}>Descartar</button>
        <button type="submit" form="negocio" className="botao principal" disabled={!mudaram || ocupado}>Salvar</button>
      </footer>
    </>
  );
}

function Texto({ rotulo, valor, mudar, dica, ajuda }: { rotulo: string; valor: string; mudar: (v: string) => void; dica?: string; ajuda?: string }) {
  const id = useId();
  return (
    <div className="campo-bloco">
      <label htmlFor={id}>{rotulo}</label>
      <textarea id={id} className="campo" rows={2} maxLength={2000} value={valor} placeholder={dica} aria-describedby={ajuda && `${id}-ajuda`} onChange={(e) => mudar(e.target.value)} />
      {ajuda && <small id={`${id}-ajuda`}>{ajuda}</small>}
    </div>
  );
}
