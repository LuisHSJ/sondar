import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import contrato from "../../contrato/ponte.json";
import { App } from "./App";
import { daquiA } from "./formato";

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
const clicar = (nome: string | RegExp) => fireEvent.click(screen.getByRole("button", { name: nome }));
/** O botão explica por que ainda não vale, e clicar nele não age. */
const naoVale = (nome: string) => {
  const b = screen.getByRole("button", { name: nome });
  expect([b.getAttribute("aria-disabled"), b.title !== ""]).toEqual(["true", true]);
  fireEvent.click(b);
};
const escrever = (rotulo: string, value: string) => fireEvent.change(screen.getByLabelText(rotulo), { target: { value } });
const aba = async (nome: RegExp) => fireEvent.click(await screen.findByRole("tab", { name: nome }));
const acao = async (menu: string, nome: string) => {
  fireEvent.click(await screen.findByRole("button", { name: menu }));
  fireEvent.click(await screen.findByRole("menuitem", { name: nome }));
};
async function ir(tela: string) {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: tela }));
}
async function irAjustes(pagina: string) {
  await ir("Configurações");
  fireEvent.click(await screen.findByRole("button", { name: pagina }));
}
async function abrirCliente() {
  await ir("Empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Pão Bom" }));
  await screen.findByRole("heading", { name: "Pão Bom" });
}

test("meu negócio só salva com o preço entendido, e o nome aparece no menu", async () => {
  await ir("Meu negócio");
  const campo = await screen.findByLabelText("Nome do negócio");
  fireEvent.change(campo, { target: { value: "  Padaria da Ana " } });
  escrever("Preço (R$)", "mil");
  clicar("Salvar");
  expect((await screen.findByRole("alert")).textContent).toContain("Site de uma página");
  expect(enviados("meuNegocio.salvar")).toEqual([]);
  escrever("Preço (R$)", "1.200,50");
  clicar("Salvar");
  await waitFor(() => expect(screen.getByRole("navigation").textContent).toContain("Padaria da Ana"));
  expect(enviados("meuNegocio.salvar")).toMatchObject([{ negocio: { pessoa: "Ana", produtos: [{ precoCentavos: 120050, citar: true }] } }]);
  expect(enviados("preferencias.salvar")).toEqual([{ nomeNegocio: "Padaria da Ana" }]);
});

test("o modo de teste avisa em todas as telas e pede confirmação para sair", async () => {
  await ir("Configurações");
  clicar("Ligar");
  escrever("WhatsApp que vai receber as mensagens", "11 95555-4444");
  respostas["app.estado"] = { ...contrato["app.estado"].resultado, teste: "5511955554444" };
  clicar("Ligar o teste");
  const faixa = await screen.findByRole("region", { name: "Modo de teste" });
  expect(faixa.textContent).toContain("(11) 95555-4444");
  expect(enviados("teste.entrar")).toEqual([{ numero: "11 95555-4444" }]);
  clicar("Empresas");
  expect(screen.getByRole("region", { name: "Modo de teste" })).toBeTruthy();
  clicar("Sair do teste");
  expect(enviados("teste.sair")).toEqual([]);
  respostas["app.estado"] = contrato["app.estado"].resultado;
  clicar("Apagar o teste e sair");
  await waitFor(() => expect(screen.queryByRole("region", { name: "Modo de teste" })).toBeNull());
  expect(enviados("teste.sair")).toEqual([{}]);
});

test("quem não tem campanha vê por onde começar", async () => {
  respostas["campanha.listar"] = [];
  respostas["empresas.listar"] = { ...contrato["empresas.listar"].resultado, itens: [], total: 0 };
  const h = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...h, respostas: [], robos: [], respondidas: [], atrasadas: [], hoje: [], proximas: [], depois: [], parados: [], numerosNovos: [], whatsapp: { ...h.whatsapp, chegaram: [], desconhecida: null }, fila: { ...h.fila, itens: [], prontas: 0, enviadas: 0 } };
  render(<App />);
  const comecar = within(await screen.findByRole("region", { name: "Para começar" }));
  fireEvent.click(comecar.getByRole("button", { name: "Abrir: Ache empresas" }));
  await screen.findByRole("heading", { name: "Achar empresas" });
});

test("resposta abre o WhatsApp, e pedido para parar oferece parar, com volta", async () => {
  const h = contrato["hoje.abrir"].resultado;
  const r = h.respostas[0]!;
  respostas["hoje.abrir"] = { ...h, respostas: [r, { ...r, id: 99, empresaId: 9, empresa: "Bar Sul", pediuParar: true }] };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Abrir no WhatsApp" }));
  expect(enviados("canal.abrir")).toEqual([{ id: r.canalId, como: "whatsapp" }]);
  clicar(/^Bar Sul/);
  fireEvent.click(await screen.findByRole("button", { name: "Parar mensagens" }));
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(enviados("empresa.bloquear")).toEqual([{ id: 9, bloquear: true }, { id: 9, bloquear: false }]));
});

test("cópias que falham há dias aparecem em Hoje, com o caminho para resolver", async () => {
  const h = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...h, avisoCopia: "A última cópia de segurança é de 20/12/2026. As novas não estão sendo feitas: disco cheio." };
  render(<App />);
  await screen.findByText(/^A última cópia de segurança é de 20/);
  clicar("Ver cópias");
  await screen.findByRole("button", { name: "Fazer cópia" });
});

test("cópia que falha mostra o motivo e libera o botão", async () => {
  falhar["copia.criar"] = "Disco cheio.";
  await irAjustes("Seus dados");
  clicar("Fazer cópia");
  expect((await screen.findByRole("alert")).textContent).toContain("Disco cheio.");
  expect((screen.getByRole("button", { name: "Fazer cópia" }) as HTMLButtonElement).disabled).toBe(false);
});

test("restaurar pede confirmação antes de trocar os dados", async () => {
  await irAjustes("Seus dados");
  clicar("Restaurar");
  const janela = await screen.findByRole("dialog");
  fireEvent.click((await within(janela).findAllByRole("button", { name: "Restaurar" }))[0]!);
  expect(enviados("copia.restaurar")).toEqual([]);
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Restaurar" }));
  await waitFor(() => expect(enviados("copia.restaurar")).toEqual([{ arquivo: "crm-2026-12-23-160000000-manual.db" }]));
});

test("se os dados não carregam, dá para tentar de novo", async () => {
  falhar["app.estado"] = "banco ocupado";
  render(<App />);
  expect((await screen.findByRole("alert")).textContent).toContain("banco ocupado");
  falhar = {};
  clicar("Tentar de novo");
  await screen.findByRole("heading", { name: "Hoje" });
});

test("concluir uma tarefa oferece desfazer", async () => {
  render(<App />);
  await aba(/^Tarefas/);
  fireEvent.click((await screen.findAllByRole("checkbox", { name: "Concluir: Ligar para a Ana" }))[0]!);
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  expect(enviados("tarefa.concluir")).toEqual([{ id: 2, feita: true }, { id: 2, feita: false }]);
});

const semPasso = { ...contrato["empresa.abrir"].resultado, tarefas: [], campanhas: [] };
async function concluirUltima() {
  respostas["empresa.abrir"] = semPasso;
  render(<App />);
  await aba(/^Tarefas/);
  const caixas = await screen.findAllByRole("checkbox", { name: "Concluir: Ligar para a Ana" });
  const h = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...h, atrasadas: [], hoje: [] };
  fireEvent.click(caixas[0]!);
  return within(await screen.findByRole("region", { name: "Tarefa concluída" }));
}

test("concluir a última tarefa de um negócio aberto pergunta o próximo passo", async () => {
  const painel = await concluirUltima();
  expect(enviados("tarefa.salvar")).toEqual([]);
  expect((painel.getByLabelText("O que fazer") as HTMLInputElement).value).toBe("Retomar o contato");
  fireEvent.change(painel.getByLabelText("O que fazer"), { target: { value: "Mandar proposta" } });
  fireEvent.click(painel.getByRole("button", { name: /^3 dias/ }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Tarefa concluída" })).toBeNull());
  expect(enviados("tarefa.salvar")).toMatchObject([{ id: null, titulo: "Mandar proposta", dia: daquiA(3), hora: null }]);
});

test("nada por agora não marca tarefa, e desfazer traz a concluída de volta", async () => {
  const painel = await concluirUltima();
  respostas["hoje.abrir"] = contrato["hoje.abrir"].resultado;
  fireEvent.click(painel.getByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Tarefa concluída" })).toBeNull());
  expect(enviados("tarefa.concluir")).toEqual([{ id: 2, feita: true }, { id: 2, feita: false }]);
  cleanup();
  fireEvent.click((await concluirUltima()).getByRole("button", { name: "Nada por agora" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Tarefa concluída" })).toBeNull());
  expect(enviados("tarefa.salvar")).toEqual([]);
});

test("a ficha sem tarefa deixa marcar o próximo passo com dia e hora", async () => {
  respostas["empresa.abrir"] = semPasso;
  await abrirCliente();
  const passo = within(screen.getByRole("region", { name: "Próximo passo" }));
  fireEvent.click(passo.getByRole("button", { name: /^Outro dia/ }));
  escrever("Dia", "2027-01-15");
  escrever("Hora (opcional)", "14:30");
  fireEvent.click(passo.getByRole("button", { name: "Marcar" }));
  await waitFor(() => expect(enviados("tarefa.salvar")).toEqual([{ id: null, empresaId: 1, titulo: "Retomar o contato", dia: "2027-01-15", hora: "14:30" }]));
});

test("o funil mostra só quem está sem próximo passo", async () => {
  await ir("Funil");
  fireEvent.click(await screen.findByRole("button", { name: "1 sem próximo passo" }));
  expect(screen.queryByRole("button", { name: "Pão Bom" })).toBeNull();
  screen.getByRole("button", { name: "Oficina Central" });
  clicar("1 sem próximo passo");
  screen.getByRole("button", { name: "Pão Bom" });
});

test("a regra ligada diz quantas tarefas criou, e desfazer devolve tudo como estava", async () => {
  const painel = contrato["regras.abrir"].resultado;
  respostas["regras.abrir"] = { ...painel, agora: { ...painel.agora, parado: ["Oficina Central", "Pão Bom"] } };
  respostas["regras.salvar"] = { ...painel, criadas: [8, 9] };
  await ir("Funil");
  fireEvent.click(await screen.findByRole("button", { name: "Regras" }));
  const regras = within(await screen.findByRole("complementary", { name: "Regras" }));
  await regras.findByText("Se ligar, cria tarefa agora para 2 negócios: Oficina Central e Pão Bom.");
  expect(regras.getAllByRole("switch").map((c) => (c as HTMLInputElement).checked)).toEqual([false, false, false]);
  fireEvent.click(regras.getByLabelText("Ligar: Negócio parado"));
  await screen.findByText("2 tarefas criadas pela regra.");
  const ligada = { ...painel.regras, parado: { ...painel.regras.parado, ligada: true } };
  clicar("Desfazer");
  await waitFor(() => expect(enviados("regras.salvar")).toEqual([{ regras: ligada, desfazer: [] }, { regras: painel.regras, desfazer: [8, 9] }]));
  fireEvent.keyDown(regras.getByRole("heading"), { key: "Escape" });
  expect(screen.queryByRole("complementary", { name: "Regras" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Regras" }));
});

test("o funil diz quantas regras estão ligadas e qual tarefa veio de uma", async () => {
  const painel = contrato["regras.abrir"].resultado;
  const funil = contrato["funil.abrir"].resultado;
  respostas["regras.abrir"] = { ...painel, temProposta: false, regras: { ...painel.regras, parado: { ligada: true, dias: 20, tarefa: "Visitar" } } };
  respostas["funil.abrir"] = { ...funil, negocios: [{ ...funil.negocios[0], proximaTarefa: daquiA(0), tarefaDaRegra: "Visitar" }] };
  await ir("Funil");
  fireEvent.click(await screen.findByRole("button", { name: "Regras: 1 ligada" }));
  screen.getByText("Criada por uma regra");
  expect((screen.getByLabelText("Negócio parado: prazo") as HTMLSelectElement).value).toBe("20");
  screen.getByText("O seu funil não tem uma etapa com o nome Proposta.");
  fireEvent.change(screen.getByLabelText("Negócio parado: prazo"), { target: { value: "3" } });
  await waitFor(() => expect(enviados("regras.salvar")).toMatchObject([{ regras: { parado: { ligada: true, dias: 3, tarefa: "Visitar" } } }]));
});

test("a meta do mês só aparece para quem define, e apagar o valor tira a linha", async () => {
  await ir("Resultados");
  fireEvent.click(await screen.findByRole("button", { name: "Definir meta do mês" }));
  const campo = () => screen.getByLabelText<HTMLInputElement>("Meta do mês, em reais");
  const sair = (value: string) => { fireEvent.change(campo(), { target: { value } }); fireEvent.blur(campo()); };
  sair("10.000");
  await screen.findByText(/^Faltam/);
  expect([campo().value, screen.getByRole("region", { name: "Meta do mês" }).textContent]).toEqual(["10.000", expect.stringMatching(/7\.300 vendidos em dezembro\. Faltam R\$\s2\.700\./)]);
  sair("muito");
  await screen.findByText("Escreva a meta em reais, como 10.000.");
  await waitFor(() => expect(campo().value).toBe("10.000"));
  sair("5000");
  await screen.findByText("Meta batida.");
  sair("");
  await screen.findByRole("button", { name: "Definir meta do mês" });
  expect(enviados("preferencias.salvar")).toEqual([{ metaMes: 1_000_000 }, { metaMes: 500_000 }, { metaMes: 0 }]);
});

test("a lista da campanha diz em quanto tempo a mensagem sai, e tirar tem volta", async () => {
  const uma = contrato["campanha.empresas"].resultado[0]!;
  respostas["campanha.empresas"] = [
    { ...uma, dia: daquiA(3) }, { ...uma, id: 2, empresaId: 9, empresa: "Atrasada", dia: daquiA(-2) }, { ...uma, id: 3, empresaId: 10, empresa: "Já saiu", estado: "pulado" },
  ];
  await ir("Campanhas");
  await screen.findByText("em 3 dias");
  screen.getByText("hoje");
  clicar("Tirar Clínica Sorriso da campanha");
  await screen.findByText("Clínica Sorriso saiu da campanha.");
  clicar("Desfazer");
  await waitFor(() => expect(enviados("fila.desfazer")).toEqual([{ id: 1 }]));
  clicar("Pôr Já saiu de volta na campanha");
  await waitFor(() => expect(enviados("fila.desfazer")).toEqual([{ id: 1 }, { id: 3 }]));
  expect(enviados("fila.pular")).toEqual([{ id: 1 }]);
});

test("resultados trocam de período e põem no fim quem tem poucas abordagens", async () => {
  const r = contrato["resultados.abrir"].resultado;
  respostas["resultados.abrir"] = { ...r, ramos: [{ nome: "Poucas", abordadas: 3, responderam: 3 }, ...r.ramos] };
  await ir("Resultados");
  const quem = within(await screen.findByRole("region", { name: "Quem mais responde" }));
  expect(quem.getAllByRole("listitem").map((l) => l.textContent)).toMatchObject([/^Clínica odontológica17 de 52/, /^Padaria/, /^PoucasPoucas ainda/, /^Barbearia/, /^Oficina/].map((x) => expect.stringMatching(x)));
  fireEvent.click(quem.getByLabelText("Cidade"));
  quem.getByText("Goiânia");
  respostas["resultados.abrir"] = { ...r, anterior: null };
  fireEvent.click(screen.getByLabelText("Tudo"));
  await waitFor(() => expect(screen.queryByText("antes 98")).toBeNull());
  expect(enviados("resultados.abrir")).toEqual([{ dias: 30 }, { dias: null }]);
});

test("quando mais da metade responde, a conta sai em dez", async () => {
  const r = contrato["resultados.abrir"].resultado;
  respostas["resultados.abrir"] = { ...r, caminho: { ...r.caminho, abordadas: 5, responderam: 4, reuniao: 1, compraram: 0 } };
  await ir("Resultados");
  expect(await screen.findByText("8 em cada 10")).toBeTruthy();
  expect(screen.getByText("1 em cada 5")).toBeTruthy();
});

test("sem nenhuma mensagem enviada, Resultados explica o que vai aparecer", async () => {
  respostas["resultados.abrir"] = { ...contrato["resultados.abrir"].resultado, primeira: null, perdidos: 0 };
  await ir("Resultados");
  fireEvent.click(await screen.findByRole("button", { name: "Ver mensagens de hoje" }));
  await screen.findByRole("heading", { name: "Hoje" });
});

test("cadastro com erro mantém o que foi digitado, e o acerto abre a ficha", async () => {
  await ir("Empresas");
  clicar("Nova empresa");
  escrever("Nome", "Floricultura");
  escrever("Telefone", "123");
  falhar["empresa.salvar"] = "O telefone 123 não é válido.";
  clicar("Salvar");
  expect((await screen.findByRole("alert")).textContent).toContain("123");
  expect((screen.getByLabelText("Nome") as HTMLInputElement).value).toBe("Floricultura");
  falhar = {};
  clicar("Salvar");
  await waitFor(() => expect(enviados("empresa.abrir").at(-1)).toEqual({ id: 3 }));
  expect(enviados("empresa.salvar")[1]).toMatchObject({ id: null, contato: { telefone: "123" } });
});

test("voltar da ficha mantém a busca", async () => {
  await ir("Empresas");
  fireEvent.change(screen.getByRole("searchbox"), { target: { value: "pao" } });
  await waitFor(() => expect(enviados("empresas.listar").at(-1)).toMatchObject({ busca: "pao" }));
  fireEvent.click(await screen.findByRole("button", { name: "Pão Bom" }));
  await screen.findByRole("heading", { name: "Pão Bom" });
  // A ficha fica ao lado, e a lista continua à vista.
  expect(screen.getByRole("button", { name: "Pão Bom" }).closest("tr")!.className).toBe("aqui");
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(screen.queryByRole("heading", { name: "Pão Bom" })).toBeNull();
  expect((screen.getByRole("searchbox") as HTMLInputElement).value).toBe("pao");
});

test("registro no histórico só limpa o texto quando grava", async () => {
  await abrirCliente();
  escrever("Tipo de registro", "ligacao");
  escrever("O que aconteceu", "não atendeu");
  falhar["evento.registrar"] = "Falhou.";
  clicar("Registrar");
  await screen.findByRole("alert");
  const texto = screen.getByLabelText("O que aconteceu") as HTMLTextAreaElement;
  expect(texto.value).toBe("não atendeu");
  falhar = {};
  await waitFor(() => expect((screen.getByRole("button", { name: "Registrar" }) as HTMLButtonElement).disabled).toBe(false));
  fireEvent.keyDown(texto, { key: "Enter", ctrlKey: true });
  await waitFor(() => expect(texto.value).toBe(""));
  expect(enviados("evento.registrar")[1]).toEqual({ empresaId: 1, tipo: "ligacao", texto: "não atendeu" });
});

test("com muitos registros, o histórico separa por tipo, e o registro novo volta a mostrar tudo", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  const um = ficha.eventos[0]!;
  const e = (id: number, tipo: string) => ({ ...um, id, tipo, texto: `${tipo} ${id}`, automatica: false, audio: null, anexo: null });
  const muitos = [...Array.from({ length: 8 }, (_, i) => e(100 + i, i % 2 ? "mensagemRecebida" : "mensagemEnviada")), e(200, "nota"), e(201, "nota"), e(202, "etapa")];
  respostas["empresa.abrir"] = { ...ficha, eventos: muitos.slice(1) };
  await ir("Empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Pão Bom" }));
  const historico = within(await screen.findByRole("region", { name: "Histórico" }));
  expect(historico.queryByRole("button", { name: /^Tudo/ })).toBeNull();

  respostas["empresa.abrir"] = { ...ficha, eventos: muitos };
  escrever("O que aconteceu", "Primeiro");
  fireEvent.click(historico.getByRole("button", { name: /^Registrar/ }));
  fireEvent.click(await historico.findByRole("button", { name: "Notas 2" }));
  expect(historico.getAllByRole("listitem").length).toBe(2);
  expect(historico.queryByRole("button", { name: /^Ligações/ })).toBeNull();

  escrever("O que aconteceu", "Outro");
  fireEvent.click(historico.getByRole("button", { name: /^Registrar/ }));
  await waitFor(() => expect(historico.getAllByRole("listitem").length).toBe(11));
  expect(historico.getByRole("button", { name: "Tudo 11" }).getAttribute("aria-pressed")).toBe("true");
});

test("a IA resume a conversa quando a pessoa pede, e o resumo diz quando ficou velho", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  const e = contrato["app.estado"].resultado;
  const recebida = { ...ficha.eventos[0]!, id: 90, tipo: "mensagemRecebida", texto: "Me manda um exemplo", automatica: false };
  respostas["app.estado"] = { ...e, preferencias: { ...e.preferencias, responderComIa: true } };
  respostas["empresa.abrir"] = { ...ficha, bloqueadaEm: null, ondeParou: null, eventos: [recebida] };
  await abrirCliente();
  expect(enviados("empresa.ondeParou")).toEqual([]);
  const feito = contrato["empresa.ondeParou"].resultado;
  respostas["empresa.abrir"] = { ...ficha, bloqueadaEm: null, ondeParou: feito, eventos: [recebida] };
  clicar("Resumir conversa");
  await screen.findByText(feito.texto);
  expect(enviados("empresa.ondeParou")).toEqual([{ id: 1 }]);
  expect(screen.queryByRole("button", { name: "Resumir conversa" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Atualizar" })).toBeNull();

  respostas["empresa.abrir"] = { ...ficha, bloqueadaEm: null, ondeParou: { ...feito, atual: false }, eventos: [recebida] };
  fireEvent(window, new Event("crm:mudou"));
  fireEvent.click(await screen.findByRole("button", { name: "Atualizar" }));
  await waitFor(() => expect(enviados("empresa.ondeParou").length).toBe(2));
});

test("sem a permissão ou sem resposta da empresa, não há o que resumir", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  respostas["empresa.abrir"] = { ...ficha, bloqueadaEm: null, ondeParou: null, eventos: ficha.eventos.filter((x) => x.tipo !== "mensagemRecebida") };
  await abrirCliente();
  expect(screen.queryByRole("button", { name: "Resumir conversa" })).toBeNull();
});

test("o histórico corrige a resposta automática e apaga pelo menu", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  respostas["empresa.abrir"] = { ...ficha, eventos: [
    { id: 9, tipo: "mensagemRecebida", texto: "Já te respondo.", em: "2026-12-23T12:00:00Z", automatica: false },
    ...ficha.eventos,
  ] };
  await abrirCliente();
  const historico = within(screen.getByRole("region", { name: "Histórico" }));
  historico.getByText("Pão Bom respondeu");
  historico.getByText("De Novo para Contato feito");
  await acao(historico.getByRole("button", { name: /^Opções do registro: Pão Bom respondeu/ }).getAttribute("aria-label")!, "Era automática");
  await waitFor(() => expect(enviados("evento.marcarAutomatica")).toEqual([{ id: 9, automatica: true }]));
  await acao(historico.getByRole("button", { name: /^Opções do registro: Nota/ }).getAttribute("aria-label")!, "Apagar registro");
  expect(enviados("evento.apagar")).toEqual([]);
  clicar("Apagar");
  await waitFor(() => expect(enviados("evento.apagar")).toEqual([{ id: 3 }]));
});

test("o cartão do funil mostra o valor separado do título", async () => {
  await ir("Funil");
  const cartao = within((await screen.findByRole("button", { name: "Pão Bom" })).closest("li")!);
  cartao.getByText("Site novo");
  cartao.getByText(/^R\$\s1\.500$/);
});

test("perder um negócio pede o motivo antes", async () => {
  await ir("Funil");
  await acao("Mover Pão Bom", "Perdi");
  expect(enviados("negocio.fechar")).toEqual([]);
  clicar("Preço");
  clicar("Marcar como perdido");
  await waitFor(() => expect(enviados("negocio.fechar")).toEqual([{ id: 1, ganho: false, motivo: "Preço", valorCentavos: null, falarEmMeses: null }]));
});

test("perder um negócio deixa marcar quando falar de novo, com volta", async () => {
  await ir("Funil");
  await acao("Mover Pão Bom", "Perdi");
  clicar("Sem interesse agora");
  fireEvent.click(screen.getByLabelText("3 meses"));
  clicar("Marcar como perdido");
  await waitFor(() => expect(enviados("negocio.fechar")).toEqual([{ id: 1, ganho: false, motivo: "Sem interesse agora", valorCentavos: null, falarEmMeses: 3 }]));
  fireEvent.click(await screen.findByRole("button", { name: "Reabrir" }));
  await waitFor(() => expect(enviados("negocio.reabrir")).toEqual([{ id: 1 }]));
});

test("ganhar um negócio pergunta o valor e deixa marcar quando falar de novo", async () => {
  await ir("Funil");
  await acao("Mover Pão Bom", "Ganhei");
  expect(enviados("negocio.fechar")).toEqual([]);
  expect((screen.getByLabelText("Valor da venda (R$)") as HTMLInputElement).value).toBe("1500");
  escrever("Valor da venda (R$)", "1.800");
  fireEvent.click(screen.getByLabelText("6 meses"));
  clicar("Marcar como ganho");
  await waitFor(() => expect(enviados("negocio.fechar")).toEqual([{ id: 1, ganho: true, motivo: "", valorCentavos: 180000, falarEmMeses: 6 }]));
  fireEvent.click(await screen.findByRole("button", { name: "Reabrir" }));
  await waitFor(() => expect(enviados("negocio.reabrir")).toEqual([{ id: 1 }]));
});

test("a ficha mostra a campanha e deixa sair dela, com volta", async () => {
  await abrirCliente();
  const campanha = within(screen.getByRole("region", { name: "Campanha" }));
  campanha.getByText(/^Retorno 1 de 2, 5 de jan\. de 2099$/);
  clicar("Tirar da campanha Sites");
  await waitFor(() => expect(enviados("fila.pular")).toEqual([{ id: 1 }]));
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(enviados("fila.desfazer")).toEqual([{ id: 1 }]));
});

test("valor que não dá para entender não é enviado", async () => {
  await abrirCliente();
  clicar("Novo negócio");
  escrever("Valor (R$)", "mil");
  clicar("Salvar");
  await screen.findByRole("alert");
  expect(enviados("negocio.salvar")).toEqual([]);
  escrever("Valor (R$)", "1.500,50");
  clicar("Salvar");
  await waitFor(() => expect(enviados("negocio.salvar")).toMatchObject([{ negocio: { valorCentavos: 150050, empresaId: 1 } }]));
});

test("a importação só grava depois da prévia e do clique", async () => {
  await ir("Empresas");
  clicar("Importar planilha");
  fireEvent.change(screen.getByLabelText("Planilha"), { target: { files: [new File(["Nome\nA"], "x.csv")] } });
  fireEvent.click(await screen.findByRole("button", { name: "Importar 1 empresa" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(enviados("importacao.executar").map((p) => p.confirmar)).toEqual([false, true]);
  expect(enviados("importacao.ler")[0]).toEqual({ arquivo: { nome: "x.csv", conteudo: btoa("Nome\nA") } });
});

test("buscar envia o ramo e a cidade, e o erro aparece junto do formulário", async () => {
  respostas["achar.atividades"] = [];
  respostas["achar.abrir"] = { ...contrato["achar.abrir"].resultado, buscas: [] };
  await ir("Achar empresas");
  await screen.findByRole("heading", { name: "Que empresas você procura?" });
  escrever("Ramo", "Padarias");
  escrever("Cidade", "Bom Jesus");
  falhar["achar.iniciar"] = "Há mais de uma cidade com esse nome.";
  clicar("Buscar");
  expect((await screen.findByRole("alert")).textContent).toContain("mais de uma");
  falhar = {};
  clicar("Buscar");
  await waitFor(() => expect(enviados("achar.abrir").length).toBeGreaterThan(1));
  expect(enviados("achar.iniciar")[1]).toEqual({ ramo: "Padarias", cidade: "Bom Jesus", atividades: null });
});

test("um ramo que a Receita não tem mostra as atividades parecidas, e só as marcadas vão na busca", async () => {
  respostas["achar.abrir"] = { ...contrato["achar.abrir"].resultado, buscas: [] };
  await ir("Achar empresas");
  await screen.findByRole("heading", { name: "Que empresas você procura?" });
  escrever("Ramo", "chicotes elétricos");
  const opcoes = within(await screen.findByRole("group", { name: "Marque o que interessa para buscar também na Receita" }));
  fireEvent.click(opcoes.getByRole("checkbox", { name: /^Fabricação de chicotes elétricos/ }));
  clicar("Buscar");
  await waitFor(() => expect(enviados("achar.iniciar")).toEqual([{ ramo: "chicotes elétricos", cidade: "", atividades: ["2733300"] }]));
});

test("sem cidade, a busca é no Brasil inteiro e cada empresa mostra a cidade dela", async () => {
  respostas["achar.atividades"] = [];
  const { buscas } = contrato["achar.abrir"].resultado;
  const lista = contrato["achar.listar"].resultado;
  const pais = { cidade: "Brasil inteiro", paisInteiro: true, rodando: false };
  respostas["achar.abrir"] = { ...contrato["achar.abrir"].resultado, buscas: [{ ...buscas[0]!, ...pais }] };
  respostas["achar.listar"] = { ...lista, busca: { ...lista.busca, ...pais } };
  await ir("Achar empresas");
  expect((await screen.findByRole("combobox", { name: "Busca" })).textContent).toContain("Clínicas odontológicas no Brasil inteiro");
  expect((await screen.findAllByText("Goiânia, GO.")).length).toBe(lista.itens.length);
  clicar("Nova busca");
  const explica = () => document.getElementById(screen.getByLabelText("Cidade").getAttribute("aria-describedby")!)!.textContent;
  expect(explica()).toContain("no Brasil inteiro e traz só uma parte das empresas");
  escrever("Cidade", "Goiânia, GO");
  expect(explica()).toContain("Só nessa cidade");
  escrever("Cidade", "");
  escrever("Ramo", "Padarias");
  clicar("Buscar");
  await waitFor(() => expect(enviados("achar.iniciar")).toEqual([{ ramo: "Padarias", cidade: "", atividades: null }]));
});

test("durante uma busca não dá para começar outra, e dá para parar", async () => {
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Parar" }));
  expect(enviados("achar.parar")).toEqual([{}]);
  naoVale("Buscar");
});

test("acompanhar uma busca avisa das empresas novas, e ver tira o aviso", async () => {
  const abre = contrato["achar.abrir"].resultado;
  const lista = contrato["achar.listar"].resultado;
  const por = (muda: object, novas = 0) => {
    const b = { ...abre.buscas[0]!, rodando: false, ...muda };
    // A que tem novidade abre primeiro, mesmo sem ser a mais recente.
    respostas["achar.abrir"] = { ...abre, buscas: [{ ...b, id: 9, ramo: "Padarias", acompanhada: false, novas: 0 }, b] };
    respostas["achar.listar"] = { ...lista, busca: b };
    respostas["hoje.abrir"] = { ...contrato["hoje.abrir"].resultado, empresasNovas: novas };
  };
  por({ acompanhada: true, novas: 2 }, 2);
  await ir("Achar empresas");
  await waitFor(() => expect(screen.getByRole("button", { name: "Achar empresas" }).getAttribute("aria-description")).toBe("2 empresas novas"));
  await waitFor(() => expect(enviados("achar.listar").at(-1)).toMatchObject({ busca: 1, filtro: "todas" }));
  expect(await screen.findByText("Repete toda semana")).toBeTruthy();
  por({ acompanhada: true, novas: 2, novasVistas: true });
  clicar("Ver as novas");
  await waitFor(() => expect(enviados("achar.verNovas")).toEqual([{ id: 1 }]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Ver as novas" })).toBeNull());
  expect(enviados("achar.listar").at(-1)).toMatchObject({ busca: 1, filtro: "novas" });
  expect(screen.getByRole("button", { name: "Achar empresas" }).getAttribute("aria-description")).toBeNull();
});

test("acompanhar liga com um clique e diz o que vai acontecer", async () => {
  const abre = contrato["achar.abrir"].resultado;
  const lista = contrato["achar.listar"].resultado;
  const b = { ...abre.buscas[0]!, rodando: false };
  respostas["achar.abrir"] = { ...abre, buscas: [b] };
  respostas["achar.listar"] = { ...lista, busca: b };
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Acompanhar" }));
  await waitFor(() => expect(enviados("achar.acompanhar")).toEqual([{ id: 1, acompanhar: true }]));
  expect(await screen.findByText(/uma vez por semana, quando estiver aberto/)).toBeTruthy();
});

test("cada resultado mostra os motivos, e só as marcadas são adicionadas", async () => {
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Clínica Sorriso" }));
  expect(screen.getByText("Por que esta nota")).toBeTruthy();
  expect((screen.getByRole("button", { name: "Adicionar às empresas" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByLabelText("Marcar Clínica Sorriso"));
  clicar("Adicionar às empresas");
  // Só há uma campanha ativa: ela já vem escolhida, e dá para dizer que não é nenhuma.
  const campanha = await screen.findByLabelText<HTMLSelectElement>("Campanha");
  expect(campanha.value).toBe("1");
  fireEvent.change(campanha, { target: { value: "nenhuma" } });
  clicar("Adicionar");
  await waitFor(() => expect(enviados("achar.adicionar")).toEqual([{ ids: [1], porNoFunil: true, campanha: null }]));
});

test("as melhores vão direto para a campanha, sem número repetido nem empresa sem telefone", async () => {
  const lista = contrato["achar.listar"].resultado;
  const a = { ...lista.itens[0]!, empresaId: null, talvez: null };
  const fone = (valor: string) => [{ valor, fonte: "maps" }];
  respostas["achar.listar"] = { ...lista, total: 4, itens: [
    { ...a, id: 1, nome: "Um", telefones: fone("5562999990001") }, { ...a, id: 2, nome: "Mesmo número", telefones: fone("5562999990001") },
    { ...a, id: 3, nome: "Sem telefone", telefones: [] }, { ...a, id: 4, nome: "Quatro", telefones: fone("5562999990004") },
  ] };
  respostas["achar.adicionar"] = { novas: 2, jaEstavam: 0, naCampanha: 1 };
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Marcar as melhores" }));
  clicar("Adicionar às empresas");
  fireEvent.change(await screen.findByLabelText("Campanha"), { target: { value: "1" } });
  clicar("Adicionar à campanha");
  await waitFor(() => expect(enviados("achar.adicionar")).toEqual([{ ids: [1, 4], porNoFunil: true, campanha: 1 }]));
  await screen.findByText(/^2 empresas adicionadas\. 1 entrou na campanha Sites em Goiânia\. 1 ficou de fora/);
});

test("descartar oferece desfazer, e a dúvida entre duas empresas é resolvida pela pessoa", async () => {
  await ir("Achar empresas");
  fireEvent.click(await screen.findByLabelText("Marcar Clínica Sorriso"));
  clicar("Clínica Sorriso");
  expect(screen.queryByRole("button", { name: "Juntar" })).toBeNull();
  clicar("Descartar esta");
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  expect(enviados("achar.descartar")).toEqual([{ ids: [1], descartar: true }, { ids: [1], descartar: false }]);
  clicar(contrato["achar.listar"].resultado.itens.find((a) => a.id === 3)!.nome);
  clicar("Juntar");
  expect(enviados("achar.juntar")).toEqual([{ id: 3 }]);
});

test("conferir o CNPJ atualiza a ficha", async () => {
  await abrirCliente();
  const antes = enviados("empresa.abrir").length;
  clicar("Conferir na Receita");
  await waitFor(() => expect(enviados("empresa.abrir").length).toBeGreaterThan(antes));
  expect(enviados("empresa.conferirCnpj")).toEqual([{ id: 1 }]);
});

const semTarefas = { ...contrato["hoje.abrir"].resultado, atrasadas: [], hoje: [] };
const comFila = (...itens: unknown[]) => ({ ...semTarefas, fila: { limite: 20, enviadas: 0, prontas: itens.length, itens } });
const [aberta, porAbrir] = contrato["hoje.abrir"].resultado.fila.itens;

test("abrir no WhatsApp leva o texto ajustado e não conta como envio", async () => {
  respostas["hoje.abrir"] = comFila(porAbrir);
  render(<App />);
  await aba(/^Mensagens/);
  const texto = await screen.findByLabelText("Mensagem para Clínica Sorriso");
  expect(screen.queryByRole("button", { name: "Enviei" })).toBeNull();
  expect(screen.getByText(/também está em 2 outras empresas/)).toBeTruthy();
  fireEvent.change(texto, { target: { value: "Oi {pessoa}" } });
  expect(screen.getByText(/Troque ou apague \{pessoa\}/)).toBeTruthy();
  fireEvent.change(texto, { target: { value: "Oi, Ana" } });
  respostas["hoje.abrir"] = comFila({ ...porAbrir, aberto: true, texto: "Oi, Ana" });
  fireEvent.keyDown(texto, { key: "Enter", ctrlKey: true });
  await screen.findByRole("button", { name: "Enviei" });
  expect(enviados("fila.abrir")).toEqual([{ id: 1, texto: "Oi, Ana" }]);
  expect(enviados("fila.enviei")).toEqual([]);
});

test("confirmar o envio passa para a próxima mensagem e dá para desfazer", async () => {
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByLabelText("Mensagem para Barbearia Central");
  respostas["hoje.abrir"] = comFila(porAbrir);
  clicar("Enviei");
  await screen.findByLabelText("Mensagem para Clínica Sorriso");
  respostas["hoje.abrir"] = comFila(aberta, porAbrir);
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  await screen.findByLabelText("Mensagem para Barbearia Central");
  expect(enviados("fila.enviei")).toEqual([{ id: 2 }]);
  expect(enviados("fila.desfazer")).toEqual([{ id: 2 }]);
});

test("resposta de cliente fica em Hoje até ser tirada da lista, e dá para desfazer", async () => {
  render(<App />);
  await screen.findAllByText("Quanto custa um site?");
  respostas["hoje.abrir"] = { ...contrato["hoje.abrir"].resultado, respostas: [] };
  await acao("Mais ações", "Tirar da lista");
  await waitFor(() => expect(screen.queryByText("Quanto custa um site?")).toBeNull());
  respostas["hoje.abrir"] = contrato["hoje.abrir"].resultado;
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  await screen.findAllByText("Quanto custa um site?");
  expect(enviados("evento.encerrar")).toEqual([{ id: 50, encerrar: true }, { id: 50, encerrar: false }]);
});

test("nova campanha já vem com a sequência, e só entra quem foi marcada", async () => {
  await ir("Campanhas");
  clicar("Nova campanha");
  escrever("Nome", "Sites");
  escrever("Dias até o retorno 1", "dois");
  clicar("Salvar");
  await screen.findByRole("alert");
  expect(enviados("campanha.salvar")).toEqual([]);
  escrever("Dias até o retorno 1", "2");
  clicar("Salvar");
  await screen.findByRole("heading", { name: "Sites em Goiânia" });
  expect(enviados("campanha.salvar")).toMatchObject([{ id: null, campanha: { nome: "Sites", passos: [{ dias: 0 }, { dias: 2 }, { dias: 3 }] } }]);

  clicar("Adicionar empresas");
  await screen.findByText(/Outras 1 não têm telefone|Outra não tem telefone/);
  clicar("Adicionar");
  await screen.findByRole("alert");
  // A linha inteira marca, e a célula da caixa também, uma vez só.
  fireEvent.click(screen.getByLabelText(/Pão Bom/).closest("td")!);
  clicar("Adicionar 1 empresa");
  await waitFor(() => expect(enviados("campanha.adicionar")).toEqual([{ id: 1, empresas: [1] }]));
});

test("o caminho da campanha mostra cada empresa em um lugar só", async () => {
  const uma = contrato["campanha.empresas"].resultado[0]!;
  const e = (id: number, empresa: string, mais: object) => ({ ...uma, id, empresaId: id, empresa, ...mais });
  respostas["campanha.empresas"] = [
    e(1, "Espera a primeira", {}),
    e(2, "Falta confirmar", { passo: 2, estado: "aberto", pendencia: "confirmar" }),
    e(10, "Sem número", { estado: "cancelado", motivo: "sem WhatsApp", pendencia: "semNumero" }),
    e(11, "Saindo agora", { passo: 2, estado: "aberto" }),
    e(3, "Respondeu e parou", { passo: 2, estado: "cancelado", motivo: "respondeu", respondeu: true }),
    e(4, "Respondeu no fim", { passo: 2, estado: "enviado", enviadoEm: "2026-12-23T12:00:00Z", respondeu: true }),
    e(5, "Aberta e respondida", { passo: 2, estado: "aberto", motivo: "respondeu", respondeu: true }),
    e(6, "Recebeu tudo", { passo: 2, estado: "enviado", enviadoEm: "2026-12-23T12:00:00Z" }),
    e(7, "Pediu para parar", { estado: "cancelado", motivo: "pediu para parar" }),
    e(8, "Tirada", { estado: "pulado" }),
    e(9, "Volta a receber", { passo: 2, respondeu: true }),
  ];
  await ir("Campanhas");
  fireEvent.click(await screen.findByRole("tab", { name: "Caminho" }));
  const quais = async (nome: string) => {
    fireEvent.click(await screen.findByRole("button", { name: nome }));
    const empresas = [...document.querySelectorAll(".trajeto-quais .nome")].map((b) => b.textContent);
    expect(screen.getByRole("button", { name: nome }).getAttribute("aria-expanded")).toBe("true");
    return empresas;
  };
  expect(await quais("Primeira mensagem: 1 empresa esperando a vez")).toEqual(["Espera a primeira"]);
  expect(await quais("Retorno 1: 2 empresas esperando a vez")).toEqual(["Saindo agora", "Volta a receber"]);
  expect(await quais("Retorno 1: 1 empresa precisa de você")).toEqual(["Falta confirmar"]);
  screen.getByRole("button", { name: "Conferir Falta confirmar em Hoje" });
  expect(await quais("Primeira mensagem: 1 empresa precisa de você")).toEqual(["Sem número"]);
  clicar("Pôr outro número em Sem número");
  await waitFor(() => expect(enviados("empresa.abrir")).toContainEqual({ id: 10 }));
  expect(await quais("Fim, sem resposta: 1 empresa")).toEqual(["Recebeu tudo"]);
  expect(await quais("Se responder, em qualquer passo: 3 empresas")).toEqual(["Respondeu e parou", "Respondeu no fim", "Aberta e respondida"]);
  expect(await quais("Pararam antes do fim: 2 empresas")).toEqual(["Pediu para parar", "Tirada"]);
  screen.getByText(/^Parou: pediu para parar/);
  screen.getByText("Sem resposta em 2 dias, vem o Retorno 1");
  clicar("Tirada");
  await waitFor(() => expect(enviados("empresa.abrir")).toContainEqual({ id: 8 }));
});

test("o caminho avisa que o envio parou e leva às mensagens de Hoje", async () => {
  respostas["aparelho.abrir"] = { ...contrato["aparelho.abrir"].resultado, conexao: "conectado", travado: "3 envios seguidos falharam" };
  await ir("Campanhas");
  fireEvent.click(await screen.findByRole("tab", { name: "Caminho" }));
  screen.getByText(/Motivo: 3 envios seguidos falharam\. As mensagens continuam na fila/);
  clicar("Ver em Hoje");
  await screen.findByRole("heading", { name: "Hoje" });
});

test("quem pediu para parar perde os botões de mensagem", async () => {
  await abrirCliente();
  expect(screen.getAllByRole("button", { name: "WhatsApp" }).length).toBeGreaterThan(0);
  respostas["empresa.abrir"] = { ...contrato["empresa.abrir"].resultado, bloqueadaEm: "2026-12-23T13:00:00Z" };
  await acao("Mais ações", "Pediu para parar");
  clicar("Parar mensagens");
  await screen.findByText(/não receber mensagens/);
  expect(enviados("empresa.bloquear")).toEqual([{ id: 1, bloquear: true }]);
  expect(screen.queryByRole("button", { name: "WhatsApp" })).toBeNull();
});

test("limite diário inválido volta ao valor que está valendo", async () => {
  await irAjustes("Conversas");
  const campo = screen.getByLabelText("Limite por dia") as HTMLInputElement;
  falhar["preferencias.salvar"] = "O limite precisa ser de 1 a 100 mensagens por dia.";
  fireEvent.change(campo, { target: { value: "abc" } });
  fireEvent.blur(campo);
  await waitFor(() => expect(campo.value).toBe("20"));
  expect(enviados("preferencias.salvar")).toEqual([{ limiteDiario: 0 }]);
});

test("antes de usar a IA pela primeira vez, a pessoa vê o que é enviado", async () => {
  respostas["app.estado"] = { ...contrato["app.estado"].resultado, preferencias: { ...contrato["app.estado"].resultado.preferencias, escreverComIa: false } };
  respostas["hoje.abrir"] = comFila(porAbrir);
  render(<App />);
  await aba(/^Mensagens/);
  fireEvent.click(await screen.findByRole("button", { name: "Escrever com IA" }));
  const janela = await screen.findByRole("dialog");
  expect(janela.textContent).toContain("Anthropic");
  expect(enviados("fila.gerar")).toEqual([]);
  fireEvent.click(within(janela).getByRole("button", { name: "Ligar" }));
  await waitFor(() => expect(enviados("fila.gerar")).toEqual([{ id: 1 }]));
  expect(enviados("preferencias.salvar")).toEqual([{ escreverComIa: true }]);
});

test("o texto da IA entra na caixa com os fatos, e desfazer volta ao da campanha", async () => {
  respostas["hoje.abrir"] = comFila(porAbrir);
  render(<App />);
  await aba(/^Mensagens/);
  const texto = await screen.findByLabelText("Mensagem para Clínica Sorriso") as HTMLTextAreaElement;
  const nova = contrato["fila.gerar"].resultado;
  respostas["hoje.abrir"] = comFila({ ...porAbrir, ...nova, origem: "ia" });
  clicar("Escrever com IA");
  await waitFor(() => expect(texto.value).toBe(nova.texto));
  await screen.findByText(/A IA se baseou em/);
  expect(screen.getByText("Google, 20/12/2026")).toBeTruthy();
  respostas["hoje.abrir"] = comFila(porAbrir);
  clicar("Desfazer");
  await waitFor(() => expect(texto.value).toBe("Oi, Clínica Sorriso!"));
  expect(enviados("fila.escrever")).toEqual([{ id: 1, texto: "" }]);
});

test("escrever várias pula o que a pessoa mudou e para quando a franquia acaba", async () => {
  const itens = [1, 2, 3, 4, 5, 6].map((id) => ({ ...porAbrir, id, empresa: `Empresa ${id}`, origem: id === 1 ? "pessoa" : "campanha" }));
  respostas["hoje.abrir"] = comFila(...itens);
  falhar["fila.gerar"] = "A franquia do seu plano do Claude acabou por enquanto.";
  render(<App />);
  await aba(/^Mensagens/);
  fireEvent.click(await screen.findByRole("button", { name: "Escrever as 5 com IA" }));
  expect((await screen.findByRole("alert")).textContent).toContain("franquia");
  expect(enviados("fila.gerar")).toEqual([{ id: 2 }, { id: 3 }, { id: 4 }]);
});

test("o atalho traz o texto, escolhe a empresa do telefone e registra", async () => {
  await ir("Hoje");
  await act(async () => window.__receberDoApp!({ evento: "captura", texto: "Oi! Meu número novo é (62) 99999-1234" }));
  const janela = await screen.findByRole("dialog", { name: "Registrar conversa" });
  await waitFor(() => expect((within(janela).getByRole("radio", { name: /Pão Bom/ }) as HTMLInputElement).checked).toBe(true));
  respostas["evento.registrar"] = { automatica: true };
  fireEvent.click(within(janela).getByRole("button", { name: "Registrar" }));
  expect(await screen.findByText(/resposta automática, que não conta/)).toBeTruthy();
  expect(enviados("evento.registrar")).toEqual([{ empresaId: 1, tipo: "mensagemRecebida", texto: "Oi! Meu número novo é (62) 99999-1234" }]);
});

test("sem uma empresa certa, o atalho não registra nada antes da escolha", async () => {
  respostas["captura.sugerir"] = { ...contrato["captura.sugerir"].resultado, empresas: [{ id: 1, nome: "Pão Bom", cidade: null, certa: false, em: "2026-12-22T17:30:00Z" }] };
  await ir("Hoje");
  await act(async () => window.__receberDoApp!({ evento: "captura", texto: "quanto custa?" }));
  const janela = await screen.findByRole("dialog", { name: "Registrar conversa" });
  await within(janela).findByRole("radio", { name: /Pão Bom/ });
  fireEvent.click(within(janela).getByRole("button", { name: "Registrar" }));
  expect((await within(janela).findByRole("alert")).textContent).toContain("Escolha a empresa");
  expect(enviados("evento.registrar")).toEqual([]);
});

test("a janela do WhatsApp só liga depois do aviso de risco", async () => {
  await irAjustes("Conversas");
  const chave = await screen.findByLabelText("Janela do WhatsApp dentro do app");
  fireEvent.click(chave);
  expect((await screen.findByRole("dialog")).textContent).toContain("Você pode perder o número");
  expect(enviados("preferencias.salvar")).toEqual([]);
  clicar("Entendi o risco, ligar");
  await waitFor(() => expect(enviados("whatsapp.mostrar")).toHaveLength(1));
  expect(enviados("preferencias.salvar")).toEqual([{ janelaWhatsapp: true }]);
});

test("conversa desconhecida é ligada a uma empresa ou dispensada", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...hoje, whatsapp: { ...hoje.whatsapp, desconhecida: "Ana" } };
  await ir("Hoje");
  fireEvent.click(await screen.findByRole("button", { name: /De qual empresa é esta conversa/ }));
  fireEvent.click(await screen.findByRole("radio", { name: /Pão Bom/ }));
  clicar("Usar esta empresa");
  await waitFor(() => expect(enviados("conversa.ligar")).toEqual([{ nome: "Ana", empresaId: 1 }]));
  // Escolhida a empresa, abre a conversa dela.
  await screen.findByLabelText(/^Resposta para/);
  fireEvent.click(await screen.findByRole("button", { name: /De qual empresa é esta conversa/ }));
  clicar("Ignorar esta conversa");
  await waitFor(() => expect(enviados("conversa.ligar")).toHaveLength(2));
});

test("número fora do cadastro é dispensado, ligado a uma empresa ou vira cadastro", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const { id } = hoje.numerosNovos[0]!;
  await ir("Hoje");
  const abrir = async () => fireEvent.click(await screen.findByRole("button", { name: /De quem é\?/ }));
  await abrir();
  fireEvent.click(await screen.findByRole("radio", { name: /Pão Bom/ }));
  clicar("Usar esta empresa");
  await waitFor(() => expect(enviados("numero.resolver")).toEqual([{ id, empresaId: 1 }]));
  await screen.findByLabelText(/^Resposta para/);
  await abrir();
  clicar("Não é cliente");
  await waitFor(() => expect(enviados("numero.resolver")[1]).toEqual({ id, empresaId: null }));
  await waitFor(() => expect((screen.getByRole("button", { name: "Cadastrar empresa" }) as HTMLButtonElement).disabled).toBe(false));
  clicar("Cadastrar empresa");
  expect((screen.getByLabelText("Telefone") as HTMLInputElement).value).toBe("(62) 97777-1234");
  escrever("Nome", "Oficina Nova");
  clicar("Salvar");
  await waitFor(() => expect(enviados("numero.resolver")[2]).toEqual({ id, empresaId: contrato["empresa.salvar"].resultado }));
});

test("resposta em dúvida espera a pessoa conferir antes de enviar outra", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = {
    ...hoje, aparelho: { ...hoje.aparelho, conexao: "conectado", travado: null },
    respostas: [{ ...hoje.respostas[0]!, saindo: { id: 7, texto: "Mando hoje", em: "2026-12-23T13:00:00Z", duvida: true } }],
  };
  await ir("Hoje");
  expect(await screen.findByText(/não sabe se esta mensagem saiu/)).toBeTruthy();
  naoVale("Enviar");
  expect(enviados("resposta.enviar")).toEqual([]);
  escrever(`Resposta para ${hoje.respostas[0]!.empresa}`, "Mando hoje");
  clicar("Não saiu");
  await waitFor(() => expect(enviados("resposta.conferir")).toEqual([{ id: 7, saiu: false }]));
  const caixa = screen.getByLabelText(`Resposta para ${hoje.respostas[0]!.empresa}`) as HTMLTextAreaElement;
  expect(caixa.value).toBe("Mando hoje");
  clicar("Ela saiu");
  await waitFor(() => expect(caixa.value).toBe(""));
});

test("envio parado deixa liberar só o que a pessoa manda enviar", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...hoje, aparelho: { ...hoje.aparelho, conexao: "conectado", travado: "o WhatsApp recusou" } };
  await ir("Hoje");
  await aba(/^Mensagens/);
  clicar("Só eu envio");
  await waitFor(() => expect(enviados("aparelho.ligarEnvio")).toEqual([{ ligar: false }]));
});

test("o menu recolhe pelo botão e por Ctrl B, e guarda a escolha", async () => {
  await ir("Hoje");
  clicar("Recolher menu");
  await screen.findByRole("button", { name: "Expandir menu" });
  // Recolhido, cada tela continua com o nome.
  expect(screen.getByRole("button", { name: "Funil" }).title).toBe("Funil");
  fireEvent.keyDown(window, { key: "b", ctrlKey: true });
  await screen.findByRole("button", { name: "Recolher menu" });
  expect(enviados("preferencias.salvar")).toEqual([{ barraRecolhida: true }, { barraRecolhida: false }]);
});

test("o tamanho do texto muda em Configurações e com Ctrl +, até o maior", async () => {
  await ir("Configurações");
  const marcado = (nome: string) => waitFor(() => expect((screen.getByRole("radio", { name: nome }) as HTMLInputElement).checked).toBe(true));
  fireEvent.click(screen.getByRole("radio", { name: "Grande" }));
  await marcado("Grande");
  // O atalho passa a valer com o tamanho novo depois que a tela assenta.
  await act(async () => {});
  fireEvent.keyDown(window, { key: "+", ctrlKey: true });
  await marcado("Muito grande");
  await act(async () => {});
  fireEvent.keyDown(window, { key: "+", ctrlKey: true });
  expect(enviados("preferencias.salvar")).toEqual([{ tamanhoTexto: "grande" }, { tamanhoTexto: "muitoGrande" }]);
});

test("sair com texto por salvar pergunta antes", async () => {
  await ir("Meu negócio");
  fireEvent.change(await screen.findByLabelText("Nome do negócio"), { target: { value: "Outro" } });
  clicar("Funil");
  const janela = await screen.findByRole("dialog", { name: "Sair sem salvar?" });
  fireEvent.click(within(janela).getByRole("button", { name: "Cancelar" }));
  expect((screen.getByLabelText("Nome do negócio") as HTMLInputElement).value).toBe("Outro");
  clicar("Funil");
  clicar("Sair sem salvar");
  await screen.findByRole("heading", { name: "Funil" });
  expect(enviados("meuNegocio.salvar")).toEqual([]);
});

test("fechar a ficha com uma anotação por registrar pergunta antes", async () => {
  await abrirCliente();
  escrever("O que aconteceu", "ligar amanhã");
  clicar("Fechar painel");
  const janela = await screen.findByRole("dialog", { name: "Sair sem salvar?" });
  fireEvent.click(within(janela).getByRole("button", { name: "Cancelar" }));
  expect((screen.getByLabelText("O que aconteceu") as HTMLTextAreaElement).value).toBe("ligar amanhã");
  clicar("Fechar painel");
  clicar("Sair sem salvar");
  await waitFor(() => expect(screen.queryByRole("heading", { name: "Pão Bom" })).toBeNull());
  expect(enviados("evento.registrar")).toEqual([]);
});

test("o painel é o mesmo em todas as telas, e as setas dele andam na lista", async () => {
  const lista = contrato["achar.listar"].resultado;
  const a = { ...lista.itens[0]!, empresaId: null, talvez: null };
  respostas["achar.listar"] = { ...lista, total: 3, itens: [{ ...a, id: 1, nome: "Um" }, { ...a, id: 2, nome: "Dois" }, { ...a, id: 3, nome: "Três" }] };
  await ir("Achar empresas");
  // Fechado até a pessoa escolher uma.
  fireEvent.click(await screen.findByRole("button", { name: "Um" }));
  const painel = within(screen.getByRole("complementary", { name: "Empresa aberta" }));
  painel.getByText("1 de 3");
  expect(painel.getByRole("button", { name: "Empresa anterior" }).getAttribute("aria-disabled")).toBe("true");
  clicar("Próxima empresa");
  painel.getByRole("heading", { name: "Dois" });
  expect(screen.getByRole("button", { name: "Dois" }).getAttribute("aria-current")).toBe("true");
  fireEvent.keyDown(document.body, { key: "j" });
  painel.getByText("3 de 3");
  fireEvent.keyDown(document.body, { key: "k" });
  painel.getByRole("heading", { name: "Dois" });
  clicar("Adicionar esta");
  await screen.findByLabelText("Campanha");
  clicar("Adicionar à campanha");
  await waitFor(() => expect(enviados("achar.adicionar")).toMatchObject([{ ids: [2] }]));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  // Descartar já mostra a seguinte.
  clicar("Descartar esta");
  await painel.findByRole("heading", { name: "Três" });
  expect(enviados("achar.descartar")).toEqual([{ ids: [2], descartar: true }]);
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(screen.queryByRole("complementary", { name: "Empresa aberta" })).toBeNull();
});

test("no funil o painel fica ao lado do quadro, e em Hoje ele cobre a tela", async () => {
  await ir("Funil");
  const cartao = await screen.findByRole("button", { name: "Pão Bom" });
  fireEvent.click(cartao);
  await screen.findByRole("heading", { name: "Pão Bom" });
  expect(cartao.closest("[inert]")).toBeNull();
  expect(cartao.closest("li")!.className).toContain("aqui");
  fireEvent.click(screen.getByRole("button", { name: "Hoje" }));
  await aba(/Tarefas/);
  const ficha = await screen.findByRole("button", { name: "Ver ficha" });
  fireEvent.click(ficha);
  expect(ficha.closest("[inert]")).toBeTruthy();
  clicar("Fechar painel");
  expect(ficha.closest("[inert]")).toBeNull();
});

test("em Configurações o menu lateral vira o delas, com busca, e voltar leva à tela de antes", async () => {
  await ir("Funil");
  clicar("Configurações");
  expect(await screen.findByRole("heading", { name: "Geral" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Funil" })).toBeNull();
  clicar("IA");
  expect(screen.getByRole("heading", { name: "Inteligência artificial" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "IA" }).getAttribute("aria-current")).toBe("page");
  // A barra leva à busca, que ignora acentos.
  fireEvent.keyDown(document.body, { key: "/" });
  const busca = screen.getByLabelText("Buscar nas configurações");
  expect(document.activeElement).toBe(busca);
  fireEvent.change(busca, { target: { value: "backup" } });
  expect(screen.queryByRole("button", { name: "Geral" })).toBeNull();
  clicar("Cópias de segurança, em Seus dados");
  expect(screen.getByRole("button", { name: "Fazer cópia" })).toBeTruthy();
  fireEvent.change(busca, { target: { value: "versao" } });
  fireEvent.keyDown(busca, { key: "Enter" });
  expect(screen.getByRole("heading", { name: "Versão" })).toBeTruthy();
  fireEvent.change(busca, { target: { value: "xyz" } });
  expect(screen.getByText("Nada com “xyz”.")).toBeTruthy();
  // Esc limpa a busca antes de sair.
  fireEvent.keyDown(busca, { key: "Escape" });
  expect((busca as HTMLInputElement).value).toBe("");
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect((await screen.findByRole("button", { name: "Funil" })).getAttribute("aria-current")).toBe("page");
});

const comSugestao = (sugestao: unknown) => {
  const h = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...h, respostas: [{ ...h.respostas[0]!, sugestao }] };
};

test("a conversa só vai para a IA depois da permissão própria", async () => {
  const e = contrato["app.estado"].resultado;
  respostas["app.estado"] = { ...e, preferencias: { ...e.preferencias, responderComIa: false } };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Sugerir resposta" }));
  const janela = await screen.findByRole("dialog");
  expect(janela.textContent).toContain("mensagens da conversa");
  expect(enviados("resposta.gerar")).toEqual([]);
  fireEvent.click(within(janela).getByRole("button", { name: "Ligar" }));
  await waitFor(() => expect(enviados("resposta.gerar")).toEqual([{ id: 50, respostas: [] }]));
  expect(enviados("preferencias.salvar")).toEqual([{ responderComIa: true }]);
});

test("o que a IA não sabe é perguntado, e a resposta serve para todos se não for uma decisão", async () => {
  const s = contrato["resposta.gerar"].resultado;
  comSugestao({ ...s, duvidas: [...s.duvidas, { pergunta: "Aceita 1.200?", decisao: true }] });
  render(<App />);
  fireEvent.change(await screen.findByLabelText("Você faz loja virtual?"), { target: { value: "Sim" } });
  escrever("Aceita 1.200?", "Não");
  clicar("Ajustar a resposta");
  await waitFor(() => expect(enviados("resposta.gerar")).toEqual([{ id: 50, respostas: [
    { pergunta: "Você faz loja virtual?", resposta: "Sim", guardar: true },
    { pergunta: "Aceita 1.200?", resposta: "Não", guardar: false },
  ] }]));
});

test("a resposta sugerida pode ser mudada, abre com o texto e é registrada", async () => {
  comSugestao({ ...contrato["resposta.gerar"].resultado, duvidas: [] });
  render(<App />);
  const caixa = await screen.findByLabelText(/^Resposta para /);
  fireEvent.change(caixa, { target: { value: "Custa R$ 1.500." } });
  fireEvent.blur(caixa);
  expect(enviados("resposta.escrever")).toEqual([{ id: 50, texto: "Custa R$ 1.500." }]);
  clicar("Abrir no WhatsApp");
  fireEvent.click(await screen.findByRole("button", { name: "Enviei" }));
  expect(enviados("resposta.abrir")).toEqual([{ id: 50, texto: "Custa R$ 1.500." }]);
  expect(enviados("evento.registrar")).toMatchObject([{ tipo: "mensagemEnviada", texto: "Custa R$ 1.500." }]);
});

test("texto recusado deixa a pergunta e a caixa vazia para a pessoa escrever, e a pergunta frequente é salva com o negócio", async () => {
  comSugestao({ ...contrato["resposta.gerar"].resultado, texto: "" });
  render(<App />);
  await screen.findByLabelText("Você faz loja virtual?");
  expect(screen.getByLabelText<HTMLTextAreaElement>(/^Resposta para /).value).toBe("");
  clicar("Meu negócio");
  fireEvent.change(await screen.findByLabelText("Resposta 1"), { target: { value: "Só no fim" } });
  clicar("Salvar");
  await waitFor(() => expect(enviados("meuNegocio.salvar")).toMatchObject([{ negocio: { perguntas: [{ pergunta: "Dá nota fiscal?", resposta: "Só no fim" }] } }]));
});

const doApp = (detalhe: object) => act(() => window.__receberDoApp!(detalhe as never));
const teclaK = () => fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });

test("o assistente só liga depois de a pessoa ler o que sai do computador", async () => {
  respostas["app.estado"] = { ...contrato["app.estado"].resultado, preferencias: { ...contrato["app.estado"].resultado.preferencias, assistenteComIa: false } };
  render(<App />);
  await screen.findByRole("heading", { name: "Hoje" });
  teclaK();
  clicar("Ligar o assistente");
  within(screen.getByRole("dialog")).getByText(/Telefones, e-mails, CNPJ/);
  expect(enviados("preferencias.salvar")).toEqual([]);
  clicar("Ligar");
  await screen.findByLabelText("Mensagem para o assistente");
  expect(enviados("preferencias.salvar")).toEqual([{ assistenteComIa: true }]);
});

test("a conversa mostra a resposta chegando e só muda algo com o clique em Aprovar", async () => {
  await abrirCliente();
  teclaK();
  const campo = await screen.findByLabelText("Mensagem para o assistente");
  const cartao = await screen.findByRole("region", { name: "Proposta: Mudar o negócio de Pão Bom" });
  within(cartao).getByText("R$ 1.500");
  within(cartao).getByText("R$ 1.800");
  expect(enviados("assistente.decidir")).toEqual([]);

  escrever("Mensagem para o assistente", "E agora?");
  fireEvent.keyDown(campo, { key: "Enter", shiftKey: true });
  expect(enviados("assistente.dizer")).toEqual([]);
  fireEvent.keyDown(campo, { key: "Enter" });
  await waitFor(() => expect(enviados("assistente.dizer")).toEqual([{ texto: "E agora?", tela: "Empresas", empresaId: 1 }]));
  await waitFor(() => expect((campo as HTMLTextAreaElement).value).toBe(""));

  doApp({ evento: "assistente", agora: { respondendo: true, texto: "", passo: "Olhando o funil" } });
  screen.getByText("Olhando o funil…");
  doApp({ evento: "assistente", agora: { respondendo: true, texto: "- Ligue para **Ana**\n- Veja [Ofi", passo: null } });
  expect(screen.getByText("Ana").tagName).toBe("STRONG");
  expect(screen.queryByText(/\[Ofi/)).toBeNull();
  clicar("Parar");
  await waitFor(() => expect(enviados("assistente.parar")).toHaveLength(1));

  fireEvent.click(within(cartao).getByRole("button", { name: "Aprovar" }));
  await waitFor(() => expect(enviados("assistente.decidir")).toEqual([{ id: 1, aprovar: true }]));
});

test("o que a IA escreve não vira link nem código, só empresa do cadastro", async () => {
  respostas["assistente.abrir"] = {
    mensagens: [{ id: 1, quem: "ia", falhou: false, em: "2026-12-23T14:00:00Z", propostas: [],
      texto: "Veja [aqui](https://site.com) <img src=x> e [Oficina](empresa:2)" }],
    agora: { respondendo: false, texto: "", passo: null },
  };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Assistente" }));
  const painel = screen.getByRole("complementary", { name: "Assistente" });
  await within(painel).findByText(/\[aqui\]\(https:\/\/site\.com\) <img src=x>/);
  expect(painel.querySelector("a, img")).toBeNull();
  fireEvent.click(within(painel).getByRole("button", { name: "Oficina" }));
  await waitFor(() => expect(enviados("empresa.abrir")).toContainEqual({ id: 2 }));
  fireEvent.keyDown(screen.getByLabelText("Mensagem para o assistente"), { key: "Escape" });
  expect(screen.queryByRole("complementary", { name: "Assistente" })).toBeNull();
  screen.getByRole("complementary", { name: "Empresa aberta" });
});

test("a semana passada aparece em Hoje, e a IA só entra se a pessoa clicar", async () => {
  render(<App />);
  const semana = await screen.findByRole("region", { name: "Semana passada" });
  expect(semana.textContent).toContain("14 empresas abordadas (9 na anterior) · 3 responderam");
  expect(enviados("assistente.dizer")).toEqual([]);
  fireEvent.click(within(semana).getByRole("button", { name: "Conversar sobre ela" }));
  await waitFor(() => expect(enviados("assistente.dizer")).toHaveLength(1));
  fireEvent.click(within(semana).getByRole("button", { name: "Fechar o resumo da semana" }));
  await waitFor(() => expect(enviados("semana.fechar")).toHaveLength(1));
});

test("o limite da IA vale para tudo e fica junto do gasto", async () => {
  await irAjustes("IA");
  await screen.findByText(/Usados neste mês: 64\.600/);
  fireEvent.click(screen.getByRole("radio", { name: "2 milhões" }));
  await waitFor(() => expect(enviados("preferencias.salvar")).toEqual([{ limiteIa: 2000000 }]));
});

const daIa = (mais: object) => ({ ...contrato["ia.situacao"].resultado, chaves: [], ...mais });
const escolherIa = (nome: string) => {
  const lista = screen.getByRole<HTMLSelectElement>("combobox", { name: "IA" });
  fireEvent.change(lista, { target: { value: [...lista.options].find((o) => o.text.startsWith(nome))!.value } });
};

test("a chave de API é cobrada, entra escondida e tem limite em dinheiro", async () => {
  respostas["ia.situacao"] = daIa({});
  await irAjustes("IA");
  fireEvent.click(await screen.findByRole("button", { name: "Trocar a IA" }));
  escolherIa("ChatGPT, por chave");
  await screen.findByText(/passa a ir para a OpenAI/);
  // Sem a chave, não troca.
  expect(screen.getByRole("button", { name: "Usar esta" }).ariaDisabled ?? screen.getByRole<HTMLButtonElement>("button", { name: "Usar esta" }).disabled).toBeTruthy();
  expect(screen.getByLabelText<HTMLInputElement>("Chave de API").type).toBe("password");
  escrever("Chave de API", "sk-teste-123");
  respostas["ia.situacao"] = daIa({ via: "openai", condicao: "comChave", chaves: ["openai"] });
  clicar("Usar esta");
  await screen.findByText(/cada pedido é cobrado na sua conta da OpenAI/i);
  expect(enviados("ia.guardarChave")).toEqual([{ via: "openai", chave: "sk-teste-123" }]);
  // Na primeira vez, começa pelo modelo mais barato.
  expect(enviados("preferencias.salvar")).toEqual([{ viaIa: "openai", modeloIa: "haiku" }]);
  screen.getByText(/US\$\s?1,25/);
  fireEvent.click(screen.getByRole("radio", { name: "US$ 20" }));
  await waitFor(() => expect(enviados("preferencias.salvar")).toContainEqual({ limiteDolares: 20 }));
  screen.getByText(/Apagar aqui não cancela a chave/);
  // Desligar e ligar de novo: a permissão diz quem recebe e quem paga.
  const chaveDaResposta = () => screen.getByRole<HTMLInputElement>("switch", { name: "Sugerir respostas aos clientes" });
  fireEvent.click(chaveDaResposta());
  await waitFor(() => expect(chaveDaResposta().checked).toBe(false));
  fireEvent.click(chaveDaResposta());
  const janela = await screen.findByRole("dialog");
  expect(janela.textContent).toMatch(/cobrado na sua conta da OpenAI.*envia para a OpenAI/);
  expect(janela.textContent).not.toContain("Anthropic");
});

test("a IA pelo endereço guarda o servidor antes da chave, e o Gemini avisa da cota grátis", async () => {
  respostas["ia.situacao"] = daIa({});
  await irAjustes("IA");
  fireEvent.click(await screen.findByRole("button", { name: "Trocar a IA" }));
  escolherIa("Gemini");
  screen.getByText(/o Google usa o que recebe para melhorar os produtos/);
  escolherIa("Outra IA");
  escrever("Endereço", "http://localhost:11434/v1");
  await screen.findByText(/os dados não saem dele/);
  fireEvent.change(screen.getByRole("textbox", { name: "Modelo" }), { target: { value: "llama3.3" } });
  escrever("Chave, se ele pedir", "segredo-do-servidor");
  respostas["ia.situacao"] = daIa({ via: "compativel", condicao: "comChave", chaves: ["compativel"] });
  clicar("Usar esta");
  await screen.findByText(/O servidor respondeu/);
  expect(enviados("preferencias.salvar")).toEqual([{ viaIa: "compativel", modeloEscrito: "llama3.3", enderecoIa: "http://localhost:11434/v1" }]);
  expect(enviados("ia.guardarChave")).toEqual([{ via: "compativel", chave: "segredo-do-servidor" }]);
  const ordem = pedidos.map((p) => p.metodo);
  expect(ordem.indexOf("preferencias.salvar")).toBeLessThan(ordem.indexOf("ia.guardarChave"));
});

test("ligar a IA confere antes se ela vai funcionar e deixa escolher outra", async () => {
  respostas["app.estado"] = { ...contrato["app.estado"].resultado, preferencias: { ...contrato["app.estado"].resultado.preferencias, assistenteComIa: false } };
  respostas["ia.situacao"] = daIa({ condicao: "naoInstalado" });
  render(<App />);
  await screen.findByRole("heading", { name: "Hoje" });
  teclaK();
  clicar("Ligar o assistente");
  const janela = await screen.findByRole("dialog");
  expect(janela.textContent).toContain("O app funciona sem IA");
  fireEvent.click(await within(janela).findByRole("button", { name: "Ver como instalar" }));
  await waitFor(() => expect(enviados("ia.abrirPagina")).toEqual([{ via: "claudeCode", qual: "instalar" }]));
  // Sem a IA funcionando, não liga.
  clicar("Ligar");
  await within(janela).findByText(/A IA ainda não vai funcionar/);
  expect(enviados("preferencias.salvar")).toEqual([]);

  respostas["ia.situacao"] = daIa({ condicao: "semEntrar" });
  clicar("Conferir de novo");
  fireEvent.click(await within(janela).findByRole("button", { name: "Entrar" }));
  await waitFor(() => expect(enviados("ia.entrar")).toHaveLength(1));

  clicar("Escolher a IA");
  escolherIa("ChatGPT, pelo seu plano");
  respostas["ia.situacao"] = daIa({ via: "codex", condicao: "pronto" });
  clicar("Usar esta");
  await screen.findByText(/Codex pronto/);
  expect(enviados("preferencias.salvar")).toEqual([{ viaIa: "codex" }]);
  clicar("Ligar");
  await screen.findByLabelText("Mensagem para o assistente");
  expect(enviados("preferencias.salvar")).toContainEqual({ assistenteComIa: true });
});

test("a senha da consulta que mudou sozinha pede para copiar de novo", async () => {
  respostas["consulta.situacao"] = { ...contrato["consulta.ligar"].resultado, trocada: true };
  await irAjustes("IA");
  await screen.findByText(/trocou o endereço e a senha/);
});

test("outros programas de IA só consultam depois que a pessoa lê o que eles veem", async () => {
  const copiado = vi.fn(() => Promise.resolve());
  Object.defineProperty(navigator, "clipboard", { value: { writeText: copiado }, configurable: true });
  await irAjustes("IA");
  fireEvent.click(await screen.findByRole("switch", { name: "Deixar consultar o Sondar" }));
  await screen.findByText(/as mensagens trocadas com clientes$/);
  screen.getByText(/tenta dar ordens à outra IA/);
  expect(enviados("consulta.ligar")).toEqual([]);
  respostas["consulta.situacao"] = contrato["consulta.ligar"].resultado;
  clicar("Ligar");
  fireEvent.click(await screen.findByRole("button", { name: "Copiar comando" }));
  await waitFor(() => expect(copiado).toHaveBeenCalledWith('claude mcp add --scope user --transport http sondar http://127.0.0.1:50123/mcp --header "Authorization: Bearer 0f1e2d"'));
  expect(enviados("consulta.ligar")).toEqual([{ ligada: true }]);
  expect(document.body.textContent).not.toContain("0f1e2d");
  respostas["consulta.situacao"] = { ...contrato["consulta.ligar"].resultado, endereco: null, senha: null, erro: "outro programa está usando a porta" };
  clicar("Trocar senha");
  await screen.findByText(/Não está funcionando: outro programa/);
});

const conectado = { ...contrato["aparelho.abrir"].resultado, conexao: "conectado", numero: "5562977770000" };

test("depois de responder, a conversa continua aberta, e a volta do cliente não troca de tela", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  const ze = dia.respostas[0]!;
  const outra = { ...ze, id: 40, empresaId: 8, empresa: "Corá", texto: "E o prazo?" };
  const com = (esperando: unknown[], respondidas: unknown[]) => { respostas["hoje.abrir"] = { ...dia, aparelho: conectado, respostas: esperando, respondidas }; };
  com([outra, ze], []);
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /Barbearia do Zé/ }));
  fireEvent.change(await screen.findByLabelText("Resposta para Barbearia do Zé"), { target: { value: "R$ 500" } });
  com([outra], [{ ...ze, texto: "R$ 500" }]);
  clicar("Enviar");
  await screen.findByRole("heading", { name: "Esperando o cliente" });
  expect(screen.getByRole("heading", { level: 2, name: "Barbearia do Zé" })).toBeTruthy();
  const caixa = screen.getByLabelText<HTMLTextAreaElement>("Resposta para Barbearia do Zé");
  expect(caixa.value).toBe("");
  expect(screen.queryByRole("button", { name: "Sugerir resposta" })).toBeNull();
  fireEvent.change(caixa, { target: { value: "Outra coisa" } });
  com([outra, { ...ze, id: 60, texto: "Fechado" }], []);
  window.__receberDoApp!({ evento: "mudou" } as never);
  await screen.findByRole("button", { name: "Sugerir resposta" });
  expect(screen.getByLabelText<HTMLTextAreaElement>("Resposta para Barbearia do Zé").value).toBe("Outra coisa");
});

test("a aba conta só quem espera a pessoa, e só essas conversas têm o ponto", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  const ze = dia.respostas[0]!;
  respostas["hoje.abrir"] = {
    ...dia, numerosNovos: [], whatsapp: { ...dia.whatsapp, chegaram: [], desconhecida: null },
    respostas: [ze], respondidas: [{ ...ze, id: 40, empresaId: 8, empresa: "Corá", texto: "R$ 500" }],
  };
  render(<App />);
  const espera = await screen.findByRole("button", { name: /Barbearia do Zé/ });
  expect(screen.getByRole("tab", { name: /^Conversas/ }).textContent).toBe("Conversas1");
  expect(espera.querySelector(".ponto")).toBeTruthy();
  expect(screen.getByRole("button", { name: /Corá/ }).querySelector(".ponto")).toBeNull();
});

test("com o WhatsApp conectado, aprovar guarda o texto e passa para a próxima, sem enviar", async () => {
  const outra = { ...porAbrir, id: 9, empresaId: 9, empresa: "Bar Sul", impedimento: null };
  const ligado = { ...conectado, ligado: true, agora: "2 mensagens esperam você" };
  respostas["hoje.abrir"] = { ...comFila(porAbrir, outra), aparelho: ligado };
  render(<App />);
  await aba(/^Mensagens/);
  const texto = await screen.findByLabelText("Mensagem para Clínica Sorriso");
  expect(screen.getByText("2 mensagens esperam você")).toBeTruthy();
  fireEvent.change(texto, { target: { value: "Oi, Ana" } });
  respostas["hoje.abrir"] = { ...comFila({ ...porAbrir, aprovada: true }, outra), aparelho: ligado };
  fireEvent.keyDown(texto, { key: "Enter", ctrlKey: true });
  await screen.findByLabelText("Mensagem para Bar Sul");
  expect(enviados("fila.escrever")).toEqual([{ id: 1, texto: "Oi, Ana" }]);
  expect(enviados("fila.aprovar")).toEqual([{ ids: [1], aprovar: true }]);
  expect(enviados("fila.enviar")).toEqual([]);
});

test("enviar na hora é só pelo botão, e a que ficou em dúvida pede para a pessoa conferir", async () => {
  respostas["hoje.abrir"] = { ...comFila(porAbrir), aparelho: conectado };
  render(<App />);
  await aba(/^Mensagens/);
  fireEvent.keyDown(await screen.findByLabelText("Mensagem para Clínica Sorriso"), { key: "Enter", ctrlKey: true });
  expect(enviados("fila.enviar")).toEqual([]);
  respostas["hoje.abrir"] = { ...comFila({ ...porAbrir, aberto: true, saida: "duvida" }), aparelho: conectado };
  falhar["fila.enviar"] = "O app não sabe se a mensagem saiu";
  clicar("Enviar agora");
  await waitFor(() => expect(enviados("fila.enviar")).toHaveLength(1));
  act(() => { window.dispatchEvent(new Event("crm:mudou")); });
  fireEvent.click(await screen.findByRole("button", { name: "Não saiu" }));
  await waitFor(() => expect(enviados("fila.naoSaiu")).toEqual([{ id: 1 }]));
});

test("o áudio do cliente aparece em texto, toca, e a sugestão espera ele ficar pronto", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  const evento = (texto: string, estado: string) => ({ id: 50, tipo: "mensagemRecebida", texto, em: "2026-12-25T13:00:00Z", automatica: false, audio: { estado, motivo: null, temSom: true, repete: true }, anexo: null });
  respostas["empresa.abrir"] = { ...ficha, eventos: [evento("(Áudio)", "transcrever")] };
  render(<App />);
  await screen.findByText("Áudio. Passando para texto…");
  naoVale("Sugerir resposta");
  expect(enviados("resposta.gerar")).toEqual([]);
  respostas["empresa.abrir"] = { ...ficha, eventos: [evento("(Áudio) Fazem loja virtual?", "pronto")] };
  window.__receberDoApp!({ evento: "mudou" } as never);
  await screen.findByText("Fazem loja virtual?");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Sugerir resposta" }).disabled).toBe(false);
  clicar("Ouvir");
  expect((await screen.findByLabelText<HTMLAudioElement>("Áudio da mensagem")).src).toBe("data:audio/ogg;base64,T2dnUw==");
});

test("a foto do cliente aparece na conversa, e o documento só abre com um clique", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  const evento = (id: number, texto: string, foto: boolean, estado: string) => ({ id, tipo: "mensagemRecebida", texto, em: "2026-12-25T13:00:00Z", automatica: false, audio: null,
    anexo: { nome: foto ? "Foto.jpg" : "Cardápio.pdf", foto, tamanho: 2000, miniatura: null, recebido: { estado, motivo: null } } });
  respostas["empresa.abrir"] = { ...ficha, eventos: [evento(50, "(Imagem) A fachada", true, "pronto"), evento(51, "(Documento) Cardápio.pdf\nSegue", false, "esperando")] };
  respostas["arquivo.abrir"] = null;
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "Ver a foto maior" }));
  await screen.findByRole("dialog", { name: "Foto recebida" });
  expect(screen.getByAltText<HTMLImageElement>("Foto recebida, maior").src).toContain("data:image/jpeg");
  clicar("Fechar");
  screen.getByText("Segue");
  expect(enviados("arquivo.abrir")).toEqual([]);
  clicar("Abrir Cardápio.pdf");
  await waitFor(() => expect(enviados("arquivo.abrir")).toEqual([{ id: 51 }]));
});

test("um áudio solto na conversa vai para o app", async () => {
  render(<App />);
  const painel = await screen.findByRole("region", { name: "Resposta" });
  const arquivo = new File(["OggS"], "audio.ogg", { type: "audio/ogg" });
  fireEvent.drop(painel, { dataTransfer: { types: ["Files"], files: [arquivo] } });
  await waitFor(() => expect(enviados("audio.juntar")).toEqual([{ empresaId: contrato["hoje.abrir"].resultado.respostas[0]!.empresaId, dados: "T2dnUw==" }]));
  await screen.findByText("Áudio do cliente na conversa.");
});

test("a transcrição só é baixada quando a pessoa pede", async () => {
  const v = contrato["voz.situacao"].resultado;
  respostas["voz.situacao"] = { ...v, estado: "falta" };
  await irAjustes("Conversas");
  await screen.findByText(/Precisa baixar 528 MB/);
  expect(enviados("voz.baixar")).toEqual([]);
  respostas["voz.situacao"] = { ...v, estado: "baixando", baixados: 264_000_000 };
  clicar("Baixar");
  await screen.findByText(/264 de 528 MB/);
  clicar("Cancelar");
  await waitFor(() => expect(enviados("voz.parar")).toHaveLength(1));
});

test("fotos e arquivos vão um por vez, com o texto no primeiro, e o que falhou continua na lista", async () => {
  respostas["hoje.abrir"] = { ...contrato["hoje.abrir"].resultado, aparelho: conectado };
  render(<App />);
  const painel = await screen.findByRole("region", { name: "Resposta" });
  const id = contrato["hoje.abrir"].resultado.respostas[0]!.id;
  const pdf = (nome: string) => new File(["%PDF-"], nome, { type: "application/pdf" });
  fireEvent.drop(painel, { dataTransfer: { types: ["Files"], files: [pdf("um.pdf"), pdf("dois.pdf")] } });
  await screen.findByText("dois.pdf");
  expect(enviados("audio.juntar")).toEqual([]);
  await acao("Juntar", "Material pronto");
  fireEvent.click(await screen.findByRole("button", { name: "Usar Portfólio" }));
  clicar("Tirar um.pdf");
  fireEvent.change(screen.getByLabelText(/^Resposta para/), { target: { value: "Segue" } });
  clicar("Enviar");
  const arquivo = { nome: "dois.pdf", tipo: "application/pdf", dados: "JVBERi0=", miniatura: null };
  await waitFor(() => expect(enviados("resposta.enviar")).toEqual([{ id, texto: "Segue", arquivo, materialId: null }, { id, texto: "", arquivo: null, materialId: 1 }]));
  await waitFor(() => expect(screen.queryByText("dois.pdf")).toBeNull());

  falhar["resposta.enviar"] = "a mensagem não saiu";
  fireEvent.drop(painel, { dataTransfer: { types: ["Files"], files: [pdf("tres.pdf")] } });
  await screen.findByText("tres.pdf");
  clicar("Enviar");
  await screen.findByText(/a mensagem não saiu/);
  screen.getByText("tres.pdf");
});

test("um texto longo demais para a legenda vai antes, e um link pronto entra no texto", async () => {
  respostas["hoje.abrir"] = { ...contrato["hoje.abrir"].resultado, aparelho: conectado };
  render(<App />);
  const campo = await screen.findByLabelText<HTMLTextAreaElement>(/^Resposta para/);
  fireEvent.change(campo, { target: { value: "a".repeat(1100) } });
  await acao("Juntar", "Material pronto");
  fireEvent.click(await screen.findByRole("button", { name: "Usar Site de exemplo" }));
  expect(campo.value.endsWith("\n\nhttps://exemplo.com.br")).toBe(true);
  await acao("Juntar", "Material pronto");
  fireEvent.click(await screen.findByRole("button", { name: "Usar Portfólio" }));
  clicar("Enviar");
  await waitFor(() => expect(enviados("resposta.enviar")).toHaveLength(2));
  expect(enviados("resposta.enviar")).toMatchObject([{ arquivo: null, materialId: null }, { texto: "", materialId: 1 }]);
});

test("o material que a IA escolheu já vem junto, e a pessoa pode tirar", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const sugestao = { texto: "Segue o portfólio.", fatos: [], duvidas: [], parar: false, decisoes: [], material: 1 };
  respostas["hoje.abrir"] = { ...hoje, aparelho: conectado, respostas: [{ ...hoje.respostas[0]!, pediuParar: false, sugestao }] };
  render(<App />);
  await screen.findByText("Escolhido pela IA");
  clicar("Tirar Portfólio");
  expect(screen.queryByText("Escolhido pela IA")).toBeNull();
  clicar("Enviar");
  await waitFor(() => expect(enviados("resposta.enviar")).toMatchObject([{ texto: "Segue o portfólio.", arquivo: null, materialId: null }]));
});

test("sem o WhatsApp conectado, o app lembra de anexar o material e mostra onde ele está", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const sugestao = { texto: "Segue o portfólio.", fatos: [], duvidas: [], parar: false, decisoes: [], material: 1 };
  respostas["hoje.abrir"] = { ...hoje, respostas: [{ ...hoje.respostas[0]!, pediuParar: false, sugestao }] };
  render(<App />);
  await screen.findByText(/^Este arquivo não vai sozinho/);
  expect(screen.queryByText(/^Falta anexar/)).toBeNull();
  clicar("Mostrar Portfólio na pasta");
  await waitFor(() => expect(enviados("material.mostrar")).toEqual([{ id: 1 }]));
  clicar(/^Abrir no WhatsApp/);
  await screen.findByText("Falta anexar: Portfólio.");
  clicar("Enviei");
  await waitFor(() => expect(enviados("evento.registrar")).toHaveLength(1));
  await waitFor(() => expect(screen.queryByText(/^Este arquivo não vai sozinho/)).toBeNull());
});

test("um material novo é guardado em Meu negócio", async () => {
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /^Meu negócio/ }));
  fireEvent.click(await screen.findByRole("button", { name: "Adicionar material" }));
  fireEvent.change(await screen.findByLabelText("Nome do material"), { target: { value: "Meu site" } });
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Guardar" }).disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Link ou texto"), { target: { value: "https://exemplo.com" } });
  clicar("Guardar");
  await waitFor(() => expect(enviados("material.salvar")).toEqual([{ id: null, material: { titulo: "Meu site", quando: "", texto: "https://exemplo.com", arquivo: null } }]));
  await screen.findByText("Material guardado.");
});

test("reabrir o assistente não repete a pergunta pronta", async () => {
  render(<App />);
  const semana = await screen.findByRole("region", { name: "Semana passada" });
  fireEvent.click(within(semana).getByRole("button", { name: "Conversar sobre ela" }));
  await waitFor(() => expect(enviados("assistente.dizer")).toHaveLength(1));
  clicar("Fechar assistente");
  clicar("Assistente");
  await screen.findByLabelText("Mensagem para o assistente");
  await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
  expect(enviados("assistente.dizer")).toHaveLength(1);
});

test("voltar à conversa durante o envio não deixa enviar de novo", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  const ze = { ...dia.respostas[0]!, sugestao: { ...contrato["resposta.gerar"].resultado, duvidas: [], texto: "Custa R$ 1.500." } };
  const outra = { ...dia.respostas[0]!, id: 40, empresaId: 8, empresa: "Corá" };
  respostas["hoje.abrir"] = { ...dia, aparelho: conectado, respostas: [ze, outra], respondidas: [] };
  const normal = window.ipc!;
  window.ipc = { postMessage(c) {
    const p = JSON.parse(c) as Pedido;
    if (p.metodo === "resposta.enviar") { pedidos.push(p); return; } // o WhatsApp ainda não confirmou
    normal.postMessage(c);
  } };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /Barbearia do Zé/ }));
  clicar("Enviar");
  await screen.findByRole("button", { name: "Enviando…" });
  fireEvent.click(screen.getByRole("button", { name: /Corá/ }));
  await screen.findByLabelText("Resposta para Corá");
  fireEvent.click(screen.getByRole("button", { name: /Barbearia do Zé/ }));
  await screen.findByLabelText("Resposta para Barbearia do Zé");
  expect(screen.getByRole<HTMLButtonElement>("button", { name: /^(Enviar|Enviando…)$/ }).disabled).toBe(true);
});

test("salvar Meu negócio não apaga o que o assistente acabou de cadastrar", async () => {
  await ir("Meu negócio");
  await screen.findByLabelText("Seu nome");
  const m = contrato["meuNegocio.abrir"].resultado;
  respostas["meuNegocio.abrir"] = { ...m, perguntas: [...m.perguntas, { pergunta: "Faz loja virtual?", resposta: "Sim" }] };
  act(() => { window.dispatchEvent(new Event("crm:mudou")); });
  await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
  escrever("Seu nome", "Ana Lima");
  clicar("Salvar");
  await waitFor(() => expect(enviados("meuNegocio.salvar")).toHaveLength(1));
  expect(JSON.stringify(enviados("meuNegocio.salvar")[0])).toContain("Faz loja virtual?");
});

test("mensagem nova do cliente não apaga a sugestão que a pessoa está ajustando", async () => {
  comSugestao({ ...contrato["resposta.gerar"].resultado, duvidas: [] });
  respostas["hoje.abrir"] = { ...(respostas["hoje.abrir"] as object), aparelho: conectado };
  render(<App />);
  const caixa = await screen.findByLabelText<HTMLTextAreaElement>(/^Resposta para /);
  fireEvent.focus(caixa);
  fireEvent.change(caixa, { target: { value: "Custa 1.500, e eu faço em 10 dias" } });
  const h = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...h, aparelho: conectado, respostas: [{ ...h.respostas[0]!, id: 60, texto: "E o prazo?", sugestao: null }] };
  act(() => { window.__receberDoApp!({ evento: "mudou" } as never); });
  await screen.findByRole("button", { name: "Sugerir resposta" });
  expect(screen.getByLabelText<HTMLTextAreaElement>(/^Resposta para /).value).toBe("Custa 1.500, e eu faço em 10 dias");
});

test("no menu do robô, a opção que leva a uma pessoa já vem escrita e só sai quando a pessoa envia", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...dia, aparelho: conectado };
  render(<App />);
  expect(await screen.findByRole("heading", { name: "Caiu no robô" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Clínica Sol.*Sugestão: 2 - Falar com atendente/ }));
  const caixa = await screen.findByLabelText<HTMLTextAreaElement>("Resposta para Clínica Sol");
  expect(caixa.value).toBe("2");
  expect(screen.getByRole("button", { name: "2 - Falar com atendente" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.queryByRole("button", { name: "Sugerir resposta" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "1 - Agendamento" }));
  expect(caixa.value).toBe("1");
  fireEvent.click(screen.getByRole("button", { name: "2 - Falar com atendente" }));
  expect(enviados("resposta.enviar")).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: "Enviar" }));
  await waitFor(() => expect(enviados("resposta.enviar")).toHaveLength(1));
  expect(enviados("resposta.enviar")[0]).toMatchObject({ id: 52, texto: "2" });
});

test("quando uma pessoa assume no lugar do robô, a conversa diz", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  respostas["hoje.abrir"] = { ...dia, robos: [], respondidas: [], respostas: [{ ...dia.respostas[0]!, assumiu: true }] };
  render(<App />);
  expect(await screen.findByText(/Parece que uma pessoa assumiu a conversa/)).toBeTruthy();
  expect(screen.getByRole("button", { name: /Barbearia do Zé.*Uma pessoa assumiu/ })).toBeTruthy();
});

test("o que a pessoa escreveu continua lá ao voltar para a conversa", async () => {
  const dia = contrato["hoje.abrir"].resultado;
  const ze = dia.respostas[0]!;
  respostas["hoje.abrir"] = { ...dia, aparelho: conectado, respostas: [ze, { ...ze, id: 40, empresaId: 8, empresa: "Corá" }], respondidas: [] };
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: /Barbearia do Zé/ }));
  fireEvent.change(await screen.findByLabelText("Resposta para Barbearia do Zé"), { target: { value: "Resposta longa" } });
  fireEvent.click(screen.getByRole("button", { name: /Corá/ }));
  await screen.findByLabelText("Resposta para Corá");
  fireEvent.click(screen.getByRole("button", { name: /Barbearia do Zé/ }));
  expect((await screen.findByLabelText<HTMLTextAreaElement>("Resposta para Barbearia do Zé")).value).toBe("Resposta longa");
});

test("o fim de um envio não tira a pessoa da mensagem que ela está editando", async () => {
  const b = { ...porAbrir, id: 9, empresaId: 9, empresa: "Bar Sul" };
  respostas["hoje.abrir"] = { ...comFila(porAbrir, b), aparelho: conectado };
  const normal = window.ipc!;
  let espera = 0;
  window.ipc = { postMessage(c) {
    const p = JSON.parse(c) as Pedido;
    if (p.metodo === "fila.enviar") { espera = p.id; return; }
    normal.postMessage(c);
  } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByLabelText("Mensagem para Clínica Sorriso");
  clicar("Enviar agora");
  fireEvent.click(screen.getByRole("button", { name: /Bar Sul/ }));
  fireEvent.change(await screen.findByLabelText("Mensagem para Bar Sul"), { target: { value: "Meu texto" } });
  await act(async () => { window.__receberDoApp!({ id: espera, resultado: null }); await new Promise((r) => setTimeout(r, 20)); });
  expect(screen.getByLabelText<HTMLTextAreaElement>("Mensagem para Bar Sul").value).toBe("Meu texto");
});

test("o ritmo do envio mostra o valor que acabou de ser salvo", async () => {
  const a = contrato["aparelho.abrir"].resultado;
  respostas["aparelho.abrir"] = { ...a, conexao: "conectado" };
  await irAjustes("Conversas");
  const campo = await screen.findByLabelText<HTMLInputElement>("Minutos entre as mensagens");
  fireEvent.focus(campo);
  fireEvent.change(campo, { target: { value: "25" } });
  respostas["aparelho.abrir"] = { ...a, conexao: "conectado", ajustes: { ...a.ajustes, intervalo: 25 } };
  fireEvent.blur(campo);
  await waitFor(() => expect(enviados("aparelho.ajustar")).toHaveLength(1));
  await waitFor(() => expect(campo.value).toBe("25"));
});

test("descartar uma pelo painel mantém as outras marcadas", async () => {
  const lista = contrato["achar.listar"].resultado;
  const a = { ...lista.itens[0]!, empresaId: null, talvez: null, descartado: false };
  respostas["achar.listar"] = { ...lista, total: 3, itens: [{ ...a, id: 1, nome: "Um" }, { ...a, id: 2, nome: "Dois" }, { ...a, id: 3, nome: "Tres" }] };
  await ir("Achar empresas");
  fireEvent.click(await screen.findByLabelText("Marcar Um"));
  clicar("Dois");
  fireEvent.click(await screen.findByRole("button", { name: "Descartar esta" }));
  await waitFor(() => expect(enviados("achar.descartar")).toHaveLength(1));
  await screen.findByText("Empresa descartada.");
  expect(screen.getByLabelText<HTMLInputElement>("Marcar Um").checked).toBe(true);
});

test("dá para responder sem IA e sem o WhatsApp conectado, e o que foi enviado fica registrado", async () => {
  render(<App />);
  const caixa = await screen.findByLabelText<HTMLTextAreaElement>("Resposta para Barbearia do Zé");
  naoVale("Enviei");
  expect(enviados("evento.registrar")).toEqual([]);
  fireEvent.change(caixa, { target: { value: "Custa R$ 900" } });
  clicar("Abrir no WhatsApp");
  await waitFor(() => expect(enviados("resposta.abrir")).toEqual([{ id: 50, texto: "Custa R$ 900" }]));
  clicar("Enviei");
  await waitFor(() => expect(enviados("evento.registrar")).toMatchObject([{ empresaId: 5, tipo: "mensagemEnviada", texto: "Custa R$ 900" }]));
  await waitFor(() => expect(caixa.value).toBe(""));
});

test("a resposta que a pessoa escreveu continua lá ao trocar de tela, e se a IA falhar", async () => {
  render(<App />);
  fireEvent.change(await screen.findByLabelText("Resposta para Barbearia do Zé"), { target: { value: "Meu texto" } });
  clicar("Empresas");
  clicar(/^Hoje/);
  falhar["resposta.gerar"] = "A IA não respondeu.";
  fireEvent.click(await screen.findByRole("button", { name: "Sugerir resposta" }));
  await screen.findByText("A IA não respondeu.");
  await waitFor(() => expect(screen.getByLabelText<HTMLTextAreaElement>("Resposta para Barbearia do Zé").value).toBe("Meu texto"));
});

test("o texto mudado na fila é guardado quando a pessoa passa para outra mensagem", async () => {
  respostas["hoje.abrir"] = comFila(porAbrir, { ...porAbrir, id: 9, empresaId: 9, empresa: "Bar Sul" });
  render(<App />);
  await aba(/^Mensagens/);
  fireEvent.change(await screen.findByLabelText("Mensagem para Clínica Sorriso"), { target: { value: "Oi, Ana" } });
  clicar(/Bar Sul/);
  await screen.findByLabelText("Mensagem para Bar Sul");
  await waitFor(() => expect(enviados("fila.escrever")).toEqual([{ id: 1, texto: "Oi, Ana" }]));
});

test("aprovar várias mostra o texto de cada uma antes do botão", async () => {
  const uma = { ...porAbrir, impedimento: null, texto: "Oi, Clínica" };
  respostas["hoje.abrir"] = { ...comFila(uma, { ...uma, id: 9, empresaId: 9, empresa: "Bar Sul", texto: "Oi, Bar" }), aparelho: { ...conectado, ligado: true } };
  render(<App />);
  await aba(/^Mensagens/);
  clicar("Aprovar as 2");
  const janela = within(await screen.findByRole("dialog"));
  janela.getByText("Oi, Clínica");
  janela.getByText("Oi, Bar");
  expect(enviados("fila.aprovar")).toEqual([]);
  fireEvent.click(janela.getByRole("button", { name: "Aprovar as 2" }));
  await waitFor(() => expect(enviados("fila.aprovar")).toEqual([{ ids: [1, 9], aprovar: true }]));
});

test("a tarefa mais para frente abre ao clicar, e a apagada volta com Desfazer", async () => {
  render(<App />);
  await aba(/^Tarefas/);
  screen.getByRole("heading", { name: "Mais para frente" });
  clicar(/^Perguntar do contrato/);
  await screen.findByRole("heading", { level: 2, name: "Perguntar do contrato" });
  clicar("Apagar tarefa");
  fireEvent.click(await screen.findByRole("button", { name: "Desfazer" }));
  await waitFor(() => expect(enviados("tarefa.voltar")).toHaveLength(1));
  expect(enviados("tarefa.apagar")).toEqual([{ id: 4 }]);
});

test("Esc com texto por salvar pergunta antes de fechar a janela", async () => {
  await ir("Empresas");
  clicar("Nova empresa");
  escrever("Nome", "Floricultura");
  fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true, bubbles: false }));
  fireEvent.click(await screen.findByRole("button", { name: "Continuar escrevendo" }));
  expect(screen.getByLabelText<HTMLInputElement>("Nome").value).toBe("Floricultura");
  fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true, bubbles: false }));
  fireEvent.click(await screen.findByRole("button", { name: "Descartar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(enviados("empresa.salvar")).toEqual([]);
});

test("o modelo de campanha serve a qualquer ofício e apresenta o negócio", async () => {
  await ir("Campanhas");
  clicar("Nova campanha");
  const textos = screen.getAllByRole<HTMLTextAreaElement>("textbox").map((t) => t.value).join("\n");
  expect(textos).toContain("{negocio}");
  expect(textos).not.toMatch(/\bsites?\b|[ao] \{empresa\}|conseguiu ver/i);
});

test("as marcadas que o filtro esconde também entram, e a tela diz quantas são", async () => {
  const lista = contrato["achar.listar"].resultado;
  const a = { ...lista.itens[0]!, empresaId: null, talvez: null };
  respostas["achar.listar"] = { ...lista, total: 2, itens: [{ ...a, id: 1, nome: "Um" }, { ...a, id: 2, nome: "Dois" }] };
  await ir("Achar empresas");
  fireEvent.click(await screen.findByLabelText("Marcar Um"));
  respostas["achar.listar"] = { ...lista, total: 1, itens: [{ ...a, id: 2, nome: "Dois" }] };
  fireEvent.change(screen.getByLabelText("Mostrar"), { target: { value: "semSite" } });
  await waitFor(() => expect(screen.queryByLabelText("Marcar Um")).toBeNull());
  screen.getByText(/1 marcada, 1 fora deste filtro/);
  clicar("Adicionar às empresas");
  await screen.findByLabelText("Campanha");
  clicar("Adicionar à campanha");
  await waitFor(() => expect(enviados("achar.adicionar")).toMatchObject([{ ids: [1] }]));
});

test("o que mudou por fora não é salvo por cima sem perguntar", async () => {
  await ir("Meu negócio");
  await screen.findByLabelText("Seu nome");
  escrever("Seu nome", "Ana Lima");
  const m = contrato["meuNegocio.abrir"].resultado;
  respostas["meuNegocio.abrir"] = { ...m, perguntas: [...m.perguntas, { pergunta: "Faz loja virtual?", resposta: "Sim" }] };
  act(() => { window.dispatchEvent(new Event("crm:mudou")); });
  await screen.findByText(/mudaram em outro lugar/);
  expect(screen.getByLabelText<HTMLInputElement>("Seu nome").value).toBe("Ana Lima");
  clicar("Salvar");
  fireEvent.click(await screen.findByRole("button", { name: "Salvar por cima" }));
  await waitFor(() => expect(enviados("meuNegocio.salvar")).toHaveLength(1));
});

test("apagar um contato pergunta antes", async () => {
  await abrirCliente();
  fireEvent.click(screen.getAllByRole("button", { name: /^Editar (telefone|contato|\(|\+)/ })[0]!);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar este contato" }));
  expect(enviados("canal.apagar")).toEqual([]);
  fireEvent.click(await screen.findByRole("button", { name: "Apagar contato" }));
  await waitFor(() => expect(enviados("canal.apagar")).toHaveLength(1));
});

test("a nota parte do que a pessoa vende, mostra o efeito e só muda ao salvar", async () => {
  const a = contrato["achar.abrir"].resultado;
  const sistemas = { ...a.pesos, semSite: 0, soRede: 0, siteRuim: 0, bemAvaliada: 3, antiga: 2 };
  respostas["achar.abrir"] = { ...a, modelos: [...a.modelos, { nome: "Sistemas", pesos: sistemas }] };
  respostas["achar.previaDaNota"] = [{ id: 9, nome: "Loja Antiga", nota: 88, motivos: [{ texto: "No mercado desde 2010", pontos: 20 }], antes: 12 }];
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Nota" }));
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Sites" }).checked).toBe(true);
  fireEvent.click(screen.getByRole("radio", { name: "Sistemas" }));
  const previa = await screen.findByRole("region", { name: "Quem viria primeiro" });
  await within(previa).findByText("Loja Antiga");
  expect(previa.textContent).toContain("Sobe 11");
  await waitFor(() => expect(enviados("achar.previaDaNota").at(-1)).toEqual({ busca: 1, pesos: sistemas }));

  fireEvent.change(screen.getByLabelText("Tem nota abaixo de 4"), { target: { value: "-1" } });
  expect(screen.getByRole<HTMLInputElement>("radio", { name: "Sistemas" }).checked).toBe(false);
  expect(enviados("achar.salvarPesos")).toEqual([]);
  clicar("Salvar");
  await waitFor(() => expect(enviados("achar.salvarPesos")).toEqual([{ pesos: { ...sistemas, malAvaliada: -1 } }]));
});

/** O jsdom não mede nem desenha: o mapa aparece sem ruas, com as empresas e os botões. */
function comMapa() {
  localStorage.setItem("achar.vista", "mapa");
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  vi.stubGlobal("matchMedia", () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  return () => {
    localStorage.clear();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  };
}

test("o mapa só liga depois de a pessoa ler o que sai do computador", async () => {
  const desfazer = comMapa();
  const e = contrato["app.estado"].resultado;
  respostas["app.estado"] = { ...e, preferencias: { ...e.preferencias, verMapa: false } };
  await ir("Achar empresas");
  await screen.findByText(/Nomes, telefones e a sua busca não vão para ele/);
  expect(screen.queryByRole("application")).toBeNull();
  clicar("Ligar o mapa");
  await waitFor(() => expect(enviados("preferencias.salvar")).toEqual([{ verMapa: true }]));
  desfazer();
});

test("no mapa, a empresa abre um cartão, é marcada pelo teclado e vai para a mesma janela de adicionar", async () => {
  const desfazer = comMapa();
  await ir("Achar empresas");
  const mapa = await screen.findByRole("application");
  const ponto = await within(mapa).findByRole("button", { name: /^Clínica Sorriso, nota/ });
  expect(enviados("achar.listar").at(-1)).toMatchObject({ noMapa: true, aproximadas: false, limite: 2000 });
  fireEvent.keyDown(ponto, { key: " " });
  expect(ponto.getAttribute("aria-label")).toContain("Marcada");
  fireEvent.click(ponto);
  const cartao = within(mapa).getByRole("region", { name: "Clínica Sorriso" });
  expect(within(cartao).getByRole("button", { name: "Desmarcar" })).toBeTruthy();
  fireEvent.click(within(cartao).getByRole("button", { name: "Ver detalhes" }));
  expect(screen.getByText("Por que esta nota")).toBeTruthy();
  clicar("Fechar painel");
  fireEvent.keyDown(within(mapa).getByRole("button", { name: "Ver detalhes" }), { key: "Escape" });
  expect(within(mapa).queryByRole("region", { name: "Clínica Sorriso" })).toBeNull();
  clicar("Adicionar");
  await screen.findByRole("heading", { name: "Adicionar 1 empresa?" });
  desfazer();
});

test("quem não tem posição é encontrado a partir do mapa, e o crédito abre a página do mapa", async () => {
  const desfazer = comMapa();
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "1 sem posição" }));
  await waitFor(() => expect(enviados("achar.listar").at(-1)).toMatchObject({ filtro: "semPosicao", noMapa: false }));
  // Sem espaço para os dois, a lista toma o lugar do mapa.
  expect(screen.queryByRole("application")).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "Mapa" }));
  fireEvent.click(await screen.findByRole("button", { name: /OpenStreetMap/ }));
  expect(enviados("achar.abrirCredito")).toEqual([{}]);
  desfazer();
});

test("as empresas da Receita só vão para o mapa quando a pessoa pede, depois de saber o que baixa", async () => {
  const desfazer = comMapa();
  const lista = contrato["achar.listar"].resultado;
  await ir("Achar empresas");
  fireEvent.click(await screen.findByRole("button", { name: "Mostrar mais pelo CEP" }));
  const quadro = screen.getByRole("region", { name: "Posição pelo CEP" });
  expect(quadro.textContent).toContain("O IBGE recebe o seu endereço de internet e a cidade");
  expect(enviados("achar.baixarCeps")).toEqual([]);

  respostas["achar.listar"] = { ...lista, ceps: { estado: "baixando", baixados: 1_000_000, bytes: 1_900_000, erro: null } };
  fireEvent.click(within(quadro).getByRole("button", { name: "Baixar" }));
  await screen.findByText(/1,0 de 1,9 MB/);
  expect(enviados("achar.baixarCeps")).toEqual([{ busca: 1 }]);

  const a = lista.itens[0]!;
  respostas["achar.listar"] = { ...lista, semPosicao: 0, peloCep: 1, ceps: { estado: "pronto", baixados: 0, bytes: 0, erro: null }, itens: [{ ...a, aproximada: true, posicao: { lat: -16.68, lon: -49.25 }, empresaId: null }] };
  await act(async () => { window.dispatchEvent(new Event("crm:mudou")); });
  await screen.findByRole("button", { name: /Posição aproximada/ });
  expect(enviados("achar.listar").at(-1)).toMatchObject({ aproximadas: true });
  clicar("Esconder as do CEP");
  await waitFor(() => expect(enviados("achar.listar").at(-1)).toMatchObject({ aproximadas: false }));
  expect(screen.getByRole("button", { name: "Mostrar 1 pelo CEP" })).toBeTruthy();
  desfazer();
});

test("a mensagem enviada diz se foi entregue ou lida", async () => {
  const ficha = contrato["empresa.abrir"].resultado;
  const enviada = (id: number, texto: string, m: object) => ({ ...ficha.eventos[0]!, id, tipo: "mensagemEnviada", texto, ...m });
  respostas["empresa.abrir"] = { ...ficha, eventos: [
    enviada(93, "Terceira", {}), enviada(92, "Segunda", { entregueEm: "2026-12-23T10:00:00Z" }), enviada(91, "Primeira", { entregueEm: "2026-12-23T10:00:00Z", lidaEm: "2026-12-23T10:05:00Z" }),
  ] };
  render(<App />);
  const painel = within(await screen.findByRole("region", { name: "Resposta" }));
  const balao = async (texto: string) => (await painel.findByText(texto)).parentElement!.textContent;
  expect(await balao("Primeira")).toMatch(/Lida$/);
  expect(await balao("Segunda")).toMatch(/Entregue$/);
  expect(await balao("Terceira")).not.toMatch(/Lida|Entregue/);
});

test("quem muda bastante o texto da IA pode guardar o seu como exemplo", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const daIa = "Olá! O nosso site custa R$ 1.500 e fica pronto em dez dias.";
  const sugestao = { texto: daIa, fatos: [], duvidas: [], parar: false, decisoes: [], material: null, original: null };
  respostas["hoje.abrir"] = { ...hoje, aparelho: conectado, respostas: [{ ...hoje.respostas[0]!, pediuParar: false, sugestao }] };
  render(<App />);
  const campo = await screen.findByLabelText<HTMLTextAreaElement>(/^Resposta para/);
  // Uma vírgula não ensina nada.
  fireEvent.change(campo, { target: { value: daIa.replace(" e fica", ", e fica") } });
  clicar("Enviar");
  await waitFor(() => expect(enviados("resposta.enviar")).toHaveLength(1));
  await waitFor(() => expect(campo.value).toBe(""));
  expect(screen.queryByText(/Você mudou o texto da IA/)).toBeNull();

  const meu = "Opa, tudo bem? Sai por R$ 1.500, em dez dias. Topa conversar amanhã cedo?";
  fireEvent.change(campo, { target: { value: meu } });
  clicar("Enviar");
  await screen.findByText(/Você mudou o texto da IA/);
  expect(enviados("meuNegocio.guardarExemplo")).toEqual([]);
  clicar("Guardar");
  await waitFor(() => expect(enviados("meuNegocio.guardarExemplo")).toEqual([{ texto: meu }]));
  await screen.findByText(/Guardado em Meu negócio/);
});

test("o freio avisa em Hoje, e quem envia uma por uma continua podendo", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const motivo = "nenhuma das últimas 30 empresas respondeu. Mude a primeira mensagem ou o público antes de continuar";
  respostas["hoje.abrir"] = { ...comFila(porAbrir), aparelho: { ...conectado, ligado: false, travado: motivo, freio: true } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByText(/O envio parou: nenhuma das últimas 30/);
  await screen.findByRole("button", { name: "Enviar agora" });
  cleanup();

  respostas["hoje.abrir"] = { ...hoje, aparelho: { ...conectado, conexao: "desligado", alerta: motivo } };
  render(<App />);
  await aba(/^Mensagens/);
  await screen.findByText(/As mensagens não estão dando certo: nenhuma/);
  clicar("Entendi");
  await waitFor(() => expect(enviados("aparelho.entendi")).toHaveLength(1));
});

test("com número novo, a pessoa vê quantas podem sair hoje", async () => {
  respostas["aparelho.abrir"] = { ...conectado, limiteDeHoje: 4, ajustes: { ...conectado.ajustes, devagarDesde: "2026-12-20T10:00:00Z" } };
  await irAjustes("Conversas");
  await screen.findByText(/Hoje, até 4/);
  fireEvent.click(screen.getByLabelText("Começar devagar, com um número novo"));
  await waitFor(() => expect(enviados("aparelho.ajustar")).toMatchObject([{ ajustes: { devagarDesde: null } }]));
});

test("os exemplos de resposta aparecem em Meu negócio e podem ser retirados", async () => {
  await ir("Meu negócio");
  const secao = within(await screen.findByRole("region", { name: "Exemplos de resposta" }));
  secao.getByLabelText("Exemplo 1");
  fireEvent.click(secao.getByRole("button", { name: "Retirar o exemplo 1" }));
  clicar("Salvar");
  await waitFor(() => expect(enviados("meuNegocio.salvar")).toMatchObject([{ negocio: { exemplos: [] } }]));
});

test("cada tarefa concluída continua com a sua volta, e a falha só sai quando a pessoa fecha", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    render(<App />);
    await screen.findByRole("navigation");
    const avisar = (texto: string) => act(() => { window.__receberDoApp!({ evento: "aviso", texto } as never); });
    fireEvent.click(await screen.findByRole("button", { name: "Empresas" }));
    fireEvent.click(await screen.findByRole("button", { name: "Pão Bom" }));
    const caixas = await screen.findAllByRole("checkbox", { name: /^Concluir: / });
    fireEvent.click(caixas[0]!);
    expect(await screen.findAllByRole("button", { name: "Desfazer" })).toHaveLength(1);
    fireEvent.click(caixas[0]!);
    await waitFor(() => expect(screen.getAllByRole("button", { name: "Desfazer" })).toHaveLength(2));
    avisar("Não deu certo");
    avisar("Não deu certo");
    expect(screen.getAllByText("Não deu certo")).toHaveLength(1);

    // Fora do Sondar, o tempo não corre.
    fireEvent.blur(window);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(screen.getAllByRole("button", { name: "Desfazer" })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole("button", { name: "Desfazer" })[0]!);
    await waitFor(() => expect(enviados("tarefa.concluir").at(-1)).toMatchObject({ feita: false }));
    fireEvent.focus(window);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(screen.queryByRole("button", { name: "Desfazer" })).toBeNull();
    expect(screen.getByText("Não deu certo").closest("[role=alert]")).toBeTruthy();
    clicar("Fechar aviso");
    expect(screen.queryByText("Não deu certo")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a cidade aparece sem acento, e Enter só troca o texto depois das setas", async () => {
  respostas["achar.abrir"] = { ...contrato["achar.abrir"].resultado, buscas: [] };
  respostas["achar.opcoes"] = { ramos: ["Padarias"], cidades: ["Aparecida de Goiânia, GO", "Goianinha, RN", "Goiânia, GO", "São Paulo, SP"] };
  await ir("Achar empresas");
  const campo = await screen.findByRole<HTMLInputElement>("combobox", { name: "Cidade" });
  // O jsdom não abre popover, e dá a lista como escondida.
  const nomes = () => screen.queryAllByRole("option", { hidden: true }).map((o) => o.textContent);
  fireEvent.change(campo, { target: { value: "goiani" } });
  expect(nomes()).toEqual(["Goiânia, GO", "Goianinha, RN", "Aparecida de Goiânia, GO"]);
  expect(fireEvent.keyDown(campo, { key: "Enter" })).toBe(true);
  expect(campo.value).toBe("goiani");
  fireEvent.keyDown(campo, { key: "ArrowDown" });
  expect(campo.getAttribute("aria-activedescendant")).toBe(screen.getAllByRole("option", { hidden: true })[0]!.id);
  expect(fireEvent.keyDown(campo, { key: "Enter" })).toBe(false);
  expect(campo.value).toBe("Goiânia, GO");
  expect(nomes()).toEqual([]);
  fireEvent.change(campo, { target: { value: "sao pa" } });
  fireEvent.click(screen.getByRole("option", { name: "São Paulo, SP", hidden: true }));
  expect(campo.value).toBe("São Paulo, SP");
  fireEvent.change(campo, { target: { value: "xyz" } });
  expect(screen.getByText("Nenhuma cidade com esse nome")).toBeTruthy();
  fireEvent.keyDown(campo, { key: "Escape" });
  expect(screen.queryByText("Nenhuma cidade com esse nome")).toBeNull();
});

test("Ctrl P abre a empresa por cima da tela, e Enter espera a procura chegar", async () => {
  await ir("Funil");
  const abrirBusca = async () => {
    fireEvent.keyDown(window, { key: "p", ctrlKey: true });
    return screen.findByRole("combobox", { name: "Ir para" });
  };
  let campo = await abrirBusca();
  fireEvent.change(campo, { target: { value: "oficina" } });
  fireEvent.keyDown(campo, { key: "Enter" });
  await waitFor(() => expect(enviados("empresa.abrir").at(-1)).toEqual({ id: 1 }));
  expect(enviados("empresas.listar").at(-1)).toMatchObject({ busca: "oficina" });
  expect(screen.queryByRole("combobox", { name: "Ir para" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Funil", hidden: true })).toBeTruthy();

  respostas["empresas.listar"] = { total: 0, itens: [], cidades: [] };
  campo = await abrirBusca();
  fireEvent.change(campo, { target: { value: "negocio" } });
  await waitFor(() => expect(within(screen.getByRole("listbox", { name: "Resultados" })).getAllByRole("option").map((o) => o.textContent)).toEqual(["Meu negócio"]));
  fireEvent.keyDown(campo, { key: "Enter" });
  expect(await screen.findByLabelText("Nome do negócio")).toBeTruthy();

  campo = await abrirBusca();
  fireEvent.click(screen.getByRole("option", { name: "Nova tarefa" }));
  expect(await screen.findByRole("dialog", { name: "Nova tarefa" })).toBeTruthy();
});

test("o título da coluna ordena as empresas, e clicar de novo inverte", async () => {
  await ir("Empresas");
  const coluna = async (nome: string) => screen.findByRole("columnheader", { name: nome });
  expect((await coluna("Empresa")).getAttribute("aria-sort")).toBe("ascending");
  clicar("Próxima tarefa");
  await waitFor(() => expect(enviados("empresas.listar").at(-1)).toMatchObject({ ordem: "proximaTarefa", descendente: false }));
  clicar("Próxima tarefa");
  await waitFor(() => expect(enviados("empresas.listar").at(-1)).toMatchObject({ ordem: "proximaTarefa", descendente: true }));
  expect((await coluna("Próxima tarefa")).getAttribute("aria-sort")).toBe("descending");
  expect((await coluna("Empresa")).getAttribute("aria-sort")).toBeNull();
});

const comModo = (muda: object = {}) => ({ ...conectado, modo: { ...conectado.modo, ligado: true, desde: "2026-12-27T10:00:00Z", agora: "Nada para responder agora", ...muda } });

test("o modo automático começa desligado e só liga depois de explicar", async () => {
  respostas["aparelho.abrir"] = conectado;
  respostas["app.estado"] = { ...contrato["app.estado"].resultado, preferencias: { ...contrato["app.estado"].resultado.preferencias, responderComIa: false } };
  respostas["preferencias.salvar"] = { ...contrato["app.estado"].resultado.preferencias, responderComIa: true };
  await irAjustes("Conversas");
  const chave = await screen.findByRole("switch", { name: "A IA responde os clientes sozinha" });
  expect((chave as HTMLInputElement).checked).toBe(false);
  expect(screen.queryByRole("switch", { name: "Responder a qualquer hora" })).toBeNull();
  fireEvent.click(chave);
  const janela = await screen.findByRole("dialog", { name: "Deixar a IA responder sozinha" });
  within(janela).getByText(/Ninguém lê antes de sair/);
  within(janela).getByText(/ela diz que é um assistente automático/);
  expect(enviados("aparelho.ligarModo")).toEqual([]);
  respostas["aparelho.abrir"] = comModo({ hoje: 2 });
  fireEvent.click(await within(janela).findByRole("button", { name: /Ligar|Entendi|Permitir/ }));
  await waitFor(() => expect(enviados("aparelho.ligarModo")).toEqual([{ ligar: true }]));
  expect(enviados("preferencias.salvar")).toEqual([{ responderComIa: true }]);
  await screen.findByText(/ela já respondeu 2 vezes/);
  fireEvent.click(screen.getByRole("switch", { name: "Responder a qualquer hora" }));
  const { porConversa, porDia, campanhas } = conectado.modo;
  await waitFor(() => expect(enviados("aparelho.ajustarModo")).toEqual([{ modo: { porConversa, porDia, campanhas, aQualquerHora: true } }]));
  fireEvent.click(screen.getByRole("switch", { name: "A IA responde os clientes sozinha" }));
  await waitFor(() => expect(enviados("aparelho.ligarModo")).toEqual([{ ligar: true }, { ligar: false }]));
});

test("em Hoje, a pessoa vê o que a IA faz, assume e devolve a conversa", async () => {
  const hoje = contrato["hoje.abrir"].resultado;
  const base = { ...hoje.respostas[0]!, pediuParar: false, saindo: null, sugestao: null };
  const com = (r: object) => { respostas["hoje.abrir"] = { ...hoje, aparelho: comModo(), respostas: [{ ...base, ...r }], robos: [], respondidas: [] }; };
  com({ daIa: true });
  render(<App />);
  await screen.findByText("IA respondendo sozinha.");
  // Enquanto a IA cuida, não há caixa nem botões de resposta.
  expect(screen.queryByLabelText(/^Resposta para/)).toBeNull();
  com({ assumida: true });
  fireEvent.click(await screen.findByRole("button", { name: "Assumir a conversa" }));
  await waitFor(() => expect(enviados("conversa.assumir")).toEqual([{ empresaId: base.empresaId, assumir: true }]));
  com({ passada: "O cliente quer negociar o preço" });
  fireEvent.click(await screen.findByRole("button", { name: "Devolver para a IA" }));
  await screen.findByText(/A IA deixou com você: O cliente quer negociar o preço/);
  expect(enviados("conversa.assumir")).toHaveLength(2);
  // Com pergunta, o campo de responder toma o lugar do aviso.
  com({ passada: "falta você decidir. Aceita dar desconto?", sugestao: { texto: "Vou ver e te falo.", original: "Vou ver e te falo.", fatos: [], decisoes: [], parar: false, material: null, duvidas: [{ pergunta: "Aceita dar desconto?", decisao: true }] } });
  window.__receberDoApp!({ evento: "mudou" } as never);
  await screen.findByLabelText("Aceita dar desconto?");
  escrever("Aceita dar desconto?", "Só à vista, 10%");
  expect(screen.queryByText(/falta você decidir/)).toBeNull();
  clicar("Ajustar a resposta");
  await waitFor(() => expect(enviados("resposta.gerar")).toHaveLength(1));
  clicar("Desligar");
  await waitFor(() => expect(enviados("aparelho.ligarModo")).toEqual([{ ligar: false }]));
});

test("a versão nova aparece no menu, leva ao lugar de baixar e some quando a pessoa desliga", async () => {
  await ir("Empresas");
  expect(screen.queryByRole("button", { name: /Versão nova/ })).toBeNull();
  act(() => window.__receberDoApp!({ evento: "versao", nova: "9.1.0" }));
  clicar("Versão nova: 9.1.0");
  expect(await screen.findByText("A 9.1.0 já saiu")).toBeTruthy();
  clicar("Abrir a página para baixar");
  await waitFor(() => expect(enviados("versao.abrir")).toEqual([{}]));
  fireEvent.click(screen.getByRole("switch", { name: "Avisar quando sair versão nova" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: /Versão nova/ })).toBeNull());
  expect(screen.queryByText("A 9.1.0 já saiu")).toBeNull();
  expect(enviados("preferencias.salvar")).toEqual([{ avisarVersao: false }]);
});
