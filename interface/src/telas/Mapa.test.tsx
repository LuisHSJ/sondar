import { cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import contrato from "../../../contrato/ponte.json";
import type { Busca, EtapaBusca } from "../ponte";
import { Mapa } from "./Mapa";

beforeEach(() => {
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const nada = () => {};
const exemplo = contrato["achar.listar"].resultado.busca as Busca;
const lugar = (n: number) => ({ lat: exemplo.centro.lat + n * 0.036, lon: exemplo.centro.lon });

function tela(areas: number, maps: EtapaBusca["estado"], rodando = true) {
  const busca: Busca = { ...exemplo, rodando, areas: Array.from({ length: areas }, (_, n) => lugar(n)), andamento: { ...exemplo.andamento, maps: { ...exemplo.andamento.maps, estado: maps } } };
  return (
    <Mapa ligado ligar={nada} verLista={nada} busca={busca} rodando={rodando} pontos={[]} lista={[]} total={0} semPosicao={0}
      doCep={{ quantas: 0, ceps: null, mostrando: false, mostrar: nada, baixar: nada, parar: nada }} filtro="todas" filtrar={nada} filtrando={false} carregou
      aberta={null} escolher={nada} verDetalhes={nada} comDetalhes={false} abrir={nada} marcadas={new Set()} foraDaVista={0} marcar={nada} marcarVarias={nada}
      desmarcarTodas={nada} melhores={[]} novas={0} mostrarNovas={nada} adicionar={nada} />
  );
}

test("a onda só existe enquanto a busca consulta uma área do mapa", () => {
  const { container, rerender } = render(tela(0, "esperando"));
  const onda = () => container.querySelector(".onda");
  expect(onda()).toBeNull();
  rerender(tela(1, "rodando"));
  const primeira = onda();
  expect(primeira).not.toBeNull();
  // A mesma área, em outra resposta do app: a onda não recomeça.
  rerender(tela(1, "rodando"));
  expect(onda()).toBe(primeira);
  rerender(tela(2, "rodando"));
  expect(onda()).not.toBeNull();
  expect(onda()).not.toBe(primeira);
  // O Google Maps terminou, e a busca ainda olha os sites.
  rerender(tela(2, "pronta"));
  expect(onda()).toBeNull();
  rerender(tela(2, "rodando", false));
  expect(onda()).toBeNull();
});
