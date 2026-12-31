import { AppWindow, ArrowRight, Check, ChevronRight, CircleHelp, Microchip, Power, RefreshCw, TrendingDown, TrendingUp, Zap, type LucideIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { api, degrees, percent, usePolled, watts, when, type Change, type Compared, type History, type Point } from "./api";
import { fixed, locale } from "./lang";
import { Pane, Segments } from "./ui";

type Kind = Change["kind"];
const LANES: { kind: Kind; name: string; icon: LucideIcon; tone: string }[] = [
  { kind: "program", name: "Programs", icon: AppWindow, tone: "var(--ram)" },
  { kind: "driver", name: "Drivers", icon: Microchip, tone: "var(--rest)" },
  { kind: "update", name: "Windows updates", icon: RefreshCw, tone: "var(--down)" },
  { kind: "startup", name: "Startup", icon: Power, tone: "var(--fair)" },
  { kind: "crash", name: "Crashes", icon: Zap, tone: "var(--bad)" },
];
const LANE = Object.fromEntries(LANES.map((l) => [l.kind, l])) as Record<Kind, (typeof LANES)[number]>;
const SPANS = [{ label: "7 days", ms: 7 }, { label: "30 days", ms: 30 }, { label: "90 days", ms: 90 }];
const LINES = [{ key: "cpu_temp", name: "CPU", tone: "var(--cpu)" }, { key: "gpu_temp", name: "Graphics card", tone: "var(--gpu)" }] as const;
const LOW = 20, HIGH = 100;

const dayOf = (t: number) => new Date(t).toLocaleDateString("sv");
const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const mean = (points: Point[], key: "cpu_temp" | "gpu_temp") => {
  const v = points.flatMap((p) => p[key] ?? []);
  return v.length ? v.reduce((a, b) => a + b, 0) / v.length : null;
};

/** Every day of the span, the oldest first. Counted by date, because two days a year don't have 24 hours. */
function daysBack(n: number): Date[] {
  return Array.from({ length: n }, (_, i) => { const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - (n - 1 - i)); return d; });
}

function said(c: Change, times: number): string {
  const driver = c.kind === "driver";
  if (c.kind === "update") return "Windows update installed";
  if (c.kind === "startup") return { added: "Now starts with Windows", removed: "No longer starts with Windows", on: "Turned on, so it starts with Windows", off: "Turned off, so it no longer starts with Windows" }[c.what] ?? "Starts in another way than before";
  if (c.kind === "crash") return c.what === "program" ? (times > 1 ? `Crashed ${times} times` : "Crashed") : c.what === "hang" ? (times > 1 ? `Stopped answering ${times} times` : "Stopped answering") : times > 1 ? `Happened ${times} times` : c.what === "blue" ? "Windows had to restart" : "A power cut, a freeze or the reset button";
  if (c.what === "updated" && c.from && c.to) return `${driver ? "Driver updated" : "Updated"} from ${c.from} to ${c.to}`;
  if (c.what === "removed") return c.from ? `Removed, it was version ${c.from}` : "Removed";
  const word = driver ? (c.what === "updated" ? "Driver updated" : "Driver installed") : { dated: "Installed or updated", updated: "Updated" }[c.what] ?? "Installed";
  return c.to ? `${word}, version ${c.to}` : word;
}

function time(c: Change): string {
  if (c.day_only) return "Time not known";
  // The app looks once an hour. After a longer pause the moment can't be told.
  if (c.since && c.t - c.since > 2 * 3_600_000) return `After ${when(c.since)}`;
  return new Date(c.t).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
}

/** The temperature with everything that happened below it, on one line of time. */
function Track({ days, events, history, only, setOnly, picked, pick }: { days: Date[]; events: Change[]; history: History | null; only: Kind | null; setOnly: (k: Kind | null) => void; picked: string | null; pick: (day: string) => void }) {
  const [over, setOver] = useState<string | null>(null);
  const start = days[0].getTime(), end = new Date(days.at(-1)!).setHours(24), n = days.length;
  const byDay = useMemo(() => Object.groupBy(events, (e) => dayOf(e.t)), [events]);
  const points = useMemo(() => Object.groupBy(history?.points ?? [], (p) => dayOf(p.t)), [history]);
  const paths = useMemo(() => LINES.map((l) => {
    let last = -Infinity;
    return (history?.points ?? []).filter((p) => p[l.key] != null && p.t >= start).map((p) => {
      const x = ((p.t - start) / (end - start)) * 1000, y = 100 - ((Math.min(HIGH, Math.max(LOW, p[l.key]!)) - LOW) / (HIGH - LOW)) * 100;
      const joined = p.t - last < history!.bucket_ms * 2.5;
      last = p.t;
      return `${joined ? "L" : `M${x.toFixed(1)} ${y.toFixed(1)}L`}${x.toFixed(1)} ${y.toFixed(1)}`;
    }).join("");
  }), [history, start, end]);

  const shown = over ?? picked;
  const changes = (list: Change[]) => list.filter((e) => e.kind !== "crash").length, crashes = (list: Change[]) => list.filter((e) => e.kind === "crash").length;
  const summary = (day: string) => {
    const list = byDay[day] ?? [], [a, b] = [changes(list), crashes(list)];
    return [a && count(a, "change"), b && count(b, "crash", "crashes")].filter(Boolean).join(", ") || "Nothing happened";
  };
  const cpu = shown ? mean(points[shown] ?? [], "cpu_temp") : null, gpu = shown ? mean(points[shown] ?? [], "gpu_temp") : null;
  // About eight dates fit, and the newest day always has one.
  const step = Math.ceil(n / 8);
  return (
    <div>
      <div className="mb-3 flex min-h-6 flex-wrap items-center justify-between gap-x-6 gap-y-1">
        <p className="text-ink-2" role="status">
          {shown ? <><span className="font-semibold text-ink">{new Date(`${shown}T12:00`).toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" })}</span><span className="ml-3">{summary(shown)}</span>{cpu != null && <span className="ml-3">{`CPU ${degrees(cpu)}`}</span>}{gpu != null && <span className="ml-3">{`Graphics card ${degrees(gpu)}`}</span>}</> : "Point at a day to read it, click it to see what changed."}
        </p>
        <ul className="flex gap-x-5 text-[13px] text-ink-2">{LINES.map((l) => <li key={l.key} className="flex items-center gap-2"><span className="hue" style={{ "--tone": l.tone } as CSSProperties} aria-hidden />{l.name}</li>)}</ul>
      </div>
      <div className="when" style={{ "--n": n } as CSSProperties}>
        <div className="when-side text-right text-[12px] tabular-nums text-ink-3" style={{ height: 150 }} aria-hidden>
          {[40, 60, 80].map((v) => <span key={v} className="absolute right-3 -translate-y-1/2" style={{ top: `${100 - ((v - LOW) / (HIGH - LOW)) * 100}%` }}>{degrees(v)}</span>)}
        </div>
        <div className="when-plot" style={{ height: 150 }}>
          <svg key={n} className="when-lines" viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden>
            {[40, 60, 80].map((v) => { const y = 100 - ((v - LOW) / (HIGH - LOW)) * 100; return <line key={v} x1="0" x2="1000" y1={y} y2={y} stroke="var(--edge)" strokeDasharray="2 6" vectorEffect="non-scaling-stroke" />; })}
            {paths.map((d, i) => d && <path key={LINES[i].key} d={d} fill="none" stroke={LINES[i].tone} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />)}
          </svg>
          {history && !paths.some(Boolean) && <p className="absolute inset-0 grid place-items-center px-4 text-center text-[13px] text-ink-3">No temperatures saved in this time. They are kept while Ultimate Toolset is open.</p>}
        </div>
        {LANES.map(({ kind, name, icon: Icon, tone }) => (
          <div key={kind} className="contents" data-dim={only !== null && only !== kind}>
            <button className="when-name near" aria-pressed={only === kind} onClick={() => setOnly(only === kind ? null : kind)}><Icon size={15} className="shrink-0" style={{ color: tone }} aria-hidden /><span className="truncate">{name}</span></button>
            <div className="when-lane" style={{ "--tone": tone } as CSSProperties}>
              {days.map((d, i) => { const many = byDay[dayOf(d.getTime())]?.filter((e) => e.kind === kind).length ?? 0; return many > 0 && <i key={`${n} ${i}`} style={{ left: `${((i + 0.5) / n) * 100}%`, animationDelay: `${Math.round((i / n) * 500)}ms` }} data-many={many > 4}>{n <= 30 && many > 1 ? many : ""}</i>; })}
            </div>
          </div>
        ))}
        <div />
        <div className="relative h-6 text-[12px] tabular-nums text-ink-3" aria-hidden>
          {days.map((d, i) => (n - 1 - i) % step === 0 && <span key={i} className="absolute top-1.5 -translate-x-1/2 whitespace-nowrap" style={{ left: `${((i + 0.5) / n) * 100}%` }}>{d.toLocaleDateString(locale(), { day: "numeric", month: "short" })}</span>)}
        </div>
        <div className="when-days">
          {days.map((d) => { const day = dayOf(d.getTime()); return <button key={day} aria-label={`${d.toLocaleDateString(locale(), { day: "numeric", month: "long" })}: ${summary(day)}`} aria-pressed={picked === day} tabIndex={byDay[day] ? 0 : -1} onPointerEnter={() => setOver(day)} onPointerLeave={() => setOver(null)} onFocus={() => setOver(day)} onBlur={() => setOver(null)} onClick={() => pick(day)} />; })}
        </div>
      </div>
    </div>
  );
}

const VERDICTS = {
  worse: { word: "Went up", tone: "var(--low)", icon: TrendingUp },
  better: { word: "Went down", tone: "var(--good)", icon: TrendingDown },
  same: { word: "About the same", tone: "var(--ink-3)", icon: Check },
  unknown: { word: "Too little recorded", tone: "var(--ink-3)", icon: CircleHelp },
};
const UNITS = { degrees, percent, watts, crashes: (v: number | null) => (v == null ? "–" : fixed(v, 1)) };
const span = (days: number) => (days < 1 ? count(Math.max(1, Math.round(days * 24)), "hour") : count(Math.round(days), "day"));

function Compare({ id }: { id: string }) {
  const [c, setC] = useState<Compared | null>(null), [error, setError] = useState<string | null>(null);
  useEffect(() => { api.compareChange(id).then(setC, (e) => setError(String(e))); }, [id]);
  if (error) return <p role="alert" className="py-3">{error}</p>;
  if (!c) return <p className="py-3 text-ink-2">Comparing…</p>;
  const up = c.rows.filter((r) => r.verdict === "worse"), unknown = c.rows.filter((r) => r.verdict === "unknown").length;
  return (
    <div className="mb-3 rounded-2xl px-5 py-4" style={{ background: "var(--well)" }}>
      <p className="text-[16px] font-semibold" style={{ color: up.length ? "var(--low)" : undefined }}>{unknown === c.rows.length ? "Too little recorded to compare yet" : up.length ? `${count(up.length, "thing")} went up after this` : unknown ? "Nothing went up after this, as far as it was recorded" : "Nothing went up after this"}</p>
      <p className="mb-3 text-[13px] text-ink-2">{`Compares ${span(c.before_days)} before with ${span(c.after_days)} after. Temperatures are compared at the same load, so gaming more doesn't count against it.`}</p>
      <ul className="grid gap-x-10 gap-y-2.5 xl:grid-cols-2">
        {c.rows.map((r) => {
          const { word, tone, icon: Icon } = VERDICTS[r.verdict], show = UNITS[r.unit];
          return (
            <li key={r.name} className="flex items-center gap-3">
              <Icon size={17} className="shrink-0" style={{ color: tone }} aria-hidden />
              <span className="min-w-0 flex-1"><span className="block">{r.name}</span><span className="block text-[13px] text-ink-2">{word}</span></span>
              {r.before != null && <span className="flex shrink-0 items-center gap-2 tabular-nums"><span className="text-ink-2">{show(r.before)}</span><ArrowRight size={14} className="text-ink-3" aria-label="then" /><span className="font-semibold">{show(r.after)}</span></span>}
            </li>
          );
        })}
      </ul>
      <p className="mt-3 text-[13px] text-ink-2">{c.others ? `${count(c.others, "other change")} happened within a day of this one, so any of them could be the reason.` : "Nothing else changed within a day of this one. That makes it a good suspect if something got worse, but not proof."}</p>
    </div>
  );
}

/** The same crash twenty times on one day is one line. */
function folded(list: Change[]) {
  const groups = Object.values(Object.groupBy(list, (e) => (e.kind === "crash" ? `${e.what} ${e.name}` : e.key))) as Change[][];
  return groups.map((g) => ({ c: g[0], times: g.length }));
}

function Day({ day, list, open, setOpen }: { day: string; list: Change[]; open: string | null; setOpen: (k: string | null) => void }) {
  const [all, setAll] = useState(false);
  const rows = folded(list), shown = all ? rows : rows.slice(0, 8), date = new Date(`${day}T12:00`);
  return (
    <li id={`day-${day}`} className="when-day">
      <h3><span className="block font-display text-[26px] font-semibold leading-none tabular-nums">{date.toLocaleDateString(locale(), { day: "numeric", month: "short" })}</span><span className="text-[13px] text-ink-2">{date.toLocaleDateString(locale(), { weekday: "long" })}</span></h3>
      <ul>
        {shown.map(({ c, times }) => {
          const { icon: Icon, tone } = LANE[c.kind], pc = c.what === "blue" || c.what === "power";
          const body = <>
            <span className="tile shrink-0" style={{ "--tone": tone, width: 34, height: 34 } as CSSProperties}><Icon size={18} aria-hidden /></span>
            <span className="min-w-0 flex-1"><span translate={pc ? undefined : "no"} className={`block font-medium ${pc ? "" : "truncate"}`}>{c.name}</span><span className="block truncate text-[13px] text-ink-2">{said(c, times)}</span></span>
            <span className="shrink-0 whitespace-nowrap text-[13px] tabular-nums text-ink-2">{time(c)}</span>
          </>;
          return (
            <li key={c.key}>
              {c.kind === "crash" ? <div className="flex items-center gap-4 px-2 py-2 pr-9">{body}</div> : (
                <button className="press row flex w-full items-center gap-4 rounded-xl px-2 py-2 text-left" aria-expanded={open === c.key} onClick={() => setOpen(open === c.key ? null : c.key)}>
                  {body}<ChevronRight size={16} className="-ml-1 shrink-0 text-ink-3 transition-transform" style={{ rotate: open === c.key ? "90deg" : undefined }} aria-hidden />
                </button>
              )}
              <AnimatePresence initial={false}>
                {open === c.key && <motion.div className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.25 }}><Compare id={c.key} /></motion.div>}
              </AnimatePresence>
            </li>
          );
        })}
        {rows.length > shown.length && <li><button className="button press ml-2 mt-2" onClick={() => setAll(true)}>{`Show ${rows.length - shown.length} more`}</button></li>}
      </ul>
    </li>
  );
}

export function ChangesPage() {
  const [n, setN] = useState(30), [only, setOnly] = useState<Kind | null>(null), [picked, setPicked] = useState<string | null>(null), [open, setOpen] = useState<string | null>(null), [most, setMost] = useState(10);
  const today = dayOf(Date.now()), days = useMemo(() => daysBack(n), [n, today]), from = days[0].getTime();
  const [wait, setWait] = useState(1500);
  const { data, error } = usePolled(() => api.changes(from), from, wait);
  const { data: history } = usePolled(() => api.history(Date.now() - from), from, 60_000);
  useEffect(() => { if (data) setWait(data.busy ? 1500 : 60_000); }, [data]);
  // A new list each minute is usually the same one, and the drawing needn't start over for it.
  const events = useMemo(() => data?.events ?? [], [data?.events.length, data?.events[0]?.key, from]);
  const list = events.filter((e) => !only || e.kind === only);
  const byDay = Object.entries(Object.groupBy(list, (e) => dayOf(e.t))) as [string, Change[]][];
  const jump = useRef<string | null>(null);
  const pick = (day: string) => {
    setPicked(day);
    const at = byDay.findIndex(([d]) => d === day);
    if (at < 0) return;
    setMost((m) => Math.max(m, at + 1));
    jump.current = day;
  };
  useEffect(() => {
    if (!jump.current) return;
    document.getElementById(`day-${jump.current}`)?.scrollIntoView({ block: "start", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
    jump.current = null;
  });
  const crashes = events.filter((e) => e.kind === "crash").length, changes = events.length - crashes;
  const reading = !data || (data.busy && !events.length);
  return (
    <>
      <Pane className="p-6">
        <div className="mb-5 flex flex-wrap items-end justify-between gap-4">
          <div>
            <h2 className="font-display text-[28px] font-semibold leading-tight">{error ? "The list could not be read" : reading ? "Reading what Windows wrote down…" : `${count(changes, "change")} and ${count(crashes, "crash", "crashes")}`}</h2>
            <p className="max-w-[64ch] text-ink-2">{error ?? "New programs, drivers, updates and startup entries, next to temperatures and crashes. Everything stays on this PC."}</p>
          </div>
          <Segments label="Time shown" options={SPANS} value={n} onChange={(v) => { setN(v); setPicked(null); }} />
        </div>
        <Track days={days} events={events} history={history} only={only} setOnly={setOnly} picked={picked} pick={pick} />
        {!!data?.error && <p role="alert" className="mt-3">{data.error}</p>}
        {!!data?.refused.length && <p className="mt-3 text-[13px] text-ink-2">Windows did not let these be read: {data.refused.join(", ")}.</p>}
      </Pane>
      <Pane title="Day by day" side={<Segments label="Which" options={[{ label: "All", ms: -1 }, ...LANES.map((l, i) => ({ label: l.name, ms: i }))]} value={LANES.findIndex((l) => l.kind === only)} onChange={(i) => setOnly(LANES[i]?.kind ?? null)} />}>
        <p className="mb-2 max-w-[78ch] text-ink-2">Click a change to compare the days before it with the days after.</p>
        {byDay.length ? <ol>{byDay.slice(0, most).map(([day, l]) => <Day key={day} day={day} list={l} open={open} setOpen={setOpen} />)}</ol> : !reading && <p className="py-8 text-center text-ink-2">Nothing here in this time.</p>}
        {byDay.length > most && <button className="button press mt-4" onClick={() => setMost(most + 20)}>Show older days</button>}
        {data?.first != null && <p className="mt-5 max-w-[78ch] text-[13px] text-ink-3">{`Windows doesn't write down when a program is removed or when something starts with it. The app has noticed those itself since ${when(data.first)}.`}</p>}
      </Pane>
    </>
  );
}
