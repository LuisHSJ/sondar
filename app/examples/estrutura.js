// Descreve como a conversa aberta é montada, sem conteúdo: letras viram "a", algarismos viram "9". Só olha.
(() => {
  const forma = (t) => (t ?? "").trim().slice(0, 60).replace(/\p{L}/gu, "a").replace(/\p{N}/gu, "9").replace(/\s+/g, " ");
  // Só nomes de partes da página. Códigos, nomes de arquivo e rótulos com gente ficam de fora.
  const nome = (v) => (/^[a-z][a-z_-]{1,40}$/i.test(v ?? "") ? v : forma(v));
  const partes = (raiz) => {
    const contas = new Map();
    for (const e of [raiz, ...raiz.querySelectorAll("*")]) {
      for (const a of e.attributes) {
        if (!a.name.startsWith("data-") && a.name !== "role") continue;
        const chave = `${a.name}=${a.name === "data-pre-plain-text" ? forma(a.value) : nome(a.value)}`;
        contas.set(chave, (contas.get(chave) ?? 0) + 1);
      }
      if (e.localName === "title") contas.set(`svg:${nome(e.textContent)}`, 1);
    }
    return [...contas].map(([k, n]) => (n > 1 ? `${k} x${n}` : k)).join("; ");
  };
  const principal = document.querySelector("#main");
  if (!principal) return "sem conversa";
  const saida = ["ESTRUTURA"];
  const topo = principal.querySelector('[data-testid="conversation-header"], header');
  if (topo) {
    saida.push(`topo: ${partes(topo)}`);
    saida.push(`textos do topo: ${[...topo.querySelectorAll("span")].filter((e) => !e.children.length).map((e) => forma(e.textContent)).join(" | ")}`);
  }
  const lista = principal.querySelector('[data-testid="conversation-panel-messages"]') ?? principal;
  const linhas = [...lista.querySelectorAll("[data-id]")].filter((e) => !e.parentElement?.closest("[data-id]"));
  saida.push(`mensagens: ${linhas.length}, com data no texto: ${lista.querySelectorAll("[data-pre-plain-text]").length}, em [role=row]: ${linhas.filter((e) => e.closest('[role="row"]')).length}`);
  for (const l of linhas.slice(-8)) saida.push(`mensagem: ${partes(l)}`);
  // Separadores de dia: folhas fora das mensagens.
  const dias = /^(hoje|ontem|(segunda|terça|quarta|quinta|sexta)-feira|sábado|domingo|\d{1,2}\/\d{1,2}\/\d{2,4})$/i;
  for (const e of lista.querySelectorAll("span, div")) {
    const t = e.textContent.trim();
    if (e.children.length || e.closest("[data-id]") || !t) continue;
    const seguinte = linhas.findIndex((l) => e.compareDocumentPosition(l) & Node.DOCUMENT_POSITION_FOLLOWING);
    saida.push(`fora das mensagens: ${dias.test(t) ? `DIA ${/\d/.test(t) ? forma(t) : t}` : forma(t)} (antes da mensagem ${seguinte})`);
  }
  return saida.join("\n");
})()
