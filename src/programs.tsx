import { ChevronRight, Cpu, FolderOpen, Layers, MemoryStick, OctagonX, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useMemo, useRef, useState, type CSSProperties } from "react";
import { api, bytes, duration, percent, usePolled, type Running } from "./api";
import { fixed, t } from "./lang";
import { SortHead } from "./network";
import type { PageProps } from "./pages";
import { AppMark, Pane, Segments, Stat, useConfirm } from "./ui";

interface App { key: string; name: string; path: string | null; list: Running[]; cpu: number; memory: number; window: boolean; keep: Running["keep"]; started: number }
const KINDS = [{ label: "With a window", ms: 0 }, { label: "In the background", ms: 1 }, { label: "Part of Windows", ms: 2 }, { label: "All", ms: 3 }];
const inWindows = (path: string | null) => !!path && /^[a-z]:\\windows\\/i.test(path);

/** A browser alone runs as twenty programs, so those from one file stand together. */
function together(list: Running[]): App[] {
  const groups = Map.groupBy(list, (p) => (p.path ?? p.name).toLowerCase());
  return [...groups].map(([key, list]) => ({
    key, list: list.toSorted((a, b) => b.memory - a.memory), name: list[0].name.replace(/\.exe$/i, ""), path: list[0].path, cpu: list.reduce((n, p) => n + p.cpu, 0), memory: list.reduce((n, p) => n + p.memory, 0),
    window: list.some((p) => p.window), keep: list.find((p) => p.keep)?.keep ?? null, started: Math.min(...list.map((p) => p.started)),
  }));
}

type Sort = "name" | "cpu" | "memory" | "time";
const ORDER: Record<Sort, (a: App, b: App) => number> = { name: (a, b) => a.name.localeCompare(b.name), cpu: (a, b) => b.cpu - a.cpu, memory: (a, b) => b.memory - a.memory, time: (a, b) => a.started - b.started };
const share = (v: number) => (v < 0.05 ? "0%" : `${fixed(v, 1)}%`);

export function ProgramsPage({ s }: PageProps) {
  const [round, setRound] = useState(0);
  const { data, error } = usePolled(api.programs, round, 2000);
  const [find, setFind] = useState(""), [kind, setKind] = useState(0), [sort, setSort] = useState<Sort>("memory"), [open, setOpen] = useState<string | null>(null), [all, setAll] = useState(false);
  const [said, setSaid] = useState<{ text: string; again?: App } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [ask, dialog] = useConfirm();
  const apps = useMemo(() => together(data ?? []), [data]);

  // Under the pointer the rows keep their places, or a click could land on another program's button.
  const held = useRef(false), places = useRef(new Map<string, number>());
  const text = find.trim().toLowerCase();
  const list = apps
    .filter((a) => (text || [a.window, !a.window && !a.keep && !inWindows(a.path), !a.window && (!!a.keep || inWindows(a.path)), true][kind]) && (!text || `${a.name} ${a.path ?? ""} ${a.list.map((p) => p.pid).join(" ")}`.toLowerCase().includes(text)))
    .sort(ORDER[sort]);
  if (held.current) list.sort((a, b) => (places.current.get(a.key) ?? 1e6) - (places.current.get(b.key) ?? 1e6));
  else places.current = new Map(list.map((a, i) => [a.key, i]));

  const close = async (a: App, force: boolean) => {
    setSaid(null);
    setBusy(a.key);
    try {
      const r = await api.closePrograms((force ? a.list : a.list.filter((p) => p.window)).map(({ pid, started }) => ({ pid, started })), force);
      if (r.asked) setSaid({ text: `${a.name} is still open. It may be asking you whether to save something.`, again: a });
      // One part ends the others on its way out, so "no longer running" is good news.
      else if (r.closed) setSaid({ text: `${a.name} is closed.` });
      else setSaid({ text: `${a.name} was not closed. ${r.problems.map((p) => `${t(p)}.`).join(" ")}` });
      return r;
    } finally {
      setBusy(null);
      setRound((n) => n + 1);
    }
  };
  const force = (a: App) => ask({
    title: `Force ${a.name} to close?`, action: "Force close", danger: true, run: () => close(a, true),
    body: <><p>It ends at once and can't save anything. Work you haven't saved in it is lost.</p>{a.list.length > 1 && <p className="mt-2">All {a.list.length} parts of it are closed.</p>}{/^explorer$/i.test(a.name) && <p className="mt-2">This is your desktop and taskbar. They disappear for a moment and come back.</p>}{inWindows(a.path) && !/^explorer$/i.test(a.name) && <p className="mt-2">It belongs to Windows, so something may stop working until you restart the PC.</p>}</>,
  });

  if (error && !data) return <Pane><p role="alert">{error}</p></Pane>;
  const shown = list.slice(0, all || text ? 400 : 25);
  return (
    <>
      <div className="grid gap-5 sm:grid-cols-3">
        <Stat name="Programs" icon={Layers} tone="var(--good)" value={data ? String(apps.length) : "–"} note={data && `${apps.filter((a) => a.window).length} with a window, ${data.length} processes`} />
        <Stat name="CPU in use" icon={Cpu} tone="var(--cpu)" value={percent(s.cpu.usage)} note={apps.length ? `Most: ${apps.toSorted(ORDER.cpu)[0].name}` : ""} />
        <Stat name="Memory in use" icon={MemoryStick} tone="var(--ram)" value={bytes(s.memory.used)} note={`of ${bytes(s.memory.total)}`} />
      </div>
      <Pane title="Running programs" side={<Segments label="Which programs" options={KINDS} value={kind} onChange={(k) => { held.current = false; setKind(k); }} />}>
        <input className="field selectable mb-4 max-w-80" type="search" placeholder="Find a program or folder" aria-label="Find a program or folder" value={find} onChange={(e) => setFind(e.target.value)} />
        <AnimatePresence initial={false}>
          {said && (
            <motion.div role="status" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} className="overflow-hidden">
              <p className="mb-4 flex flex-wrap items-center gap-3 rounded-xl px-4 py-2.5" style={{ background: "var(--well)" }}><span className="flex-1">{said.text}</span>{said.again && <button className="button danger press" onClick={() => force(said.again!)}>Force close</button>}<button className="button press" onClick={() => setSaid(null)}>OK</button></p>
            </motion.div>
          )}
        </AnimatePresence>
        <table className="w-full" onPointerEnter={() => (held.current = true)} onPointerLeave={() => (held.current = false)}>
          <thead className="text-left text-[13px] text-ink-3"><tr><SortHead id="name" {...{ sort, setSort }}>Program</SortHead><SortHead id="time" className="text-right" {...{ sort, setSort }}>Running for</SortHead><SortHead id="cpu" className="text-right" {...{ sort, setSort }}>CPU</SortHead><SortHead id="memory" className="text-right" {...{ sort, setSort }}>Memory</SortHead><th className="w-60" /></tr></thead>
          {shown.map((a) => (
            <tbody key={a.key}>
              <tr className="row border-t border-edge" style={{ opacity: busy === a.key ? 0.5 : 1 }}>
                <td className="max-w-0 py-1.5" style={{ width: "36%" }}>
                  <button className="press flex w-full items-center gap-3 rounded-lg px-1 py-1 text-left" aria-expanded={open === a.key} onClick={() => setOpen(open === a.key ? null : a.key)}>
                    <ChevronRight size={16} aria-hidden className="shrink-0 text-ink-3" style={{ transform: open === a.key ? "rotate(90deg)" : "none", transition: "transform .2s" }} />
                    <AppMark name={a.name} path={a.path} /><span className="truncate font-medium" title={a.path ?? a.name}>{a.name}</span>{a.list.length > 1 && <span className="text-[12px] tabular-nums text-ink-3">{a.list.length}</span>}
                  </button>
                </td>
                <td className="whitespace-nowrap text-right tabular-nums text-ink-2">{a.started ? duration(Math.max(0, Date.now() / 1000 - a.started)) : "–"}</td>
                <td className="w-20 text-right tabular-nums">{share(a.cpu)}</td>
                <td className="w-32 pl-6 text-right tabular-nums">{bytes(a.memory)}<span className="meter mt-1 block" style={{ "--tone": "var(--ram)", "--at": `${Math.min(100, (a.memory / s.memory.total) * 400)}%` } as CSSProperties} aria-hidden><i /></span></td>
                <td className="whitespace-nowrap pl-4 text-right">
                  {a.keep ? <span className="text-[13px] text-ink-3">{a.keep === "self" ? "This app" : "Windows needs it"}</span> : <>
                    {a.window && <button className="button press" disabled={!!busy} onClick={() => void close(a, false).catch((e) => setSaid({ text: String(e) }))}><X size={14} strokeWidth={3} className="mr-1.5 inline align-[-2px]" aria-hidden />Close</button>}
                    <button className="button press ml-2" disabled={!!busy} onClick={() => force(a)}><OctagonX size={14} className="mr-1.5 inline align-[-2px]" style={{ color: "var(--bad)" }} aria-hidden />Force close</button>
                  </>}
                </td>
              </tr>
              {open === a.key && (
                <tr><td colSpan={5} className="pb-4 pl-8 pr-1">
                  <p className="selectable mb-2 break-all text-[13px] text-ink-2">{a.path ?? "Windows doesn't show where this program is"}</p>
                  {a.path && <button className="button press mb-3" onClick={() => void api.showProgram(a.list[0].pid).catch((e) => setSaid({ text: String(e) }))}><FolderOpen size={14} className="mr-1.5 inline align-[-2px]" aria-hidden />Show in its folder</button>}
                  <ul className="grid gap-x-8 text-[13px] sm:grid-cols-2">{a.list.slice(0, 60).map((p) => <li key={p.pid} className="flex justify-between border-t border-edge py-1 tabular-nums"><span className="text-ink-2">Process {p.pid}</span><span>{share(p.cpu)}, {bytes(p.memory)}</span></li>)}</ul>
                </td></tr>
              )}
            </tbody>
          ))}
        </table>
        {!list.length && <p className="py-6 text-center text-ink-2">{data ? "No program matches." : "Reading the list…"}</p>}
        {!text && list.length > 25 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the first 25" : `Show all ${list.length}`}</button>}
        <p className="mt-4 max-w-[90ch] text-[13px] text-ink-3">Close does the same as the X in the program's own window, so it can ask you to save. Force close ends it at once. What Windows can't run without has no buttons. The list keeps its order while the pointer is on it.</p>
      </Pane>
      {dialog}
    </>
  );
}
