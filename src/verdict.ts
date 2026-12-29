import type { Diagnosis } from "./api";

const things = (n: number) => `${n} ${n === 1 ? "thing" : "things"}`;

/** What to say about a health check in one line. */
export function verdict(d: Diagnosis) {
  const bad = d.checks.filter((c) => c.state === "bad").length, look = d.checks.filter((c) => c.state === "look").length;
  return bad ? `${things(bad)} ${bad === 1 ? "needs" : "need"} attention` : look ? `${things(look)} worth a look` : "Everything checked is fine";
}
