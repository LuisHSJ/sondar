// Os pedaços do mapa na memória. O app baixa e guarda no computador: a página só pede para ele.
import { lerPedaco, type Pedaco } from "./pedaco";

export interface Endereco { z: number; x: number; y: number }
const JUNTOS = 4;
const NA_MEMORIA = 90;
const chave = ({ z, x, y }: Endereco) => `${z}/${x}/${y}`;

export class Ruas {
  #tem = new Map<string, Pedaco<Path2D>>();
  #falharam = new Set<string>();
  #vindo = new Set<string>();
  #querem: string[] = [];
  #fim = false;

  constructor(private readonly mudou: () => void) {}

  /** Nulo: não veio. Indefinido: ainda vem. */
  pegar(e: Endereco): Pedaco<Path2D> | null | undefined {
    const k = chave(e);
    const p = this.#tem.get(k);
    if (p) {
      // O usado agora vai para o fim da fila de quem sai da memória.
      this.#tem.delete(k);
      this.#tem.set(k, p);
      return p;
    }
    return this.#falharam.has(k) ? null : undefined;
  }

  /** O que a tela precisa agora, do mais importante ao menos. O que ela não quer mais deixa de ser pedido. */
  querer(quais: readonly Endereco[]) {
    this.#querem = quais.map(chave).filter((k) => !this.#tem.has(k) && !this.#falharam.has(k));
    this.#andar();
  }

  get falhou() {
    return this.#falharam.size > 0;
  }

  tentar() {
    this.#falharam.clear();
    this.mudou();
  }

  fechar() {
    this.#fim = true;
  }

  #andar() {
    for (const k of this.#querem) {
      if (this.#vindo.size >= JUNTOS) return;
      if (this.#vindo.has(k)) continue;
      this.#vindo.add(k);
      void this.#buscar(k);
    }
  }

  async #buscar(k: string) {
    try {
      const r = await fetch(`/mapa/${k}`);
      if (!r.ok) throw new Error(String(r.status));
      this.#tem.set(k, lerPedaco(new Uint8Array(await r.arrayBuffer()), () => new Path2D()));
      if (this.#tem.size > NA_MEMORIA) this.#tem.delete(this.#tem.keys().next().value!);
    } catch {
      this.#falharam.add(k);
    }
    this.#vindo.delete(k);
    this.#querem = this.#querem.filter((q) => q !== k);
    if (this.#fim) return;
    this.#andar();
    this.mudou();
  }
}
