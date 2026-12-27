import { useContext, useEffect, useRef, useState, type DragEvent } from "react";
import { Avisar, lerArquivo, useDados, useTentar } from "../dados";
import { IconeAviso } from "../Icones";
import { pedir, type AudioDaMensagem, type Evento } from "../ponte";
import { ComAnexo } from "./Arquivos";

const MARCA = "(Áudio)";
/** Todas as telas abertas buscam os dados de novo. */
const atualizar = () => window.dispatchEvent(new Event("crm:mudou"));
const megas = (bytes: number) => Math.round(bytes / 1_000_000);

/** O texto da mensagem e, se ela foi falada, o som e de onde veio o texto. */
export function Conteudo({ evento: e }: { evento: Pick<Evento, "id" | "texto" | "audio" | "anexo"> }) {
  if (e.anexo) return <ComAnexo id={e.id} texto={e.texto} anexo={e.anexo} />;
  if (!e.audio) return <p>{e.texto}</p>;
  const falado = e.texto.startsWith(MARCA) ? e.texto.slice(MARCA.length).trim() : e.texto;
  return (
    <>
      {falado && <p>{falado}</p>}
      <Som id={e.id} audio={e.audio} />
    </>
  );
}

function Som({ id, audio: a }: { id: number; audio: AudioDaMensagem }) {
  const [som, setSom] = useState<string | null>(null);
  const tentar = useTentar();
  const ouvir = () => tentar(async () => setSom(await pedir("audio.ouvir", { id })));
  return (
    <div className="audio">
      {som ? <audio controls autoPlay src={som} aria-label="Áudio da mensagem" />
        : a.temSom && <button type="button" className="botao pequeno" onClick={() => void ouvir()}>Ouvir</button>}
      <span className="fraco" role="status">
        {a.estado === "pronto" ? "Áudio que o app passou para texto. Pode ter erro."
          : a.estado === "baixando" ? "Áudio. Baixando do WhatsApp…"
          : a.estado === "transcrever" ? <Esperando />
          : `Áudio: ${a.motivo ?? "não deu para passar para texto"}.`}
      </span>
      {a.estado === "falhou" && a.repete && <button type="button" className="link" onClick={() => void tentar(() => pedir("audio.tentar", { id })).then(atualizar)}>Tentar de novo</button>}
    </div>
  );
}

function Esperando() {
  const { dados } = useDados("voz.situacao", {});
  if (!dados || dados.estado === "pronto") return "Áudio. Passando para texto…";
  return dados.estado === "baixando" ? "Áudio. Vira texto quando o download terminar." : "Áudio. Para ver em texto, baixe a transcrição em Configurações, Conversas.";
}

/** O áudio ainda vai virar texto: pedir uma resposta agora seria responder sem saber o que foi dito. */
export function useVaiVirarTexto(audio: AudioDaMensagem | null | undefined): boolean {
  const { dados } = useDados("voz.situacao", {});
  return dados?.estado === "pronto" && (audio?.estado === "baixando" || audio?.estado === "transcrever");
}

const eAudio = (a: File) => a.type.startsWith("audio/") || /\.(ogg|opus|oga|mp3|m4a|wav|aac)$/i.test(a.name);

/** Arrastar um áudio para a conversa, ou escolher o arquivo. `area` vai no elemento que recebe.
 * `outros`: o que fazer com um arquivo solto que não é áudio. Sem isto, só áudio serve. */
export function useJuntarAudio(empresaId: number, mudou: () => unknown, outros?: (arquivos: File[]) => void) {
  const [sobre, setSobre] = useState(false);
  const [lendo, setLendo] = useState(false);
  const campo = useRef<HTMLInputElement>(null);
  const tentar = useTentar();
  const avisar = useContext(Avisar);
  const juntar = async (arquivos: FileList | null) => {
    const [arquivo] = arquivos ?? [];
    if (!arquivo || lendo) return;
    setLendo(true);
    const certo = await tentar(async () => {
      if (arquivo.size > 16 * 1024 * 1024) throw new Error("O áudio tem mais de 16 MB.");
      await pedir("audio.juntar", { empresaId, dados: await lerArquivo(arquivo) });
    });
    if (certo) avisar({ texto: "Áudio do cliente na conversa." });
    await mudou();
    atualizar();
    setLendo(false);
  };
  const deArquivo = (e: DragEvent) => e.dataTransfer.types.includes("Files");
  const area = {
    "data-soltar": sobre || undefined,
    onDragOver: (e: DragEvent) => {
      if (!deArquivo(e)) return;
      e.preventDefault();
      setSobre(true);
    },
    onDragLeave: (e: DragEvent) => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setSobre(false); },
    onDrop: (e: DragEvent) => {
      if (!deArquivo(e)) return;
      e.preventDefault();
      setSobre(false);
      const soltos = [...e.dataTransfer.files];
      if (outros && soltos.length > 0 && !soltos.every(eAudio)) outros(soltos);
      else void juntar(e.dataTransfer.files);
    },
  };
  const escolher = () => campo.current?.click();
  const entrada = (
      <input ref={campo} type="file" hidden accept="audio/*,.ogg,.opus,.oga,.mp3,.m4a,.wav,.aac" aria-label="Arquivo de áudio do cliente"
        onChange={(e) => {
          const { files } = e.target;
          void juntar(files);
          e.target.value = "";
        }}
      />
  );
  const botao = <><button type="button" className="link" disabled={lendo} onClick={escolher}>{lendo ? "Lendo o áudio…" : "Juntar um áudio do cliente"}</button>{entrada}</>;
  return { area, botao, entrada, escolher, lendo };
}

/** Em Configurações: baixar o que passa os áudios para texto. */
export function AjustesVoz() {
  const { dados: v, recarregar } = useDados("voz.situacao", {});
  const tentar = useTentar();
  const fazer = (acao: () => Promise<unknown>) => void tentar(acao).then(recarregar);
  const baixando = v?.estado === "baixando";
  useEffect(() => {
    if (!baixando) return;
    const relogio = setInterval(() => void recarregar(), 1000);
    return () => clearInterval(relogio);
  }, [baixando, recarregar]);
  if (!v) return null;
  return (
    <div className="linha">
      <div className="crescer">
        <div className="linha-rotulo">Áudios em texto</div>
        <div className="linha-ajuda">
          {v.estado === "pronto" ? "Ligado. Os áudios das conversas viram texto neste computador e não são enviados a ninguém."
            : baixando ? <><progress max={v.bytes} value={v.baixados} aria-label="Download" /> {megas(v.baixados)} de {megas(v.bytes)} MB</>
            : `Os áudios das conversas viram texto neste computador, sem ir para a internet. Precisa baixar ${megas(v.bytes)} MB uma vez.`}
          {v.estado === "pronto" && !v.nosso && " Usa o arquivo que o Entrelinhas já baixou."}
          {v.erro && !baixando && <span className="com-icone ruim"><IconeAviso t={14} /><span>{v.erro}.</span></span>}
        </div>
      </div>
      {v.estado === "falta" && <button type="button" className="botao" onClick={() => fazer(() => pedir("voz.baixar", {}))}>Baixar</button>}
      {baixando && <button type="button" className="botao" onClick={() => fazer(() => pedir("voz.parar", {}))}>Cancelar</button>}
      {v.estado === "pronto" && v.nosso && <button type="button" className="botao" onClick={() => fazer(() => pedir("voz.remover", {}))}>Apagar do computador</button>}
    </div>
  );
}
