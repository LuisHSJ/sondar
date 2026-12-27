// Lê um pedaço do mapa no formato Mapbox Vector Tile, com as camadas do OpenMapTiles. Só o que o app desenha.

export type Traco = "agua" | "verde" | "rio" | "g1" | "g2" | "g3" | "g4";
export const TRACOS: readonly Traco[] = ["verde", "agua", "rio", "g4", "g3", "g2", "g1"];
/** O lado de um pedaço, nas medidas dele. */
export const MEDIDA = 4096;

export interface Caneta {
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  closePath(): void;
}
/** `ordem`: 1 é o mais importante. */
export interface Lugar { nome: string; x: number; y: number; tipo: "cidade" | "bairro"; ordem: number }
export interface Rua { nome: string; pontos: [number, number][]; comprimento: number }
export interface Pedaco<C> { tracos: Partial<Record<Traco, C>>; lugares: Lugar[]; ruas: Rua[] }

const VIAS: Record<string, Traco> = { motorway: "g1", trunk: "g1", primary: "g1", secondary: "g2", tertiary: "g3", minor: "g4" };
const COM_NOME = new Set(["trunk", "primary", "secondary", "tertiary"]);
const LUGARES: Record<string, Lugar["tipo"]> = { city: "cidade", town: "cidade", village: "cidade", suburb: "bairro", quarter: "bairro", neighbourhood: "bairro" };
const CAMADAS = new Set(["water", "waterway", "park", "landcover", "transportation", "transportation_name", "place"]);
const LETRAS = new TextDecoder();

class Leitor {
  i = 0;
  constructor(readonly b: Uint8Array) {}
  numero(): number {
    let r = 0;
    let vezes = 1;
    for (;;) {
      const c = this.b[this.i++];
      if (c === undefined) throw new Error("o pedaço do mapa acabou antes da hora");
      r += (c & 127) * vezes;
      if (c < 128) return r;
      vezes *= 128;
    }
  }
  parte(): Uint8Array {
    const n = this.numero();
    this.i += n;
    if (this.i > this.b.length) throw new Error("o pedaço do mapa acabou antes da hora");
    return this.b.subarray(this.i - n, this.i);
  }
  /** Passa por todos os campos. `ler` consome o valor quando devolve verdadeiro. */
  campos(ler: (campo: number, tipo: number) => boolean) {
    while (this.i < this.b.length) {
      const chave = this.numero();
      const tipo = chave & 7;
      if (ler(chave >>> 3, tipo)) continue;
      if (tipo === 0) this.numero();
      else if (tipo === 2) this.parte();
      else if (tipo === 5) this.i += 4;
      else if (tipo === 1) this.i += 8;
      else throw new Error("o pedaço do mapa veio em um formato desconhecido");
    }
  }
}

const zigue = (n: number) => (n % 2 === 0 ? n / 2 : -(n + 1) / 2);

function valor(b: Uint8Array): string | number | null {
  const l = new Leitor(b);
  let v: string | number | null = null;
  l.campos((campo, tipo) => {
    if (campo === 1 && tipo === 2) v = LETRAS.decode(l.parte());
    else if (tipo === 0) v = campo === 6 ? zigue(l.numero()) : l.numero();
    else return false;
    return true;
  });
  return v;
}

export function lerPedaco<C extends Caneta>(bytes: Uint8Array, nova: () => C): Pedaco<C> {
  const p: Pedaco<C> = { tracos: {}, lugares: [], ruas: [] };
  const tudo = new Leitor(bytes);
  tudo.campos((campo, tipo) => {
    if (campo !== 3 || tipo !== 2) return false;
    camada(tudo.parte(), p, nova);
    return true;
  });
  return p;
}

function camada<C extends Caneta>(b: Uint8Array, p: Pedaco<C>, nova: () => C) {
  let nome = "";
  let medida = MEDIDA;
  const chaves: string[] = [];
  const valores: Uint8Array[] = [];
  const itens: Uint8Array[] = [];
  const l = new Leitor(b);
  l.campos((campo, tipo) => {
    if (campo === 1) nome = LETRAS.decode(l.parte());
    else if (campo === 2) itens.push(l.parte());
    else if (campo === 3) chaves.push(LETRAS.decode(l.parte()));
    else if (campo === 4) valores.push(l.parte());
    else if (campo === 5 && tipo === 0) medida = l.numero();
    else return false;
    return true;
  });
  if (!CAMADAS.has(nome)) return;
  const k = MEDIDA / medida;
  const lidos = new Map<number, string | number | null>();
  const doIndice = (i: number) => {
    if (!lidos.has(i)) lidos.set(i, valores[i] ? valor(valores[i]) : null);
    return lidos.get(i)!;
  };

  for (const item of itens) {
    let forma = 0;
    let marcas = new Uint8Array();
    let desenho = new Uint8Array();
    const f = new Leitor(item);
    f.campos((campo, tipo) => {
      if (campo === 2 && tipo === 2) marcas = f.parte() as Uint8Array<ArrayBuffer>;
      else if (campo === 3 && tipo === 0) forma = f.numero();
      else if (campo === 4 && tipo === 2) desenho = f.parte() as Uint8Array<ArrayBuffer>;
      else return false;
      return true;
    });
    const dados: Record<string, string | number | null> = {};
    const m = new Leitor(marcas);
    while (m.i < marcas.length) {
      const chave = chaves[m.numero()];
      const qual = m.numero();
      if (chave === "class" || chave === "name" || chave === "rank") dados[chave] = doIndice(qual);
    }
    const classe = String(dados.class ?? "");
    const texto = typeof dados.name === "string" ? dados.name : "";

    const traco: Traco | undefined = nome === "water" ? "agua" : nome === "waterway" ? "rio" : nome === "park" || (nome === "landcover" && (classe === "grass" || classe === "wood")) ? "verde"
      : nome === "transportation" ? VIAS[classe] : undefined;
    if (traco) {
      const area = traco === "agua" || traco === "verde";
      if (forma !== (area ? 3 : 2)) continue;
      const c = (p.tracos[traco] ??= nova());
      andar(desenho, k, (x, y, comeca) => (comeca ? c.moveTo(x, y) : c.lineTo(x, y)), () => area && c.closePath());
    } else if (nome === "transportation_name" && forma === 2 && texto && COM_NOME.has(classe)) {
      let pontos: [number, number][] = [];
      const partes = [pontos];
      andar(desenho, k, (x, y, comeca) => {
        if (comeca && pontos.length > 0) partes.push(pontos = []);
        pontos.push([x, y]);
      });
      // Um nome por rua em cada pedaço: no trecho mais comprido.
      let melhor: Rua | null = null;
      for (const pontosDaParte of partes) {
        const comprimento = pontosDaParte.reduce((s, q, i, t) => (i === 0 ? 0 : s + Math.hypot(q[0] - t[i - 1]![0], q[1] - t[i - 1]![1])), 0);
        if (comprimento > (melhor?.comprimento ?? 0)) melhor = { nome: texto, pontos: pontosDaParte, comprimento };
      }
      const antes = p.ruas.findIndex((r) => r.nome === texto);
      if (!melhor) continue;
      if (antes < 0) p.ruas.push(melhor);
      else if (p.ruas[antes]!.comprimento < melhor.comprimento) p.ruas[antes] = melhor;
    } else if (nome === "place" && forma === 1 && texto && LUGARES[classe]) {
      andar(desenho, k, (x, y) => {
        // O de fora do pedaço também está no vizinho.
        if (x >= 0 && y >= 0 && x < MEDIDA && y < MEDIDA) p.lugares.push({ nome: texto, x, y, tipo: LUGARES[classe]!, ordem: typeof dados.rank === "number" ? dados.rank : 99 });
      });
    }
  }
}

function andar(desenho: Uint8Array, k: number, ponto: (x: number, y: number, comeca: boolean) => void, fechar?: () => void) {
  const l = new Leitor(desenho);
  let x = 0;
  let y = 0;
  while (l.i < desenho.length) {
    const ordem = l.numero();
    if ((ordem & 7) === 7) {
      fechar?.();
      continue;
    }
    for (let n = ordem >>> 3; n > 0; n--) {
      x += zigue(l.numero());
      y += zigue(l.numero());
      ponto(x * k, y * k, (ordem & 7) === 1);
    }
  }
}
