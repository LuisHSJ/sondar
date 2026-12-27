import { useContext, useEffect, useRef, useState } from "react";
import { Erro, Janela } from "../componentes";
import { Avisar, mensagemDe } from "../dados";
import { plural } from "../formato";
import { pedir, type Arquivo, type Campo, type Metodos, type ResultadoImportacao } from "../ponte";

const CAMPOS: readonly { id: Campo; nome: string }[] = [
  { id: "nome", nome: "Nome da empresa" },
  { id: "telefone", nome: "Telefone" },
  { id: "email", nome: "E-mail" },
  { id: "contato", nome: "Pessoa de contato" },
  { id: "cargo", nome: "Cargo da pessoa" },
  { id: "cidade", nome: "Cidade" },
  { id: "uf", nome: "Estado" },
  { id: "atividade", nome: "Atividade" },
  { id: "endereco", nome: "Endereço" },
  { id: "site", nome: "Site" },
  { id: "cnpj", nome: "CNPJ" },
  { id: "razaoSocial", nome: "Razão social" },
  { id: "nota", nome: "Observação (vai para o histórico)" },
];
const LIMITE = 20 * 1024 * 1024;

type Leitura = Metodos["importacao.ler"]["resultado"];

function lerArquivo(arquivo: File): Promise<Arquivo> {
  return new Promise((resolver, rejeitar) => {
    const leitor = new FileReader();
    leitor.onload = () => {
      const texto = leitor.result as string;
      resolver({ nome: arquivo.name, conteudo: texto.slice(texto.indexOf(",") + 1) });
    };
    leitor.onerror = () => rejeitar(new Error("Não foi possível ler o arquivo. Se ele estiver aberto no Excel, feche e tente de novo."));
    leitor.readAsDataURL(arquivo);
  });
}

export function Importar({ aoFechar, porEmCampanha, mudou }: { aoFechar: () => void; /** O passo seguinte, se a pessoa quiser. */ porEmCampanha?: () => void; mudou: () => unknown }) {
  const [arquivo, setArquivo] = useState<Arquivo | null>(null);
  const [leitura, setLeitura] = useState<Leitura | null>(null);
  const [mapa, setMapa] = useState<(Campo | null)[]>([]);
  const [porNoFunil, setPorNoFunil] = useState(false);
  const [previa, setPrevia] = useState<ResultadoImportacao | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [gravando, setGravando] = useState(false);
  const entrada = useRef<HTMLInputElement>(null);
  const avisar = useContext(Avisar);

  const escolher = async (escolhido: File | undefined) => {
    if (!escolhido) return;
    setErro(null);
    setLeitura(null);
    try {
      if (escolhido.size > LIMITE) throw new Error("O arquivo passa de 20 MB. Divida em partes menores.");
      const lido = await lerArquivo(escolhido);
      const l = await pedir("importacao.ler", { arquivo: lido });
      setArquivo(lido);
      setMapa(l.colunas.map((c) => c.campo));
      setLeitura(l);
    } catch (e) {
      setErro(mensagemDe(e));
    }
  };

  const temNome = mapa.includes("nome") || mapa.includes("razaoSocial");
  useEffect(() => {
    setPrevia(null);
    if (!leitura || !arquivo || !temNome) return;
    let valendo = true;
    setErro(null);
    pedir("importacao.executar", { arquivo, mapa, porNoFunil: false, confirmar: false }).then(
      (p) => valendo && setPrevia(p),
      (e: unknown) => valendo && setErro(mensagemDe(e)),
    );
    return () => {
      valendo = false;
    };
  }, [arquivo, leitura, mapa, temNome]);

  const gravar = async () => {
    setGravando(true);
    setErro(null);
    try {
      const r = await pedir("importacao.executar", { arquivo: arquivo!, mapa, porNoFunil, confirmar: true });
      const partes = [
        r.novas > 0 && plural(r.novas, "empresa nova", "empresas novas"),
        r.completadas > 0 && plural(r.completadas, "completada", "completadas"),
      ];
      avisar({ texto: `Importação pronta: ${partes.filter(Boolean).join(" e ")}.`, desfazer: porEmCampanha, nomeDesfazer: "Pôr em uma campanha" });
      void mudou();
      aoFechar();
    } catch (e) {
      setErro(mensagemDe(e));
      setGravando(false);
    }
  };

  const util = previa ? previa.novas + previa.completadas : 0;

  return (
    <Janela titulo="Importar planilha" aoFechar={() => !gravando && aoFechar()} larga>
      <div className="janela-corpo">
        <input
          ref={entrada}
          type="file"
          accept=".xlsx,.csv,.txt"
          hidden
          aria-label="Planilha"
          onChange={(e) => {
            void escolher(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
        {!leitura && (
          <>
            <p>Use um arquivo do Excel (.xlsx) ou CSV, com os títulos na primeira linha. Nada é gravado antes de você conferir.</p>
            <button type="button" className="botao principal" onClick={() => entrada.current!.click()}>Escolher arquivo</button>
          </>
        )}
        {leitura && arquivo && (
          <>
            <div className="linha">
              <span className="crescer"><b className="forte">{arquivo.nome}</b>, {plural(leitura.linhas, "linha", "linhas")}</span>
              <button type="button" className="botao" disabled={gravando} onClick={() => entrada.current!.click()}>Trocar arquivo</button>
            </div>
            <div>
              <table className="tabela">
                <thead><tr><th scope="col">Coluna</th><th scope="col">Exemplo</th><th scope="col" style={{ width: "44%" }}>Vai para</th></tr></thead>
                <tbody>
                  {leitura.colunas.map((c, i) => (
                    <tr key={i}>
                      <td className="cortar">{c.titulo || <span className="fraco">sem título</span>}</td>
                      <td className="fraco cortar">{c.exemplo}</td>
                      <td>
                        <select
                          className="campo"
                          aria-label={`Destino da coluna ${c.titulo || i + 1}`}
                          value={mapa[i] ?? ""}
                          disabled={gravando}
                          onChange={(e) => setMapa(mapa.map((m, j) => (j === i ? ((e.target.value || null) as Campo | null) : m)))}
                        >
                          <option value="">Não importar</option>
                          {CAMPOS.map((o) => <option key={o.id} value={o.id}>{o.nome}</option>)}
                        </select>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {!temNome && <p>Diga qual coluna tem o nome da empresa.</p>}
            {previa && (
              <div aria-live="polite" style={{ display: "grid", gap: 14 }}>
                <dl className="numeros">
                  <div><dt>Novas</dt><dd>{previa.novas.toLocaleString("pt-BR")}</dd></div>
                  <div><dt>Ganham dados</dt><dd>{previa.completadas}</dd></div>
                  <div><dt>Sem novidade</dt><dd>{previa.iguais}</dd></div>
                  <div><dt>Ficam de fora</dt><dd>{previa.ignoradas}</dd></div>
                </dl>
                {previa.avisos.length > 0 && (
                  <details>
                    <summary>{previa.avisos.length >= 100 ? "Primeiros 100 avisos" : plural(previa.avisos.length, "aviso", "avisos")}</summary>
                    <ul className="lisa fraco">
                      {previa.avisos.map((a, i) => <li key={i}>Linha {a.linha}: {a.texto}</li>)}
                    </ul>
                  </details>
                )}
                <label className="marcar">
                  <input type="checkbox" checked={porNoFunil} disabled={gravando} onChange={(e) => setPorNoFunil(e.target.checked)} />
                  Colocar as empresas novas no começo do funil
                </label>
              </div>
            )}
          </>
        )}
      </div>
      {erro && <Erro>{erro}</Erro>}
      <div className="janela-fim">
        <button type="button" className="botao leve" disabled={gravando} onClick={aoFechar}>Cancelar</button>
        {leitura && (
          <button type="button" className="botao principal" disabled={!previa || util === 0 || gravando} onClick={() => void gravar()}>
            {gravando ? "Importando…" : previa ? `Importar ${plural(util, "empresa", "empresas")}` : "Importar"}
          </button>
        )}
      </div>
    </Janela>
  );
}
