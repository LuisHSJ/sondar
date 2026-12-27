import { useContext, useEffect, useId, useRef, useState, type ClipboardEvent } from "react";
import { createPortal } from "react-dom";
import { Atencao, Campo, Falha, Formulario, Janela, type OpcaoDeMenu } from "../componentes";
import { Avisar, lerArquivo, mensagemDe, useDados, useTentar } from "../dados";
import { IconeArquivo } from "../Icones";
import { pedir, type Anexo, type Escolhido, type Material } from "../ponte";
import { useRascunho, type Junto } from "../rascunhos";

const MAIOR = 16 * 1024 * 1024;
/** O que cabe na legenda de um arquivo no WhatsApp. */
const LEGENDA = 1024;
/** O lado maior da foto que sai: nítida no celular, sem pesar. */
const LADO = 2560;
const LADO_MINIATURA = 160;

function tamanho(bytes: number) {
  return bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toLocaleString("pt-BR", { maximumFractionDigits: 1 })} MB`;
}

function desenhar(foto: ImageBitmap, lado: number, qualidade: number): string {
  const escala = Math.min(1, lado / Math.max(foto.width, foto.height));
  const tela = document.createElement("canvas");
  tela.width = Math.max(1, Math.round(foto.width * escala));
  tela.height = Math.max(1, Math.round(foto.height * escala));
  const c = tela.getContext("2d");
  if (!c) throw new Error("Não foi possível preparar a foto.");
  // O JPEG não tem fundo transparente: sem isto, ele ficaria preto.
  c.fillStyle = "#fff";
  c.fillRect(0, 0, tela.width, tela.height);
  c.drawImage(foto, 0, 0, tela.width, tela.height);
  return tela.toDataURL("image/jpeg", qualidade).replace(/^[^,]*,/, "");
}

/** Uma foto é refeita: fica menor, do lado certo e sem o lugar onde foi tirada, que as câmeras guardam dentro do arquivo. */
async function preparar(arquivo: File): Promise<Escolhido> {
  if (/^image\/(jpeg|png|webp)$/.test(arquivo.type)) {
    const foto = await createImageBitmap(arquivo).catch(() => null);
    if (!foto) throw new Error(`Não foi possível abrir a foto ${arquivo.name}.`);
    try {
      const nome = `${arquivo.name.replace(/\.[^.]*$/, "") || "foto"}.jpg`;
      return { nome, tipo: "image/jpeg", dados: desenhar(foto, LADO, 0.88), miniatura: desenhar(foto, LADO_MINIATURA, 0.7) };
    } finally {
      foto.close();
    }
  }
  if (arquivo.size > MAIOR) throw new Error(`${arquivo.name} tem mais de 16 MB.`);
  if (arquivo.size === 0) throw new Error(`${arquivo.name} está vazio.`);
  return { nome: arquivo.name, tipo: arquivo.type, dados: await lerArquivo(arquivo), miniatura: null };
}

const mostrar = (e: Escolhido): Anexo => ({
  nome: e.nome,
  foto: e.tipo === "image/jpeg",
  tamanho: Math.floor(e.dados.length * 3 / 4),
  miniatura: e.miniatura && `data:image/jpeg;base64,${e.miniatura}`,
  recebido: null,
});

/** A foto pequena, ou um ícone com o nome e o tamanho. */
export function Arquivo({ anexo: a, titulo }: { anexo: Anexo; titulo?: string }) {
  return (
    <span className="arquivo">
      {a.miniatura ? <img src={a.miniatura} alt={a.foto ? "Foto" : ""} /> : <IconeArquivo />}
      <span className="arquivo-nome"><span className="cortar">{titulo ?? a.nome}</span><small className="fraco">{a.foto ? "Foto" : "Arquivo"}{a.tamanho > 0 && `, ${tamanho(a.tamanho)}`}</small></span>
    </span>
  );
}

/** Os outros motivos não mudam com outra tentativa: o formato é desconhecido, ou o arquivo já saiu do computador. */
const adiantaTentar = (motivo: string | null) => !motivo || motivo.startsWith("não deu para baixar");

const MARCA = /^\((?:Imagem|Documento)\)[^\S\n]*/;

/** A mensagem que foi ou veio com um arquivo. A foto aparece no lugar do nome dela. */
export function ComAnexo({ id, texto, anexo: a }: { id: number; texto: string; anexo: Anexo }) {
  const legenda = a.foto ? texto.replace(MARCA, "") : texto.split("\n").slice(1).join("\n");
  return (
    <>
      {a.recebido ? <Recebido id={id} anexo={a} recebido={a.recebido} /> : a.foto && a.miniatura ? <img className="foto" src={a.miniatura} alt={`Foto enviada: ${a.nome}`} /> : <Arquivo anexo={a} />}
      {legenda && <p>{legenda}</p>}
    </>
  );
}

function Recebido({ id, anexo: a, recebido: r }: { id: number; anexo: Anexo; recebido: NonNullable<Anexo["recebido"]> }) {
  const [foto, setFoto] = useState<string | null>(null);
  const [grande, setGrande] = useState(false);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const pronta = a.foto && r.estado === "pronto";
  useEffect(() => {
    if (!pronta) return;
    let aqui = true;
    // Sem a foto, fica a miniatura.
    pedir("arquivo.ver", { id }).then((f) => { if (aqui) setFoto(f); }, () => undefined);
    return () => { aqui = false; };
  }, [id, pronta]);
  const abrir = () => tentar(async () => {
    const dito = await pedir("arquivo.abrir", { id });
    if (dito) avisar({ texto: dito });
    else window.dispatchEvent(new Event("crm:mudou"));
  });
  if (pronta && foto) {
    return (
      <>
        <button type="button" className="ver-foto" aria-label="Ver a foto maior" onClick={() => setGrande(true)}><img className="foto" src={foto} alt="Foto recebida" /></button>
        {grande && createPortal(
          <Janela titulo="Foto recebida" larga aoFechar={() => setGrande(false)}>
            <div className="janela-corpo"><img className="foto inteira" src={foto} alt="Foto recebida, maior" /></div>
            <div className="janela-fim">
              <button type="button" className="botao" onClick={() => void abrir()}>Salvar em Downloads</button>
              <button type="button" className="botao principal" onClick={() => setGrande(false)}>Fechar</button>
            </div>
          </Janela>, document.body)}
      </>
    );
  }
  return (
    <div className="recebido">
      <Arquivo anexo={a} titulo={a.foto ? "Foto recebida" : undefined} />
      {r.estado === "baixando" ? <span className="fraco" role="status">Baixando…</span>
        : r.estado !== "pronto" && (r.estado !== "falhou" || adiantaTentar(r.motivo)) && <button type="button" className="botao pequeno" aria-label={`${r.estado === "falhou" ? "Tentar abrir" : "Abrir"} ${a.nome}`} onClick={() => void abrir()}>{r.estado === "falhou" ? "Tentar de novo" : "Abrir"}</button>}
      {r.estado === "falhou" && r.motivo && <small className="fraco">Este arquivo não abriu: {r.motivo}.</small>}
    </div>
  );
}

function EscolherArquivo({ varios, escolheu, children, ocupado }: { varios?: boolean; escolheu: (arquivos: File[]) => void; children: string; ocupado: boolean }) {
  const campo = useRef<HTMLInputElement>(null);
  return (
    <>
      <button type="button" className="link" disabled={ocupado} onClick={() => campo.current?.click()}>{ocupado ? "Preparando…" : children}</button>
      <input ref={campo} type="file" hidden multiple={varios} aria-label={children}
        onChange={(e) => {
          const arquivos = [...(e.target.files ?? [])];
          e.target.value = "";
          if (arquivos.length > 0) escolheu(arquivos);
        }}
      />
    </>
  );
}

let vez = 0;

const doMaterial = (m: Material): Junto[] => (m.arquivo ? [{ chave: `m${m.id}`, anexo: m.arquivo, titulo: m.titulo, arquivo: null, materialId: m.id }] : []);

/** O que vai junto da resposta a uma empresa. `sugerido`: o material que a IA escolheu, que a pessoa pode tirar. */
export function useAnexos(empresa: number, sugerido: number | null, escrever: (mudar: (texto: string) => string) => void) {
  const { dados: materiais, erro, recarregar } = useDados("material.listar", {});
  const campo = useRef<HTMLInputElement>(null);
  const [{ escolhidos, recusado }, mudar] = useRascunho(empresa);
  const setEscolhidos = (m: (l: Junto[]) => Junto[]) => mudar((r) => ({ escolhidos: m(r.escolhidos) }));
  const [lendo, setLendo] = useState(false);
  const [vendo, setVendo] = useState(false);
  const tentar = useTentar();

  const daIa = sugerido !== null && sugerido !== recusado ? materiais?.find((m) => m.id === sugerido) : undefined;
  const juntos = [...(daIa ? doMaterial(daIa) : []), ...escolhidos.filter((x) => x.chave !== `m${daIa?.id}`)];

  const por = async (arquivos: readonly File[]) => {
    setLendo(true);
    // Um por vez: várias fotos grandes de uma vez encheriam a memória.
    for (const arquivo of arquivos) {
      await tentar(async () => {
        const pronto = await preparar(arquivo);
        const chave = `a${++vez}`;
        setEscolhidos((l) => [...l, { chave, anexo: mostrar(pronto), arquivo: pronto, materialId: null }]);
      });
    }
    setLendo(false);
  };
  const tirar = (j: Junto) => {
    setEscolhidos((l) => l.filter((x) => x.chave !== j.chave));
    if (j.materialId !== null && j.materialId === sugerido) mudar({ recusado: sugerido });
  };
  const usar = (m: Material) => {
    setVendo(false);
    if (m.arquivo) setEscolhidos((l) => [...l.filter((x) => x.chave !== `m${m.id}`), ...doMaterial(m)]);
    if (m.texto) escrever((t) => (!t.trim() ? m.texto : t.includes(m.texto) ? t : `${t.trimEnd()}\n\n${m.texto}`));
  };
  /** Copiar do Word traz o texto e uma imagem dele: aí vale o texto. */
  const colar = (e: ClipboardEvent) => {
    const arquivos = [...e.clipboardData.files];
    if (arquivos.length === 0 || e.clipboardData.types.includes("text/plain")) return;
    e.preventDefault();
    void por(arquivos);
  };

  /** Um por vez, na ordem. O que já saiu some da lista, e uma falha para o resto. */
  const enviar = async (id: number, texto: string, saiuOTexto: () => void) => {
    let legenda = texto;
    if (juntos.length === 0 || texto.trim().length > LEGENDA) {
      await pedir("resposta.enviar", { id, texto, arquivo: null, materialId: null });
      saiuOTexto();
      legenda = "";
    }
    for (const j of juntos) {
      await pedir("resposta.enviar", { id, texto: legenda, arquivo: j.arquivo, materialId: j.materialId });
      if (legenda) saiuOTexto();
      legenda = "";
      tirar(j);
    }
  };

  /** A pessoa conferiu que a mensagem em dúvida saiu. É a primeira da lista, porque as que saíram antes já não estão nela. */
  const saiu = (enviada: string, texto: string, saiuOTexto: () => void) => {
    const t = texto.trim();
    if (t && enviada.endsWith(t)) saiuOTexto();
    const [primeiro] = juntos;
    if (primeiro && enviada !== t && /^\((Imagem|Documento)\)/.test(enviada)) tirar(primeiro);
  };

  const barra = (parado: boolean) => (
    <>
      {juntos.length > 0 && (
        <ul className="lisa juntos" aria-label="Vai junto">
          {juntos.map((j) => (
            <li key={j.chave}>
              <Arquivo anexo={j.anexo} titulo={j.titulo} />
              {j.materialId !== null && j.materialId === daIa?.id && <small className="fraco">Escolhido pela IA</small>}
              <button type="button" className="botao leve pequeno" disabled={parado} aria-label={`Tirar ${j.titulo ?? j.anexo.nome}`} onClick={() => tirar(j)}>Tirar</button>
            </li>
          ))}
        </ul>
      )}
      <input ref={campo} type="file" hidden multiple aria-label="Foto ou arquivo"
        onChange={(e) => {
          const arquivos = [...(e.target.files ?? [])];
          e.target.value = "";
          if (arquivos.length > 0) void por(arquivos);
        }}
      />
    </>
  );
  /** Sem o WhatsApp conectado, quem anexa é a pessoa: o app mostra o que falta e onde está. */
  const aMao = (
    <>
      {juntos.length > 0 && (
        <div className="anexar">
          <Atencao>{juntos.length === 1 ? "Este arquivo não vai sozinho. Anexe no WhatsApp, junto da mensagem." : "Estes arquivos não vão sozinhos. Anexe no WhatsApp, junto da mensagem."}</Atencao>
          <ul className="lisa juntos" aria-label="Para anexar">
            {juntos.map((j) => (
              <li key={j.chave}>
                <Arquivo anexo={j.anexo} titulo={j.titulo} />
                {j.materialId !== null && <button type="button" className="botao pequeno" aria-label={`Mostrar ${j.titulo ?? j.anexo.nome} na pasta`} onClick={() => void tentar(() => pedir("material.mostrar", { id: j.materialId! }))}>Mostrar na pasta</button>}
                <button type="button" className="botao leve pequeno" aria-label={`Tirar ${j.titulo ?? j.anexo.nome}`} onClick={() => tirar(j)}>Tirar</button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </>
  );
  const material: OpcaoDeMenu = { nome: "Material pronto", acao: () => setVendo(true) };
  const arquivo: OpcaoDeMenu = { nome: "Foto ou arquivo", acao: () => campo.current?.click() };
  const janela = vendo && (
    <Janela titulo="Materiais prontos" aoFechar={() => setVendo(false)}>
      <div className="janela-corpo">
        {erro && <Falha erro={erro} tentar={recarregar} />}
        {materiais?.length === 0 && <p>Nenhum ainda. Guarde em Meu negócio o que você sempre manda, como portfólio, fotos e links.</p>}
        {materiais && materiais.length > 0 && (
          <ul className="lisa materiais">
            {materiais.map((m) => <li key={m.id}><UmMaterial m={m} /><button type="button" className="botao" aria-label={`Usar ${m.titulo}`} onClick={() => usar(m)}>Usar</button></li>)}
          </ul>
        )}
      </div>
      <div className="janela-fim"><button type="button" className="botao" onClick={() => setVendo(false)}>Fechar</button></div>
    </Janela>
  );
  /** O que entra no histórico quando a pessoa enviou por fora, como o app escreve nos que ele envia. */
  const registro = (texto: string) => {
    if (juntos.length === 0) return texto;
    const nomes = juntos.map((j) => j.titulo ?? j.anexo.nome).join(", ");
    return `(${juntos.every((j) => j.anexo.foto) ? "Imagem" : "Documento"}) ${nomes}${texto.trim() ? `\n${texto}` : ""}`;
  };
  return { registro, tem: juntos.length > 0, lendo, por, colar, enviar, saiu, barra, aMao, material, arquivo, esvaziar: () => juntos.forEach(tirar), nomes: juntos.map((j) => j.titulo ?? j.anexo.nome), janela };
}

function UmMaterial({ m }: { m: Material }) {
  return (
    <div className="crescer">
      <div className="forte">{m.titulo}</div>
      {m.quando && <small className="fraco">{m.quando}</small>}
      {m.arquivo ? <Arquivo anexo={m.arquivo} /> : <p className="cortar">{m.texto}</p>}
    </div>
  );
}

/** Em Meu negócio. Cada material é guardado na hora, separado do resto da tela. */
export function Materiais() {
  const { dados, erro, recarregar } = useDados("material.listar", {});
  const [editando, setEditando] = useState<Material | "novo" | null>(null);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const apagar = async (m: Material) => {
    if (await tentar(() => pedir("material.apagar", { id: m.id }))) avisar({ texto: `${m.titulo} apagado.` });
    setEditando(null);
    await recarregar();
  };
  return (
    <section aria-label="Materiais prontos" className="na-largura">
      <header>
        <h2 className="crescer">Materiais prontos</h2>
        <button type="button" className="botao" aria-label="Adicionar material" onClick={() => setEditando("novo")}>Adicionar</button>
      </header>
      <p className="fraco">O que você sempre manda: portfólio, fotos, PDFs e links. Na conversa, é só escolher. A IA também pode sugerir um, e você confere antes de enviar.</p>
      {erro && <Falha erro={erro} tentar={recarregar} />}
      {dados && dados.length > 0 && (
        <ul className="lisa materiais">
          {dados.map((m) => <li key={m.id}><UmMaterial m={m} /><button type="button" className="botao" aria-label={`Editar ${m.titulo}`} onClick={() => setEditando(m)}>Editar</button></li>)}
        </ul>
      )}
      {editando && createPortal(
        <FormMaterial m={editando === "novo" ? null : editando} aoFechar={() => setEditando(null)} apagar={apagar} salvou={async () => {
          setEditando(null);
          avisar({ texto: "Material guardado." });
          await recarregar();
        }} />, document.body)}
    </section>
  );
}

function FormMaterial({ m, aoFechar, apagar, salvou }: { m: Material | null; aoFechar: () => void; apagar: (m: Material) => Promise<void>; salvou: () => Promise<void> }) {
  const id = useId();
  const [titulo, setTitulo] = useState(m?.titulo ?? "");
  const [quando, setQuando] = useState(m?.quando ?? "");
  const [texto, setTexto] = useState(m?.texto ?? "");
  const [novo, setNovo] = useState<Escolhido | null>(null);
  const [ocupado, setOcupado] = useState(false);
  const [certeza, setCerteza] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const anexo = novo ? mostrar(novo) : m?.arquivo;
  const fazer = async (acao: () => Promise<unknown>) => {
    setErro(null);
    setOcupado(true);
    try {
      await acao();
    } catch (e) {
      setErro(mensagemDe(e));
    }
    setOcupado(false);
  };
  const escolher = ([arquivo]: File[]) => fazer(async () => {
    const pronto = await preparar(arquivo!);
    setNovo(pronto);
    setTitulo((t) => t || pronto.nome.replace(/\.[^.]*$/, "").slice(0, 120));
  });
  const salvar = async () => {
    await pedir("material.salvar", { id: m?.id ?? null, material: { titulo, quando, texto, arquivo: novo } });
    await salvou();
  };
  return (
    <Formulario titulo={m ? "Editar material" : "Novo material"} botao="Guardar" aoFechar={aoFechar} enviar={salvar} falta={ocupado || !titulo.trim() || (!anexo && !texto.trim())}
      naPonta={m && <button type="button" className="botao leve na-ponta" disabled={ocupado} onClick={() => (certeza ? void apagar(m) : setCerteza(true))}>{certeza ? "Apagar mesmo" : "Apagar"}</button>}>
        <div className="campo-bloco">
          <span className="rotulo">Arquivo</span>
          {anexo && <Arquivo anexo={anexo} />}
          <div><EscolherArquivo ocupado={ocupado} escolheu={(a) => void escolher(a)}>{anexo ? "Trocar o arquivo" : "Escolher um arquivo"}</EscolherArquivo></div>
          <small>Foto, PDF ou outro arquivo de até 16 MB. Se for só um link, deixe sem arquivo.</small>
        </div>
        <Campo rotulo="Nome do material" valor={titulo} mudar={setTitulo} dica="Ex.: Portfólio" limite={120} />
        <Campo rotulo="Quando usar" valor={quando} mudar={setQuando} dica="Ex.: Quando pedirem exemplos de trabalhos" ajuda="Ajuda a IA a escolher. Ela lê o nome e isto, e não abre o arquivo." />
        <div className="campo-bloco">
          <label htmlFor={id}>{anexo ? "Texto que vai junto" : "Link ou texto"}</label>
          <textarea id={id} className="campo" rows={3} maxLength={1000} value={texto} placeholder={anexo ? "Opcional" : "Ex.: https://…"} onChange={(e) => setTexto(e.target.value)} />
        </div>
        {erro && <p className="ruim" role="alert">{erro}</p>}
    </Formulario>
  );
}
