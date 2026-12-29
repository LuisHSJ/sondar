// Como os dados aparecem na tela, e a volta do dinheiro digitado para centavos.

export function telefone(valor: string): string {
  const br = /^55(\d{2})(\d{4,5})(\d{4})$/.exec(valor);
  return br ? `(${br[1]}) ${br[2]}-${br[3]}` : `+${valor}`;
}

export function cnpj(valor: string): string {
  const p = /^(.{2})(.{3})(.{3})(.{4})(.{2})$/.exec(valor);
  return p ? `${p[1]}.${p[2]}.${p[3]}/${p[4]}-${p[5]}` : valor;
}

const REAIS = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "BRL" });
const REAIS_INTEIROS = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "BRL", maximumFractionDigits: 0 });

export function dinheiro(centavos: number): string {
  return (centavos % 100 === 0 ? REAIS_INTEIROS : REAIS).format(centavos / 100);
}

export function dinheiroParaCampo(centavos: number | null): string {
  return centavos === null ? "" : (centavos / 100).toFixed(2).replace(".", ",").replace(/,00$/, "");
}

/** "1.500,50", "R$ 1500" e "1500.5" viram centavos. Vazio é null; o que não dá para entender é undefined. */
export function centavos(digitado: string): number | null | undefined {
  const t = digitado.replace(/R\$|\s/g, "");
  if (t === "") return null;
  const comMilhar = /^\d{1,3}(\.\d{3})+(,\d{1,2})?$/.test(t);
  const normal = comMilhar ? t.replaceAll(".", "").replace(",", ".") : t.replace(",", ".");
  if (!/^\d{1,12}(\.\d{1,2})?$/.test(normal)) return undefined;
  return Math.round(Number(normal) * 100);
}

/** AAAA-MM-DD no horário da pessoa. */
export function diaLocal(data = new Date()): string {
  const dois = (n: number) => String(n).padStart(2, "0");
  return `${data.getFullYear()}-${dois(data.getMonth() + 1)}-${dois(data.getDate())}`;
}

export function daquiA(dias: number, desde = new Date()): string {
  return diaLocal(new Date(desde.getFullYear(), desde.getMonth(), desde.getDate() + dias));
}

const DIA = new Intl.DateTimeFormat("pt-BR", { weekday: "short", day: "numeric", month: "short" });
const DIA_ANO = new Intl.DateTimeFormat("pt-BR", { day: "numeric", month: "short", year: "numeric" });
const SEMANA = new Intl.DateTimeFormat("pt-BR", { weekday: "short" });
const HORA = new Intl.DateTimeFormat("pt-BR", { hour: "2-digit", minute: "2-digit" });

/** 2026-11-20 vira 20/11/2026. */
export function data(valor: string): string {
  return valor.split("-").reverse().join("/");
}

export function dia(valor: string, agora = new Date()): string {
  if (valor === daquiA(0, agora)) return "hoje";
  if (valor === daquiA(1, agora)) return "amanhã";
  if (valor === daquiA(-1, agora)) return "ontem";
  const [a, m, d] = valor.split("-").map(Number) as [number, number, number];
  return (a === agora.getFullYear() ? DIA : DIA_ANO).format(new Date(a, m - 1, d));
}

/** "hoje", "amanhã" ou "em 3 dias". O que já passou sai hoje. */
export function daquiQuanto(valor: string, agora = new Date()): string {
  const [a, m, d] = valor.split("-").map(Number) as [number, number, number];
  const faltam = Math.round((Date.UTC(a, m - 1, d) - Date.UTC(agora.getFullYear(), agora.getMonth(), agora.getDate())) / 86_400_000);
  return faltam <= 0 ? "hoje" : faltam === 1 ? "amanhã" : `em ${faltam} dias`;
}

/** "seg., 28/12", para caber em botão. */
export function diaCurto(valor: string): string {
  const [a, m, d] = valor.split("-").map(Number) as [number, number, number];
  return `${SEMANA.format(new Date(a, m - 1, d))}, ${data(valor).slice(0, 5)}`;
}

export function quando(instante: string, agora = new Date()): string {
  const data = new Date(instante);
  return `${dia(diaLocal(data), agora)}, ${HORA.format(data)}`;
}

/** Para a lista, onde sobra pouco espaço: "14:32", "ontem", "seg." ou "21/12". */
export function quandoCurto(instante: string, agora = new Date()): string {
  const quando = new Date(instante);
  const doDia = diaLocal(quando);
  if (doDia === daquiA(0, agora)) return HORA.format(quando);
  if (doDia === daquiA(-1, agora)) return "ontem";
  if (doDia > daquiA(-7, agora) && doDia < daquiA(0, agora)) return SEMANA.format(quando);
  return doDia.slice(0, 4) === diaLocal(agora).slice(0, 4) ? data(doDia).slice(0, 5) : data(doDia);
}

export function dias(n: number): string {
  return n === 1 ? "1 dia" : `${n} dias`;
}

export const semAcento = (texto: string) => texto.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

/** Só letras e números, para comparar o que a pessoa digitou: "Goiânia, GO" vira "goiania go". */
export const simples = (texto: string) => semAcento(texto).replace(/[^\p{L}\p{N}]+/gu, " ").trim();

/** As opções que batem com o que foi digitado: primeiro as que começam com ele e, entre essas, a mais curta. */
export function parecidas(opcoes: readonly { nome: string; simples: string }[], digitado: string, maximo = 8): string[] {
  const q = simples(digitado);
  const peso = (s: string) => (s.startsWith(q) ? 0 : s.includes(` ${q}`) ? 1 : s.includes(q) ? 2 : 3);
  return opcoes.map((o) => ({ nome: o.nome, peso: peso(o.simples) }))
    .filter((o) => o.peso < 3)
    .sort((a, b) => a.peso - b.peso || a.nome.length - b.nome.length || a.nome.localeCompare(b.nome, "pt-BR"))
    .slice(0, maximo)
    .map((o) => o.nome);
}

export function plural(n: number, um: string, varios: string): string {
  return `${n.toLocaleString("pt-BR")} ${n === 1 ? um : varios}`;
}
