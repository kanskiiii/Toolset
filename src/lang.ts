/**
 * The app is written in English, and an English text is the key to its translation in lang/*.json. In there {0} is a part
 * that changes and {0:one|few|many} picks a word by that number. Texts pass through here on their way to the page (see
 * jsx-runtime.ts), so what a page compares and stores stays English in every language.
 */
export type Language = "en" | "pl" | "ru";
export const LANGUAGES: { id: Language; name: string }[] = [{ id: "en", name: "English" }, { id: "pl", name: "Polski" }, { id: "ru", name: "Русский" }];

type Words = Record<string, string>;
const LOADS: Record<string, () => Promise<{ default: Words }>> = { pl: () => import("./lang/pl.json"), ru: () => import("./lang/ru.json") };
const LOCALES: Record<Language, string> = { en: "en-GB", pl: "pl-PL", ru: "ru-RU" };
const UNITS: Words = { B: "Б", KB: "КБ", MB: "МБ", GB: "ГБ", TB: "ТБ", W: "Вт", Wh: "Вт·ч", kWh: "кВт·ч", Hz: "Гц", kHz: "кГц", MHz: "МГц", GHz: "ГГц", ms: "мс", s: "с", min: "мин", h: "ч", d: "д", m: "м", "m/s": "м/с", km: "км", V: "В" };

let language: Language = "en";
let words = new Map<string, string>();
let shapes: { needle: string; test: RegExp; to: string; weak: boolean }[] = [];
let forms = new Intl.PluralRules("en");
const known = new Map<string, string>();

export const spoken = () => language;
export const locale = () => LOCALES[language];

/** Reads a language's words. Only then does the app speak it. */
export async function speak(next: Language) {
  const all = Object.entries((await LOADS[next]?.())?.default ?? {});
  language = next;
  known.clear();
  words = new Map(all);
  forms = new Intl.PluralRules(next);
  if (next !== "en") {
    const [from, to] = ["en", next].map((l) => new Intl.DisplayNames(l, { type: "region" })), A = 65;
    for (let i = 0; i < 676; i++) {
      const code = String.fromCharCode(A + Math.floor(i / 26), A + (i % 26)), name = from.of(code)!;
      if (name !== code && !words.has(name)) words.set(name, to.of(code)!);
    }
  }
  shapes = all.flatMap(([from, to]) => {
    const parts = from.split(/\{\d\}/);
    const needle = parts.reduce((a, b) => (b.length > a.length ? b : a));
    // Too little to recognise: it would fit almost any text.
    if (parts.length < 2 || !/\p{L}/u.test(needle)) return [];
    return { needle, test: new RegExp(`^${parts.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("(.*?)")}$`, "s"), to, weak: from.match(/\p{L}/gu)!.length < 5 };
  }).sort((a, b) => b.test.source.length - a.test.source.length);
  document.documentElement.lang = next;
}

/** "12,5" or "1 234" as people read it, back to a number. */
const amount = (text: string) => Number(text.match(/\d[\d\s.,]*/)?.[0].replace(/[\s,.](?=\d{3}(?!\d))/g, "").replace(",", ".") ?? NaN);
const FORMS: Partial<Record<Intl.LDMLPluralRule, number>> = { one: 0, few: 1, many: 2 };
const fill = (to: string, parts: string[]) =>
  to.replace(/\{(\d)(?::([^}]*))?\}/g, (_, i, choice?: string) => (choice ? choice.split("|")[FORMS[forms.select(amount(parts[i]) || 0)] ?? 1] : t(parts[i])));

function find(text: string): string | null {
  const exact = words.get(text);
  if (exact !== undefined) return exact;
  for (const { needle, test, to, weak } of shapes) {
    const m = text.includes(needle) && test.exec(text);
    // " to " and the like are in half of all sentences, so there the parts have to be short.
    // And a list of the same texts is not one text.
    if (m && m.slice(1).every((p) => !p.includes(needle) && (!weak || p.length < 26))) return fill(to, m.slice(1));
  }
  if (language === "ru" && text.length > 1 && UNITS[text]) return UNITS[text];
  // "security" in the middle of a sentence is "Security" on its own.
  const large = text[0].toUpperCase() + text.slice(1), small = large !== text && words.get(large);
  return small ? small[0].toLowerCase() + small.slice(1) : null;
}

/** Several texts in one: first sentences, then what follows a colon, then facts between commas. */
const CUTS = [/((?<=[.!?]) )/, /(: )/, /(, | \(|\)(?=,|$))/];
function pieces(text: string, level: number): string | null {
  const whole = /\p{L}/u.test(text) ? find(text) : text;
  if (whole !== null || level === CUTS.length) return whole;
  const plain = text.endsWith(".") ? find(text.slice(0, -1)) : null;
  if (plain !== null) return `${plain}.`;
  // "Name: two sentences."
  const colon = text.indexOf(": ") + 2, rest = colon > 1 ? find(text.slice(colon)) : null;
  if (rest !== null) return `${pieces(text.slice(0, colon - 2), 1)}: ${rest}`;
  return text.split(CUTS[level]).map((p) => (p ? pieces(p, level + 1) ?? p : p)).join("");
}

/** The text in the chosen language. A name, a path or anything else without a translation comes back as it is. */
export function t(text: string): string {
  if (language === "en" || !/\p{L}/u.test(text)) return text;
  const before = known.get(text);
  if (before !== undefined) return before;
  const body = text.trim();
  let out = pieces(body.replace(/\s+/g, " "), 0) ?? body;
  if (language === "ru") out = out.replace(/(\d) (B|[KMGT]B|k?Wh?|[kMG]?Hz|ms|s|min|h|d|m|m\/s|km|V)(?!\p{L}|\/(?!s))/gu, (_, n, unit) => `${n} ${UNITS[unit]}`).replace(/([КМГТ]?Б)\/s/g, "$1/с").replace(/\bkWh\b/g, "кВт·ч");
  out = text.slice(0, text.length - text.trimStart().length) + out + (body && text.slice(text.trimEnd().length));
  // Numbers change all the time, so this would grow for ever.
  if (known.size > 4000) known.clear();
  known.set(text, out);
  // What is already translated passes through here again when a component hands it on.
  known.set(out, out);
  return out;
}

/** A number with this many decimals and the language's decimal mark. */
export const fixed = (v: number, digits: number) => (language === "en" ? v.toFixed(digits) : v.toFixed(digits).replace(".", ","));

/** Every word for a report, which is written to a file outside the page. */
export const glossary = (texts: Iterable<string>) => Object.fromEntries([...words, ...[...texts].map((x) => [x, t(x)])]);
