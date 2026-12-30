import { Activity, BellRing, Check, ChevronRight, CircleHelp, Info, List, OctagonAlert, Rocket, ShieldCheck, ShieldAlert, TriangleAlert, BrickWall, type LucideIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { Fragment, useState, type CSSProperties, type ReactNode } from "react";
import { api, bytes, duration, usePolled, when, type Alert, type Connection, type Firewall, type Proc, type Rule, type Security, type Severity, type Signature } from "./api";
import { Connections, SortHead } from "./network";
import type { PageProps } from "./pages";
import { Fact, Pane, Panel, Segments, Tabs, useConfirm, useIdle, type Question } from "./ui";
import { fixed, locale } from "./lang";

type Ask = (q: Question) => void;
const LEVELS: Record<Severity, { name: string; tone: string; icon: LucideIcon; rank: number }> = {
  critical: { name: "Critical", tone: "--bad", icon: OctagonAlert, rank: 4 },
  high: { name: "High", tone: "--bad", icon: TriangleAlert, rank: 3 },
  medium: { name: "Medium", tone: "--low", icon: TriangleAlert, rank: 2 },
  low: { name: "Low", tone: "--fair", icon: Info, rank: 1 },
  info: { name: "Good to know", tone: "--cpu", icon: Info, rank: 0 },
};
const WATCHED = ["Programs that pretend to be part of Windows", "Programs changed after they were signed", "Unsigned programs in unusual folders or on the internet", "Documents that start command tools", "New programs that open with Windows", "Programs that begin waiting for connections", "Addresses on the threat list, once you download it", "Apps that send far more than usual", "New devices, found when you scan", "Changes to DNS, proxy and other network settings"];
const STATES: Record<Signature["state"], string> = { signed: "Signed", unsigned: "Not signed", changed: "Changed after signing", untrusted: "Certificate not accepted", unknown: "Not checked" };
const maker = (s: Signature) => (s.state === "signed" ? (s.publisher ?? "Signed") : STATES[s.state]);
const Maker = ({ s }: { s: Signature }) => <span className={s.state === "signed" ? "" : "font-medium"} style={s.state === "changed" ? { color: "var(--bad)" } : undefined}>{maker(s)}</span>;

function Shield({ d }: { d: Security }) {
  const idle = useIdle();
  const open = d.alerts.filter((a) => !a.dismissed && a.severity !== "info");
  const worst = open.toSorted((a, b) => LEVELS[b.severity].rank - LEVELS[a.severity].rank)[0];
  const tone = worst ? LEVELS[worst.severity].tone : "--good";
  const Icon = worst ? ShieldAlert : ShieldCheck;
  const { antivirus, antivirus_names, firewall, uac } = d.protection;
  const state = (v: boolean | null, on = "On", off = "Off") => (
    <span className="inline-flex items-baseline gap-2">{v == null ? <CircleHelp size={16} className="self-center" aria-hidden /> : v ? <Check size={16} className="self-center" style={{ color: "var(--good)" }} strokeWidth={3} aria-hidden /> : <TriangleAlert size={16} className="self-center" style={{ color: "var(--bad)" }} aria-hidden />}{v == null ? "Windows doesn't say" : v ? on : off}</span>
  );
  return (
    <Pane className="p-7">
      <div className="flex flex-wrap items-center gap-x-10 gap-y-6">
        <div className={`guard ${idle ? "idle" : ""}`} style={{ "--tone": `var(${tone})` } as CSSProperties} aria-hidden><i /><i /><span><Icon size={54} strokeWidth={1.6} /></span></div>
        <div className="min-w-64 flex-1">
          <h2 className="font-display text-[30px] font-semibold leading-tight">{!d.checked ? "Looking around…" : worst ? `${open.length} ${open.length === 1 ? "thing" : "things"} to look at` : "Nothing needs your attention"}</h2>
          <p className="mt-1 max-w-[52ch] text-ink-2">{worst ? worst.title : "Ultimate Toolset looks for unusual programs, connections and settings. It doesn't replace your antivirus."}</p>
          {d.checked && <p className="mt-2 text-[13px] text-ink-3">{d.procs.length} programs watched, last checked {new Date(d.checked).toLocaleTimeString(locale())}</p>}
          {d.problem && <p role="alert" className="mt-2">The last check did not finish: {d.problem}</p>}
        </div>
      </div>
      <dl className="mt-6 grid gap-3 sm:grid-cols-3">
        {([["Antivirus", antivirus, antivirus_names.join(", "), state(antivirus, "On and up to date", "Needs attention")], ["Firewall", firewall, "Blocks what nobody asked for", state(firewall)], ["Asks before big changes", uac, "User Account Control", state(uac)]] as const).map(([name, v, note, text]) => (
          <div key={name} className="guarded" style={{ "--tone": v == null ? "var(--ink-3)" : v ? "var(--good)" : "var(--bad)" } as CSSProperties}><dt className="text-[13px] text-ink-2">{name}</dt><dd><p className="text-[16px] font-semibold">{text}</p><p className="truncate text-[13px] text-ink-3" title={note}>{note}</p></dd></div>
        ))}
      </dl>
    </Pane>
  );
}

const Folding = ({ open, children }: { open: boolean; children: ReactNode }) => (
  <AnimatePresence initial={false}>{open && <motion.div className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}>{children}</motion.div>}</AnimatePresence>
);
const Arrow = ({ open }: { open: boolean }) => <ChevronRight size={16} aria-hidden className="shrink-0 text-ink-3" style={{ transform: open ? "rotate(90deg)" : "none", transition: "transform .2s" }} />;
const inWindows = (path: string) => /^[a-z]:\\windows\\/i.test(path);

const blockQuestion = (what: { path: string } | { ip: string }, name: string): Question => ({
  title: `Block ${name}?`, action: "Block", danger: true, run: () => api.block(what),
  body: <><p>This adds two rules to Windows Firewall that stop {"ip" in what ? "every program from exchanging data with this address" : "this program from using the internet and your network"}. You can delete them again under Firewall.</p><p className="selectable mt-3 break-all text-[13px]">{"ip" in what ? what.ip : what.path}</p></>,
});

function Alerts({ d, ask, again }: { d: Security; ask: Ask; again: () => void }) {
  const [open, setOpen] = useState<string | null>(null);
  const [old, setOld] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const list = d.alerts.filter((a) => a.dismissed === old).sort((a, b) => LEVELS[b.severity].rank - LEVELS[a.severity].rank || b.first - a.first);
  const done = d.alerts.length - d.alerts.filter((a) => !a.dismissed).length;
  const markAll = () => ask({
    title: `Mark all ${list.length} as fine?`, action: "Mark all as fine", run: () => api.dismissAll(list.map((a) => a.key)).then(again),
    body: <><p>They leave this list and the number beside Security goes away. You can still see them under "Marked as fine" and bring each one back.</p>{serious > 0 && <p className="mt-3 font-medium text-ink">{serious} of them {serious === 1 ? "is" : "are"} high or critical. Read {serious === 1 ? "it" : "those"} first.</p>}</>,
  });
  const serious = list.filter((a) => LEVELS[a.severity].rank >= 3).length;
  const mark = (a: Alert) => api.dismiss(a.key, !a.dismissed).then(() => { setError(null); again(); }, (e) => setError(`Not saved: ${e}`));
  return (
    <Pane title={old ? "Marked as fine" : "Alerts"} side={<div className="flex flex-wrap gap-2">
      {!old && list.length > 1 && <button className="button main press" onClick={markAll}>Mark all as fine</button>}
      {(done > 0 || old) && <button className="button press" onClick={() => setOld(!old)}>{old ? "Back to alerts" : `Show ${done} marked as fine`}</button>}
    </div>}>
      {error && <p role="alert" className="mb-3">{error}</p>}
      {!list.length && (old || !d.checked ? <p className="py-6 text-center text-ink-2">{old ? "Nothing is marked as fine." : "The first check is running."}</p> : (
        <div className="py-2">
          <p className="mb-4 flex items-center gap-3 text-[17px] font-semibold"><span className="tile" style={{ "--tone": "var(--good)", width: 36, height: 36 } as CSSProperties}><Check size={20} strokeWidth={3} aria-hidden /></span>No alerts. This is what is being watched:</p>
          <ul className="grid gap-x-8 gap-y-2 text-ink-2 sm:grid-cols-2">{WATCHED.map((w) => <li key={w} className="flex gap-2.5"><Check size={16} className="mt-0.5 shrink-0" style={{ color: "var(--good)" }} strokeWidth={3} aria-hidden />{w}</li>)}</ul>
        </div>
      ))}
      <ul>
        <AnimatePresence initial={false}>
          {list.map((a) => {
            const { name, tone, icon: Icon } = LEVELS[a.severity];
            return (
              <motion.li key={a.key} layout="position" exit={{ opacity: 0, x: 60 }} transition={{ duration: 0.25 }} className="border-t border-edge first:border-0">
                <button className="press flex w-full items-center gap-4 rounded-lg px-1 py-3 text-left" aria-expanded={open === a.key} onClick={() => setOpen(open === a.key ? null : a.key)}>
                  <span className="tile shrink-0" style={{ "--tone": `var(${tone})`, width: 34, height: 34 } as CSSProperties}><Icon size={18} aria-hidden /></span>
                  <span className="min-w-0 flex-1"><span className="block truncate font-medium">{a.title}</span><span className="text-[13px] text-ink-2">{name}</span></span>
                  <span className="whitespace-nowrap text-[13px] tabular-nums text-ink-2">{when(a.first)}</span><Arrow open={open === a.key} />
                </button>
                <Folding open={open === a.key}>
                  <div className="mb-4 ml-[52px] max-w-[78ch] space-y-3">
                    <p>{a.why}</p>
                    <div><h3 className="text-[13px] text-ink-3">What was seen</h3><ul className="selectable">{a.evidence.map((e) => <li key={e} className="break-words">{e}</li>)}</ul></div>
                    <div><h3 className="text-[13px] text-ink-3">What to do</h3><p>{a.next}</p></div>
                    <p className="text-[13px] text-ink-3">First seen {when(a.first)}, last seen {when(a.last)}</p>
                    <div className="flex flex-wrap gap-2 pt-1">
                      <button className="button press" onClick={() => mark(a)}>{a.dismissed ? "Show as an alert again" : "Mark as fine"}</button>
                      {a.ip && <button className="button press" onClick={() => ask(blockQuestion({ ip: a.ip! }, a.ip!))}>Block the address</button>}
                      {a.path && !inWindows(a.path) && <button className="button press" onClick={() => ask(blockQuestion({ path: a.path! }, a.subject))}>Block the program</button>}
                    </div>
                  </div>
                </Folding>
              </motion.li>
            );
          })}
        </AnimatePresence>
      </ul>
    </Pane>
  );
}

type Sort = "name" | "maker" | "cpu" | "memory" | "links";
function Programs({ d, ask }: { d: Security; ask: Ask }) {
  const [find, setFind] = useState(""), [sort, setSort] = useState<Sort>("cpu"), [only, setOnly] = useState(0), [all, setAll] = useState(false), [open, setOpen] = useState<string | null>(null);
  const { data: traffic } = usePolled(api.traffic, "programs", 2000);
  const links = Map.groupBy(traffic?.apps.flatMap((a) => a.connections) ?? ([] as Connection[]), (c) => c.pid);
  const count = (p: Proc) => links.get(p.pid)?.length ?? 0;
  const order: Record<Sort, (a: Proc, b: Proc) => number> = {
    name: (a, b) => a.name.localeCompare(b.name), maker: (a, b) => maker(a.signature).localeCompare(maker(b.signature)),
    cpu: (a, b) => b.cpu - a.cpu, memory: (a, b) => b.memory - a.memory, links: (a, b) => count(b) - count(a),
  };
  const text = find.trim().toLowerCase();
  const list = d.procs
    .filter((p) => (only !== 1 || !["signed", "unknown"].includes(p.signature.state)) && (only !== 2 || p.ports.length) && (!text || `${p.name} ${p.path ?? ""} ${maker(p.signature)} ${p.pid}`.toLowerCase().includes(text)))
    .sort((a, b) => order[sort](a, b) || a.name.localeCompare(b.name) || a.pid - b.pid);
  const parent = (p: Proc) => { const x = d.procs.find((q) => q.pid === p.parent && q.started <= p.started); return x ? `${x.name} (${x.pid})` : p.parent ? "Already closed" : "–"; };
  return (
    <Pane title="Running programs" side={<Segments label="Show programs" options={[{ label: "All", ms: 0 }, { label: "Not signed", ms: 1 }, { label: "Open ports", ms: 2 }]} value={only} onChange={setOnly} />}>
      <input className="field selectable mb-4 max-w-80" type="search" placeholder="Find a program, maker or folder" aria-label="Find a program, maker or folder" value={find} onChange={(e) => setFind(e.target.value)} />
      <table className="w-full">
        <thead className="text-left text-[13px] text-ink-3"><tr><SortHead id="name" {...{ sort, setSort }}>Program</SortHead><SortHead id="maker" {...{ sort, setSort }}>Made by</SortHead><SortHead id="links" className="text-right" {...{ sort, setSort }}>Connections</SortHead><SortHead id="cpu" className="text-right" {...{ sort, setSort }}>CPU</SortHead><SortHead id="memory" className="text-right" {...{ sort, setSort }}>Memory</SortHead></tr></thead>
        <tbody>
          {list.slice(0, all || text ? 400 : 15).map((p) => {
            const key = `${p.pid} ${p.started}`;
            return (
              <Fragment key={key}>
                <tr className="row border-t border-edge">
                  <td className="max-w-0 py-1" style={{ width: "38%" }}><button className="press flex w-full items-center gap-2 rounded-lg px-1 py-1.5 text-left" aria-expanded={open === key} onClick={() => setOpen(open === key ? null : key)}><Arrow open={open === key} /><span className="truncate font-medium">{p.name}</span><span className="text-[12px] tabular-nums text-ink-3">{p.pid}</span></button></td>
                  <td className="max-w-0 truncate pr-3 text-ink-2" title={maker(p.signature)}><Maker s={p.signature} /></td>
                  <td className="w-28 text-right tabular-nums">{count(p) || ""}</td><td className="w-20 text-right tabular-nums">{p.cpu < 0.05 ? "0%" : `${fixed(p.cpu, 1)}%`}</td><td className="w-24 text-right tabular-nums">{bytes(p.memory)}</td>
                </tr>
                <tr><td colSpan={5} className="p-0"><Folding open={open === key}>
                  <div className="pb-3 pl-7 pr-1">
                    <dl><Fact label="File"><span className="break-all">{p.path ?? "Windows doesn't show it"}</span></Fact><Fact label="Signature">{STATES[p.signature.state]}{p.signature.publisher ? `, ${p.signature.publisher}` : ""}</Fact><Fact label="Started by">{parent(p)}</Fact><Fact label="Running for">{p.started ? duration(Math.max(0, Date.now() / 1000 - p.started)) : "–"}</Fact><Fact label="Ports open to other devices">{p.ports.join(", ") || "None"}</Fact></dl>
                    {links.get(p.pid) && <div className="-ml-9 mt-2"><Connections list={links.get(p.pid)!} /></div>}
                    {p.path && !inWindows(p.path) && <button className="button press mt-2" onClick={() => ask(blockQuestion({ path: p.path! }, p.name))}>Block in the firewall</button>}
                  </div>
                </Folding></td></tr>
              </Fragment>
            );
          })}
        </tbody>
      </table>
      {!list.length && <p className="py-6 text-center text-ink-2">No program matches.</p>}
      {!text && list.length > 15 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the first 15" : `Show all ${list.length}`}</button>}
      <p className="mt-4 text-[13px] text-ink-3">Not signed only means the maker is unknown to Windows. Many small programs and games aren't signed.</p>
    </Pane>
  );
}

function Startup({ d }: { d: Security }) {
  const [windows, setWindows] = useState(false);
  const hidden = d.startup.filter((e) => e.windows).length, list = d.startup.filter((e) => windows || !e.windows);
  return (
    <Pane title="Starts by itself" side={hidden > 0 && <button className="button press" onClick={() => setWindows(!windows)}>{windows ? "Hide Windows' own" : `Show ${hidden} of Windows' own`}</button>}>
      <table className="selectable w-full">
        <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Name</th><th className="pb-2 font-normal">Made by</th><th className="pb-2 font-normal">When</th><th className="pb-2 text-right font-normal">State</th></tr></thead>
        <tbody>{list.map((e) => (
          <tr key={`${e.place} ${e.name}`} className="row border-t border-edge">
            <td className="max-w-0 py-2 pr-3" style={{ width: "48%" }}><p className="truncate font-medium" title={e.name}>{e.name}</p><p className="truncate text-[13px] text-ink-3" title={e.command}>{e.path ?? e.command}</p></td>
            <td className="max-w-0 truncate pr-3 text-ink-2" style={{ width: "22%" }} title={maker(e.signature)}>{/\.lnk$/i.test(e.path ?? "") ? "Shortcut" : <Maker s={e.signature} />}</td><td className="pr-3 text-ink-2">{e.place}</td><td className="text-right">{e.on ? "On" : <span className="text-ink-3">Off</span>}</td>
          </tr>
        ))}</tbody>
      </table>
      {!list.length && <p className="py-6 text-center text-ink-2">{d.checked ? "Nothing starts by itself." : "Still reading the list."}</p>}
      <p className="mt-4 text-[13px] text-ink-3">To turn one off, use Startup apps in Task Manager. You get an alert when something new is added.</p>
    </Pane>
  );
}

function Events({ d }: { d: Security }) {
  const [all, setAll] = useState(false);
  return (
    <Pane title="Programs that opened and closed">
      {!d.events.length && <p className="py-6 text-center text-ink-2">Nothing has opened or closed since Ultimate Toolset started.</p>}
      <table className="selectable w-full">
        <tbody>{d.events.slice(0, all ? 400 : 20).map((e, i) => (
          <tr key={`${e.t} ${e.pid} ${e.started} ${i}`} className="row border-t border-edge first:border-0">
            <td className="w-24 py-2 tabular-nums text-ink-2">{new Date(e.t).toLocaleTimeString(locale())}</td>
            <td className="w-24"><span className="flex items-center gap-2"><span className="size-2 rounded-full" style={{ background: `var(${e.started ? "--good" : "--loss"})` }} aria-hidden />{e.started ? "Opened" : "Closed"}</span></td>
            <td className="max-w-0"><p className="truncate" title={e.path ?? ""}><span className="font-medium">{e.name}</span> <span className="text-[13px] text-ink-3">{e.path}</span></p></td>
            <td className="w-56 truncate pl-3 text-right text-[13px] text-ink-2">{e.parent && `by ${e.parent}`}</td>
          </tr>
        ))}</tbody>
      </table>
      {d.events.length > 20 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the latest 20" : `Show all ${d.events.length}`}</button>}
      <p className="mt-4 text-[13px] text-ink-3">Looks every two seconds, so a program that opens and closes faster can be missed. Kept until you close Ultimate Toolset.</p>
    </Pane>
  );
}

const FILTERS = [{ label: "On", ms: 0 }, { label: "Blocking", ms: 1 }, { label: "Made here", ms: 2 }, { label: "All", ms: 3 }];
function FirewallTab({ ask, round }: { ask: Ask; round: number }) {
  const [find, setFind] = useState(""), [filter, setFilter] = useState(0), [all, setAll] = useState(false), [again, setAgain] = useState(0);
  const { data, error } = usePolled(api.firewall, `${round} ${again}`, 15_000);
  const text = find.trim().toLowerCase();
  const list = (data?.rules ?? []).filter((r) => [r.on, r.on && r.blocks, r.ours, true][filter] && (!text || `${r.name} ${r.app ?? ""} ${r.ports} ${r.addresses}`.toLowerCase().includes(text)));
  const change = (run: () => Promise<unknown>) => () => run().then(() => setAgain((n) => n + 1));
  const toggle = (r: Rule) => ask({
    title: `Turn ${r.on ? "off" : "on"} this rule?`, action: r.on ? "Turn off" : "Turn on", danger: r.on === r.blocks, run: change(() => api.switchRule(r.id, !r.on)),
    body: <><p className="font-medium text-ink">{r.name}</p><p className="mt-1">{r.on === r.blocks ? (r.on ? "What it blocks now will be able to get through." : "It will let connections through that may be stopped now.") : r.on ? "What it lets through now may stop working." : "It will block connections that work now."}</p></>,
  });
  if (error) return <Pane title="Firewall"><p>{error}</p></Pane>;
  if (!data) return <Pane title="Firewall"><p className="text-ink-2">Reading the rules…</p></Pane>;
  return (
    <>
      <div className="grid grid-cols-3 gap-5">{data.profiles.map((p: Firewall["profiles"][number]) => (
        <Pane key={p.name} title={p.name} side={p.active && <span className="text-[13px] font-medium">In use now</span>}>
          <p className="flex items-center gap-2 text-[17px] font-semibold">{p.on ? <Check size={19} strokeWidth={3} style={{ color: "var(--good)" }} aria-hidden /> : <TriangleAlert size={19} style={{ color: "var(--bad)" }} aria-hidden />}{p.on ? "On" : "Off"}</p>
          <p className="mt-1 text-[13px] text-ink-2">{p.blocks_incoming ? "Blocks" : "Allows"} incoming and {p.blocks_outgoing ? "blocks" : "allows"} outgoing connections that no rule covers.</p>
        </Pane>
      ))}</div>
      <Pane title="Rules" side={<Segments label="Show rules" options={FILTERS} value={filter} onChange={setFilter} />}>
        <input className="field selectable mb-4 max-w-80" type="search" placeholder="Find a rule, program or port" aria-label="Find a rule, program or port" value={find} onChange={(e) => setFind(e.target.value)} />
        <table className="w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Rule</th><th className="pb-2 font-normal">Does</th><th className="pb-2 font-normal">Ports</th><th className="pb-2 font-normal">Where</th><th className="pb-2 text-right font-normal">State</th></tr></thead>
          <tbody>{list.slice(0, all ? 600 : 15).map((r) => (
            <tr key={r.id} className="row border-t border-edge">
              <td className="max-w-0 py-2 pr-3" style={{ width: "42%" }}><p className="truncate font-medium" title={r.name}>{r.name}</p>{r.app && <p className="truncate text-[13px] text-ink-3" title={r.app}>{r.app}</p>}{r.addresses !== "Any" && <p className="truncate text-[13px] text-ink-3" title={r.addresses}>Address {r.addresses}</p>}</td>
              <td className="pr-3">{r.blocks ? "Blocks" : "Allows"} {r.incoming ? "incoming" : "outgoing"}</td><td className="max-w-0 truncate pr-3 text-ink-2" style={{ width: "15%" }} title={`${r.protocol} ${r.ports}`}>{r.protocol === "Any" ? "Any" : `${r.protocol}${r.ports === "Any" ? "" : ` ${r.ports}`}`}</td><td className="pr-3 text-ink-2">{r.profiles}</td>
              <td className="whitespace-nowrap py-1.5 text-right">
                {r.ours && <button className="button press mr-2" onClick={() => ask({ title: "Delete this rule?", action: "Delete", danger: true, body: `Everything named “${r.name}” is removed, in both directions, so it can connect again.`, run: change(() => api.deleteRule(r.name)) })}>Delete</button>}
                <button className="switch" role="switch" aria-checked={r.on} aria-label={`${r.name}, ${r.on ? "on" : "off"}`} onClick={() => toggle(r)}><i /></button>
              </td>
            </tr>
          ))}</tbody>
        </table>
        {!list.length && <p className="py-6 text-center text-ink-2">{filter === 2 && !text ? "You haven't blocked anything here yet. Open a program under Programs to block it." : "No rule matches."}</p>}
        {list.length > 15 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the first 15" : `Show all ${list.length}`}</button>}
      </Pane>
      <Pane title="Blocked connections">
        {!data.blocked ? <p className="max-w-[80ch] text-ink-2">Windows isn't keeping a record of blocked connections. To start one, open Windows Defender Firewall with Advanced Security, then Properties, then Logging, and set "Log dropped packets" to Yes.</p>
          : !data.blocked.length ? <p className="text-ink-2">Nothing was blocked recently.</p>
          : <table className="selectable w-full"><tbody>{data.blocked.slice(0, 40).map((b, i) => <tr key={i} className="border-t border-edge first:border-0"><td className="py-1.5 tabular-nums text-ink-2">{b.time}</td><td>{b.incoming ? "Incoming" : "Outgoing"} {b.protocol}</td><td>{b.from}</td><td>{b.to}</td><td className="text-right tabular-nums">port {b.port}</td></tr>)}</tbody></table>}
      </Pane>
    </>
  );
}

function ThreatList({ d, again }: { d: Security; again: () => void }) {
  const [state, setState] = useState<{ busy: boolean; text: string | null }>({ busy: false, text: null });
  const get = () => { setState({ busy: true, text: null }); api.download("threats").then(() => { setState({ busy: false, text: "Up to date." }); again(); }, (e) => setState({ busy: false, text: `Not downloaded: ${e}` })); };
  const { made, ranges } = d.threats;
  return (
    <Pane title="Threat list" side={<button className="button press" disabled={state.busy} onClick={get}>{state.busy ? "Downloading…" : made ? "Update list" : "Download list"}</button>}>
      <p className="max-w-[85ch] text-ink-2">{made ? `${ranges.toLocaleString(locale())} address ranges run by criminals, from Spamhaus DROP, dated ${when(made)}.` : "There is no list yet, so connections can't be compared with known bad addresses. It's a small free file from Spamhaus."} Your connections are compared with it on this PC. It only downloads when you press the button.</p>
      {state.text && <p role="status" className="mt-2">{state.text}</p>}
    </Pane>
  );
}

type Tab = "alerts" | "programs" | "startup" | "activity" | "firewall";
export function SecurityPage({ part }: PageProps) {
  const [tab, setTab] = useState<Tab>((part as Tab) ?? "alerts");
  const [round, setRound] = useState(0);
  const [ask, dialog] = useConfirm();
  const { data: d, error } = usePolled(api.security, round, 2000);
  const again = () => setRound((n) => n + 1);
  if (!d) return <p className="grid h-[50vh] place-items-center text-ink-2" role="status">{error ? `Security could not be read: ${error}` : "Looking around…"}</p>;
  const open = d.alerts.filter((a) => !a.dismissed).length;
  // After a block, the firewall list is read again.
  const question: Ask = (q) => ask({ ...q, run: () => q.run().then(again) });
  return (
    <>
      <Shield d={d} />
      <Tabs label="Security" value={tab} onChange={setTab} tabs={[
        { id: "alerts", name: "Alerts", icon: BellRing, tone: "#d6455d", live: open ? `${open} open` : "None" },
        { id: "programs", name: "Programs", icon: List, tone: "var(--cpu)", live: `${d.procs.length} running` },
        { id: "startup", name: "Startup", icon: Rocket, tone: "var(--ram)", live: `${d.startup.filter((e) => !e.windows && e.on).length} on` },
        { id: "activity", name: "Activity", icon: Activity, tone: "var(--gpu)", live: `${d.events.length} since opening` },
        { id: "firewall", name: "Firewall", icon: BrickWall, tone: "var(--down)", live: d.protection.firewall == null ? "Windows Firewall" : d.protection.firewall ? "On" : "Off" },
      ]} />
      <Panel id={tab}>
        {tab === "alerts" && <><Alerts d={d} ask={question} again={again} /><ThreatList d={d} again={again} /></>}
        {tab === "programs" && <Programs d={d} ask={question} />}
        {tab === "startup" && <Startup d={d} />}
        {tab === "activity" && <Events d={d} />}
        {tab === "firewall" && <FirewallTab ask={question} round={round} />}
      </Panel>
      {dialog}
    </>
  );
}
