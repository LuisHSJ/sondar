import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test } from "vitest";
import contrato from "../../contrato/ponte.json";
import { App } from "./App";

type Pedido = { id: number; metodo: keyof typeof contrato; parametros: Record<string, unknown> };
let pedidos: Pedido[];
let falhar: Partial<Record<Pedido["metodo"], string>>;
let respostas: Partial<Record<Pedido["metodo"], unknown>>;

beforeEach(() => {
  // O jsdom não abre <dialog> de verdade.
  Object.assign(HTMLDialogElement.prototype, {
    showModal(this: HTMLDialogElement) { this.open = true; },
    close(this: HTMLDialogElement) { this.open = false; },
  });
  pedidos = [];
  falhar = {};
  respostas = {};
  let preferencias = contrato["app.estado"].resultado.preferencias;
  window.ipc = {
    postMessage(corpo) {
      const p = JSON.parse(corpo) as Pedido;
      pedidos.push(p);
      const erro = falhar[p.metodo];
      let resultado: unknown = p.metodo in respostas ? respostas[p.metodo] : contrato[p.metodo].resultado;
      if (p.metodo === "preferencias.salvar") resultado = preferencias = { ...preferencias, ...p.parametros };
      queueMicrotask(() => window.__receberDoApp!(erro ? { id: p.id, erro } : { id: p.id, resultado }));
    },
  };
});
afterEach(cleanup);

const enviados = (metodo: Pedido["metodo"]) => pedidos.filter((p) => p.metodo === metodo).map((p) => p.parametros);
const escrever = (rotulo: string, value: string) => fireEvent.change(screen.getByLabelText(rotulo), { target: { value } });
const aba = async (nome: RegExp) => fireEvent.click(await screen.findByRole("tab", { name: nome }));
async function ir(tela: string) {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: tela }));
}
const h = contrato["hoje.abrir"].resultado;
const sug = { ...contrato["resposta.gerar"].resultado, duvidas: [] };
const mudou = () => act(async () => { window.__receberDoApp!({ evento: "mudou" } as never); await new Promise((r) => setTimeout(r, 30)); });
const valor = (r: RegExp | string) => screen.getByLabelText<HTMLTextAreaElement>(r).value;
/** Segura a resposta de um método até soltar(). */
function segurar(metodo: string) {
  const original = window.ipc!.postMessage.bind(window.ipc);
  const presos: (() => void)[] = [];
  window.ipc!.postMessage = (corpo: string) => {
    if (JSON.parse(corpo).metodo === metodo) presos.push(() => original(corpo)); else original(corpo);
  };
  return () => act(async () => { presos.splice(0).forEach((f) => f()); await new Promise((r) => setTimeout(r, 50)); });
}

test("cliente escreve enquanto a IA pensa: a caixa continua esperando, e o texto da pessoa volta com Desfazer", async () => {
  render(<App />);
  const soltar = segurar("resposta.gerar");
  await screen.findByRole("button", { name: "Sugerir resposta" });
  escrever("Resposta para Barbearia do Zé", "Meu começo");
  fireEvent.click(screen.getByRole("button", { name: "Sugerir resposta" }));
  respostas["hoje.abrir"] = { ...h, respostas: [{ ...h.respostas[0]!, id: 77, texto: "E loja virtual?" }] };
  await mudou();
  expect(screen.getByLabelText<HTMLTextAreaElement>(/^Resposta para/).readOnly).toBe(true);
  await soltar();
  expect(screen.getByLabelText<HTMLTextAreaElement>(/^Resposta para/).readOnly).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
  expect(valor(/^Resposta para/)).toBe("Meu começo");
});

test("o texto da IA pede aprovação mesmo com o envio sem aprovação", async () => {
  const ap = { ...h.aparelho, conexao: "conectado", ligado: true, travado: null, ajustes: { ...h.aparelho.ajustes, aprovar: false } };
  const m = { ...h.fila.itens[1]!, aprovada: false, impedimento: null };
  respostas["aparelho.abrir"] = ap;
  respostas["hoje.abrir"] = { ...h, aparelho: ap, fila: { ...h.fila, itens: [{ ...m, origem: "ia" }] } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByRole("button", { name: /^Aprovar/ });
  await screen.findByText("Escrita pela IA: leia e aprove");
});

test("a captura nova não troca o que a pessoa já mexeu", async () => {
  render(<App />);
  await screen.findByRole("heading", { name: "Hoje" });
  const captar = (texto: string) => act(async () => { window.__receberDoApp!({ evento: "captura", texto } as never); await new Promise((r) => setTimeout(r, 20)); });
  await captar("primeiro");
  await captar("segundo");
  expect(valor("Texto")).toBe("segundo");
  escrever("Texto", "segundo, com ajuste");
  await captar("terceiro");
  expect(valor("Texto")).toBe("segundo, com ajuste");
});

test("Ctrl Enter no assistente não mexe na mensagem da fila", async () => {
  respostas["hoje.abrir"] = { ...h, fila: { ...h.fila, itens: [h.fila.itens[1]] } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByLabelText("Mensagem para Clínica Sorriso");
  fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
  const campo = await screen.findByLabelText("Mensagem para o assistente");
  fireEvent.change(campo, { target: { value: "Resuma o dia" } });
  fireEvent.keyDown(campo, { key: "Enter", ctrlKey: true });
  await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
  expect(enviados("assistente.dizer").length).toBe(1);
  expect(enviados("fila.abrir")).toEqual([]);
});

test("Ctrl Enter no assistente não aprova a mensagem da fila", async () => {
  const ap = { ...h.aparelho, conexao: "conectado", ligado: true };
  respostas["aparelho.abrir"] = ap;
  respostas["hoje.abrir"] = { ...h, aparelho: ap, fila: { ...h.fila, itens: [h.fila.itens[1]] } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByRole("button", { name: /^Aprovar/ });
  fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
  const campo = await screen.findByLabelText("Mensagem para o assistente");
  fireEvent.change(campo, { target: { value: "Resuma o dia" } });
  fireEvent.keyDown(campo, { key: "Enter", ctrlKey: true });
  await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
  expect(enviados("fila.aprovar")).toEqual([]);
});

test("a mensagem da fila não troca enquanto a pessoa digita", async () => {
  const m = h.fila.itens[1]!;
  respostas["hoje.abrir"] = { ...h, fila: { ...h.fila, itens: [m] } };
  render(<App />);
  await aba(/^Mensagens/);
  const c = await screen.findByLabelText("Mensagem para Clínica Sorriso");
  c.focus();
  escrever("Mensagem para Clínica Sorriso", "Meu texto");
  respostas["hoje.abrir"] = { ...h, fila: { ...h.fila, itens: [m, { ...m, id: 9, empresaId: 9, empresa: "Bar Sul", passo: 2, aberto: false }] } };
  await mudou();
  expect(screen.queryByLabelText("Mensagem para Clínica Sorriso")).toBeTruthy();
});

test("a conversa lida não troca quando o cliente escreve de novo", async () => {
  const r = h.respostas[0]!;
  const b = { ...r, id: 60, empresaId: 9, empresa: "Bar Sul", sugestao: sug };
  respostas["hoje.abrir"] = { ...h, respostas: [{ ...r, sugestao: sug }, b] };
  render(<App />);
  await screen.findByLabelText("Resposta para Barbearia do Zé");
  respostas["hoje.abrir"] = { ...h, respostas: [b, { ...r, id: 61, texto: "Oi?", sugestao: null }] };
  await mudou();
  expect(screen.queryByLabelText("Resposta para Barbearia do Zé")).toBeTruthy();
});

test("Esc em Novo material não joga fora o que foi escrito", async () => {
  await ir("Meu negócio");
  fireEvent.click(await screen.findByRole("button", { name: /Adicionar material|Novo material/ }));
  escrever("Quando usar", "Quando pedirem exemplos");
  fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
  expect(screen.queryByRole("dialog")).toBeTruthy();
});

test("quem mandou só o arquivo consegue registrar", async () => {
  respostas["hoje.abrir"] = { ...h, respostas: [{ ...h.respostas[0]!, sugestao: { ...sug, texto: "", material: contrato["material.listar"].resultado[0]!.id } }] };
  render(<App />);
  await screen.findByText(/Anexe no WhatsApp/);
  fireEvent.click(screen.getByRole("button", { name: "Enviei" }));
  const nome = contrato["material.listar"].resultado[0]!.titulo;
  await waitFor(() => expect(enviados("evento.registrar")).toMatchObject([{ texto: expect.stringContaining(nome) as string }]));
});

test("mudança não salva em tarefa sobrevive a trocar de tarefa", async () => {
  render(<App />);
  await aba(/^Tarefas/);
  const campo = () => within(screen.getByRole("region", { name: "Tarefa" })).getByRole<HTMLInputElement>("textbox", { name: /O que fazer/ });
  const item = (n: string) => fireEvent.click(screen.getAllByRole("button").find((b) => b.hasAttribute("data-item") && b.textContent!.includes(n))!);
  await screen.findByRole("region", { name: "Tarefa" });
  item("Mandar orçamento");
  fireEvent.change(campo(), { target: { value: "Mandar com desconto" } });
  expect(campo().value).toBe("Mandar com desconto");
  item("Ligar para a Ana");
  item("Mandar orçamento");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(campo().value).toBe("Mandar com desconto");
});

test("o que a pessoa acabou de registrar aparece na conversa aberta", async () => {
  render(<App />);
  await screen.findByLabelText("Resposta para Barbearia do Zé");
  await screen.findByRole("region", { name: "Resposta" });
  const antes = enviados("empresa.abrir").length;
  escrever("Resposta para Barbearia do Zé", "Sai a partir de R$ 1.500");
  const ficha = contrato["empresa.abrir"].resultado;
  respostas["empresa.abrir"] = { ...ficha, eventos: [{ ...ficha.eventos[0]!, id: 990, tipo: "mensagemEnviada", texto: "Balão novo na conversa", audio: null, anexo: null }, ...ficha.eventos] };
  fireEvent.click(screen.getByRole("button", { name: "Enviei" }));
  await screen.findByText("Balão novo na conversa");
  expect(enviados("empresa.abrir").length).toBeGreaterThan(antes);
});

test("tarefa nova não perde o cliente digitado e não escolhido", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Nova tarefa" }));
  fireEvent.change(within(screen.getByRole("dialog")).getByRole("textbox", { name: "O que fazer" }), { target: { value: "Ligar" } });
  escrever("De qual cliente? (opcional)", "Restaurante");
  fireEvent.click(screen.getByRole("button", { name: "Salvar" }));
  await screen.findByText(/Escolha o cliente na lista/);
  expect(enviados("tarefa.salvar")).toEqual([]);
});

test("resolvida uma mensagem, vem a de baixo, e não a do topo", async () => {
  const m = { ...h.fila.itens[1]!, aberto: false, aprovada: false, passo: 1 };
  const [a, b, c] = ["Alfa", "Beta", "Gama"].map((empresa, i) => ({ ...m, id: 70 + i, empresaId: 70 + i, empresa }));
  respostas["hoje.abrir"] = { ...h, fila: { ...h.fila, itens: [a, b, c] } };
  render(<App />);
  await aba(/^Mensagens/);
  fireEvent.click((await screen.findAllByRole("button")).find((x) => x.hasAttribute("data-item") && x.textContent!.includes("Beta"))!);
  await screen.findByLabelText("Mensagem para Beta");
  respostas["hoje.abrir"] = { ...h, fila: { ...h.fila, itens: [a, c] } };
  fireEvent.click(screen.getByRole("button", { name: "Deixar para depois" }));
  await screen.findByLabelText("Mensagem para Gama");
});
