import { AppWindow, ArrowDownUp, Cpu, Earth, FileDown, FolderOpen, HeartPulse, List, Network, Router, ShieldAlert, Zap, type LucideIcon } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { api, daysAgo, degrees, percent, today, type Days, type Report, type ReportTable, type Section } from "./api";
import { Dates } from "./network";
import type { PageProps } from "./pages";
import { Chart, Pane, Segments } from "./ui";
import { glossary, locale } from "./lang";

const PARTS: { id: string; name: string; icon: LucideIcon; tone: string }[] = [
  { id: "hardware", name: "Hardware", icon: Cpu, tone: "var(--gpu)" },
  { id: "readings", name: "Power and heat", icon: Zap, tone: "#e06f1a" },
  { id: "diagnostics", name: "Health check", icon: HeartPulse, tone: "#0f9f8f" },
  { id: "traffic", name: "Data used", icon: ArrowDownUp, tone: "var(--up)" },
  { id: "places", name: "Where data went", icon: Earth, tone: "var(--cpu)" },
  { id: "alerts", name: "Security alerts", icon: ShieldAlert, tone: "#d6455d" },
  { id: "devices", name: "Devices", icon: Network, tone: "var(--down)" },
  { id: "network", name: "Network setup", icon: Router, tone: "#0a86b8" },
  { id: "programs", name: "Running programs", icon: List, tone: "#77719a" },
  { id: "apps", name: "Installed apps", icon: AppWindow, tone: "var(--ram)" },
];
const FILES = [["pdf", "PDF"], ["csv", "Table (CSV)"], ["txt", "Text"], ["json", "JSON"]] as const;
const PERIODS = [{ label: "Today", ms: 0 }, { label: "7 days", ms: 6 }, { label: "30 days", ms: 29 }, { label: "Dates", ms: -1 }];
const MOST = 20;
const RESULT: Record<string, string> = { Good: "--good", "Worth a look": "--low", "Needs attention": "--bad", Unknown: "--loss" };
/** Everything in it that people read. */
const texts = (r: Report) => r.sections.flatMap((s) => [s.title, s.note ?? "", ...s.tables.flatMap((t) => [t.title ?? "", ...t.columns, ...t.units, ...t.rows.flat().map((c) => c.text)])]);
const day = (d: string, year = true) => new Date(`${d}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "long", ...(year && { year: "numeric" }) });

function Rows({ table }: { table: ReportTable }) {
  if (!table.columns.length)
    return <dl className="mb-4">{table.rows.map(([k, v], i) => <div key={i} className="flex gap-4 border-t border-edge py-1 first:border-0"><dt className="w-44 shrink-0 text-ink-2">{k.text}</dt><dd className="min-w-0 break-words">{v.text || "–"}</dd></div>)}</dl>;
  const rows = table.rows.slice(0, MOST), left = table.rows.length - rows.length;
  // The first column of sizes gets a bar behind it, so the big ones stand out.
  const bar = table.title?.startsWith("By ") ? table.units.indexOf("bytes") : -1, most = Math.max(1, ...table.rows.map((r) => r[bar]?.value ?? 0));
  const right = table.columns.map((_, i) => table.rows.every((r) => r[i].value != null || r[i].text === "–") && table.rows.some((r) => r[i].value != null));
  return (
    <div className="mb-5">
      {table.title && <h3 className="mb-1 font-semibold">{table.title}</h3>}
      <table className="w-full">
        <thead><tr className="text-ink-2">{table.columns.map((c, i) => <th key={c} className={`py-1 pr-5 font-normal last:pr-0 ${right[i] ? "text-right" : "text-left"}`}>{c}</th>)}</tr></thead>
        <tbody>{rows.map((r, n) => (
          <tr key={n} className="border-t border-edge align-top">{r.map((c, i) => (
            <td key={i} className={`py-1 pr-5 last:pr-0 ${right[i] ? "whitespace-nowrap text-right tabular-nums" : RESULT[c.text] || /^\d{4}-\d\d-\d\d/.test(c.text) ? "whitespace-nowrap" : "max-w-64 break-words"}`} style={i === bar && c.value ? { background: `linear-gradient(to left, color-mix(in srgb, var(--accent) 22%, transparent) ${(c.value / most) * 100}%, transparent 0)` } : undefined}>
              {RESULT[c.text] && <span className="mr-1.5 inline-block size-2.5 rounded-full" style={{ background: `var(${RESULT[c.text]})` }} aria-hidden />}{c.text}
            </td>
          ))}</tr>
        ))}</tbody>
      </table>
      {left > 0 && <p className="mt-1 text-ink-2">And {left} more. The table, text and JSON files have them all.</p>}
    </div>
  );
}

function Part({ s, r }: { s: Section; r: Report }) {
  const start = new Date(`${r.from}T00:00`).getTime(), end = Math.min(r.made, new Date(`${r.to}T00:00`).getTime() + 86_400_000);
  const chart = { history: s.history, rangeMs: end - start, end, height: 170 };
  const has = (k: "cpu_temp" | "gpu_temp" | "cpu_pct") => s.history?.points.some((p) => p[k] != null);
  return (
    <section className="mt-8">
      <h2 className="mb-1 font-display text-[19px] font-semibold">{s.title}</h2>
      {s.note && <p className="mb-3 text-ink-2">{s.note}</p>}
      {s.history && (
        <div className="mb-4 space-y-4">
          <div className="keep"><h3 className="font-semibold">Power</h3><Chart {...chart} format={(v) => (v == null ? "–" : `${Math.round(v)} W`)} series={[{ key: "total_w", name: "Whole PC", color: "var(--ink)", wash: true }, { key: "cpu_w", name: "CPU", color: "var(--cpu)" }, { key: "gpu_w", name: "Graphics card", color: "var(--gpu)" }]} /></div>
          {(has("cpu_temp") || has("gpu_temp")) && <div className="keep"><h3 className="font-semibold">Temperature</h3><Chart {...chart} format={degrees} series={[{ key: "cpu_temp", name: "CPU", color: "var(--cpu)" }, { key: "gpu_temp", name: "Graphics card", color: "var(--gpu)" }]} /></div>}
          {has("cpu_pct") && <div className="keep"><h3 className="font-semibold">Load</h3><Chart {...chart} max={100} format={percent} series={[{ key: "cpu_pct", name: "CPU", color: "var(--cpu)" }, { key: "gpu_pct", name: "Graphics card", color: "var(--gpu)" }, { key: "ram_pct", name: "Memory", color: "var(--ram)" }]} /></div>}
        </div>
      )}
      {s.tables.map((t, i) => <Rows key={i} table={t} />)}
      {!s.tables.length && !s.history && !s.note && <p className="text-ink-2">Nothing to show.</p>}
    </section>
  );
}

export function ReportsPage(_: PageProps) {
  const [parts, setParts] = useState(PARTS.slice(0, 6).map((p) => p.id));
  const [period, setPeriod] = useState(6);
  const [dates, setDates] = useState<Days>({ from: daysAgo(6), to: today() });
  const [report, setReport] = useState<Report | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [saved, setSaved] = useState<{ text: string; ok: boolean } | null>(null);
  const span = period < 0 ? dates : { from: daysAgo(period), to: today() };

  const run = async (what: string, job: () => Promise<{ text: string; ok: boolean } | null>) => {
    setBusy(what);
    setSaved(await job().catch((e) => ({ text: `${what === "make" ? "The report could not be made" : "Not saved"}: ${e}`, ok: false })));
    setBusy(null);
  };
  const make = () => run("make", async () => (setReport(await api.makeReport(PARTS.filter((p) => parts.includes(p.id)).map((p) => p.id), span)), null));
  const save = (format: string) => run(format, async () => ({ text: `Saved as ${await api.saveReport(format, glossary(texts(report!)))}`, ok: true }));

  return (
    <div className="grid items-start gap-5 xl:grid-cols-[330px_minmax(0,1fr)]">
      <div className="screen-only space-y-5 xl:sticky xl:top-0">
        <Pane title="What to include">
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-1">
            {PARTS.map(({ id, name, icon: Icon, tone }) => (
              <button key={id} role="switch" aria-checked={parts.includes(id)} className="layer press" style={{ "--tone": tone } as CSSProperties} onClick={() => setParts((now) => (now.includes(id) ? now.filter((p) => p !== id) : [...now, id]))}>
                <span className="tile shrink-0"><Icon size={16} aria-hidden /></span><span className="min-w-0 flex-1">{name}</span><span className="switch shrink-0" data-on={parts.includes(id)} aria-hidden><i /></span>
              </button>
            ))}
          </div>
          <div className="mt-5"><Segments label="Days" options={PERIODS} value={period} onChange={setPeriod} /></div>
          {period < 0 && <div className="mt-3 [&>div]:flex-wrap"><Dates value={dates} onChange={setDates} /></div>}
          <button className="button main press mt-4 w-full" style={{ "--tone": "#b0459a" } as CSSProperties} disabled={!parts.length || busy !== null} onClick={make}>{busy === "make" ? "Putting it together…" : report ? "Make it again" : "Make the report"}</button>
          {!parts.length && <p className="mt-2 text-[13px] text-ink-2">Turn on at least one part.</p>}
        </Pane>
        {report && (
          <Pane title="Save to Downloads">
            <div className="grid grid-cols-2 gap-2">
              {FILES.map(([id, name]) => <button key={id} className="button press flex items-center justify-center gap-2 px-2" disabled={busy !== null} onClick={() => save(id)}><FileDown size={15} aria-hidden />{busy === id ? "Saving…" : name}</button>)}
            </div>
          </Pane>
        )}
        {saved && <div className="pane p-4"><p role="status" className="selectable break-words text-[13px]">{saved.text}</p>{saved.ok && <button className="button press mt-3 flex items-center gap-2" onClick={() => api.showReport().catch((e) => setSaved({ text: String(e), ok: false }))}><FolderOpen size={15} aria-hidden />Show in folder</button>}</div>}
        <p className="px-1 text-[13px] text-ink-3">A report can hold your computer's name, addresses and the programs you use. Read it before you send it to anyone.</p>
      </div>

      {report ? (
        <article data-theme="light" className="paper selectable" key={report.made} aria-label="The report">
          <div className="band" aria-hidden />
          <header>
            <h1 className="font-display text-[32px] font-semibold leading-tight">{report.computer ?? "This PC"}</h1>
            <p className="text-[16px]">{report.from === report.to ? day(report.to) : `${day(report.from, report.from.slice(0, 4) !== report.to.slice(0, 4))} to ${day(report.to)}`}</p>
            <p className="mt-1 text-ink-2">Made by Ultimate Toolset, {new Date(report.made).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" })}</p>
          </header>
          {report.sections.map((s) => <Part key={s.id} s={s} r={report} />)}
        </article>
      ) : (
        <div className="paper-empty screen-only"><FileDown size={34} strokeWidth={1.5} aria-hidden /><p className="font-display text-[19px] font-semibold text-ink">Your report appears here</p><p className="max-w-[40ch]">Pick what to include and the days, then press Make the report. Nothing is saved until you choose a kind of file.</p></div>
      )}
    </div>
  );
}
