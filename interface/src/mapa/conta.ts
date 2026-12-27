// As contas do mapa, sem desenhar nada. O mundo vai de 0 a 1 nos dois eixos, como nos pedaços que o app entrega.
import type { Posicao } from "../ponte";

export interface Ponto { x: number; y: number }
/** O meio da tela e o quanto ela está perto. Cada número inteiro de `z` dobra o tamanho. */
export interface Vista extends Ponto { z: number }

export const LADO = 512;
const LONGE = 7;
export const PERTO = 17.5;

export const paraMundo = ({ lat, lon }: Posicao): Ponto => ({
  x: (lon + 180) / 360,
  y: (1 - Math.asinh(Math.tan((lat * Math.PI) / 180)) / Math.PI) / 2,
});
/** Quantos pontos da tela tem o mundo inteiro. */
export const tamanho = (z: number) => LADO * 2 ** z;
export const nosLimites = (z: number) => Math.min(PERTO, Math.max(LONGE, z));
/** Tantos quilômetros, na medida do mundo, naquela altura do mapa. */
export const quilometros = (km: number, lat: number) => km / (40_075 * Math.cos((lat * Math.PI) / 180));

export interface Grupo<T> extends Ponto { itens: T[] }

/** Daqui para perto ninguém fica junto: quem está no mesmo endereço se abre em volta dele. */
const SEPARA = PERTO - 0.4;
/** A distância entre os que se abrem em volta. */
const VAO = 38;

/** Junta quem ficaria um por cima do outro. A primeira de cada grupo é a que veio antes na lista: a de maior nota. */
export function agrupar<T extends Ponto & { id: number }>(itens: readonly T[], z: number, aberta: number | null): Grupo<T>[] {
  const s = tamanho(z);
  const junta = z < 15 ? 40 : 26;
  // Bem de perto ela já aparece, aberta em volta do endereço com as outras.
  const sozinha = z < SEPARA ? aberta : null;
  const grupos: Grupo<T>[] = [];
  for (const i of itens) {
    const perto = i.id === sozinha ? undefined : grupos.find((g) => g.itens[0]!.id !== sozinha && Math.hypot(g.x - i.x, g.y - i.y) * s < junta);
    if (perto) perto.itens.push(i);
    else grupos.push({ x: i.x, y: i.y, itens: [i] });
  }
  return z < SEPARA ? grupos : grupos.flatMap((g) => {
    if (g.itens.length === 1) return [g];
    const raio = VAO / 2 / Math.sin(Math.PI / g.itens.length) / s;
    return g.itens.map((i, n) => {
      const giro = (2 * Math.PI * n) / g.itens.length - Math.PI / 2;
      return { x: g.x + raio * Math.cos(giro), y: g.y + raio * Math.sin(giro), itens: [i] };
    });
  });
}

function limites(pontos: readonly Ponto[], sobra: number) {
  const em = (valores: number[]) => {
    valores.sort((a, b) => a - b);
    const fora = Math.floor(valores.length * sobra);
    return [valores[fora]!, valores[valores.length - 1 - fora]!] as const;
  };
  return { x: em(pontos.map((p) => p.x)), y: em(pontos.map((p) => p.y)) };
}

/** A vista em que todos cabem. `folga`: o que a lista cobre à esquerda. `sobra`: a parte de cada ponta que pode ficar de fora. */
export function enquadrar(pontos: readonly Ponto[], largura: number, altura: number, folga: number, ate = 15.5, sobra = 0): Vista | null {
  if (pontos.length === 0) return null;
  const { x: [x1, x2], y: [y1, y2] } = limites(pontos, sobra);
  const cabe = Math.min(Math.max(80, largura - folga - 110) / Math.max(1e-9, x2 - x1), Math.max(80, altura - 150) / Math.max(1e-9, y2 - y1));
  const z = nosLimites(Math.min(ate, Math.log2(cabe / LADO)));
  return { x: (x1 + x2) / 2 - folga / 2 / tamanho(z), y: (y1 + y2) / 2, z };
}

/** O próximo na direção da seta. Quem está de lado conta como mais longe. */
export function vizinho<T extends Ponto>(todos: readonly T[], de: T, [dx, dy]: readonly [number, number]): T | null {
  let melhor: T | null = null;
  let menor = Infinity;
  for (const t of todos) {
    const x = t.x - de.x;
    const y = t.y - de.y;
    const frente = x * dx + y * dy;
    const longe = frente + 2 * (Math.abs(x * dy) + Math.abs(y * dx));
    if (t !== de && frente > 0 && longe < menor) {
      menor = longe;
      melhor = t;
    }
  }
  return melhor;
}
