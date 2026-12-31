import { Circle, Copy, ImagePlus, MonitorDot, MonitorPlay, Paintbrush, Plus, RotateCw, Sparkles, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState, type CSSProperties, type PointerEvent } from "react";
import { api, type ScreenConfig, type ScreenState, type Snapshot } from "./api";
import type { PageProps } from "./pages";
import { METRICS, Painter, READY, find, type Design, type Metric, type PartKind, type ScreenPart, type Values } from "./screen-draw";
import { SCENES, making } from "./scenes";
import { Pane, Panel, Row, Segments, Slider, Tabs, Toggle, useConfirm } from "./ui";

/** The same readings that `view` in screen.rs sends to the real screen. */
const readings = (s: Snapshot): Values => ({
  cpu: s.cpu.usage, cpu_temp: s.cpu.temp, cpu_mhz: s.cpu.mhz, gpu: s.gpu?.usage, gpu_temp: s.gpu?.temp, gpu_mhz: s.gpu?.core_mhz, fan: s.gpu?.fan_pct,
  vram: s.gpu?.vram_total ? ((s.gpu.vram_used ?? 0) / s.gpu.vram_total) * 100 : null, ram: (s.memory.used / s.memory.total) * 100, watts: s.power.total.value, down: s.traffic.down_bps, up: s.traffic.up_bps,
});

/** Draws a design into the page. A small one moves only under the pointer. */
function Live({ design, values, size, calm = false, className = "", style }: { design: Design; values: Values; size: number; calm?: boolean; className?: string; style?: CSSProperties }) {
  const canvas = useRef<HTMLCanvasElement>(null), painter = useRef<Painter>(null), now = useRef(design), over = useRef(false);
  painter.current ??= new Painter();
  now.current = design;
  useEffect(() => painter.current!.read(values), [values]);
  useEffect(() => {
    const c = canvas.current!.getContext("2d", { alpha: false })!;
    let frame = 0, last = 0, drawn = 0;
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const step = (t: number) => {
      frame = requestAnimationFrame(step);
      if (t - last < 32) return;
      // A few pictures are needed until numbers, fonts and an own picture are there.
      if (drawn > 12 && (!document.hasFocus() || ((calm || still) && !over.current))) return;
      last = t;
      painter.current!.draw(c, now.current, t);
      if (!making(now.current.scene)) drawn++;
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [design.id, calm, calm && design]);
  return <canvas ref={canvas} width={size} height={size} className={className} style={style} onPointerEnter={() => (over.current = true)} onPointerLeave={() => (over.current = false)} aria-hidden />;
}

/** Own pictures are made as large as a cooler needs. A GIF stays as it is, or it would stop moving. */
async function readPicture(file: File): Promise<string> {
  const url = await new Promise<string>((ok, no) => { const r = new FileReader(); r.onload = () => ok(String(r.result)); r.onerror = () => no("The file can't be read"); r.readAsDataURL(file); });
  if (file.type === "image/gif") {
    if (file.size > 12 << 20) throw "This GIF is larger than 12 MB. Pick a smaller one";
    return url;
  }
  const image = new Image();
  await new Promise((ok, no) => { image.onload = ok; image.onerror = () => no("This file isn't a picture the app can show"); image.src = url; });
  const k = Math.min(1, 720 / Math.min(image.naturalWidth, image.naturalHeight)), c = document.createElement("canvas");
  [c.width, c.height] = [Math.round(image.naturalWidth * k), Math.round(image.naturalHeight * k)];
  c.getContext("2d")!.drawImage(image, 0, 0, c.width, c.height);
  return c.toDataURL("image/jpeg", 0.9);
}

const KINDS: { id: PartKind; name: string }[] = [{ id: "value", name: "Big number" }, { id: "ring", name: "Ring" }, { id: "bar", name: "Bar" }, { id: "graph", name: "Graph" }, { id: "clock", name: "Time of day" }, { id: "date", name: "Date" }, { id: "text", name: "Text" }];
const SIZES: Record<PartKind, [number, number, number]> = { value: [18, 200, 84], ring: [30, 232, 110], bar: [80, 420, 220], graph: [100, 440, 280], clock: [18, 160, 70], date: [14, 70, 28], text: [12, 120, 36] };
const measures = (k: PartKind) => k === "value" || k === "ring" || k === "bar" || k === "graph";
/** Everything the app can talk to, see screen_usb.rs. */
const KNOWN: [string, string][] = [
  ["Corsair", "Elite LCD, iCUE LINK LCD, XC7, XD5 and Nautilus LCD"],
  ["NZXT", "Kraken Elite and Plus, 2023 and 2024. The older Kraken Z works through NZXT CAM"],
  ["DeepCool", "AK, AG, LS, LD and LQ Digital, CH and Morpheus cases, LM LCD"],
  ["Lian Li", "Galahad II LCD and Vision, HydroShift LCD"],
  ["Thermalright", "Frozen Warframe, Vision and other TRCC screens"],
  ["Thermaltake", "LCD coolers with a 480 × 480 screen"],
  ["LovingCool", "Round and square USB screens, also sold as HongTai"],
  ["Case screens", "3.5 to 7 inch USB monitors for inside the case, such as Turing"],
  ["Any second monitor", "Small HDMI and USB-C screens that Windows sees"],
];
const fresh = () => `own-${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;

function Editor({ design, change, picked, pick }: { design: Design; change: (d: Design) => void; picked: string | null; pick: (id: string | null) => void }) {
  const [error, setError] = useState<string | null>(null);
  const part = design.parts.find((p) => p.id === picked);
  const set = (c: Partial<Design>) => change({ ...design, ...c });
  const put = (c: Partial<ScreenPart>) => set({ parts: design.parts.map((p) => (p.id === picked ? { ...p, ...c } : p)) });
  const add = (kind: PartKind) => {
    const p: ScreenPart = { id: fresh(), kind, metric: "cpu_temp", x: 240, y: 240, size: SIZES[kind][2], color: "#ffffff", label: measures(kind), text: kind === "text" ? "Hello" : "" };
    set({ parts: [...design.parts, p] });
    pick(p.id);
  };
  const upload = async (file: File | undefined) => {
    if (!file) return;
    try { const picture = await readPicture(file); setError(null); set({ scene: "picture", picture }); } catch (e) { setError(String(e)); }
  };
  const swatch = (label: string, value: string, save: (v: string) => void) => <label className="flex items-center gap-2 text-[13px] text-ink-2"><input type="color" className="swatch" value={value} onChange={(e) => save(e.target.value)} />{label}</label>;
  return (
    <>
      <Pane title="Background">
        <div className="grid grid-cols-4 gap-2 sm:grid-cols-5 xl:grid-cols-6">
          {SCENES.map((x) => <button key={x.id} aria-pressed={design.scene === x.id} className="behind press near" onClick={() => set({ scene: x.id })}><Live design={{ ...design, id: x.id, scene: x.id, parts: [], dim: 0 }} values={{}} size={120} calm /><span className="line-clamp-2 leading-tight">{x.name}</span></button>)}
          <button aria-pressed={design.scene === "plain"} className="behind press near" onClick={() => set({ scene: "plain" })}><span className="behind-face" style={{ background: `radial-gradient(circle at 30% 20%, ${design.a}, ${design.b})` }} /><span>Plain</span></button>
          <label className="behind press near cursor-pointer" data-on={design.scene === "picture"}>
            <input type="file" accept="image/png,image/jpeg,image/webp,image/gif" className="sr-only" onChange={(e) => { void upload(e.target.files?.[0]); e.target.value = ""; }} />
            {design.picture ? <img src={design.picture} alt="" className="behind-face object-cover" /> : <span className="behind-face grid place-items-center"><ImagePlus size={26} aria-hidden /></span>}<span>Your picture</span>
          </label>
        </div>
        {error && <p role="alert" className="mt-3">{error}</p>}
        <div className="mt-5 flex flex-wrap items-center gap-x-7 gap-y-3">
          {design.scene !== "picture" && <>{swatch("First colour", design.a, (a) => set({ a }))}{swatch("Second colour", design.b, (b) => set({ b }))}</>}
          <label className="flex min-w-60 flex-1 items-center gap-3 text-[13px] text-ink-2 [&>span:last-child]:flex-1"><span>Darker</span><Slider label="Darker background" min={0} max={90} unit="%" value={Math.round(design.dim * 100)} onChange={(v) => set({ dim: v / 100 })} /></label>
        </div>
        <p className="mt-3 text-[13px] text-ink-3">Your picture can be a moving GIF. It stays on this PC.</p>
      </Pane>

      <Pane title="What stands on it">
        <div className="flex flex-wrap gap-2">{KINDS.map((k) => <button key={k.id} className="button press near" onClick={() => add(k.id)} disabled={design.parts.length >= 14}><Plus size={14} strokeWidth={3} className="mr-1.5 inline align-[-2px]" aria-hidden />{k.name}</button>)}</div>
        <ul className="mt-4 flex flex-wrap gap-2">{design.parts.map((p) => <li key={p.id}><button className="bubble press near" aria-pressed={p.id === picked} onClick={() => pick(p.id === picked ? null : p.id)}><span className="size-2.5 rounded-full" style={{ background: p.color }} aria-hidden />{measures(p.kind) ? METRICS[p.metric].name : KINDS.find((k) => k.id === p.kind)!.name}</button></li>)}</ul>
        {part ? (
          <div className="mt-4">
            {measures(part.kind) && <Row label="Shows"><select className="field" value={part.metric} aria-label="Shows" onChange={(e) => put({ metric: e.target.value as Metric })}>{(Object.keys(METRICS) as Metric[]).map((m) => <option key={m} value={m}>{METRICS[m].name}</option>)}</select></Row>}
            {measures(part.kind) && <Row label="Drawn as"><select className="field" value={part.kind} aria-label="Drawn as" onChange={(e) => { const kind = e.target.value as PartKind; put({ kind, size: SIZES[kind][2] }); }}>{KINDS.filter((k) => measures(k.id)).map((k) => <option key={k.id} value={k.id}>{k.name}</option>)}</select></Row>}
            {part.kind === "text" && <Row label="Text"><input className="field selectable" maxLength={24} value={part.text} aria-label="Text" onChange={(e) => put({ text: e.target.value })} /></Row>}
            <Row label="Size"><Slider label="Size" min={SIZES[part.kind][0]} max={SIZES[part.kind][1]} unit="" value={part.size} onChange={(size) => put({ size })} /></Row>
            <Row label="Colour">{swatch("", part.color, (color) => put({ color }))}</Row>
            {measures(part.kind) && <Toggle label="With its name" value={part.label} save={async (label) => { put({ label }); return null; }} />}
            <div className="mt-4 flex flex-wrap gap-2"><button className="button press" onClick={() => put({ x: 240 })}>Centre it</button><button className="button press" onClick={() => { set({ parts: design.parts.filter((p) => p.id !== picked) }); pick(null); }}><Trash2 size={14} className="mr-1.5 inline align-[-2px]" aria-hidden />Remove</button></div>
          </div>
        ) : <p className="mt-4 text-[13px] text-ink-3">Drag things on the picture to where you want them. Pick one to change it.</p>}
      </Pane>
    </>
  );
}

type Part = "ready" | "edit" | "where";
export function ScreenPage({ s }: PageProps) {
  const [state, setState] = useState<ScreenState | null>(null), [part, setPart] = useState<Part>("ready"), [picked, setPicked] = useState<string | null>(null), [error, setError] = useState<string | null>(null);
  const [ask, dialog] = useConfirm();
  const [copied, setCopied] = useState(false);
  const values = readings(s);
  useEffect(() => {
    let live = true;
    const look = () => void api.screen().then((n) => live && setState((old) => (old ? { ...n, config: old.config } : n)), (e) => live && setError(String(e)));
    look();
    const id = setInterval(() => document.hidden || look(), 5000);
    return () => { live = false; clearInterval(id); };
  }, []);

  // While something is dragged, only the last place needs to be written down.
  const timer = useRef(0), waiting = useRef<ScreenConfig>(null);
  const flush = useCallback(() => {
    clearTimeout(timer.current);
    const config = waiting.current;
    if (!config) return;
    waiting.current = null;
    api.saveScreen(config).then((n) => { setError(null); if (!waiting.current) setState((old) => ({ ...n, config: old?.config ?? n.config })); }, (e) => setError(`Not saved: ${e}`));
  }, []);
  useEffect(() => flush, [flush]);
  const box = useRef<{ id: string; dx: number; dy: number; at: (e: { clientX: number; clientY: number }) => number[] } | null>(null);
  if (!state) return <Pane><p className="text-ink-2" role={error ? "alert" : undefined}>{error ?? "Looking for screens…"}</p></Pane>;
  const { config, outputs } = state;
  const save = (c: Partial<ScreenConfig>, wait = 0) => {
    const next = { ...config, ...c };
    setState({ ...state, config: next });
    waiting.current = next;
    clearTimeout(timer.current);
    timer.current = window.setTimeout(flush, wait);
  };
  const design = find(config.design, config.own), mine = config.own.some((d) => d.id === design.id);
  /** A ready design stays as it is: the first change makes a copy. */
  const change = (d: Design) => {
    if (mine) return save({ own: config.own.map((o) => (o.id === d.id ? d : o)) }, 500);
    const id = fresh();
    save({ own: [...config.own, { ...d, id, name: `My design ${config.own.length + 1}` }], design: id }, 500);
  };

  const drag = (e: PointerEvent<HTMLDivElement>) => {
    if (part !== "edit") return;
    const area = e.currentTarget, rect = area.getBoundingClientRect(), k = 480 / rect.width;
    const at = (ev: { clientX: number; clientY: number }) => [(ev.clientX - rect.x) * k, (ev.clientY - rect.y) * k];
    const [x, y] = at(e);
    const reach = (p: ScreenPart) => (p.kind === "bar" || p.kind === "graph" ? p.size * 0.5 : p.kind === "ring" ? p.size : p.size * 0.9);
    // The smallest one under the pointer, because large rings lie around everything.
    const hit = design.parts.filter((p) => Math.hypot(p.x - x, p.y - y) < Math.max(26, reach(p))).sort((a, b) => reach(a) - reach(b))[0];
    setPicked(hit?.id ?? null);
    if (!hit) return;
    area.setPointerCapture(e.pointerId);
    box.current = { id: hit.id, dx: hit.x - x, dy: hit.y - y, at };
  };
  const move = (e: PointerEvent) => {
    const b = box.current;
    if (!b) return;
    const [x, y] = b.at(e), snap = (v: number) => (Math.abs(v - 240) < 7 ? 240 : Math.round(Math.min(480, Math.max(0, v))));
    change({ ...design, parts: design.parts.map((p) => (p.id === b.id ? { ...p, x: snap(x + b.dx), y: snap(y + b.dy) } : p)) });
  };
  const nudge = (e: React.KeyboardEvent) => {
    const step = ({ ArrowLeft: [-2, 0], ArrowRight: [2, 0], ArrowUp: [0, -2], ArrowDown: [0, 2] } as Record<string, [number, number]>)[e.key];
    if (!step || !picked || part !== "edit") return;
    e.preventDefault();
    change({ ...design, parts: design.parts.map((p) => (p.id === picked ? { ...p, x: Math.min(480, Math.max(0, p.x + step[0])), y: Math.min(480, Math.max(0, p.y + step[1])) } : p)) });
  };
  const at = design.parts.find((p) => p.id === picked);
  const output = outputs.find((o) => o.id === config.to);
  const remove = (d: Design) => ask({ title: `Delete ${d.name}?`, action: "Delete", danger: true, body: "This design is gone for good.", run: async () => save({ own: config.own.filter((o) => o.id !== d.id), design: config.design === d.id ? READY[0].id : config.design }) });
  const copyAddress = () => navigator.clipboard.writeText(state.address!).then(() => { setCopied(true); setTimeout(() => setCopied(false), 1600); }, () => setError("The address couldn't be copied"));

  return (
    <div className="grid items-start gap-5 lg:grid-cols-[360px_1fr]">
      <Pane className="lg:sticky lg:top-0">
        <div className="cooler" data-round={config.round} data-edit={part === "edit"} tabIndex={part === "edit" ? 0 : -1} aria-label={`Preview of ${design.name}`} role={part === "edit" ? "application" : "img"} onPointerDown={drag} onPointerMove={move} onPointerUp={() => (box.current = null)} onPointerCancel={() => (box.current = null)} onKeyDown={nudge}>
          <Live design={design} values={values} size={480} className="block size-full" />
          {part === "edit" && at && <span className="grip" style={{ left: `${(at.x / 480) * 100}%`, top: `${(at.y / 480) * 100}%` }} aria-hidden />}
        </div>
        <p className="mt-4 text-center text-[17px] font-semibold">{design.name}</p>
        <p className="mb-4 text-center text-[13px] text-ink-2" role="status">{!config.on ? "Only shown here" : state.problem ?? (output ? `On ${output.name}` : "The screen isn't connected")}</p>
        <button className={`button press w-full ${config.on ? "" : "main"}`} onClick={() => { if (!config.on && !output) setPart("where"); else save({ on: !config.on }); }}>{config.on ? "Stop showing it" : "Show it on the cooler"}</button>
        <div className="mt-4 flex items-center justify-between gap-3 text-[13px] text-ink-2"><span className="flex items-center gap-2"><RotateCw size={15} aria-hidden />Turned</span><Segments label="Turned" options={[0, 90, 180, 270].map((d) => ({ label: `${d}°`, ms: d }))} value={config.turn} onChange={(turn) => save({ turn: turn as ScreenConfig["turn"] })} /></div>
        <div className="mt-4 flex items-center justify-between gap-3 text-[13px] text-ink-2"><span className="flex items-center gap-2"><Circle size={15} aria-hidden />Round glass</span><button className="switch" role="switch" aria-checked={config.round} aria-label="Round glass" onClick={() => save({ round: !config.round })}><i /></button></div>
        {error && <p role="alert" className="mt-3">{error}</p>}
      </Pane>

      <div className="min-w-0 space-y-5">
        <Tabs label="Cooler screen" value={part} onChange={(p) => { setPart(p); setPicked(null); }} tabs={[
          { id: "ready", name: "Designs", icon: Sparkles, tone: "#b02ae0", live: `${READY.length} ready, ${config.own.length} yours` },
          { id: "edit", name: "Make your own", icon: Paintbrush, tone: "#e0457a", live: mine ? design.name : "From the one you picked" },
          { id: "where", name: "Where it shows", icon: MonitorPlay, tone: "#0a8fb0", live: output?.name ?? "Not chosen yet" },
        ]} />
        <Panel id={part}>
          {part === "ready" && [["Yours", config.own], ["Ready to use", READY]].map(([title, list]) => (list as Design[]).length > 0 && (
            <Pane key={title as string} title={title as string}>
              <div className="grid grid-cols-2 gap-4 sm:grid-cols-3 xl:grid-cols-4">
                {(list as Design[]).map((d) => (
                  <div key={d.id} className="relative">
                    <button className="design press near" aria-pressed={d.id === design.id} onClick={() => save({ design: d.id })}><Live design={d} values={values} size={240} calm className="cooler-small" style={{ borderRadius: config.round ? "50%" : "18%" }} /><span className="mt-2 line-clamp-2 break-words font-medium leading-tight">{d.name}</span></button>
                    {list !== READY && <button className="map-button press absolute right-0 top-0" aria-label={`Delete ${d.name}`} onClick={() => remove(d)}><Trash2 size={15} aria-hidden /></button>}
                  </div>
                ))}
              </div>
            </Pane>
          ))}
          {part === "edit" && <>
            {mine && <Pane><Row label="Name"><input className="field selectable" maxLength={30} value={design.name} aria-label="Name" onChange={(e) => change({ ...design, name: e.target.value })} /></Row></Pane>}
            <Editor design={design} change={change} picked={picked} pick={setPicked} />
          </>}
          {part === "where" && <>
            <Pane title="Screens">
              <ul className="space-y-2">{outputs.map((o) => (
                <li key={o.id}><button className="output press near" aria-pressed={config.to === o.id} onClick={() => save({ to: o.id })}><span className="tile shrink-0" style={{ "--tone": o.kind === "usb" || o.kind === "numbers" ? "#0a8fb0" : o.kind === "web" ? "#7a35d8" : "#3f7bf5", width: 38, height: 38 } as CSSProperties}><MonitorDot size={20} aria-hidden /></span><span className="min-w-0 flex-1"><span className="block font-medium">{o.name}</span><span className="block text-[13px] text-ink-2">{o.about}</span></span></button></li>
              ))}</ul>
              {!outputs.some((o) => o.kind !== "monitor") && <p className="text-[13px] text-ink-2 [ul+&]:mt-4">No cooler with a screen is connected right now. The app looks again every few seconds, so a new one shows up here by itself.</p>}
              {state.closed.map((name) => <p key={name} className="mt-4 text-[13px] text-ink-2"><b className="text-ink">{name}</b> is connected, but only its maker's program can use its screen so far.</p>)}
              {output?.kind === "numbers" && <p className="mt-4 text-[13px] text-ink-2">This one draws its own digits, so it shows temperature and usage and not a design.</p>}
            </Pane>
            {config.to === "web" && <Pane title="Show it on a Kraken">
              <p className="max-w-[80ch] text-ink-2">For Krakens the app can't reach by itself. NZXT CAM can show a page, and the app gives it one, only on this PC.</p>
              <ol className="mt-3 list-decimal space-y-1.5 pl-5"><li>Press "Show it on the cooler".</li><li>In NZXT CAM open Lighting, pick your Kraken's screen, and choose the mode Web Integration.</li><li>Add a custom one, paste this address and save.</li></ol>
              <div className="mt-4 flex flex-wrap items-center gap-3"><code className="selectable rounded-lg px-3 py-2" style={{ background: "var(--well)" }}>{state.address ?? "Turn it on to get the address"}</code>{state.address && <button className="button press" onClick={copyAddress}><Copy size={14} className="mr-1.5 inline align-[-2px]" aria-hidden />{copied ? "Copied" : "Copy"}</button>}</div>
            </Pane>}
            <Pane title="Works with">
              <ul className="grid gap-x-8 gap-y-3 sm:grid-cols-2">{KNOWN.map(([maker, models]) => <li key={maker}><span className="block font-medium">{maker}</span><span className="block text-[13px] text-ink-2">{models}</span></li>)}</ul>
            </Pane>
            <Pane title="Good to know">
              <ul className="max-w-[85ch] list-disc space-y-1.5 pl-5 text-ink-2">
                <li>Only one program can use the screen. Close iCUE, L-Connect, NZXT CAM, TRCC or DeepCool's program first.</li>
                <li>It keeps showing after you close the window. The app then waits by the clock.</li>
                <li>Nobody has tried this on a real cooler yet. If yours stays dark, tell us on the project page.</li>
              </ul>
            </Pane>
          </>}
        </Panel>
      </div>
      {dialog}
    </div>
  );
}
