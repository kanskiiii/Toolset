// Checks the translations: every language has the same texts with the same changing parts, and `t` puts them together well.
import assert from "node:assert/strict";
import fs from "node:fs";
import { createServer } from "vite";

const [pl, ru] = ["pl", "ru"].map((l) => JSON.parse(fs.readFileSync(new URL(`../src/lang/${l}.json`, import.meta.url), "utf8")));
assert.deepEqual(Object.keys(pl), Object.keys(ru));
const parts = (text) => new Set([...text.matchAll(/\{(\d)/g)].map((m) => m[1]));
for (const words of [pl, ru]) {
  for (const [from, to] of Object.entries(words)) {
    assert(to.trim(), `Nothing for "${from}"`);
    assert(parts(to).isSubsetOf(parts(from)), `"${to}" asks for a part that "${from}" does not have`);
    for (const [, forms] of to.matchAll(/\{\d:([^}]*)\}/g)) assert.equal(forms.split("|").length, 3, `"${to}" needs one, few and many`);
  }
}

globalThis.document = { documentElement: {} };
const vite = await createServer({ server: { middlewareMode: true, hmr: false, watch: null }, appType: "custom", logLevel: "error" });
try {
  const { speak, t } = await vite.ssrLoadModule("/src/lang.ts");
  const file = "E:\\Settings\\My report, final.txt";
  assert.equal(t("Settings"), "Settings");
  await speak("pl");
  const files = (n) => t(`${n} files`);
  assert.deepEqual([1, 2, 5, 12, 22].map(files), ["1 plik", "2 pliki", "5 plików", "12 plików", "22 pliki"]);
  assert.equal(files("1 234"), "1 234 pliki");
  assert.equal(t(" Settings "), " Ustawienia ");
  assert.equal(t(t("Settings")), "Ustawienia");
  assert.equal(t("Germany"), "Niemcy");
  assert.equal(t("Windows Search: A service crashed. Windows usually starts it again."), `Windows Search: ${t("A service crashed. Windows usually starts it again.")}`);
  assert.equal(t("a.exe (2 times), b.exe (5 times)"), "a.exe (2 razy), b.exe (5 razy)");
  assert.equal(t("16 GB DDR4 Lexar LD4BU016G-3600WG at 3600 MT/s"), "16 GB DDR4 Lexar LD4BU016G-3600WG, 3600 MT/s");
  assert.equal(t("Board: 3 W, 2%. Your allowance for the board, memory, drives and fans"), `${t("Board")}: 3 W, 2%. ${t("Your allowance for the board, memory, drives and fans")}`);
  assert.equal(t(file), file);
  await speak("ru");
  assert.deepEqual([1, 2, 5, 11, 21].map(files), ["1 файл", "2 файла", "5 файлов", "11 файлов", "21 файл"]);
  assert.equal(t("12.5 GB/s"), "12.5 ГБ/с");
  await speak("en");
  assert.equal(t("Settings"), "Settings");
} finally {
  await vite.close();
}
console.log(`${Object.keys(pl).length} texts in each language, all fine`);
