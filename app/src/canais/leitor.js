// Lê a conversa aberta no WhatsApp Web e devolve um texto JSON. Só olha: não clica, não digita, não rola, não guarda
// nada na página e não chama o app. Quem pergunta é o app, e a resposta é tratada como dado de fora.
// Os nomes das partes da página ficam todos aqui. O mapa delas foi conferido em docs públicos de outubro de 2026.
(() => {
  const VERSAO = 1;
  const MAXIMO = 60;
  const TEXTO = 4000;
  const limpo = (t) => (t ?? "").replace(/[\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, "").trim();
  const curto = (t, n) => limpo(t).slice(0, n);
  const fim = (estado, resto) => JSON.stringify({ versao: VERSAO, estado, idioma: document.documentElement.lang || null, ...resto });

  const painel = document.querySelector("#main");
  if (!painel) {
    if (document.querySelector('#pane-side, [data-testid="wa-web-main-screen"]')) return fim("semConversa");
    if (document.querySelector('canvas[aria-label], [data-ref], [data-testid="qrcode"]')) return fim("semLogin");
    return fim("carregando");
  }

  const topo = painel.querySelector('[data-testid="conversation-header"], header');
  const titulo = topo?.querySelector('[data-testid="conversation-info-header-chat-title"], span[dir="auto"][title], span[dir="auto"]');
  const nome = curto(titulo?.getAttribute("title") || titulo?.textContent, 200);

  // Fora das citações: a mensagem citada tem nome e texto de outra pessoa.
  const proprios = (el, css) => [...el.querySelectorAll(css)].filter((e) => !e.closest('[data-testid="quoted-message"], [aria-label="Quoted message"], [aria-label="Mensagem citada"]'));

  const escrever = painel.querySelector('[data-testid="conversation-compose-box-input"], footer [contenteditable="true"]');
  const grupo =
    /\b(grupo|group)\b/i.test(escrever?.getAttribute("aria-label") ?? "") ||
    proprios(painel, '[data-testid="author"]').length > 0;
  if (grupo) return fim("grupo");

  const lista = painel.querySelector('[data-testid="conversation-panel-messages"]') ?? painel;
  const area = lista.getBoundingClientRect();
  // Só a mensagem de fora: dentro dela pode haver outras partes com o mesmo atributo.
  const linhas = [...lista.querySelectorAll("[data-id]")].filter((e) => !e.parentElement?.closest("[data-id]"));

  const lado = (linha) => {
    const sinais = [];
    const tem = (css) => proprios(linha, css).length > 0;
    // O tique de entrega só aparece no que a pessoa mandou.
    if (tem('[data-icon^="msg-check"], [data-icon^="msg-dblcheck"], [data-icon="msg-time"], [data-icon^="status-"]')) sinais.push("enviada");
    // Visto em dezembro de 2026: o nome do tique aparece como texto, ao lado da hora: "14:37wds-ic-read".
    if (/wds-ic-(read|delivered|sent|pending)/.test(proprios(linha, '[data-testid="msg-meta"]')[0]?.textContent ?? "")) sinais.push("enviada");
    if (tem('[data-icon="tail-out"]')) sinais.push("enviada");
    if (tem('[data-icon="tail-in"]')) sinais.push("recebida");
    const balao = linha.querySelector('[data-testid="msg-container"]')?.getBoundingClientRect();
    if (balao && balao.width > 0 && area.width > 0) {
      const esquerda = balao.left - area.left;
      const direita = area.right - balao.right;
      // Balão largo encosta nos dois lados: aí a posição não prova nada.
      if (Math.abs(esquerda - direita) > area.width * 0.1) sinais.push(esquerda < direita ? "recebida" : "enviada");
    }
    const diferentes = new Set(sinais);
    return { lado: diferentes.size === 1 ? sinais[0] : null, sinais: sinais.length };
  };

  const tipo = (linha, texto) => {
    const tem = (css) => proprios(linha, css).length > 0;
    if (tem('[data-icon="ptt-status"], [data-testid="ptt-status"], [data-icon^="audio-"]')) return "audio";
    if (tem('[data-testid="image-thumb"], [data-testid="video-thumb"]')) return "imagem";
    if (tem('[data-testid="document-thumb"]')) return "documento";
    return texto ? "texto" : "outro";
  };

  // Nem toda mensagem diz a própria data: arquivos nunca dizem, e as de texto às vezes não. Vale então o separador de dia
  // acima dela ou a última data lida. Sem nenhum dos dois, a data fica em branco.
  const DIA = /^(hoje|ontem|(segunda|terça|quarta|quinta|sexta)-feira|sábado|domingo|today|yesterday|(mon|tues|wednes|thurs|fri|satur|sun)day|\d{1,2}\/\d{1,2}\/\d{2,4})$/i;
  const lidas = new Set(linhas.slice(-MAXIMO));
  let dia = null;
  let fechadas = 0;
  const mensagens = [];
  for (const linha of lista.querySelectorAll("[data-id], span, div")) {
    if (!lidas.has(linha)) {
      const separador = linha.children.length || linha.closest("[data-id]") ? "" : limpo(linha.textContent);
      if (DIA.test(separador)) dia = separador;
      continue;
    }
    // Longe da tela o WhatsApp esvazia a linha.
    if (linha.closest('[data-virtualized="true"]') || linha.querySelector('[data-virtualized="true"]')) {
      fechadas++;
      continue;
    }
    // Aviso do sistema ("mensagens protegidas") não tem balão.
    if (!linha.querySelector('[data-testid="msg-container"], [data-pre-plain-text]')) continue;
    const corpo = proprios(linha, '[data-testid="selectable-text"], span.selectable-text')[0];
    const texto = curto(corpo?.innerText ?? corpo?.textContent, TEXTO);
    const antes = proprios(linha, "[data-pre-plain-text]")[0] ?? linha.querySelector("[data-pre-plain-text]");
    // "[14:32, 23/12/2026] Ana Lima: "
    const partes = /^\[([^\]]{1,40})\]\s?([\s\S]*?):\s*$/.exec(limpo(antes?.getAttribute("data-pre-plain-text")));
    const data = /\d{1,2}\/\d{1,2}\/\d{2,4}/.exec(partes?.[1] ?? "")?.[0];
    if (data) dia = data;
    mensagens.push({
      codigo: curto(linha.getAttribute("data-id"), 200),
      ...lado(linha),
      dia,
      hora: /\d{1,2}:\d{2}(\s?[ap]\.?m\b\.?)?/i.exec(limpo(proprios(linha, '[data-testid="msg-meta"]')[0]?.textContent))?.[0] ?? null,
      autor: partes ? curto(partes[2], 200) : null,
      tipo: tipo(linha, texto),
      texto,
    });
  }

  // Sem sinal próprio, vale o nome, se ele aparece sempre do mesmo lado.
  const lados = new Map();
  for (const m of mensagens) {
    if (m.autor && m.lado) lados.set(m.autor, new Set([...(lados.get(m.autor) ?? []), m.lado]));
  }
  for (const m of mensagens) {
    const conhecido = m.autor && lados.get(m.autor);
    if (!m.lado && m.sinais === 0 && conhecido?.size === 1) m.lado = [...conhecido][0];
    delete m.sinais;
  }
  // Há mensagens na página, mas nenhuma parte conhecida nelas: o WhatsApp mudou.
  if (linhas.length > fechadas && mensagens.length === 0 && linhas.length >= 3) return fim("mudou", { linhas: linhas.length });
  return fim("conversa", { nome, linhas: linhas.length, fechadas, mensagens });
})()
