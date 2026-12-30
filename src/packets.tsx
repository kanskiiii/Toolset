import { ArrowDownLeft, ArrowUpRight, Boxes, Eraser, Filter, Pause, Play, Save, Square, Waves, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { memo, useEffect, useRef, useState, type CSSProperties } from "react";
import { api, bytes, type Packet, type PacketDetail, type PacketView } from "./api";
import { locale } from "./lang";
import { Fact, Pane, Stat, useConfirm } from "./ui";

/** Each kind keeps its colour in the bar, the list and the details. */
const TONES: Record<string, string> = {
  HTTPS: "#2f8f6b", QUIC: "#1c7fd6", DNS: "#c98a10", mDNS: "#a87408", HTTP: "#d6455d", TCP: "#7a5cf0", UDP: "#0a8fb0", ICMP: "#d63a9c", ICMPv6: "#d63a9c", ARP: "#e06f1a", IGMP: "#b0459a", NTP: "#5b7f2a", SSDP: "#8a6fd0", SMB: "#b8504a",
};
const tone = (kind: string) => TONES[kind] ?? "#77719a";
const kindOf = (p: Packet) => p.service ?? p.protocol;
const QUICK = [["TCP", "tcp"], ["UDP", "udp"], ["DNS", "dns"], ["HTTPS", "https"], ["Coming in", "in"], ["Going out", "out"]] as const;
const clock = (at: number) => new Date(at / 1000).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit", second: "2-digit", fractionalSecondDigits: 3 });
const end = (a: string | null, port: number | null) => (a ? (port == null ? a : a.includes(":") ? `[${a}]:${port}` : `${a}:${port}`) : "–");

const Line = memo(function Line({ p, picked, pick }: { p: Packet; picked: boolean; pick: (n: number) => void }) {
  return (
    <button className="packet" style={{ "--tone": tone(kindOf(p)) } as CSSProperties} aria-pressed={picked} onClick={() => pick(p.n)} translate="no">
      <span className="text-ink-2">{clock(p.at)}</span>
      {p.out ? <ArrowUpRight size={14} aria-label="Out" color="var(--up)" /> : <ArrowDownLeft size={14} aria-label="In" color="var(--down)" />}
      <b>{kindOf(p)}</b>
      <span className="truncate">{p.app ?? "–"}</span>
      <span className="truncate" title={end(p.out ? p.to : p.from, p.out ? p.to_port : p.from_port)}>{p.host ?? end(p.out ? p.to : p.from, p.out ? p.to_port : p.from_port)}</span>
      <span className="text-right">{p.size}</span>
      <Info text={p.info} />
    </button>
  );
});
function Info({ text }: { text: string }) { return <span className="truncate text-ink-2">{text}</span>; }

/** Sixteen bytes a row, with the letters beside them. */
function Bytes({ data }: { data: number[] }) {
  const rows = Array.from({ length: Math.ceil(data.length / 16) }, (_, i) => data.slice(i * 16, i * 16 + 16));
  return <pre className="selectable hex" translate="no">{rows.map((r, i) => `${(i * 16).toString(16).padStart(4, "0")}  ${r.map((b) => b.toString(16).padStart(2, "0")).join(" ").padEnd(48)} ${r.map((b) => (b > 31 && b < 127 ? String.fromCharCode(b) : ".")).join("")}`).join("\n")}</pre>;
}

function Detail({ n, close, narrow }: { n: number; close: () => void; narrow: (filter: string) => void }) {
  const [d, setD] = useState<PacketDetail | null>(null), [gone, setGone] = useState(false);
  useEffect(() => { let here = true; void api.packet(n).then((d) => { if (here) { setD(d); setGone(!d); } }); return () => { here = false; }; }, [n]);
  if (gone) return <p className="p-4 text-ink-2">This packet is no longer kept.</p>;
  if (!d) return <p className="p-4 text-ink-2">Reading…</p>;
  const p = d.row, [other, port] = p.out ? [p.to, p.to_port] : [p.from, p.from_port], mine = p.out ? p.from_port : p.to_port;
  return (
    <div className="rounded-2xl p-5" style={{ background: "var(--well)" }}>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <h3 className="mr-auto text-[16px] font-semibold">{`Packet ${p.n}`}</h3>
        {other && mine != null && <button className="button press" onClick={() => narrow(`ip:${other} port:${mine}`)}>Only this conversation</button>}
        {other && <button className="button press" onClick={() => narrow(`ip:${other}`)}>Only this address</button>}
        {p.app && <button className="button press" onClick={() => narrow(`app:${p.app!.replaceAll(" ", "_")}`)}>Only this app</button>}
        <button className="button press" aria-label="Close" onClick={close}><X size={15} aria-hidden /></button>
      </div>
      <div className="grid gap-x-10 gap-y-3 lg:grid-cols-2">
        <section><h4 className="text-[13px] text-ink-3">Overview</h4><dl>
          <Fact label="Time"><span translate="no">{clock(p.at)}</span></Fact><Fact label="App"><span translate="no">{p.app ?? "–"}</span></Fact>
          <Fact label="Other end"><span translate="no">{p.host ? `${p.host}, ` : ""}{end(other, port)}</span></Fact><Fact label="Size">{bytes(p.size)}</Fact>
          {p.dropped && <Fact label="Dropped">Windows threw this packet away</Fact>}
        </dl></section>
        {d.layers.map((l) => <section key={l.name}><h4 className="text-[13px] text-ink-3" translate="no">{l.name}</h4><dl>{l.rows.map(([k, v]) => <Fact key={k} label={k}>{v}</Fact>)}</dl></section>)}
      </div>
      {!!d.bytes.length && <div className="mt-4"><Bytes data={d.bytes} /></div>}
      {d.cut > 0 && <p className="mt-2 text-[13px] text-ink-3">{`${d.cut} more bytes were not kept.`}</p>}
    </div>
  );
}

export function PacketsPage() {
  const [text, setText] = useState(""), [view, setView] = useState<PacketView | null>(null), [error, setError] = useState<string | null>(null), [note, setNote] = useState<string | null>(null);
  const [held, setHeld] = useState(false), [picked, setPicked] = useState<number | null>(null), [contents, setContents] = useState(false), [busy, setBusy] = useState(false);
  const [ask, dialog] = useConfirm();
  const wanted = useRef(text);
  wanted.current = text;
  const read = () => api.packets(wanted.current).then((v) => { setView(v); }, (e) => setError(String(e)));
  useEffect(() => {
    if (held) return;
    void read();
    const id = setInterval(() => void (document.hidden || read()), 1000);
    return () => clearInterval(id);
  }, [held]);
  useEffect(() => { const id = setTimeout(() => void read(), 180); return () => clearTimeout(id); }, [text]);
  // Leaving the page ends it. What was caught stays until the next start.
  useEffect(() => () => void api.stopPackets(), []);

  const running = !!view?.running;
  const start = async () => {
    setBusy(true); setError(null); setNote(null); setPicked(null); setHeld(false);
    await api.startPackets(contents).catch((e) => setError(String(e)));
    await read();
    setBusy(false);
  };
  /** Asked once on this PC. */
  const begin = () => localStorage.getItem("may-read") ? void start() : ask({
    title: "Read this PC's traffic?",
    action: "Start",
    body: <><p>The app shows what goes in and out of this PC, and only while this page is open. Nothing is uploaded.</p><p className="mt-2">Do this on your own PC. If other people use it, or it belongs to work or school, ask first: reading someone's traffic without their permission can be against the law.</p></>,
    run: async () => { localStorage.setItem("may-read", "yes"); void start(); },
  });
  const stop = async () => { setBusy(true); await api.stopPackets(); await read(); setBusy(false); };
  const words = text.trim().split(/\s+/).filter(Boolean);
  const flip = (w: string) => setText((words.includes(w) ? words.filter((x) => x !== w) : [...words, w]).join(" "));
  const turn = (on: boolean) => on
    ? ask({ title: "Also keep what is inside?", action: "Keep contents", body: <><p>Most of it is encrypted and can't be read by anyone. What isn't can hold private things, even passwords on old websites.</p><p className="mt-2">It stays in this PC's memory and goes away with the app. A file you save contains it, so be careful who gets it.</p></>, run: async () => setContents(true) })
    : setContents(false);
  const save = () => api.savePackets(text).then((f) => setNote(`Saved as ${f}`), (e) => setNote(`Not saved: ${e}`));
  const peak = Math.max(0, ...(view?.pace ?? [])), most = Math.max(1, peak), sum = Math.max(1, view?.bytes ?? 0);

  return (
    <>
      <Pane>
        <div className="flex flex-wrap items-center gap-4">
          <button className="button main press flex items-center gap-2 text-[15px]" style={running ? { "--tone": "var(--bad)" } as CSSProperties : undefined} disabled={busy} onClick={running ? stop : begin}>{running ? <Square size={15} aria-hidden /> : <Play size={15} aria-hidden />}{running ? "Stop" : busy ? "Starting…" : "Start"}</button>
          <span role="status" className="flex items-center gap-2.5 font-medium">{running && <i className="rec" aria-hidden />}{running ? "Reading packets" : view?.kept ? "Stopped. These packets are still here." : "Not running. Nothing is read until you press Start."}</span>
          <span className="ml-auto flex items-center gap-3"><span className="text-[13px] text-ink-2">Keep contents too</span><button className="switch" role="switch" aria-label="Keep contents too" aria-checked={running ? !!view?.contents : contents} disabled={running} onClick={() => turn(!contents)}><i /></button></span>
        </div>
        {(error ?? view?.problem) && <p role="alert" className="mt-3 font-medium" style={{ color: "var(--bad)" }}>{error ?? view?.problem}</p>}
        <div className="pace mt-5" aria-hidden data-live={running || undefined}>{(view?.pace ?? Array<number>(60).fill(0)).map((n, i) => <i key={i} style={{ "--at": n / most } as CSSProperties} />)}</div>
        <p className="mt-2 flex justify-between text-[12px] text-ink-3"><span>One minute ago</span><span>{peak > 0 && `Up to ${peak.toLocaleString(locale())} packets a second`}</span><span>Now</span></p>
      </Pane>

      <div className="grid grid-cols-2 gap-5 lg:grid-cols-4">
        <Stat name="Packets seen" icon={Boxes} tone="var(--cpu)" value={(view?.seen ?? 0).toLocaleString(locale())} note={view && view.seen > view.kept ? `The newest ${view.kept.toLocaleString(locale())} are kept` : "All of them are kept"} />
        <Stat name="Fit the filter" icon={Filter} tone="var(--ram)" value={(view?.fitting ?? 0).toLocaleString(locale())} note={bytes(view?.bytes)} />
        <Stat name="Right now" icon={Waves} tone="var(--down)" value={(view?.pace.at(-2) ?? 0).toLocaleString(locale())} note="Packets a second" />
        <Stat name="Most data" icon={ArrowDownLeft} tone="var(--up)" value={<span translate="no">{view?.ends[0]?.host ?? view?.ends[0]?.address ?? "–"}</span>} note={view?.ends[0] ? bytes(view.ends[0].bytes) : "Nothing yet"} />
      </div>

      <Pane title="Packets" side={<div className="flex flex-wrap gap-2">
        <button className="button press flex items-center gap-2" aria-pressed={held} disabled={!view?.kept} onClick={() => setHeld(!held)}>{held ? <Play size={14} aria-hidden /> : <Pause size={14} aria-hidden />}{held ? "Follow again" : "Hold the list"}</button>
        <button className="button press flex items-center gap-2" disabled={!view?.fitting} onClick={save}><Save size={14} aria-hidden />Save for Wireshark</button>
        <button className="button press flex items-center gap-2" disabled={!view?.kept} onClick={() => { setPicked(null); void api.clearPackets().then(read); }}><Eraser size={14} aria-hidden />Clear</button>
      </div>}>
        {note && <p role="status" className="selectable mb-3 text-ink-2">{note}</p>}
        <div className="mb-3 flex flex-wrap items-center gap-2">
          <input className="field selectable" style={{ maxWidth: 420 }} type="search" spellCheck={false} placeholder="Filter, for example: app:chrome port:443 !dns" aria-label="Filter packets" aria-invalid={!!view?.wrong} value={text} onChange={(e) => setText(e.target.value)} />
          {QUICK.map(([name, w]) => <button key={w} className="bubble press near" aria-pressed={words.includes(w)} onClick={() => flip(w)}>{name}</button>)}
        </div>
        {view?.wrong && <p role="alert" className="mb-3 text-[13px]" style={{ color: "var(--bad)" }}>{view.wrong}</p>}
        {!!view?.kinds.length && (
          <div className="mb-4">
            <div className="shares" aria-hidden>{view.kinds.slice(0, 8).map((k) => <i key={k.name} style={{ flexGrow: Math.max(k.bytes / sum, 0.012), background: tone(k.name) }} />)}</div>
            <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-[13px]">{view.kinds.slice(0, 8).map((k) => <button key={k.name} className="press flex items-center gap-1.5" onClick={() => flip(`proto:${k.name.toLowerCase()}`)}><i className="size-2.5 rounded-full" style={{ background: tone(k.name) }} aria-hidden /><span translate="no">{k.name}</span><span className="tabular-nums text-ink-2">{k.count.toLocaleString(locale())}</span></button>)}</div>
          </div>
        )}
        <AnimatePresence initial={false}>
          {picked != null && <motion.div key="detail" className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.26, ease: [0.22, 1, 0.36, 1] }}><div className="pb-4"><Detail n={picked} close={() => setPicked(null)} narrow={setText} /></div></motion.div>}
        </AnimatePresence>
        <div className="packets">
          <div className="packet head"><span>Time</span><span /><span>Kind</span><span>App</span><span>Other end</span><span className="text-right">Bytes</span><span>What it says</span></div>
          {view?.list.map((p) => <Line key={p.n} p={p} picked={p.n === picked} pick={setPicked} />)}
          {!view?.list.length && <p className="py-10 text-center text-ink-2">{view?.kept ? "No packet fits this filter." : running ? "Waiting for the first packet…" : "Press Start to see what goes in and out of this PC."}</p>}
        </div>
        {(view?.fitting ?? 0) > 300 && <p className="mt-2 text-[13px] text-ink-3">The newest 300 are listed. A filter or a saved file reaches all of them.</p>}
        <details className="mt-4"><summary className="press cursor-pointer text-[13px] font-medium">How to filter</summary>
          <dl className="mt-2 grid gap-x-10 text-[13px] lg:grid-cols-2">
            <Fact label="An address, or a whole network"><span translate="no">ip:192.168.1.1, ip:192.168.</span></Fact><Fact label="One of these ports"><span translate="no">port:80,443</span></Fact>
            <Fact label="An app or a website"><span translate="no">app:discord, host:google</span></Fact><Fact label="Bigger or smaller than"><span translate="no">size&gt;1000, size&lt;100</span></Fact>
            <Fact label="Everything except"><span translate="no">!dns, !app:chrome</span></Fact><Fact label="Any other word">Looks everywhere</Fact>
          </dl>
        </details>
        <p className="mt-4 text-[13px] text-ink-3">Read with Windows' own Packet Monitor, only while this page is open. Nothing leaves this PC. Unless you ask for contents, only the headers are kept: who talks to whom, and how much.</p>
      </Pane>
      {dialog}
    </>
  );
}
