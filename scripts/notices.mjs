// Collects the licences of everything the app is built from. Run it after changing a dependency: node scripts/notices.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const crates = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path", "src-tauri/Cargo.toml"], { maxBuffer: 1 << 28 }));
const nodes = new Map(crates.resolve.nodes.map((n) => [n.id, n])), used = new Set(), todo = [crates.resolve.root];
while (todo.length) {
  const id = todo.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) todo.push(d.pkg);
}
const all = crates.packages.filter((p) => used.has(p.id) && p.id !== crates.resolve.root).map((p) => ({ name: `${p.name} ${p.version}`, license: p.license, by: p.authors.map((a) => a.replace(/\s*<.*?>/, "")).join(", "), url: p.repository, dir: dirname(p.manifest_path) }));
const lock = JSON.parse(readFileSync("package-lock.json", "utf8")).packages;
for (const [dir, p] of Object.entries(lock)) {
  if (!dir || p.dev || !existsSync(join(dir, "package.json"))) continue;
  const j = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  all.push({ name: `${j.name} ${j.version}`, license: j.license, by: typeof j.author === "string" ? j.author.replace(/\s*<.*?>/, "") : j.author?.name ?? "", url: typeof j.repository === "string" ? j.repository : j.repository?.url, dir });
}
// Only four shapes are taken from it, for src/logos.tsx, so it is no dependency.
all.push({ name: "Lobe Icons", license: "MIT", by: "LobeHub", url: "https://github.com/lobehub/lobe-icons", dir: "scripts/lobe-icons" });
// The same text is printed once, under the names of everything it covers.
const texts = new Map(), bare = [];
for (const p of all) {
  const files = readdirSync(p.dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && !/\.(rs|js|json|html)$/i.test(f));
  const found = files.map((f) => { try { return readFileSync(join(p.dir, f), "utf8").replace(/\r\n/g, "\n").trim(); } catch { return ""; } }).filter(Boolean);
  if (!found.length) bare.push(p);
  for (const t of found) texts.set(t, [...(texts.get(t) ?? []), p]);
}
const line = (p) => `  ${p.name} (${p.license ?? "see its page"})${p.by ? `, by ${p.by}` : ""}${p.url ? `, ${p.url.replace(/^git\+/, "").replace(/\.git$/, "")}` : ""}`;
const rule = "\n" + "=".repeat(78) + "\n";
writeFileSync("THIRD-PARTY-NOTICES.txt", ["Ultimate Toolset is built from the open-source software below. Thank you to everyone who made it.", ...[...texts].map(([t, who]) => `${who.map(line).join("\n")}\n\n${t}`), `These come without a licence file of their own. The licence they name applies:\n\n${bare.map(line).join("\n")}`].join(rule) + "\n");
console.log(all.length, "packages,", texts.size, "texts,", bare.length, "without a file");
