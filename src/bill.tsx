import { ChevronLeft, ChevronRight, TrendingDown, TrendingUp } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { api, duration, energy, money, today, usePolled, type BillDay, type Settings } from "./api";
import { fixed, locale, t } from "./lang";
import type { PageProps } from "./pages";
import { Pane, Segments, Tag } from "./ui";

type Kind = 0 | 1 | 2;
const KINDS: { label: string; ms: Kind }[] = [{ label: "Month", ms: 0 }, { label: "Quarter", ms: 1 }, { label: "Year", ms: 2 }];
const LENGTH = [1, 3, 12];
const iso = (d: Date) => d.toLocaleDateString("sv");
const DAY = 86_400_000;

export interface Period { from: string; /** The first day after it. */ to: string; days: number; name: string }
/** `back` periods before the one that `now` is in. */
export function period(kind: Kind, back: number, now = new Date()): Period {
  const months = LENGTH[kind];
  const first = new Date(now.getFullYear(), Math.floor(now.getMonth() / months) * months - back * months, 1);
  const after = new Date(first.getFullYear(), first.getMonth() + months, 1);
  const name = kind === 0 ? first.toLocaleDateString(locale(), { month: "long", year: "numeric" }) : kind === 1 ? `Quarter ${first.getMonth() / 3 + 1}, ${first.getFullYear()}` : String(first.getFullYear());
  return { from: iso(first), to: iso(after), days: Math.round((+after - +first) / DAY), name: name[0].toUpperCase() + name.slice(1) };
}
export function sum(days: BillDay[], { from, to }: Pick<Period, "from" | "to">) {
  const list = days.filter((d) => d.day >= from && d.day < to);
  return { wh: list.reduce((n, d) => n + d.wh, 0), secs: list.reduce((n, d) => n + d.secs, 0), days: list.length, measured: list.length > 0 && list.every((d) => d.measured) };
}
/** What the whole period comes to if the days left are like those so far. Counted from the first day with a record. */
export function forecast(days: BillDay[], p: Period, now = new Date()) {
  const start = days.find((d) => d.day >= p.from)?.day;
  if (!start || iso(now) < p.from || iso(now) >= p.to) return null;
  const begun = Math.max(+new Date(`${p.from}T00:00`), +new Date(`${start}T00:00`));
  const gone = (+now - begun) / DAY, left = (+new Date(`${p.to}T00:00`) - +now) / DAY;
  // Half a day says little about a month.
  return gone < 0.5 ? null : sum(days, p).wh * (1 + left / gone);
}

type View = "cost" | "energy" | "hours";
function Days({ days, p, cfg, view }: { days: BillDay[]; p: Period; cfg: Settings; view: View }) {
  const by = new Map(days.map((d) => [d.day, d]));
  // A year is shown by month, anything shorter by day.
  const bars = p.days > 100
    ? Array.from({ length: 12 }, (_, i) => { const y = Number(p.from.slice(0, 4)); const one = { from: iso(new Date(y, i, 1)), to: iso(new Date(y, i + 1, 1)) }; return { key: one.from, name: new Date(y, i, 1).toLocaleDateString(locale(), { month: "long" }), short: new Date(y, i, 1).toLocaleDateString(locale(), { month: "short" }), ...sum(days, one) }; })
    : Array.from({ length: p.days }, (_, i) => { const d = new Date(`${p.from}T12:00`); d.setDate(d.getDate() + i); const key = iso(d), at = by.get(key); return { key, name: d.toLocaleDateString(locale(), { weekday: "short", day: "numeric", month: "long" }), short: p.days > 40 ? (d.getDate() === 1 ? d.toLocaleDateString(locale(), { month: "short" }) : "") : d.getDate() % 5 === 0 || d.getDate() === 1 ? String(d.getDate()) : "", wh: at?.wh ?? 0, secs: at?.secs ?? 0 }; });
  const of = (b: { wh: number; secs: number }) => (view === "hours" ? b.secs : b.wh);
  const say = (b: { wh: number; secs: number }) => (view === "hours" ? duration(b.secs) : view === "cost" ? (money(b.wh, cfg) ?? "–") : energy(b.wh));
  const most = bars.reduce((a, b) => (of(b) > of(a) ? b : a));
  const [on, setOn] = useState<string | null>(null);
  const told = bars.find((b) => b.key === on) ?? most;
  return (
    <div onPointerLeave={() => setOn(null)}>
      <p className="mb-3 text-[13px] text-ink-2" aria-live="off">{of(most) ? <><span className="font-medium text-ink">{say(told)}</span> {told.name}{told === most && !on ? ", the most so far" : ""}</> : "Nothing recorded in this period yet"}</p>
      <div className="flex h-48 items-end gap-[3px]" role="list" aria-label="Day by day">
        {bars.map((b) => (
          <div key={b.key} role="listitem" aria-label={`${b.name}: ${say(b)}`} onPointerEnter={() => setOn(b.key)} className="bill-day flex h-full min-w-0 flex-1 items-end" data-on={told === b && !!on} data-today={b.key === today()}>
            <i style={{ height: of(b) ? `max(3px, ${(of(b) / of(most)) * 100}%)` : 0 }} />
          </div>
        ))}
      </div>
      <div className="mt-1.5 flex gap-[3px] text-[12px] text-ink-3" aria-hidden>{bars.map((b) => <span key={b.key} className="min-w-0 flex-1 overflow-visible whitespace-nowrap text-center">{b.short}</span>)}</div>
    </div>
  );
}

export function BillPage({ cfg, go }: PageProps) {
  const { data, error } = usePolled(api.bill, "bill", 15_000);
  const [kind, setKind] = useState<Kind>(0), [back, setBack] = useState(0), [view, setView] = useState<0 | 1 | 2>(cfg.price_per_kwh == null ? 1 : 0), [saved, setSaved] = useState<{ text: string; ok: boolean } | null>(null);
  const days = data ?? [];
  const p = period(kind, back), before = period(kind, back + 1), at = sum(days, p), was = sum(days, before);
  const first = days[0]?.day ?? today();
  const cost = money(at.wh, cfg), whole = back === 0 ? forecast(days, p) : null;
  const change = was.wh > 0 && at.wh > 0 && back > 0 ? (at.wh / was.wh - 1) * 100 : null;
  const all: (Period & ReturnType<typeof sum> & { back: number })[] = [];
  for (let i = 0; i < 400 && period(kind, i).to > first; i++) { const q = period(kind, i); all.push({ ...q, ...sum(days, q), back: i, days: q.days }); }

  const save = () => {
    api.saveBill(["Day", "Hours", "kWh", `Cost, ${cfg.currency}`].map(t)).then((file) => setSaved({ text: `Saved to ${file}`, ok: true }), (e) => setSaved({ text: `Not saved: ${e}`, ok: false }));
  };
  const line = (k: string, v: string) => <div className="flex items-baseline gap-2"><dt>{k}</dt><span className="mb-1 flex-1 border-b border-dotted border-current opacity-40" aria-hidden /><dd className="shrink-0 whitespace-nowrap font-semibold tabular-nums">{v}</dd></div>;

  if (error && !data) return <Pane><p role="alert">{error}</p></Pane>;
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <button className="button press" aria-label="Earlier" disabled={p.from <= first} onClick={() => setBack(back + 1)}><ChevronLeft size={17} aria-hidden /></button>
          <h2 className="min-w-44 text-center text-[19px] font-semibold">{p.name}</h2>
          <button className="button press" aria-label="Later" disabled={back === 0} onClick={() => setBack(back - 1)}><ChevronRight size={17} aria-hidden /></button>
        </div>
        <Segments label="Length of the bill" options={KINDS} value={kind} onChange={(k) => { setKind(k); setBack(0); }} />
      </div>

      <div className="grid gap-5 lg:grid-cols-[340px_1fr]">
        <section key={`${kind} ${back}`} className="receipt" aria-label={`Bill for ${p.name}`}>
          <p className="text-center font-display text-[19px] font-semibold">Electricity of this PC</p>
          <p className="mb-5 text-center text-[13px]">{p.name}</p>
          <dl className="space-y-2">
            {line("Energy", energy(at.wh))}
            {line("Price of 1 kWh", cfg.price_per_kwh == null ? "–" : money(1000, cfg)!)}
            {line("PC was on", duration(at.secs))}
            {line("Days in use", String(at.days))}
            {line("Average for a day in use", at.days ? `${duration(at.secs / at.days)}, ${money(at.wh / at.days, cfg) ?? energy(at.wh / at.days)}` : "–")}
          </dl>
          <div className="mt-5 flex items-end justify-between border-t-2 border-dashed border-current/40 pt-4"><span className="text-[15px]">{back === 0 ? "So far" : "Total"}</span><span className="font-display text-[38px] font-semibold leading-none tabular-nums">{cost ?? "–"}</span></div>
          {cfg.price_per_kwh == null && <button className="button main press mt-4 w-full" onClick={() => go("settings", "power")}>Add your electricity price</button>}
          {whole != null && <p className="mt-4 text-[13px]">If it goes on like this, the whole {["month", "quarter", "year"][kind]} comes to about {money(whole, cfg) ?? energy(whole)}.</p>}
          {change != null && <p className="mt-4 flex items-center gap-2 text-[13px]">{change > 0 ? <TrendingUp size={16} aria-hidden /> : <TrendingDown size={16} aria-hidden />}{Math.abs(change) < 1 ? `About the same as in ${before.name}` : `${Math.round(Math.abs(change))}% ${change > 0 ? "more" : "less"} than in ${before.name}`}</p>}
        </section>

        <Pane title={kind === 2 ? "Month by month" : "Day by day"} side={<Segments label="What the bars show" options={[{ label: "Cost", ms: 0 }, { label: "Energy", ms: 1 }, { label: "Hours", ms: 2 }]} value={view} onChange={setView} />}>
          <Days days={days} p={p} cfg={cfg} view={(["cost", "energy", "hours"] as const)[view]} />
          <div className="mt-6 flex flex-wrap items-center gap-3">
            <button className="button press" disabled={!days.length} onClick={save}>Save all days as a table</button>
            {saved?.ok && <button className="button press" onClick={() => void api.showReport().catch((e) => setSaved({ text: String(e), ok: false }))}>Show the file</button>}
            {saved && <p role="status" className="selectable break-all text-[13px] text-ink-2">{saved.text}</p>}
          </div>
        </Pane>
      </div>

      <Pane title={["Every month", "Every quarter", "Every year"][kind]}>
        <table className="selectable w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Period</th><th className="pb-2 text-right font-normal">PC was on</th><th className="pb-2 text-right font-normal">Energy</th><th className="pb-2 text-right font-normal">Cost</th><th className="w-[30%]" /></tr></thead>
          <tbody>{all.map((q) => (
            <tr key={q.from} className="row border-t border-edge" aria-current={q.back === back || undefined}>
              <td className="py-1"><button className={`press rounded-lg px-1 py-1 ${q.back === back ? "font-semibold" : ""}`} onClick={() => setBack(q.back)}>{q.name}</button></td>
              <td className="text-right tabular-nums">{duration(q.secs)}</td><td className="text-right tabular-nums">{energy(q.wh)}</td><td className="text-right font-medium tabular-nums">{money(q.wh, cfg) ?? "–"}</td>
              <td className="pl-6"><span className="meter block" style={{ "--tone": "var(--rest)", "--at": `${(q.wh / Math.max(1, ...all.map((x) => x.wh))) * 100}%` } as CSSProperties} aria-hidden><i /></span></td>
            </tr>
          ))}</tbody>
        </table>
        <p className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-1 text-[13px] text-ink-3"><Tag source={at.measured ? "measured" : "estimated"} /><span className="max-w-[100ch]">Only the time while Ultimate Toolset is open counts, so let it start with Windows to miss nothing.{cfg.price_per_kwh != null && ` Every period uses your price from Settings, ${fixed(cfg.price_per_kwh, 2)} ${cfg.currency} for 1 kWh.`} The days are kept until you delete the history.</span></p>
      </Pane>
    </>
  );
}
