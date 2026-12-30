import { Activity, AppWindow, Bug, CircleCheck, CircleHelp, Cog, ExternalLink, HeartPulse, Network, RefreshCw, TriangleAlert, OctagonAlert, Puzzle, type LucideIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { Fragment, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { api, bytes, duration, lastDiagnosis, usePolled, when, type Check, type Diagnosis, type LineTest, type Problem } from "./api";
import type { PageProps } from "./pages";
import { verdict } from "./verdict";
import { Fact, Pane, Panel, Segments, Tabs } from "./ui";
import { locale } from "./lang";

export const STATES: Record<Check["state"], { word: string; tone: string; icon: LucideIcon }> = {
  bad: { word: "Needs attention", tone: "--bad", icon: OctagonAlert },
  look: { word: "Worth a look", tone: "--low", icon: TriangleAlert },
  unknown: { word: "Unknown", tone: "--loss", icon: CircleHelp },
  good: { word: "Good", tone: "--good", icon: CircleCheck },
};
const ORDER = Object.keys(STATES);
const TOOLS: Record<string, string> = { storage: "Open storage settings", apps: "Open installed apps", update: "Open Windows Update", security: "Open Windows Security", events: "Open Event Viewer", services: "Open Services", devices: "Open Device Manager", display: "Open display settings", power: "Open power settings", startup: "Open startup apps" };

/** One piece of the ring for each check, in the colour of its result. */
function CheckRing({ checks, picked, pick, busy }: { checks: Check[]; picked: string | null; pick: (n: string | null) => void; busy: boolean }) {
  const n = checks.length || 11, r = 74, round = 2 * Math.PI * r, piece = round / n, fine = checks.filter((c) => c.state === "good").length;
  return (
    <div className="relative size-48 shrink-0">
      <svg viewBox="0 0 192 192" className={`-rotate-90 ${busy ? "checking" : ""}`} aria-hidden>
        {Array.from({ length: n }, (_, i) => {
          const c = checks[i];
          return <circle key={i} className="piece" cx="96" cy="96" r={r} fill="none" stroke={c ? `var(${STATES[c.state].tone})` : "var(--well)"} strokeWidth={c && picked === c.name ? 22 : 15} strokeDasharray={`${piece - 6} ${round}`} strokeDashoffset={-i * piece} style={{ "--i": i } as CSSProperties} onPointerEnter={() => c && pick(c.name)} onPointerLeave={() => pick(null)} />;
        })}
      </svg>
      <span className="pointer-events-none absolute inset-0 grid place-content-center text-center">
        {checks.length && !busy ? <><span className="font-display text-[38px] font-semibold leading-none tabular-nums">{fine}</span><span className="text-[13px] text-ink-2">of {checks.length} fine</span></> : <span className="text-[13px] text-ink-2">Checking…</span>}
      </span>
    </div>
  );
}

function Checks({ d, picked, pick }: { d: Diagnosis; picked: string | null; pick: (n: string | null) => void }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <>
      {error && <p role="alert">{error}</p>}
      <ul className="grid gap-4 lg:grid-cols-2">
        {d.checks.map((c) => {
          const { word, tone, icon: Icon } = STATES[c.state];
          return (
            <li key={c.name} className="pane check flex gap-4 p-5" data-picked={picked === c.name} style={{ "--tone": `var(${tone})` } as CSSProperties} onPointerEnter={() => pick(c.name)} onPointerLeave={() => pick(null)}>
              <span className="tile shrink-0" style={{ width: 40, height: 40 }}><Icon size={21} aria-hidden /></span>
              <div className="min-w-0 flex-1">
                <p className="text-[13px] text-ink-2">{c.name}, {word.toLowerCase()}</p>
                <h3 className="text-[16px] font-semibold leading-snug">{c.title}</h3>
                {c.detail && <p className="selectable mt-1 break-words text-ink-2">{c.detail}</p>}
                {c.tool && c.state !== "good" && <button className="button press mt-3 flex items-center gap-2" onClick={() => api.openTool(c.tool!).then(() => setError(null), (e) => setError(String(e)))}><ExternalLink size={14} aria-hidden />{TOOLS[c.tool]}</button>}
              </div>
            </li>
          );
        })}
      </ul>
    </>
  );
}

function Errors({ list }: { list: Problem[] | null }) {
  const [open, setOpen] = useState<number | null>(null);
  const [order, setOrder] = useState(0);
  if (!list) return <Pane><p className="text-ink-2">Windows did not let the event log be read.</p></Pane>;
  if (!list.length) return <Pane><p className="py-6 text-center text-ink-2">Windows recorded no errors in the last 7 days.</p></Pane>;
  const shown = order ? list.toSorted((a, b) => b.count - a.count) : list;
  const most = Math.max(...list.map((e) => e.count));
  return (
    <Pane title="Windows errors, last 7 days" side={<Segments label="Order" options={[{ label: "Newest", ms: 0 }, { label: "Most often", ms: 1 }]} value={order} onChange={(o) => { setOrder(o); setOpen(null); }} />}>
      <p className="mb-3 max-w-[78ch] text-ink-2">Every PC has some. They matter when something also misbehaves, or when the same one keeps coming back.</p>
      <ul>
        {shown.map((e, i) => (
          <li key={`${e.source}${e.id}${e.about}`} className="border-t border-edge first:border-0">
            <button className="press flex w-full items-center gap-4 rounded-lg px-1 py-2.5 text-left" aria-expanded={open === i} onClick={() => setOpen(open === i ? null : i)}>
              <span className="w-14 shrink-0 text-right font-display text-[19px] font-semibold tabular-nums">{e.count}×</span>
              <span className="min-w-0 flex-1">
                <span translate={e.meaning || !e.message ? undefined : "no"} className="block truncate font-medium">{e.about ? `${e.about}: ` : ""}{e.meaning ?? (e.message || "Windows has no description for this one.")}</span>
                <span className="meter my-1.5 block" style={{ "--tone": "var(--low)", "--at": `${Math.max(1.5, (e.count / most) * 100)}%` } as CSSProperties} aria-hidden><i /></span>
                <span className="block truncate text-[13px] text-ink-3">{e.source}, number {e.id}</span>
              </span>
              <span className="whitespace-nowrap text-[13px] tabular-nums text-ink-2">{when(e.last)}</span>
            </button>
            <AnimatePresence initial={false}>
              {open === i && (
                <motion.div className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.25 }}>
                  <div className="selectable mb-3 ml-[76px] max-w-[78ch] rounded-xl px-4 py-3" style={{ background: "var(--well)" }}>
                    <p translate={e.message ? "no" : undefined} className="break-words">{e.message || "Windows has no description for this one."}</p>
                    <p className="mt-2 text-[13px] text-ink-3">First in these 7 days {when(e.first)}, last {when(e.last)}</p>
                  </div>
                </motion.div>
              )}
            </AnimatePresence>
          </li>
        ))}
      </ul>
    </Pane>
  );
}

interface Column<T> { name: string; show: (row: T) => ReactNode; className?: string }
/** A long list you can search. Shows the first hundred until asked for more. */
function Listing<T>({ title, rows, columns, text, side }: { title: string; rows: T[]; columns: Column<T>[]; text: (row: T) => string; side?: ReactNode }) {
  const [find, setFind] = useState("");
  const [all, setAll] = useState(false);
  const wanted = find.trim().toLowerCase();
  const found = wanted ? rows.filter((r) => text(r).toLowerCase().includes(wanted)) : rows;
  const shown = all ? found : found.slice(0, 100);
  return (
    <Pane title={title} side={<div className="flex flex-wrap items-center gap-3">{side}<input className="field" style={{ width: 220 }} type="search" placeholder="Search" aria-label={`Search ${title.toLowerCase()}`} value={find} onChange={(e) => setFind(e.target.value)} /></div>}>
      {found.length ? (
        <table className="selectable w-full table-fixed">
          <thead className="text-left text-[13px] text-ink-3"><tr>{columns.map((c) => <th key={c.name} className={`pb-2 pr-3 font-normal ${c.className ?? ""}`}>{c.name}</th>)}</tr></thead>
          <tbody>{shown.map((r, i) => <tr key={i} className="row border-t border-edge">{columns.map((c, n) => <td key={c.name} className={`truncate py-2 pr-3 ${n ? "text-ink-2" : "font-medium"} ${c.className ?? ""}`} title={typeof c.show(r) === "string" ? (c.show(r) as string) : undefined}>{c.show(r)}</td>)}</tr>)}</tbody>
        </table>
      ) : <p className="py-4 text-center text-ink-2">{wanted ? `Nothing matches "${find.trim()}".` : "Windows listed nothing here."}</p>}
      {found.length > shown.length && <button className="button press mt-4" onClick={() => setAll(true)}>Show all {found.length}</button>}
    </Pane>
  );
}

function Apps({ d }: { d: Diagnosis }) {
  const [order, setOrder] = useState(0);
  const rows = order === 1 ? d.apps.toSorted((a, b) => (b.size ?? 0) - (a.size ?? 0)) : order === 2 ? d.apps.toSorted((a, b) => (b.date ?? "").localeCompare(a.date ?? "")) : d.apps;
  return <Listing title="Installed apps" rows={rows} text={(a) => `${a.name} ${a.publisher ?? ""}`} side={<Segments label="Order" options={[{ label: "A to Z", ms: 0 }, { label: "Biggest", ms: 1 }, { label: "Newest", ms: 2 }]} value={order} onChange={setOrder} />} columns={[
    { name: "App", show: (a) => a.name, className: "w-[38%]" }, { name: "Version", show: (a) => a.version ?? "–" }, { name: "Made by", show: (a) => a.publisher ?? "–", className: "w-[24%]" },
    { name: "Size", show: (a) => bytes(a.size), className: "w-24 text-right tabular-nums" }, { name: "Installed", show: (a) => a.date ?? "–", className: "w-28 text-right tabular-nums" },
  ]} />;
}

function Services({ d }: { d: Diagnosis }) {
  const [only, setOnly] = useState(1);
  const failed = d.services.filter((s) => s.failed).length;
  const rows = d.services.filter((s) => only === 0 || (only === 1 ? s.running : s.failed));
  return <Listing title="Services" rows={rows} text={(s) => `${s.name} ${s.id}`} side={<Segments label="Which" options={[{ label: "Running", ms: 1 }, { label: `Failed (${failed})`, ms: 2 }, { label: "All", ms: 0 }]} value={only} onChange={setOnly} />} columns={[
    { name: "Service", show: (s) => s.name, className: "w-[34%]" }, { name: "State", show: (s) => s.running ? "Running" : s.failed ? "Stopped with an error" : "Stopped", className: "w-[17%]" }, { name: "Starts", show: (s) => s.start, className: "w-[13%]" }, { name: "Program", show: (s) => s.path ?? "–" },
  ]} />;
}

/** Each try is one bar, so a gap or a spike is seen at once. */
function Line() {
  const [test, setTest] = useState<LineTest | null>(null), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const run = () => { setBusy(true); setError(null); api.testLine().then(setTest, (e) => setError(String(e))).finally(() => setBusy(false)); };
  return (
    <Pane title="Where does the connection break?" side={<button className="button main press flex items-center gap-2" disabled={busy} onClick={run}><Activity size={15} aria-hidden />{busy ? "Testing, about 5 seconds…" : test ? "Test again" : "Test my connection"}</button>}>
      {error && <p role="alert">{error}</p>}
      {test ? <>
        <p className="text-[18px] font-semibold" role="status" style={{ color: `var(${test.good ? "--good" : "--low"})` }}>{test.title}</p>
        <p className="mb-4 text-ink-2">{test.detail}</p>
        <ul className="grid gap-x-8 gap-y-4 sm:grid-cols-2">{test.stops.filter((x) => x.tries.length).map((x) => {
          const got = x.tries.filter((t) => t != null), lost = x.tries.length - got.length, most = Math.max(20, ...got), ms = (v: number) => `${v < 10 ? v.toFixed(1) : Math.round(v)} ms`;
          return <li key={x.name}>
            <div className="flex items-baseline justify-between gap-3"><span className="font-medium">{x.name}{x.address && <span className="ml-2 text-[13px] font-normal text-ink-3" translate="no">{x.address}</span>}</span><span className="tabular-nums">{got.length ? ms(got.toSorted((a, b) => a - b)[got.length >> 1]) : "No answer"}</span></div>
            <div className="tries" aria-hidden>{x.tries.map((t, i) => <i key={i} style={{ height: t == null ? "100%" : `${Math.max(6, (t / most) * 100)}%`, background: `var(${t == null ? "--bad" : "--good"})`, opacity: t == null ? 0.55 : 1, animationDelay: `${i * 14}ms` }} />)}</div>
            <p className="text-[13px] text-ink-2">{got.length ? `Between ${ms(Math.min(...got))} and ${ms(Math.max(...got))}` : ""}{got.length && lost ? ", " : ""}{lost ? `${lost} of ${x.tries.length} lost` : ""}</p>
          </li>;
        })}</ul>
      </> : <p className="max-w-[78ch] text-ink-2">Shows if the trouble is your Wi-Fi or cable, your provider, or the name server. It sends 25 small pings each to your router, Cloudflare and Google, and looks up five well-known websites. Nothing about you is sent.</p>}
    </Pane>
  );
}

function Net({ d }: { d: Diagnosis }) {
  const { data } = usePolled(() => api.devices(false), "diagnostics", 60_000);
  return (
    <>
      <Line />
      <div className="grid gap-5 lg:grid-cols-2">
        {data?.networks.map((n) => (
          <Pane key={n.adapter} title={n.adapter}><dl>
            <Fact label="Addresses">{n.addresses?.map((a) => <span key={a} className="block">{a}</span>)}</Fact>
            <Fact label="Router">{n.gateways?.join(", ") || "None"}</Fact><Fact label="Name servers (DNS)">{n.dns?.join(", ") || "None"}</Fact><Fact label="Hardware address">{n.mac ?? "–"}</Fact>
          </dl></Pane>
        ))}
      </div>
      <Listing title="Open ports" rows={d.ports} text={(p) => `${p.port} ${p.program ?? ""}`} columns={[{ name: "Port", show: (p) => String(p.port), className: "w-28 tabular-nums" }, { name: "Program waiting for connections", show: (p) => p.program ?? "Windows hides its name" }, { name: "Program number", show: (p) => String(p.pid), className: "w-36 text-right tabular-nums" }]} />
      <Listing title="Routes" rows={d.routes} text={(r) => `${r.to} ${r.adapter} ${r.via ?? ""}`} columns={[{ name: "To", show: (r) => /^(0\.0\.0\.0|::)\/0$/.test(r.to) ? `The internet (${r.to})` : r.to, className: "w-[36%]" }, { name: "Through", show: (r) => r.via ?? "Directly" }, { name: "Adapter", show: (r) => r.adapter }, { name: "Cost", show: (r) => String(r.metric), className: "w-20 text-right tabular-nums" }]} />
    </>
  );
}

function SystemTab({ d, uptime }: { d: Diagnosis; uptime: number | null }) {
  const w = d.windows;
  return (
    <>
      <div className="grid gap-5 lg:grid-cols-2">
        <Pane title="Windows"><dl>
          <Fact label="Edition">{w.name ?? "–"}</Fact><Fact label="Version">{w.version ?? "–"}</Fact><Fact label="Build">{w.build ?? "–"}</Fact>
          <Fact label="Installed">{w.installed ? new Date(w.installed).toLocaleDateString(locale(), { dateStyle: "long" }) : "–"}</Fact><Fact label="On for">{uptime == null ? "–" : duration(uptime)}</Fact>
        </dl></Pane>
        <Pane title="Installed updates">
          {d.updates.length ? <dl>{d.updates.map((u) => <Fact key={u.id} label={`${u.id}, ${u.kind.toLowerCase()}`}>{u.date ?? "–"}</Fact>)}</dl> : <p className="text-ink-2">Windows listed none.</p>}
        </Pane>
      </div>
      <Listing title="Drivers" rows={d.drivers} text={(x) => `${x.name} ${x.maker ?? ""}`} columns={[{ name: "Device", show: (x) => x.name, className: "w-[42%]" }, { name: "Made by", show: (x) => x.maker ?? "–" }, { name: "Version", show: (x) => x.version ?? "–" }, { name: "Date", show: (x) => x.date ?? "–", className: "w-28 tabular-nums" }, { name: "Signed", show: (x) => x.signed == null ? "–" : x.signed ? "Yes" : "No", className: "w-20 text-right" }]} />
      <Listing title="Environment variables" rows={d.variables} text={([n, v]) => `${n} ${v}`} columns={[{ name: "Name", show: ([n]) => n, className: "w-[30%]" }, { name: "Value", show: ([, v]) => v }]} />
    </>
  );
}

type Tab = "health" | "errors" | "apps" | "services" | "network" | "system";
export function DiagnosticsPage({ s, part }: PageProps) {
  const [tab, setTab] = useState<Tab>((part as Tab) ?? "health");
  const [d, setD] = useState(lastDiagnosis);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [picked, pick] = useState<string | null>(null);
  const check = () => {
    setBusy(true);
    api.diagnose().then((x) => { setD(x); setError(null); }, (e) => setError(String(e))).finally(() => setBusy(false));
  };
  // Opening the page checks once. Coming back within five minutes shows the same answer.
  useEffect(() => { if (!d || Date.now() - d.at > 300_000) check(); }, []);
  const checks = d?.checks.toSorted((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state)) ?? [];
  const sorted = d && { ...d, checks };
  const now = checks.find((c) => c.name === picked);
  return (
    <>
      <Pane className="p-7">
        <div className="flex flex-wrap items-center gap-x-9 gap-y-5">
          <CheckRing checks={checks} picked={picked} pick={pick} busy={busy} />
          <div className="min-w-64 flex-1">
            <h2 className="font-display text-[30px] font-semibold leading-tight" role="status">{error ? "The check did not finish" : !d || busy ? "Asking Windows how it is…" : verdict(d)}</h2>
            <p className="mt-1 min-h-11 max-w-[56ch] text-ink-2">{error ?? (now ? `${now.name}: ${now.title}` : "Looks at heat, drives, crashes, updates and protection, and if memory, monitor and cable run at full speed. It only reads, and nothing leaves this PC.")}</p>
            <div className="mt-3 flex flex-wrap items-center gap-4">
              <button className="button main press flex items-center gap-2" style={{ "--tone": "#0f9f8f" } as CSSProperties} disabled={busy} onClick={check}><RefreshCw size={15} aria-hidden />{busy ? "Checking…" : "Check again"}</button>
              {d && <span className="text-[13px] text-ink-3">Checked at {new Date(d.at).toLocaleTimeString(locale())}</span>}
            </div>
          </div>
        </div>
      </Pane>
      {sorted && (
        <Fragment>
          <Tabs label="Diagnostics" value={tab} onChange={setTab} tabs={[
            { id: "health", name: "Health", icon: HeartPulse, tone: "var(--good)", live: `${checks.length} checks` },
            { id: "errors", name: "Errors", icon: Bug, tone: "var(--low)", live: sorted.errors ? `${sorted.errors.reduce((n, e) => n + e.count, 0)} in 7 days` : "Not readable" },
            { id: "apps", name: "Apps", icon: AppWindow, tone: "var(--cpu)", live: `${sorted.apps.length} installed` },
            { id: "services", name: "Services", icon: Cog, tone: "var(--gpu)", live: `${sorted.services.filter((x) => x.running).length} running` },
            { id: "network", name: "Network", icon: Network, tone: "var(--down)", live: `${new Set(sorted.ports.map((p) => p.port)).size} open ports` },
            { id: "system", name: "System", icon: Puzzle, tone: "var(--rest)", live: sorted.windows.version ?? "Windows" },
          ]} />
          <Panel id={tab}>
            {tab === "health" && <Checks d={sorted} picked={picked} pick={pick} />}
            {tab === "errors" && <Errors list={sorted.errors} />}
            {tab === "apps" && <Apps d={sorted} />}
            {tab === "services" && <Services d={sorted} />}
            {tab === "network" && <Net d={sorted} />}
            {tab === "system" && <SystemTab d={sorted} uptime={s.uptime} />}
          </Panel>
        </Fragment>
      )}
    </>
  );
}
