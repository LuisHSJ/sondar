// Desenha as ruas. A tela é coberta por quadros, cada um desenhado uma vez no tamanho exato e depois só movido:
// arrastar o mapa não redesenha nada.
import { LADO, nosLimites, tamanho, type Ponto, type Vista } from "./conta";
import { MEDIDA, TRACOS, type Pedaco, type Traco } from "./pedaco";
import { Ruas, type Endereco } from "./ruas";

interface Quadro { tela: HTMLCanvasElement; z: number; x: number; y: number; faltou: boolean }
interface Nomes { tela: HTMLCanvasElement; vista: Vista }
/** O que a busca já consultou. A área de agora se mexe, e por isso fica fora do desenho: é a `.onda` do Mapa. */
export interface Areas { pontos: readonly Ponto[]; raio: number }

/** O detalhe máximo dos pedaços. Mais perto que isso, o mesmo desenho aumenta. */
const FUNDO = 14;
/** Quanto os nomes passam da tela, para arrastar sem escrever de novo. */
const BEIRA = 180;
const PARADO = 130;
const SUAVE = 260;

const mesma = (p: Vista, q: Vista) => p.x === q.x && p.y === q.y && p.z === q.z;

type Cores = Record<"fundo" | "agua" | "verde" | "rua" | "forte" | "casca" | "nome" | "halo" | "area", string>;

export class Desenho {
  vista: Vista;
  largura = 0;
  altura = 0;
  areas: Areas | null = null;
  comRuas: boolean;
  #ruas: Ruas;
  #quadros = new Map<string, Quadro>();
  /** A aproximação para a qual os quadros são feitos. Só muda quando o movimento para. */
  #zDosQuadros: number;
  #nomes: Nomes | null = null;
  #cores: Cores | null = null;
  #pedido = 0;
  #animacao = 0;
  /** Para onde o mapa está andando sozinho. */
  #destino: Vista | null = null;
  #relogio = 0;
  #falhou = false;
  readonly #calmo = matchMedia("(prefers-reduced-motion: reduce)");
  readonly #escuro = matchMedia("(prefers-color-scheme: dark)");

  constructor(
    private readonly tela: HTMLCanvasElement,
    vista: Vista,
    comRuas: boolean,
    /** `parou`: a aproximação não está mais mudando. */
    private readonly aoMover: (parou: boolean) => void,
    private readonly aoFalhar: (falhou: boolean) => void,
  ) {
    this.vista = vista;
    this.#zDosQuadros = vista.z;
    this.comRuas = comRuas;
    this.#ruas = new Ruas(() => {
      this.#nomes = null;
      if (this.#ruas.falhou !== this.#falhou) this.aoFalhar(this.#falhou = this.#ruas.falhou);
      this.pintar();
    });
    this.#escuro.addEventListener("change", this.#outroTema);
    // Os nomes escritos antes de a letra chegar sairiam com outra.
    void document.fonts?.ready.then(() => { this.#nomes = null; this.pintar(); });
  }

  fechar() {
    cancelAnimationFrame(this.#pedido);
    cancelAnimationFrame(this.#animacao);
    clearTimeout(this.#relogio);
    this.#escuro.removeEventListener("change", this.#outroTema);
    this.#ruas.fechar();
  }

  #outroTema = () => {
    this.#cores = null;
    this.#quadros.clear();
    this.#nomes = null;
    this.pintar();
  };

  tentar() {
    for (const [k, q] of this.#quadros) if (q.faltou) this.#quadros.delete(k);
    this.#ruas.tentar();
  }

  medir(largura: number, altura: number) {
    this.largura = largura;
    this.altura = altura;
    this.#nomes = null;
    this.#desenhar();
  }

  pintar() {
    this.#pedido ||= requestAnimationFrame(() => this.#desenhar());
  }

  /** Onde um ponto do mundo aparece na tela. */
  naTela(p: Ponto): Ponto {
    const s = tamanho(this.vista.z);
    return { x: (p.x - this.vista.x) * s + this.largura / 2, y: (p.y - this.vista.y) * s + this.altura / 2 };
  }

  noMundo(p: Ponto): Ponto {
    const s = tamanho(this.vista.z);
    return { x: this.vista.x + (p.x - this.largura / 2) / s, y: this.vista.y + (p.y - this.altura / 2) / s };
  }

  parar() {
    cancelAnimationFrame(this.#animacao);
    this.#destino = null;
  }

  ir(para: Vista, suave = true) {
    const fim = { x: Math.min(1, Math.max(0, para.x)), y: Math.min(1, Math.max(0, para.y)), z: nosLimites(para.z) };
    // Durante a busca, o mesmo lugar é pedido a cada resposta do app: não recomeça o caminho nem redesenha.
    if (suave && this.#destino && mesma(this.#destino, fim)) return;
    this.parar();
    const de = this.vista;
    if (mesma(de, fim)) return;
    if (!suave || this.#calmo.matches) return this.#mudar(fim);
    this.#destino = fim;
    const inicio = performance.now();
    const passo = () => {
      const t = Math.min(1, (performance.now() - inicio) / SUAVE);
      const f = 1 - (1 - t) ** 3;
      this.#mudar(t === 1 ? fim : { x: de.x + (fim.x - de.x) * f, y: de.y + (fim.y - de.y) * f, z: de.z + (fim.z - de.z) * f });
      // Já está na hora de desenhar: esperar o próximo quadro deixaria as ruas atrás das empresas.
      this.#desenhar();
      if (t < 1) this.#animacao = requestAnimationFrame(passo);
      else this.#destino = null;
    };
    passo();
  }

  /** Aproxima sem tirar do lugar o que está neste ponto da tela. */
  aproximar(quanto: number, em: Ponto, suave = true) {
    const alvo = this.noMundo(em);
    const z = nosLimites(this.vista.z + quanto);
    const s = tamanho(z);
    this.ir({ x: alvo.x - (em.x - this.largura / 2) / s, y: alvo.y - (em.y - this.altura / 2) / s, z }, suave);
  }

  #mudar(v: Vista) {
    const outraAltura = v.z !== this.vista.z;
    this.vista = v;
    if (outraAltura) {
      clearTimeout(this.#relogio);
      this.#relogio = window.setTimeout(() => {
        this.#zDosQuadros = this.vista.z;
        this.#nomes = null;
        this.aoMover(true);
        this.pintar();
      }, PARADO);
    }
    this.aoMover(false);
    this.pintar();
  }

  #ler(): Cores {
    const estilo = getComputedStyle(this.tela);
    const cor = (n: string) => estilo.getPropertyValue(`--m-${n}`).trim();
    return this.#cores ??= {
      fundo: cor("fundo"), agua: cor("agua"), verde: cor("verde"), rua: cor("rua"), forte: cor("rua-forte"),
      casca: cor("casca"), nome: cor("nome"), halo: cor("halo"), area: cor("area"),
    };
  }

  #desenhar() {
    cancelAnimationFrame(this.#pedido);
    this.#pedido = 0;
    const { largura: l, altura: a, tela } = this;
    const c = tela.getContext("2d");
    if (!c || l === 0 || a === 0) return;
    const d = devicePixelRatio || 1;
    const lar = Math.round(l * d);
    const alt = Math.round(a * d);
    if (tela.width !== lar || tela.height !== alt) {
      tela.width = lar;
      tela.height = alt;
    }
    const cores = this.#ler();
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.fillStyle = cores.fundo;
    c.fillRect(0, 0, lar, alt);
    if (this.comRuas) this.#porQuadros(c, d, cores);
    if (this.areas) this.#porAreas(c, d, cores, this.areas);
    if (this.comRuas) this.#porNomes(c, d, cores);
  }

  #porQuadros(c: CanvasRenderingContext2D, d: number, cores: Cores) {
    const { largura: l, altura: a, vista: v } = this;
    const z = this.#zDosQuadros;
    const s = tamanho(v.z);
    const lado = LADO / tamanho(z);
    const [meioX, meioY] = [l / 2 / s, a / 2 / s];
    // Os da tela e mais um pouco em volta, do centro para fora.
    const precisa: { k: string; i: number; j: number; perto: number; visivel: boolean }[] = [];
    if (Math.abs(v.z - z) < 1.5) {
      const beira = lado * 0.4;
      for (let i = Math.floor((v.x - meioX - beira) / lado); i * lado < v.x + meioX + beira; i++) {
        for (let j = Math.floor((v.y - meioY - beira) / lado); j * lado < v.y + meioY + beira; j++) {
          const visivel = (i + 1) * lado > v.x - meioX && i * lado < v.x + meioX && (j + 1) * lado > v.y - meioY && j * lado < v.y + meioY;
          precisa.push({ k: `${z}|${d}|${i}|${j}`, i, j, perto: Math.hypot((i + 0.5) * lado - v.x, (j + 0.5) * lado - v.y) + (visivel ? 0 : 1), visivel });
        }
      }
      precisa.sort((p, q) => p.perto - q.perto);
    }
    let fez = false;
    const pedir: Endereco[] = [];
    let faltam = false;
    let falta = false;
    for (const p of precisa) {
      if (this.#quadros.has(p.k)) continue;
      if (p.visivel) faltam = true;
      const pedacos = this.#pedacosDe(p.i * lado, p.j * lado, lado, z);
      pedir.push(...pedacos.filter((e) => this.#ruas.pegar(e) === undefined));
      if (pedacos.some((e) => this.#ruas.pegar(e) === undefined)) continue;
      // Um por vez: vários juntos seguram a placa de vídeo, e tudo na tela dá um tranco.
      if (fez) {
        falta = true;
        continue;
      }
      fez = true;
      this.#quadros.set(p.k, this.#fazer(pedacos, p.i * lado, p.j * lado, z, d, cores));
    }
    this.#ruas.querer(pedir);
    if (falta) this.pintar();
    // Os da aproximação anterior ficam por baixo, esticados, até os novos cobrirem a tela.
    if (!faltam && v.z === z) for (const [k, q] of this.#quadros) if (q.z !== z) this.#quadros.delete(k);
    const quais = new Set(precisa.map((p) => p.k));
    if (this.#quadros.size > 60) {
      for (const k of this.#quadros.keys()) {
        if (this.#quadros.size <= 40) break;
        if (!quais.has(k)) this.#quadros.delete(k);
      }
    }
    const em = (x: number, meio: number, tela: number) => Math.round(((x - meio) * s + tela / 2) * d);
    const por = [...this.#quadros.values()].sort((p, q) => Number(p.z === z) - Number(q.z === z));
    for (const q of por) {
      const largo = LADO / tamanho(q.z);
      const [x1, y1, x2, y2] = [em(q.x, v.x, l), em(q.y, v.y, a), em(q.x + largo, v.x, l), em(q.y + largo, v.y, a)];
      if (x2 > 0 && y2 > 0 && x1 < l * d && y1 < a * d) c.drawImage(q.tela, x1, y1, x2 - x1, y2 - y1);
    }
  }

  #pedacosDe(x: number, y: number, lado: number, z: number): Endereco[] {
    const dz = Math.max(0, Math.min(FUNDO, Math.floor(z + 0.35)));
    const n = 2 ** dz;
    const lista: Endereco[] = [];
    const ate = (v: number) => Math.min(n - 1, Math.ceil((v + lado) * n - 1e-6) - 1);
    for (let i = Math.max(0, Math.floor(x * n + 1e-6)); i <= ate(x); i++) for (let j = Math.max(0, Math.floor(y * n + 1e-6)); j <= ate(y); j++) lista.push({ z: dz, x: i, y: j });
    return lista;
  }

  /** Se o pedaço não veio, serve o de uma aproximação anterior que já está na memória. */
  #oQueTem(e: Endereco): { e: Endereco; p: Pedaco<Path2D> } | null {
    for (let k = 0; k <= 4 && e.z - k >= 0; k++) {
      const acima = { z: e.z - k, x: e.x >> k, y: e.y >> k };
      const p = this.#ruas.pegar(acima);
      if (p) return { e: acima, p };
    }
    return null;
  }

  #fazer(pedacos: Endereco[], x: number, y: number, z: number, d: number, cores: Cores): Quadro {
    const tela = document.createElement("canvas");
    tela.width = tela.height = Math.ceil(LADO * d);
    const c = tela.getContext("2d")!;
    const s = tamanho(z) * d;
    const tem = new Map(pedacos.map((e) => this.#oQueTem(e)).filter((t) => t !== null).map((t) => [`${t.e.z}/${t.e.x}/${t.e.y}`, t]));
    const quadro = { tela, z, x, y, faltou: pedacos.some((e) => !this.#ruas.pegar(e)) };
    c.fillStyle = cores.fundo;
    c.fillRect(0, 0, tela.width, tela.height);
    c.lineJoin = c.lineCap = "round";
    // A mesma camada em todos os pedaços antes da próxima: a borda de um não passa por cima da rua do outro.
    const camada = (t: Traco, cor: string, largura: number | null) => {
      for (const { e, p } of tem.values()) {
        const caminho = p.tracos[t];
        if (!caminho) continue;
        const n = 2 ** e.z;
        const k = s / n / MEDIDA;
        c.setTransform(k, 0, 0, k, (e.x / n - x) * s, (e.y / n - y) * s);
        if (largura === null) {
          c.fillStyle = cor;
          c.fill(caminho);
        } else {
          c.strokeStyle = cor;
          c.lineWidth = (largura * d) / k;
          c.stroke(caminho);
        }
      }
    };
    const perto = 2 ** (z - 14);
    const grosso = Math.max(0.5, Math.min(4, perto * 1.5));
    const [verde, agua, rio, g4, g3, g2, g1] = TRACOS;
    camada(verde!, cores.verde, null);
    camada(agua!, cores.agua, null);
    camada(rio!, cores.agua, 1.6);
    if (perto > 0.16) camada(g4!, cores.rua, grosso * (perto > 0.8 ? 2.4 : 1.1));
    camada(g3!, cores.rua, grosso * 2.2);
    camada(g2!, cores.casca, grosso * 3.4 + 1.6);
    camada(g1!, cores.casca, grosso * 4.4 + 2);
    camada(g2!, cores.forte, grosso * 3.4);
    camada(g1!, cores.forte, grosso * 4.4);
    return quadro;
  }

  #porNomes(c: CanvasRenderingContext2D, d: number, cores: Cores) {
    const { largura: l, altura: a, vista: v } = this;
    let n = this.#nomes;
    const parado = v.z === this.#zDosQuadros;
    const longe = (q: Vista) => Math.max(Math.abs(q.x - v.x), Math.abs(q.y - v.y)) * tamanho(v.z) > BEIRA;
    if (parado && (!n || n.vista.z !== v.z || longe(n.vista))) n = this.#nomes = this.#escrever(d, cores);
    if (!n) return;
    const q = 2 ** (v.z - n.vista.z);
    const s = tamanho(v.z);
    const [largo, alto] = [(l + 2 * BEIRA) * q, (a + 2 * BEIRA) * q];
    c.drawImage(n.tela, Math.round(((n.vista.x - v.x) * s + l / 2 - largo / 2) * d), Math.round(((n.vista.y - v.y) * s + a / 2 - alto / 2) * d), Math.round(largo * d), Math.round(alto * d));
  }

  #escrever(d: number, cores: Cores): Nomes {
    const v = this.vista;
    const [l, a] = [this.largura + 2 * BEIRA, this.altura + 2 * BEIRA];
    const tela = document.createElement("canvas");
    tela.width = Math.round(l * d);
    tela.height = Math.round(a * d);
    const c = tela.getContext("2d")!;
    const s = tamanho(v.z);
    c.setTransform(d, 0, 0, d, 0, 0);
    c.textAlign = "center";
    c.textBaseline = "middle";
    c.lineJoin = "round";
    c.lineWidth = 3;
    c.strokeStyle = cores.halo;
    c.fillStyle = cores.nome;
    const lado = Math.max(l, a) / s;
    const lista = this.#pedacosDe(v.x - lado / 2, v.y - lado / 2, lado, v.z).map((e) => this.#oQueTem(e)).filter((t) => t !== null);
    const na = (e: Endereco, x: number, y: number): [number, number] => {
      const n = 2 ** e.z;
      return [((e.x + x / MEDIDA) / n - v.x) * s + l / 2, ((e.y + y / MEDIDA) / n - v.y) * s + a / 2];
    };
    const usados: [number, number, number, number, string][] = [];
    const cabe = (x: number, y: number, w: number, h: number, nome: string) => {
      if (x < 0 || y < 0 || x > l || y > a) return false;
      const r = [x - w / 2 - 6, y - h, x + w / 2 + 6, y + h] as const;
      // O mesmo nome vem em vários pedaços: só volta bem longe.
      if (usados.some((u) => (r[0] < u[2] && r[2] > u[0] && r[1] < u[3] && r[3] > u[1]) || (u[4] === nome && Math.hypot((u[0] + u[2]) / 2 - x, (u[1] + u[3]) / 2 - y) < 360))) return false;
      usados.push([...r, nome]);
      return true;
    };
    const escrever = (nome: string, x: number, y: number) => {
      c.strokeText(nome, x, y);
      c.fillText(nome, x, y);
    };
    const letra = '"Geist Variable", "Segoe UI", sans-serif';
    const perto = 2 ** (v.z - 14);
    const lugares = lista.flatMap(({ e, p }) => p.lugares.map((q) => ({ e, q })))
      .filter(({ q }) => (q.tipo === "cidade" ? v.z < 12.8 : perto > 0.2 && q.ordem <= (perto > 0.7 ? 99 : perto > 0.4 ? 14 : 11)))
      .sort((p, q) => Number(q.q.tipo === "cidade") - Number(p.q.tipo === "cidade") || p.q.ordem - q.q.ordem);
    for (const { e, q } of lugares) {
      c.font = `${q.tipo === "cidade" ? "600 13px" : "500 12px"} ${letra}`;
      const [x, y] = na(e, q.x, q.y);
      if (cabe(x, y, c.measureText(q.nome).width, 13, q.nome)) escrever(q.nome, x, y);
    }
    if (perto > 0.75) {
      c.font = `11px ${letra}`;
      const ruas = lista.flatMap(({ e, p }) => p.ruas.map((r) => ({ e, r }))).sort((p, q) => q.r.comprimento - p.r.comprimento);
      for (const { e, r } of ruas) {
        const m = Math.max(1, r.pontos.length >> 1);
        if (r.pontos.length < 2) continue;
        const [x1, y1] = na(e, ...r.pontos[m - 1]!);
        const [x2, y2] = na(e, ...r.pontos[m]!);
        const largura = c.measureText(r.nome).width;
        if ((r.comprimento / MEDIDA / 2 ** e.z) * s < largura * 1.1) continue;
        let giro = Math.atan2(y2 - y1, x2 - x1);
        if (Math.abs(giro) > Math.PI / 2) giro += Math.PI;
        const [x, y] = [(x1 + x2) / 2, (y1 + y2) / 2];
        if (!cabe(x, y, Math.abs(largura * Math.cos(giro)) + 8, Math.abs((largura / 2) * Math.sin(giro)) + 9, r.nome)) continue;
        c.save();
        c.translate(x, y);
        c.rotate(giro);
        escrever(r.nome, 0, 0);
        c.restore();
      }
    }
    return { tela, vista: v };
  }

  /** Os lugares da cidade que a busca já consultou. */
  #porAreas(c: CanvasRenderingContext2D, d: number, cores: Cores, { pontos, raio }: Areas) {
    c.setTransform(d, 0, 0, d, 0, 0);
    const r = raio * tamanho(this.vista.z);
    c.strokeStyle = c.fillStyle = cores.area;
    c.lineWidth = 1;
    for (const q of pontos) {
      const p = this.naTela(q);
      c.beginPath();
      c.arc(p.x, p.y, r, 0, 7);
      c.globalAlpha = 0.07;
      c.fill();
      c.globalAlpha = 0.3;
      c.stroke();
    }
    c.globalAlpha = 1;
  }
}
