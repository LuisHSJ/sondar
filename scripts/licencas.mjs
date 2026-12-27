// Junta em um arquivo o texto das licenças de tudo que vai dentro do instalador. Para se faltar algum ou se houver GPL.
// Uso: node scripts/licencas.mjs <pasta de saída>
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const raiz = dirname(dirname(fileURLToPath(import.meta.url)));
const app = join(raiz, "app");
const interface_ = join(raiz, "interface");
// Os textos que os pacotes não trazem, guardados à mão: <nome do pacote>.txt.
const guardados = join(raiz, "instalador", "licencas");
const LICENCA = /^(licen[cs]e|copying|copyright|notice|unlicense)/i;
const ALVO = "x86_64-pc-windows-msvc";

function guardado(nome) {
  const arquivo = join(guardados, `${nome}.txt`);
  return existsSync(arquivo) ? [readFileSync(arquivo, "utf8").replaceAll("\r\n", "\n").trim()] : [];
}

const cargo = (...a) => execFileSync("cargo", a, { cwd: app, encoding: "utf8", maxBuffer: 1 << 28 });

function textos(pasta) {
  if (!existsSync(pasta)) return [];
  return readdirSync(pasta, { withFileTypes: true, recursive: true })
    .filter((f) => f.isFile() && LICENCA.test(f.name) && !/\.(rs|js|ts|json|toml|py)$/i.test(f.name) && !/node_modules|[\\/](tests?|examples?|benches)([\\/]|$)/.test(f.parentPath.slice(pasta.length)))
    .map((f) => readFileSync(join(f.parentPath, f.name), "utf8").replaceAll("\r\n", "\n").trim())
    .filter(Boolean);
}

/** Só o que entra no executável: as ferramentas de montagem e de teste ficam de fora. */
function doRust() {
  const usados = new Set(cargo("tree", "--locked", "-e", "normal", "--target", ALVO, "--prefix", "none", "-f", "{p}").split("\n").map((l) => l.split(" ").slice(0, 2).join(" ")));
  const pacotes = JSON.parse(cargo("metadata", "--locked", "--format-version", "1", "--filter-platform", ALVO)).packages
    .filter((p) => p.source && usados.has(`${p.name} v${p.version}`))
    .map((p) => ({ nome: p.name, versao: p.version, licenca: p.license ?? "", onde: p.repository ?? "", textos: [...textos(dirname(p.manifest_path)), ...guardado(p.name)] }));
  // Pacotes do mesmo projeto costumam trazer o texto só em um deles.
  for (const p of pacotes.filter((x) => x.textos.length === 0)) {
    const irmao = p.onde && pacotes.find((x) => x.textos.length > 0 && x.licenca === p.licenca && projeto(x.onde) === projeto(p.onde));
    if (irmao) p.textos = irmao.textos;
  }
  return pacotes;
}

const projeto = (url) => url.toLowerCase().replace(/\.git$/, "").split("/").slice(0, 5).join("/");

function daInterface() {
  const trava = JSON.parse(readFileSync(join(interface_, "package-lock.json"), "utf8")).packages;
  return Object.entries(trava).filter(([caminho, p]) => caminho && !p.dev && !p.optional).map(([caminho, p]) => ({
    nome: caminho.replace(/^.*node_modules\//, ""), versao: p.version, licenca: p.license ?? "", onde: "", textos: textos(join(interface_, caminho)),
  }));
}

const todos = [...doRust(), ...daInterface()];
// O decodificador de áudio é um porte do Opus, e a licença dele pede o aviso.
todos.push({ nome: "Opus", versao: "", licenca: "BSD-3-Clause", onde: "https://opus-codec.org", textos: guardado("opus") });

// O Sondar é MIT: uma biblioteca só sob GPL ou AGPL mudaria a licença do que é distribuído.
const fechadas = todos.filter((p) => /GPL/i.test(p.licenca) && !/ OR |\//i.test(p.licenca));
if (fechadas.length > 0) {
  console.error(`Não cabem em um projeto MIT:\n${fechadas.map((p) => `${p.nome} ${p.versao} · ${p.licenca}`).join("\n")}`);
  process.exit(1);
}

const faltam = todos.filter((p) => p.textos.length === 0);
if (faltam.length > 0) {
  console.error(`Falta o texto da licença de ${faltam.length}. Guarde cada um em instalador/licencas/<nome>.txt:\n${faltam.map((p) => `${p.nome} ${p.versao} · ${p.licenca} · ${p.onde}`).join("\n")}`);
  process.exit(1);
}

// O mesmo texto serve a dezenas de pacotes: aparece uma vez, com a lista de quem o usa.
const porTexto = new Map();
for (const p of todos) {
  for (const t of new Set(p.textos)) porTexto.set(t, [...(porTexto.get(t) ?? []), `${p.nome} ${p.versao}`.trim()]);
}
const risco = "=".repeat(80);
const lista = todos.map((p) => `${p.nome} ${p.versao} (${p.licenca})${p.onde ? `\n    ${p.onde}` : ""}`).sort((a, b) => a.localeCompare(b));
const saida = process.argv[2];
mkdirSync(saida, { recursive: true });
writeFileSync(join(saida, "LICENCAS-DE-TERCEIROS.txt"), [
  "Licenças de terceiros incluídas no Sondar",
  "As da biblioteca padrão do Rust estão em LICENCAS-DO-RUST.html, e as do motor de transcrição, em voz\\licenses.",
  "O código dos pacotes sob MPL 2.0, como a symphonia, está no endereço de cada um, na versão indicada, e em https://crates.io.",
  lista.join("\n"),
  ...[...porTexto].map(([texto, quem]) => `${risco}\n${quem.join(", ")}\n${risco}\n\n${texto}`),
].join("\n\n") + "\n");
// A do Rust já vem pronta com o compilador.
const rust = execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim();
copyFileSync(join(rust, "share", "doc", "rust", "COPYRIGHT-library.html"), join(saida, "LICENCAS-DO-RUST.html"));
console.log(`${todos.length} pacotes, ${porTexto.size} textos.`);
