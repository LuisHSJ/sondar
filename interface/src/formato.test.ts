import { expect, test } from "vitest";
import { centavos, cnpj, daquiA, dia, diaLocal, dinheiroParaCampo, telefone } from "./formato";

test("dinheiro digitado de vários jeitos", () => {
  for (const [texto, valor] of [
    ["1.500,50", 150050], ["R$ 1.500", 150000], ["1500", 150000], ["1500,5", 150050], ["1500.50", 150050],
    ["1.234.567,89", 123456789], ["0,29", 29], ["", null], ["mil", undefined], ["-5", undefined], ["1,5,0", undefined], ["1.50.0", undefined],
  ] as const) expect(centavos(texto), texto).toBe(valor);
  for (const c of [0, 29, 150000, 150050]) expect(centavos(dinheiroParaCampo(c))).toBe(c);
});

test("dias relativos viram o mês e o ano", () => {
  const agora = new Date(2026, 11, 31, 23, 50);
  expect(diaLocal(agora)).toBe("2026-12-31");
  expect(daquiA(1, agora)).toBe("2027-01-01");
  expect([dia("2026-12-31", agora), dia("2027-01-01", agora), dia("2026-12-30", agora)]).toEqual(["hoje", "amanhã", "ontem"]);
  expect(dia("2027-01-05", agora)).toContain("2027");
});

test("telefone e CNPJ", () => {
  expect(telefone("5562999991234")).toBe("(62) 99999-1234");
  expect(telefone("556232221234")).toBe("(62) 3222-1234");
  expect(telefone("351912345678")).toBe("+351912345678");
  expect(cnpj("12ABC34501DE35")).toBe("12.ABC.345/01DE-35");
});
