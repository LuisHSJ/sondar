import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Desenho } from "./desenho";

/** Os quadros da animação só andam quando o teste manda. */
let quadros: Map<number, () => void>;
let hora = 0;
const andar = (ms: number) => {
  hora += ms;
  const agora = [...quadros.values()];
  quadros.clear();
  for (const f of agora) f();
};

beforeEach(() => {
  quadros = new Map();
  let n = 0;
  hora = 0;
  vi.stubGlobal("requestAnimationFrame", (f: () => void) => { quadros.set(++n, f); return n; });
  vi.stubGlobal("cancelAnimationFrame", (i: number) => quadros.delete(i));
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(performance, "now").mockImplementation(() => hora);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const novo = () => {
  const moveu = vi.fn();
  const d = new Desenho(document.createElement("canvas"), { x: 0.4, y: 0.4, z: 12 }, false, moveu, () => {});
  return { d, moveu };
};

test("pedir o lugar onde o mapa já está não o redesenha", () => {
  const { d, moveu } = novo();
  d.ir({ x: 0.4, y: 0.4, z: 12 });
  d.ir({ x: 0.4, y: 0.4, z: 12 }, false);
  expect(moveu).not.toHaveBeenCalled();
  expect(quadros.size).toBe(0);
  d.fechar();
});

test("pedir de novo o mesmo destino não recomeça o caminho", () => {
  const { d } = novo();
  const fim = { x: 0.5, y: 0.4, z: 12 };
  d.ir(fim);
  andar(130);
  const metade = d.vista.x;
  expect(metade).toBeGreaterThan(0.4);
  d.ir({ ...fim });
  expect(d.vista.x).toBe(metade);
  andar(130);
  expect(d.vista).toEqual(fim);
  d.fechar();
});

test("com áreas de busca na tela e o mapa parado, nada fica agendado", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const { d } = novo();
  d.areas = { pontos: [{ x: 0.4, y: 0.4 }], raio: 0.001 };
  d.pintar();
  andar(16);
  expect(quadros.size).toBe(0);
  expect(vi.getTimerCount()).toBe(0);
  d.fechar();
  vi.useRealTimers();
});
