import { afterEach, expect, test, vi } from "vitest";
import contrato from "../../contrato/ponte.json";
import { pedir, type Metodos } from "./ponte";

// O TypeScript exige todos os métodos aqui; o teste confere que são os mesmos do contrato.
const METODOS: Record<keyof Metodos, true> = {
  "app.estado": true, "versao.abrir": true,
  "teste.entrar": true,
  "teste.sair": true,
  "preferencias.salvar": true,
  "pasta.abrir": true,
  "copia.criar": true,
  "copia.listar": true,
  "copia.restaurar": true,
  "copia.escolherPasta": true,
  "dados.exportar": true,
  "hoje.abrir": true,
  "empresas.listar": true,
  "empresa.abrir": true,
  "arquivo.ver": true, "arquivo.abrir": true, "audio.ouvir": true,
  "material.listar": true,
  "material.salvar": true,
  "material.apagar": true,
  "material.mostrar": true,
  "audio.juntar": true,
  "audio.tentar": true,
  "voz.situacao": true,
  "voz.baixar": true,
  "voz.parar": true,
  "voz.remover": true,
  "empresa.salvar": true,
  "empresa.apagar": true,
  "empresa.juntar": true,
  "empresa.abrirSite": true,
  "empresa.bloquear": true,
  "empresa.conferirCnpj": true,
  "achar.abrir": true,
  "achar.opcoes": true,
  "achar.atividades": true,
  "achar.iniciar": true,
  "achar.parar": true,
  "achar.listar": true,
  "achar.baixarCeps": true,
  "achar.pararCeps": true,
  "achar.abrirCredito": true,
  "achar.adicionar": true,
  "achar.descartar": true,
  "achar.juntar": true,
  "achar.separar": true,
  "achar.apagarBusca": true,
  "achar.acompanhar": true,
  "achar.verNovas": true,
  "achar.salvarPesos": true,
  "achar.previaDaNota": true,
  "achar.abrirLink": true,
  "contato.salvar": true,
  "contato.apagar": true,
  "canal.salvar": true,
  "canal.apagar": true,
  "canal.abrir": true,
  "funil.abrir": true,
  "regras.abrir": true,
  "regras.salvar": true,
  "resultados.abrir": true,
  "etapas.salvar": true,
  "negocio.salvar": true,
  "negocio.mover": true,
  "negocio.fechar": true,
  "negocio.reabrir": true,
  "negocio.apagar": true,
  "evento.registrar": true,
  "evento.apagar": true,
  "evento.encerrar": true,
  "campanha.listar": true,
  "campanha.salvar": true,
 
  "campanha.pausar": true,
  "campanha.apagar": true,
  "campanha.candidatas": true,
  "campanha.adicionar": true,
  "campanha.empresas": true,
  "fila.escrever": true,
  "captura.sugerir": true,
  "whatsapp.mostrar": true,
  "conversa.ligar": true,
  "empresa.resumo": true, "empresa.ondeParou": true,
  "evento.marcarAutomatica": true,
  "fila.gerar": true, "resposta.gerar": true, "resposta.escrever": true, "resposta.abrir": true,
  "fila.abrir": true,
  "fila.enviei": true,
  "fila.semWhatsapp": true,
  "fila.adiar": true,
  "fila.pular": true,
  "fila.desfazer": true,
  "assistente.abrir": true,
  "assistente.dizer": true,
  "assistente.parar": true,
  "assistente.limpar": true,
  "assistente.decidir": true,
  "semana.fechar": true,
  "resposta.enviar": true, "resposta.conferir": true, "numero.resolver": true, "fila.enviar": true, "fila.aprovar": true, "fila.naoSaiu": true,
  "aparelho.abrir": true, "aparelho.conectar": true, "aparelho.desconectar": true, "aparelho.ajustar": true, "aparelho.ligarEnvio": true, "aparelho.entendi": true, "aparelho.ligarModo": true, "aparelho.ajustarModo": true, "conversa.assumir": true,
  "consulta.situacao": true,
  "consulta.ligar": true,
  "consulta.trocar": true,
  "ia.entrar": true,
  "ia.abrirPagina": true,
  "ia.guardarChave": true,
  "ia.apagarChave": true,
  "ia.situacao": true,
  "meuNegocio.abrir": true,
  "meuNegocio.salvar": true,
  "meuNegocio.guardarExemplo": true,
  "tarefa.salvar": true,
  "tarefa.concluir": true,
  "tarefa.apagar": true,
  "tarefa.voltar": true,
  "importacao.ler": true,
  "importacao.executar": true,
};

afterEach(() => {
  delete window.ipc;
  vi.useRealTimers();
});

test("a interface conhece exatamente os métodos do contrato", () => {
  expect(Object.keys(METODOS).sort()).toEqual(Object.keys(contrato).sort());
});

test("cada resposta chega ao pedido certo, mesmo fora de ordem", async () => {
  const enviados: { id: number; metodo: string }[] = [];
  window.ipc = { postMessage: (c) => enviados.push(JSON.parse(c) as (typeof enviados)[number]) };
  const a = pedir("copia.criar", {});
  const b = pedir("pasta.abrir", { qual: "dados" });
  expect(enviados.map((e) => e.metodo)).toEqual(["copia.criar", "pasta.abrir"]);
  window.__receberDoApp!({ id: enviados[1]!.id, erro: "sem pasta" });
  window.__receberDoApp!({ id: enviados[0]!.id, resultado: { arquivo: "x.db", rotulo: "manual", criadaEm: "2026-12-23T10:00:00-03:00" } });
  await expect(a).resolves.toMatchObject({ arquivo: "x.db" });
  await expect(b).rejects.toThrow("sem pasta");
});

test("sem resposta, o pedido termina com erro em vez de esperar para sempre", async () => {
  vi.useFakeTimers();
  window.ipc = { postMessage: () => {} };
  const p = expect(pedir("app.estado", {})).rejects.toThrow("demorou");
  await vi.advanceTimersByTimeAsync(60_000);
  await p;
});
