import { readFileSync } from "node:fs";
import { beforeEach, expect, test } from "vitest";

// O leitor roda dentro da página do WhatsApp, mas mora no app. A posição dos balões só existe num navegador de verdade:
// aqui, só os outros sinais.
const ler = (nome: string) => readFileSync(`${process.cwd()}/../app/${nome}`, "utf8");
const leitor = ler("src/canais/leitor.js");
const pagina = ler("testes/whatsapp.html");
// oxlint-disable-next-line no-eval -- é assim que o WebView2 roda o arquivo
const rodar = () => JSON.parse((0, eval)(leitor) as string);
const um = (seletor: string) => document.querySelector(seletor)!;

beforeEach(() => {
  document.documentElement.innerHTML = new DOMParser().parseFromString(pagina, "text/html").documentElement.innerHTML;
  document.documentElement.lang = "pt-BR";
});

test("lê os dois lados, sem citação e sem avisos do sistema", () => {
  const r = rodar();
  expect(r).toMatchObject({ estado: "conversa", nome: "+55 62 99999-1234", idioma: "pt-BR", fechadas: 1 });
  expect(r.mensagens.map((m: { codigo: string; lado: string | null; tipo: string }) => [m.codigo, m.lado, m.tipo])).toEqual([
    ["A2", "enviada", "texto"],
    ["A3", "recebida", "texto"],
    ["A4", null, "audio"],
    ["A5", "enviada", "texto"],
  ]);
  expect(r.mensagens.map((m: { hora: string }) => m.hora)).toEqual(["14:30", "14:32", "14:33", "14:34"]);
  expect(r.mensagens[0].texto).toBe("Oi, tudo bem?\nVi o site de vocês.");
  expect(r.mensagens[1]).toMatchObject({ texto: "Oi! Quanto custa?", autor: "Ana: Clínica", dia: "23/12/2026" });
});

test("sem data na mensagem, vale o separador de dia ou a última data lida", () => {
  const dias = () => rodar().mensagens.map((m: { dia: string | null }) => m.dia);
  // O áudio não diz a data: fica com a da mensagem anterior, até haver um separador.
  expect(dias()).toEqual(["23/12/2026", "23/12/2026", "23/12/2026", "23/12/2026"]);
  document.querySelectorAll("[data-pre-plain-text]").forEach((e) => e.removeAttribute("data-pre-plain-text"));
  um('[data-id="A4"]').parentElement!.insertAdjacentHTML("beforebegin", "<div><span>Ontem</span></div>");
  expect(dias()).toEqual(["Hoje", "Hoje", "Ontem", "Ontem"]);
  document.querySelectorAll('[data-testid="conversation-panel-messages"] > span').forEach((e) => e.remove());
  expect(dias()).toEqual([null, null, "Ontem", "Ontem"]);
});

test("não muda nada na página", () => {
  const antes = document.documentElement.outerHTML;
  rodar();
  expect(document.documentElement.outerHTML).toBe(antes);
});

test("não lê grupos", () => {
  um("[contenteditable]").setAttribute("aria-label", "Digite uma mensagem para o grupo Família");
  expect(Object.keys(rodar())).not.toContain("mensagens");
  um("[contenteditable]").setAttribute("aria-label", "Digite uma mensagem");
  um('[data-id="A3"] [data-testid="msg-container"]').insertAdjacentHTML("afterbegin", '<span data-testid="author">Ana</span>');
  expect(rodar().estado).toBe("grupo");
});

test("sinais que se contradizem viram não sei", () => {
  um('[data-id="A3"] [data-testid="msg-meta"]').insertAdjacentHTML("beforeend", '<span data-icon="msg-check"></span>');
  expect(rodar().mensagens[1].lado).toBeNull();
});

test("sem sinal próprio, vale o nome que está sempre do mesmo lado", () => {
  const linha = um('[data-id="A5"]');
  linha.querySelector("[data-icon]")!.remove();
  expect(rodar().mensagens[3].lado).toBe("recebida");
});

test("diz em que tela está e avisa quando a página mudou", () => {
  document.querySelectorAll('[data-testid="msg-container"], [data-pre-plain-text]').forEach((e) => {
    e.removeAttribute("data-testid");
    e.removeAttribute("data-pre-plain-text");
    e.querySelectorAll("[data-pre-plain-text]").forEach((d) => d.removeAttribute("data-pre-plain-text"));
  });
  expect(rodar().estado).toBe("mudou");
  um("#main").remove();
  expect(rodar().estado).toBe("semConversa");
  um("#side").innerHTML = '<div data-ref="x"><canvas aria-label="Scan"></canvas></div>';
  expect(rodar().estado).toBe("semLogin");
  um("#side").remove();
  expect(rodar().estado).toBe("carregando");
});
