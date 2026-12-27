import { describe, expect, it } from "vitest";
import { agrupar, enquadrar, paraMundo, tamanho, vizinho, PERTO } from "./conta";
import { lerPedaco, type Caneta } from "./pedaco";

/** Escreve um pedaço do mapa, para o teste não depender de um arquivo de verdade. */
const numero = (n: number): number[] => (n < 128 ? [n] : [(n & 127) | 128, ...numero(n >>> 7)]);
const campo = (n: number, b: number[]) => [...numero(n * 8 + 2), ...numero(b.length), ...b];
const texto = (t: string) => [...new TextEncoder().encode(t)];
const zigue = (n: number) => numero(n < 0 ? -2 * n - 1 : 2 * n);
const ordem = (qual: number, vezes: number) => numero(vezes * 8 + qual);
function camada(nome: string, dados: Record<string, string | number>, forma: number, desenho: number[]) {
  const chaves = Object.keys(dados);
  const marcas = chaves.flatMap((_, i) => [...numero(i), ...numero(i)]);
  return campo(3, [
    ...campo(1, texto(nome)),
    ...campo(2, [...campo(2, marcas), ...numero(3 * 8), ...numero(forma), ...campo(4, desenho)]),
    ...chaves.flatMap((c) => campo(3, texto(c))),
    ...Object.values(dados).flatMap((v) => campo(4, typeof v === "string" ? campo(1, texto(v)) : [...numero(4 * 8), ...numero(v)])),
    ...numero(5 * 8), ...numero(4096),
  ]);
}
class Anota implements Caneta {
  fez: string[] = [];
  moveTo(x: number, y: number) { this.fez.push(`M${x},${y}`); }
  lineTo(x: number, y: number) { this.fez.push(`L${x},${y}`); }
  closePath() { this.fez.push("Z"); }
}
const ler = (...partes: number[][]) => lerPedaco(new Uint8Array(partes.flat()), () => new Anota());

describe("pedaço do mapa", () => {
  it("lê as ruas, a água, os nomes e os bairros", () => {
    const linha = [...ordem(1, 1), ...zigue(10), ...zigue(20), ...ordem(2, 2), ...zigue(300), ...zigue(0), ...zigue(-5), ...zigue(7)];
    const p = ler(
      camada("transportation", { class: "primary" }, 2, linha),
      camada("transportation", { class: "ferry" }, 2, linha),
      camada("water", { class: "lake" }, 3, [...linha, ...ordem(7, 1)]),
      camada("transportation_name", { class: "secondary", name: "Avenida Goiás" }, 2, linha),
      camada("place", { class: "suburb", name: "Setor Bueno", rank: 11 }, 1, [...ordem(1, 1), ...zigue(5), ...zigue(6)]),
      camada("building", { class: "x" }, 3, linha),
    );
    expect(p.tracos.g1?.fez).toEqual(["M10,20", "L310,20", "L305,27"]);
    expect(p.tracos.agua?.fez.at(-1)).toBe("Z");
    expect(Object.keys(p.tracos).sort()).toEqual(["agua", "g1"]);
    expect(p.ruas).toMatchObject([{ nome: "Avenida Goiás", pontos: [[10, 20], [310, 20], [305, 27]] }]);
    expect(p.lugares).toEqual([{ nome: "Setor Bueno", x: 5, y: 6, tipo: "bairro", ordem: 11 }]);
  });
  it("um arquivo cortado é recusado, e um vazio não tem nada", () => {
    const inteiro = camada("water", {}, 3, [...ordem(1, 1), ...zigue(1), ...zigue(1)]);
    expect(() => ler(inteiro.slice(0, -3))).toThrow("acabou");
    expect(ler([])).toEqual({ tracos: {}, lugares: [], ruas: [] });
  });
});

describe("contas do mapa", () => {
  const goiania = paraMundo({ lat: -16.6864, lon: -49.2643 });
  it("põe a cidade no pedaço certo", () => {
    expect([Math.floor(goiania.x * 2 ** 13), Math.floor(goiania.y * 2 ** 13)]).toEqual([2974, 4481]);
  });
  it("junta quem está perto, deixa a escolhida sozinha e separa quem tem o mesmo endereço", () => {
    const em = (id: number, dx: number, z: number) => ({ id, x: goiania.x + dx / tamanho(z), y: goiania.y });
    const tres = [em(1, 0, 13), em(2, 20, 13), em(3, 100, 13)];
    expect(agrupar(tres, 13, null).map((g) => g.itens.map((i) => i.id))).toEqual([[1, 2], [3]]);
    expect(agrupar(tres, 13, 2)).toHaveLength(3);
    const mesmo = agrupar([em(1, 0, 13), em(2, 0, 13), em(3, 0, 13)], PERTO, 2);
    expect(new Set(mesmo.map((g) => `${g.x} ${g.y}`)).size).toBe(3);
  });
  it("mostra todas no espaço que a lista deixa", () => {
    const pontos = [goiania, { x: goiania.x + 0.0004, y: goiania.y + 0.0002 }];
    const v = enquadrar(pontos, 1000, 600, 336)!;
    for (const p of pontos) {
      const x = (p.x - v.x) * tamanho(v.z) + 500;
      expect(x).toBeGreaterThan(336);
      expect(x).toBeLessThan(1000);
    }
    expect(enquadrar([], 1000, 600, 0)).toBeNull();
    expect(enquadrar([goiania], 1000, 600, 0)!.z).toBe(15.5);
  });
  it("a seta vai ao vizinho daquele lado", () => {
    const [a, b, c] = [{ x: 0, y: 0 }, { x: 1, y: 5 }, { x: 3, y: 0 }];
    expect(vizinho([a, b, c], a, [1, 0])).toBe(c);
    expect(vizinho([a, b, c], a, [-1, 0])).toBeNull();
  });
});
