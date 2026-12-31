import { Copy, Dices, Lightbulb, Plus, Power, RefreshCw, RotateCw, X } from "lucide-react";
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { api, type Effect, type Light, type Lights, type LightStatus } from "./api";
import { LightCheck } from "./light-check";
import type { PageProps } from "./pages";
import { Pane, Segments, Slider, Toggle, useConfirm } from "./ui";

interface Kind { id: Effect; name: string; about: string; color?: boolean; speed?: boolean; spread?: boolean; alone?: string }
const GROUPS: { name: string; effects: Kind[] }[] = [
  { name: "All lights at once", effects: [
    { id: "steady", name: "Steady", about: "Stands still", color: true },
    { id: "breathing", name: "Breathing", about: "Fades in and out", color: true, speed: true },
    { id: "heartbeat", name: "Heartbeat", about: "Two beats and a rest", color: true, speed: true },
    { id: "cycle", name: "Colour cycle", about: "Drifts from colour to colour", color: true, speed: true, alone: "With one colour it drifts through all of them. Add a second to use only your own." },
    { id: "random", name: "Random", about: "Jumps between colours", color: true, speed: true, alone: "With one colour it picks from all of them. Add a second to use only your own." },
    { id: "flashing", name: "Flashing", about: "On and off", color: true, speed: true },
    { id: "double_flash", name: "Double flash", about: "Two quick flashes", color: true, speed: true },
    { id: "off", name: "Off", about: "Dark" },
  ] },
  { name: "Moving around the fans", effects: [
    { id: "spin", name: "Spin", about: "Your colours in clear parts, spinning", color: true, speed: true, spread: true, alone: "With one colour the other half stays dark. Add a second and both spin." },
    { id: "rainbow", name: "Rainbow", about: "All colours going round", speed: true, spread: true },
    { id: "flow", name: "Flow", about: "Like Spin, with soft blends", color: true, speed: true, spread: true },
    { id: "waves", name: "Waves", about: "Soft swells that never repeat", color: true, speed: true, spread: true },
    { id: "comet", name: "Comet", about: "A bright head with a tail", color: true, speed: true, spread: true },
    { id: "chase", name: "Chase", about: "Dots running after each other", color: true, speed: true, spread: true },
    { id: "wipe", name: "Wipe", about: "One colour paints over the last", color: true, speed: true, spread: true },
    { id: "twinkle", name: "Twinkle", about: "Stars that come and go", color: true, speed: true, spread: true },
    { id: "fire", name: "Fire", about: "Flickering flames", color: true, speed: true, spread: true, alone: "With one colour the flames are orange. Add a second to burn in your own." },
  ] },
  { name: "Following your PC", effects: [
    { id: "temperature", name: "CPU temperature", about: "Blue when cool, red when hot", alone: "This needs Core Temp running in the background. Without a temperature the lights stay a dim white." },
    { id: "load", name: "CPU load", about: "Fills up as the CPU works", spread: true },
  ] },
];
const EFFECTS = GROUPS.flatMap((g) => g.effects);
const COLORS: [string, string][] = [
  ["#ffffff", "White"], ["#ffd6a5", "Candlelight"], ["#ffb066", "Warm white"], ["#cfe8ff", "Cold white"], ["#ff1e1e", "Red"], ["#b00020", "Dark red"], ["#ff4d3d", "Coral"], ["#ff6a00", "Orange"],
  ["#ff9500", "Amber"], ["#ffc400", "Yellow"], ["#eaff00", "Lemon"], ["#9dff00", "Lime"], ["#19e36b", "Green"], ["#008a2e", "Dark green"], ["#7dffb8", "Mint"], ["#00e5c0", "Turquoise"],
  ["#00ffff", "Cyan"], ["#00c8ff", "Sky blue"], ["#0084ff", "Azure"], ["#1f4bff", "Blue"], ["#0a1aa8", "Navy"], ["#7a3cff", "Violet"], ["#b388ff", "Lavender"], ["#c800ff", "Purple"], ["#ff00d4", "Magenta"], ["#ff2fa0", "Pink"], ["#ff9ecb", "Light pink"], ["#ff0055", "Raspberry"],
];
const PAIRS: [string, string[]][] = [
  ["Neon city", ["#ff00a8", "#00e1ff"]], ["White and red", ["#ffffff", "#ff0018"]], ["Police", ["#ff0000", "#0022ff"]], ["Mint", ["#00ffa6", "#d5fff0"]], ["Ice and violet", ["#00e5ff", "#6a00ff"]], ["Red and white hot", ["#ff0000", "#ffb066"]],
  ["Green and blue", ["#00ff40", "#0050ff"]], ["Orange and blue", ["#ff6a00", "#0084ff"]], ["Purple and gold", ["#a100ff", "#ffb300"]], ["Pink and white", ["#ff2fa0", "#ffffff"]], ["Black and red", ["#000000", "#ff0000"]], ["Lime and purple", ["#9dff00", "#8a00ff"]],
  ["Blue and white", ["#0050ff", "#ffffff"]], ["Yellow and pink", ["#ffd000", "#ff0090"]], ["Turquoise and coral", ["#00e5c0", "#ff4d3d"]], ["Black and cyan", ["#000000", "#00ffff"]], ["Red and green", ["#ff0000", "#00ff2a"]], ["Magenta and yellow", ["#ff00d4", "#eaff00"]],
];
const MIXES: [string, string[]][] = [
  ["Aurora", ["#00ff9d", "#00b3ff", "#7a3cff"]], ["Sunset", ["#ff2d55", "#ff6a00", "#ffc400", "#8a2be2"]], ["Ocean", ["#0030ff", "#00a2ff", "#00ffd5"]], ["Vaporwave", ["#ff5ccd", "#8f5bff", "#2ee6ff"]], ["Fire and ice", ["#ff2a00", "#ff8c00", "#00a2ff", "#0036ff"]], ["Forest", ["#0aff3c", "#5dbb00", "#ffd000"]],
  ["Lava", ["#ff0000", "#ff3c00", "#ff9000"]], ["Candy", ["#ff4fa3", "#ffd1e8", "#7af0ff"]], ["Toxic", ["#9dff00", "#00ff44", "#6a00ff"]], ["Galaxy", ["#2a00ff", "#a100ff", "#ff2fa0"]], ["Gold", ["#ffb300", "#ff7a00", "#ffe08a"]], ["Full rainbow", ["#ff0000", "#ff9900", "#eaff00", "#00ff40", "#0066ff", "#b300ff"]],
  ["Cherry blossom", ["#ff9ecb", "#ffffff", "#ff4f9a"]], ["Red, green, blue", ["#ff0000", "#00ff00", "#0000ff"]], ["Deep sea", ["#0a1aa8", "#0084ff", "#00e5c0", "#7dffb8"]], ["Halloween", ["#ff6a00", "#7a00ff", "#39ff14"]], ["Christmas", ["#ff0018", "#ffffff", "#00b140"]], ["Pastel", ["#ffb3c7", "#ffe0a3", "#b5f5c8", "#a9d8ff", "#d2b8ff"]],
];
const SETS: [string, [string, string[]][]][] = [["Two colours", PAIRS], ["More colours", MIXES]];
const random = (n: number) => crypto.getRandomValues(new Uint32Array(1))[0] % n;
const colorsOf = (l: Light) => [l.color, ...l.more];
const painted = (c: string[]) => (c.length === 1 ? c[0] : `linear-gradient(100deg, ${c.join(", ")})`);

interface Stretch { from: number; data: Uint8Array }
const FPS = 25, STRETCH = 3;
/** The program counts the same way, so the drawing and the real lights show the same moment. */
const clock = () => (Date.now() / 1000) % 86400;

/** Plays an effect. The program draws it with the same code that lights the fans. */
function usePlay(light: Light, lights: number, playing: boolean, paint: (colors: Uint8Array) => void) {
  const latest = useRef(paint);
  latest.current = paint;
  const look = JSON.stringify(light);
  useEffect(() => {
    let alive = true, loading = false;
    let now: Stretch | null = null, next: Stretch | null = null;
    const l: Light = JSON.parse(look), size = lights * 3;
    const frame = (s: Stretch, i: number) => latest.current(s.data.subarray(i * size, (i + 1) * size));
    const get = async (from: number, frames: number) => ({ from, data: new Uint8Array(await api.drawLight(l, lights, from, frames)) });
    if (!playing || l.effect === "steady" || l.effect === "off" || matchMedia("(prefers-reduced-motion: reduce)").matches) {
      get(0, 1).then((s) => alive && frame(s, 0), () => {});
      return () => void (alive = false);
    }
    const load = async (from: number) => {
      loading = true;
      const s = await get(from, STRETCH * FPS).catch(() => null);
      loading = false;
      if (alive) next = s;
    };
    const tick = () => {
      if (document.hidden || document.documentElement.classList.contains("resting")) return;
      const t = clock();
      const holds = (s: Stretch | null): s is Stretch => s != null && t >= s.from && t < s.from + STRETCH;
      if (!holds(now) && holds(next)) [now, next] = [next, null];
      if (now && holds(now)) frame(now, Math.floor((t - now.from) * FPS));
      if (loading) return;
      if (!now || !holds(now)) load(t);
      else if (!next && t > now.from + STRETCH - 1) load(now.from + STRETCH);
    };
    tick();
    const timer = setInterval(tick, 1000 / FPS);
    return () => { alive = false; clearInterval(timer); };
  }, [look, lights, playing]);
}

/** Where each light sits in the drawing: three fans of 16, then a strip of 32. */
const SPOTS: [number, number, number][] = [
  ...[92, 260, 428].flatMap((x) => Array.from({ length: 16 }, (_, i): [number, number, number] => { const a = (i / 16) * 2 * Math.PI - Math.PI / 2; return [x + 56 * Math.cos(a), 88 + 56 * Math.sin(a), i]; })),
  ...Array.from({ length: 32 }, (_, i): [number, number, number] => [36 + i * 14.45, 204, i]),
];

function Scene({ light, single, name }: { light: Light; single: boolean; name: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const count = single ? 1 : 32;
  usePlay(light, count, true, (c) => {
    const g = canvas.current?.getContext("2d");
    if (!g) return;
    g.setTransform(2, 0, 0, 2, 0, 0);
    g.clearRect(0, 0, 520, 240);
    g.globalCompositeOperation = "lighter";
    for (const [x, y, i] of SPOTS) {
      const at = (i % count) * 3;
      g.fillStyle = `rgb(${c[at]} ${c[at + 1]} ${c[at + 2]})`;
      for (const [r, strong] of [[17, 0.12], [10, 0.25], [4.6, 1]]) {
        g.globalAlpha = strong;
        g.beginPath();
        g.arc(x, y, r, 0, 7);
        g.fill();
      }
    }
  });
  return (
    <div className="scene" role="img" aria-label={`Preview: ${name}`}>
      <svg viewBox="0 0 520 240" aria-hidden>
        <rect x="1" y="1" width="518" height="238" rx="18" className="case" />
        {[92, 260, 428].map((x) => (
          <g key={x}>
            <rect x={x - 74} y="14" width="148" height="148" rx="16" className="frame" /><circle cx={x} cy="88" r="66" className="hole" />
            {[0, 51.4, 102.8, 154.3, 205.7, 257.1, 308.6].map((a) => <path key={a} d={`M${x} 88 C${x + 8} 64 ${x + 24} 56 ${x + 33} 58 C${x + 29} 76 ${x + 18} 88 ${x} 88`} className="blade" transform={`rotate(${a} ${x} 88)`} />)}
            <circle cx={x} cy="88" r="13" className="frame" />
          </g>
        ))}
        <rect x="18" y="190" width="484" height="28" rx="9" className="frame" />
      </svg>
      <canvas ref={canvas} width="1040" height="480" />
    </div>
  );
}

function Card({ kind, light, chosen, pick }: { kind: Kind; light: Light; chosen: boolean; pick: () => void }) {
  const [over, setOver] = useState(false);
  const cells = useRef<HTMLSpanElement>(null);
  usePlay({ ...light, effect: kind.id, brightness: 100, length: 10, reverse: false }, 10, chosen || over, (c) => {
    [...(cells.current?.children ?? [])].forEach((e, i) => ((e as HTMLElement).style.backgroundColor = `rgb(${c[i * 3]} ${c[i * 3 + 1]} ${c[i * 3 + 2]})`));
  });
  return (
    <button role="radio" aria-checked={chosen} tabIndex={chosen ? 0 : -1} data-effect={kind.id} className="effect press" onClick={pick} onPointerEnter={() => setOver(true)} onPointerLeave={() => setOver(false)} onFocus={() => setOver(true)} onBlur={() => setOver(false)}>
      <span className="cells" ref={cells} aria-hidden>{Array.from({ length: 10 }, (_, i) => <i key={i} />)}</span>
      <span className="block font-medium">{kind.name}</span>
      <span className="block text-[12px] text-ink-2">{kind.about}</span>
    </button>
  );
}

function Colors({ light, note, change }: { light: Light; note?: string; change: (c: Partial<Light>) => void }) {
  const [slot, setSlot] = useState(0);
  const colors = colorsOf(light), at = Math.min(slot, colors.length - 1);
  const use = ([color, ...more]: string[]) => change({ color, more });
  const put = (c: string) => use(colors.map((o, i) => (i === at ? c : o)));
  return (
    <div className="space-y-4">
      <div>
        <p className="mb-2 text-ink-2">Your colours, up to six</p>
        <div className="flex flex-wrap items-center gap-2.5">
          {colors.map((c, i) => (
            <span key={i} className="slot" data-chosen={i === at}>
              <button className="dot press" style={{ background: c }} aria-label={`Colour ${i + 1}, ${c}`} aria-pressed={i === at} onClick={() => setSlot(i)} />
              {colors.length > 1 && <button className="gone" aria-label={`Remove colour ${i + 1}`} onClick={() => { use(colors.filter((_, k) => k !== i)); setSlot(Math.max(0, i <= at ? at - 1 : at)); }}><X size={11} strokeWidth={3} aria-hidden /></button>}
            </span>
          ))}
          {colors.length < 6 && <button className="dot add press" aria-label="Add a colour" title="Add a colour" onClick={() => { use([...colors, COLORS[(COLORS.findIndex(([c]) => c === colors.at(-1)) + 3) % COLORS.length][0]]); setSlot(colors.length); }}><Plus size={16} aria-hidden /></button>}
          <label className="ml-2 flex items-center gap-2 text-[13px]"><input type="color" className="swatch" value={colors[at]} onChange={(e) => put(e.target.value)} />Any colour</label>
        </div>
        {light.effect === "steady" && colors.length > 1 && (
          <p className="mt-3 flex flex-wrap items-center gap-3 text-ink-2">Steady keeps these colours in one place.<button className="button main press flex items-center gap-2" onClick={() => change({ effect: "spin" })}><RotateCw size={15} aria-hidden />Make them spin</button></p>
        )}
        {note && colors.length === 1 && <p className="mt-2 text-[13px] text-ink-2">{note}</p>}
      </div>
      <div>
        <p className="mb-2 text-ink-2">{colors.length > 1 ? `Change colour ${at + 1}` : "Change the colour"}</p>
        <div className="flex flex-wrap gap-2.5">{COLORS.map(([c, name]) => <button key={c} className="dot press" style={{ background: c }} aria-label={name} title={name} aria-pressed={colors[at] === c} onClick={() => put(c)} />)}</div>
      </div>
      {SETS.map(([title, mixes]) => <div key={title}>
        <p className="mb-2 text-ink-2">{title}</p>
        <div className="mixes">{mixes.map(([name, mix]) => <button key={name} className="mix press" aria-pressed={mix.join() === colors.join()} onClick={() => { use(mix); setSlot(0); }}><i style={{ background: painted(mix) }} aria-hidden />{name}</button>)}</div>
      </div>)}
    </div>
  );
}

function Controls({ light, single, change }: { light: Light; single: boolean; change: (c: Partial<Light>) => void }) {
  const now = EFFECTS.find((e) => e.id === light.effect)!;
  // Dragging through the colour picker would otherwise redraw every card many times a second.
  const [calm, setCalm] = useState(light);
  useEffect(() => { const t = setTimeout(() => setCalm(light), 150); return () => clearTimeout(t); }, [light]);
  const move = (e: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = EFFECTS[(EFFECTS.indexOf(now) + step + EFFECTS.length) % EFFECTS.length].id;
    e.currentTarget.querySelector<HTMLElement>(`[data-effect="${next}"]`)?.focus();
    change({ effect: next });
  };
  const spread = !single && (now.spread || (now.id === "steady" && light.more.length > 0));
  const surprise = () => {
    const all = [...PAIRS, ...MIXES], [color, ...more] = all[random(all.length)][1], fun = EFFECTS.filter((e) => e.color && !e.id.includes("flash"));
    change({ effect: fun[random(fun.length)].id, color, more, speed: 3 + random(5) });
  };
  return (
    <div className="space-y-4">
      <Pane title="Effect" side={<button className="button press flex items-center gap-2" onClick={surprise}><Dices size={15} aria-hidden />Surprise me</button>}>
        <div role="radiogroup" aria-label="Effect" className="space-y-4" onKeyDown={move}>
          {GROUPS.map((g) => (
            <div key={g.name}>
              <p className="mb-2 text-ink-2">{g.name}</p>
              <div className="effects">{g.effects.map((e) => <Card key={e.id} kind={e} light={calm} chosen={e === now} pick={() => change({ effect: e.id })} />)}</div>
            </div>
          ))}
        </div>
        {!now.color && now.alone && <p className="mt-3 text-[13px] text-ink-2">{now.alone}</p>}
      </Pane>
      {now.color && <Pane title="Colours"><Colors light={light} note={now.alone} change={change} /></Pane>}
      {now.id !== "off" && (
        <Pane title="Fine tuning">
          <div className="grid gap-x-10 gap-y-4 lg:grid-cols-2">
            <div><p className="mb-1 text-ink-2">Brightness</p><Slider label="Brightness" value={light.brightness} min={5} max={100} unit="%" onChange={(brightness) => change({ brightness })} /><p className="mt-1 text-[13px] text-ink-2">The lights rise to it over a few seconds, so the power supply never gets a sudden jump.</p></div>
            {now.speed && <div><p className="mb-1 text-ink-2">Speed</p><Slider label="Speed" value={light.speed} min={1} max={10} unit="of 10" onChange={(speed) => change({ speed })} /></div>}
            {spread && <div><p className="mb-1 text-ink-2">Pattern length</p><Slider label="Pattern length" value={light.length} min={2} max={60} unit="lights" onChange={(length) => change({ length })} /><p className="mt-1 text-[13px] text-ink-2">Set it to the number of lights in one fan, and the pattern closes into a full circle.</p></div>}
            {spread && <div><p className="mb-1 text-ink-2">Direction</p><div className="flex"><Segments label="Direction" value={light.reverse ? 1 : 0} options={[{ label: "Forwards", ms: 0 }, { label: "Backwards", ms: 1 }]} onChange={(v) => change({ reverse: v === 1 })} /></div></div>}
          </div>
        </Pane>
      )}
    </div>
  );
}

export function LightsPage({ cfg, save }: PageProps) {
  const [mine, setMine] = useState(cfg.lights);
  const [status, setStatus] = useState<LightStatus | null>(null);
  const [picked, setPicked] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [rivals, setRivals] = useState<string[]>([]);
  const latest = useRef(mine), timer = useRef<ReturnType<typeof setTimeout>>(undefined), busy = useRef(false), again = useRef(false);

  useEffect(() => {
    const ask = () => void (document.hidden || api.lights().then(setStatus, () => {}));
    const look = () => void (document.hidden || api.lightRivals().then(setRivals, () => {}));
    api.findLights().then(ask, () => {});
    look();
    const t = setInterval(ask, 1500), slow = setInterval(look, 10_000);
    return () => { clearInterval(t); clearInterval(slow); };
  }, []);

  /** One at a time and always the newest, so a slow answer can't bring an old colour back. */
  const send = async () => {
    if (busy.current) return void (again.current = true);
    busy.current = true;
    do {
      again.current = false;
      setError(await save({ lights: latest.current }));
    } while (again.current);
    busy.current = false;
  };
  const set = (change: Partial<Lights>) => {
    setMine((latest.current = { ...latest.current, ...change }));
    clearTimeout(timer.current);
    timer.current = setTimeout(send, 120);
  };

  const devices = status?.devices ?? [];
  const device = mine.together ? undefined : devices.find((d) => d.id === picked) ?? devices[0];
  const light = (device && mine.own[device.id]) ?? mine.light;
  const change = (c: Partial<Light>) => {
    const { light: all, own } = latest.current;
    set(device ? { own: { ...own, [device.id]: { ...(own[device.id] ?? all), ...c } } } : { light: { ...all, ...c } });
  };
  const [ask, dialog] = useConfirm();
  const openRgb = () => ask({
    title: "Set up OpenRGB?",
    body: <><p>OpenRGB is a free, open program that knows lights from almost every maker. Windows' package manager downloads it from its authors, about 30 MB, together with two parts it needs: Microsoft's C++ runtime and PawnIO, a driver for reading and lighting parts on the board.</p><p className="mt-2">The app then starts it without a window while it controls your lights, and closes it again. This can take a few minutes. You can remove all of it in Windows' settings.</p></>,
    action: "Set it up",
    run: async () => { await api.setupOpenRgb(); set({ openrgb: true, on: true }); },
  });
  const details = `${status?.details ?? ""}\nOther lighting programs running: ${rivals.join(", ") || "none"}`;
  const nothing = status?.looked && devices.length === 0;
  const waiting = devices.filter((d) => !d.ready && d.through === "windows"), away = devices.filter((d) => !d.ready && d.through === "bluetooth");

  return (
    <>
      {dialog}
      <section className="pane lights-top">
        <Scene light={light} single={device?.lights === 1} name={EFFECTS.find((e) => e.id === light.effect)!.name} />
        <div className="min-w-0">
          <h2 className="font-display text-[26px] font-semibold leading-tight">{nothing ? "No lights found yet" : mine.on ? "Your lights follow this page" : "The app isn't touching your lights"}</h2>
          <p className="mt-2 max-w-[48ch] text-ink-2">{nothing ? "The app looked in three places and found none it can control. The section below says what to try." : mine.on ? "What moves in the drawing moves on your lights at the same moment." : "Pick something below and see it in the drawing. The real lights change only after you turn this on."}</p>
          <button className={`button press mt-4 flex items-center gap-2 ${mine.on ? "" : "main"}`} disabled={!mine.on && !devices.length} aria-pressed={mine.on} onClick={() => set({ on: !mine.on })}>{mine.on ? <Power size={16} aria-hidden /> : <Lightbulb size={16} aria-hidden />}{mine.on ? "Stop controlling them" : "Control my lights"}</button>
          {(error || status?.problem) && <p role="alert" className="mt-3">{error ? `Not saved: ${error}` : `${status!.problem}. The app keeps trying.`}</p>}
          {rivals.length > 0 && devices.length > 0 && <p role="status" className="mt-3 max-w-[60ch]" style={{ color: "var(--warn)" }}>{`Also running: ${rivals.join(", ")}.`} It can take the lights back at any time. Close it completely or turn off its lighting, then pick a colour here again.</p>}
          <div className="stay mt-4"><Toggle label="Keep the lights moving when I close the window" hint="The app then stays as a small icon near the clock and keeps measuring. Click the icon to open it, right-click it to quit." value={cfg.keep_lights} save={(keep_lights) => save({ keep_lights })} /></div>
          <p className="mt-3 text-[13px] text-ink-2">After you restart the PC, your lights come back when the app opens. It can start with Windows: Settings, General. Nothing is saved permanently on your hardware.</p>
        </div>
      </section>

      <LightCheck status={status} on={mine.on} turnOn={() => set({ on: true })} kept={mine.bluetooth} keep={(bluetooth) => set({ bluetooth, on: true })} />

      <Pane title="Lights in this PC" side={<button className="button press flex items-center gap-2" onClick={() => api.findLights()}><RefreshCw size={15} aria-hidden />Look again</button>}>
        {devices.length > 0 && (
          <div className="space-y-3">
            <div className="flex"><Segments label="How the lights are set" value={mine.together ? 1 : 0} options={[{ label: "All the same", ms: 1 }, { label: "One by one", ms: 0 }]} onChange={(v) => set({ together: v === 1 })} /></div>
            <ul className="found">
              {devices.map((d) => {
                const own = (!mine.together && mine.own[d.id]) || mine.light, own_kind = EFFECTS.find((e) => e.id === own.effect)!;
                // A pattern can't move on a single light, so there it stands still or drifts.
                const alone = d.calm && (mine.together || !mine.own[d.id]) && GROUPS[1].effects.includes(own_kind);
                const kind = alone ? EFFECTS.find((e) => e.id === (own_kind.id === "rainbow" ? "cycle" : "steady"))! : own_kind;
                const inside = <><i style={{ background: kind.color ? painted(alone ? [own.color] : colorsOf(own)) : kind.id === "off" ? "#000" : "linear-gradient(100deg, #ff1e1e, #ffc400, #19e36b, #00c8ff, #7a3cff)" }} aria-hidden /><span className="min-w-0"><span className="block font-medium">{d.name}</span><span className="block text-[12px] text-ink-2">{d.about}</span></span><span className="ml-auto text-right text-[12px] text-ink-2">{d.ready ? kind.name : "Waiting"}</span></>;
                return (
                  <li key={d.id} className="flex items-stretch gap-2">
                    {mine.together ? <div className="place">{inside}</div> : <button className="place press" aria-pressed={d === device} onClick={() => setPicked(d.id)}>{inside}</button>}
                    {mine.on && <button className="button press" aria-label={`Test ${d.name}`} title="Blinks white for a few seconds" onClick={() => api.testLight(d.id)}>Test</button>}
                  </li>
                );
              })}
            </ul>
            {waiting.length > 0 && <p className="text-ink-2">Windows gives {waiting.map((d) => d.name).join(", ")} to another program right now. It comes back when this window is in front.</p>}
            {mine.on && away.length > 0 && <p className="text-ink-2">{away.map((d) => d.name).join(", ")} doesn't answer over Bluetooth yet. Is it on, and is its phone app closed? The app keeps trying.</p>}
          </div>
        )}
        {!status?.looked && <p className="text-ink-2">Looking for lights…</p>}
        {(nothing || !!status?.others.length || mine.openrgb) && (
          <div className="stay mt-3 flex flex-wrap items-center gap-3">
            <div className="min-w-0 flex-1 basis-[340px]">
              <p className="font-medium">{status?.others.length ? `Parts from ${status.others.join(", ")} found` : "More lights through OpenRGB"}</p>
              <p className="text-[13px] text-ink-2">{status?.openrgb ? "OpenRGB is connected. What it finds inside the PC is in the list above." : status?.waiting ? "OpenRGB is starting and looks for your lights. This can take a minute." : mine.openrgb ? mine.on ? "OpenRGB didn't answer. Switch it off and on again, or press Look again." : "OpenRGB starts when you turn your lights on." : "The free program OpenRGB reaches lights from almost every maker, also on graphics cards, memory, coolers and older boards. The app can set it up and run it unseen."}</p>
            </div>
            {mine.openrgb ? <button className="button press" onClick={() => set({ openrgb: false })}>Stop using OpenRGB</button> : !status?.openrgb && <button className="button main press" onClick={openRgb}>Set up OpenRGB</button>}
          </div>
        )}
        <details className="more mt-3" open={nothing || undefined}>
          <summary>A light is missing or doesn't react</summary>
          <div className="max-w-[72ch] space-y-2 pt-3 text-ink-2">
            {status?.asrock && <Toggle label="My fans stay dark" hint="Some ASRock boards are set to no lights on the 3-pin headers, so nothing reaches the fans. This tells the board to use the full length. It is forgotten when the PC loses power, and the app sets it again." value={mine.full_strips} save={async (full_strips) => { set({ full_strips }); return null; }} />}
            <p><b className="text-ink">Which PCs work.</b> Every maker does lighting in its own way. The app reaches Gigabyte, MSI and Asus motherboards, newer ASRock ones and those in Lenovo Legion and HP Omen PCs by itself{status?.board ? ` (here: ${status.board})` : ""}, and any case light that supports Windows Dynamic Lighting.</p>
            <p><b className="text-ink">Older boards, graphics cards, memory, Corsair, NZXT and others.</b> These need OpenRGB, a free program. Set it up with the button above, or open your own copy and press Start Server in its SDK Server tab. The app talks to it on this PC only.</p>
            <p><b className="text-ink">One program at a time.</b> Close MSI Center, Armoury Crate, RGB Fusion or iCUE while this app controls your lights. Two programs on one controller fight over it.</p>
            <p><b className="text-ink">Before you plug anything in.</b> Turn the PC off at the wall. A 3-pin 5 V plug goes only into a 3-pin header. The 4-pin one has 12 V, which would destroy those lights.</p>
            <p><b className="text-ink">Still nothing?</b> Copy these details and send them to whoever helps you. They hold the names of your board and its lighting parts, and nothing about you.</p>
            <pre className="selectable whitespace-pre-wrap rounded-xl p-3 text-[12px]" style={{ background: "var(--well)" }} translate="no">{details}</pre>
            <button className="button press flex items-center gap-2" onClick={() => void navigator.clipboard.writeText(details).then(() => setCopied(true), () => setCopied(false))}><Copy size={15} aria-hidden />{copied ? "Copied" : "Copy the details"}</button>
          </div>
        </details>
      </Pane>
      <Controls key={device?.id ?? "all"} light={light} single={device?.lights === 1} change={change} />
    </>
  );
}
