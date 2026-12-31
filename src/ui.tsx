import { CircleHelp, Gauge, Sigma, type LucideIcon } from "lucide-react";
import { motion } from "motion/react";
import { Suspense, lazy, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type ComponentProps, type ComponentType, type CSSProperties, type ReactNode } from "react";
import { api, watts, type Point, type Reading, type Snapshot, type Source } from "./api";
import { t } from "./lang";

/** The chart code is large and Overview has no chart, so it is read when the first one is needed. */
const RealChart = lazy(() => import("./Chart").then((m) => ({ default: m.Chart })));
export const Chart = (p: ComponentProps<typeof RealChart>) => <Suspense fallback={<div style={{ height: p.height ?? 240 }} />}><RealChart {...p} /></Suspense>;

const TAGS: Record<Source, { label: string; icon: LucideIcon }> = {
  measured: { label: "Measured", icon: Gauge },
  estimated: { label: "Estimated", icon: Sigma },
  unavailable: { label: "Unavailable", icon: CircleHelp },
};

export function Tag({ source }: { source: Source }) {
  const { label, icon: Icon } = TAGS[source];
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap text-[12px] text-ink-3">
      <Icon size={13} aria-hidden /> {label}
    </span>
  );
}

export function Pane({ title, side, children, className = "" }: { title?: string; side?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={`pane p-5 ${className}`}>
      {title && (
        <header className="mb-4 flex min-h-7 flex-wrap items-center justify-between gap-3">
          <h2 className="text-[15px] font-semibold">{title}</h2>
          {side}
        </header>
      )}
      {children}
    </section>
  );
}

export function Meter({ value, tone, label }: { value: number | null; tone: string; label: string }) {
  const pct = Math.min(100, Math.max(0, value ?? 0));
  return (
    <div className="meter" style={{ "--tone": `var(--${tone})`, "--at": `${pct}%` } as React.CSSProperties} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct)}>
      <i />
    </div>
  );
}

/** Drag to choose a number. `now` marks where the reading is at this moment. */
export function Slider({ label, value, min, max, unit, tone = "accent", now, disabled, onChange, onDone }: { label: string; value: number; min: number; max: number; unit: string; tone?: string; now?: number | null; disabled?: boolean; onChange: (v: number) => void; onDone?: () => void }) {
  const at = (v: number) => `${Math.min(100, Math.max(0, ((v - min) / (max - min)) * 100))}%`;
  return (
    <span className="flex items-center gap-3">
      <span className="slider" style={{ "--tone": `var(--${tone})`, "--at": at(value) } as CSSProperties}>
        <input type="range" aria-label={label} aria-valuetext={`${value} ${unit}`} min={min} max={max} value={value} disabled={disabled} onChange={(e) => onChange(+e.target.value)} onPointerUp={onDone} onKeyUp={onDone} onBlur={onDone} />
        {now != null && <i style={{ left: at(now) }} title="Now" />}
      </span>
      <span className="min-w-14 whitespace-nowrap text-right font-medium tabular-nums">{value} {unit}</span>
    </span>
  );
}

/** Colours for how much of something good is left: green, then yellow, orange and red. */
export const severity = (left: number) => (left >= 80 ? "good" : left >= 50 ? "fair" : left >= 20 ? "low" : "bad");

export function Ring({ value, tone, label }: { value: number; tone: string; label: string }) {
  const pct = Math.min(100, Math.max(0, value)), length = 2 * Math.PI * 38, id = useId();
  return (
    <div className="life relative size-24 shrink-0" style={{ "--tone": `var(--${tone})`, "--turn": `${pct / 100}turn` } as React.CSSProperties} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(pct)}>
      <svg viewBox="0 0 92 92" aria-hidden>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="46" y1="4" x2="46" y2="88"><stop className="from" /><stop className="to" offset="1" /></linearGradient>
        <circle cx="46" cy="46" r="38" stroke="var(--well)" />
        {pct > 0 && <><circle className="arc" cx="46" cy="46" r="38" style={{ stroke: `url(#${id})` }} strokeDasharray={`${(pct / 100) * length} ${length}`} /><g className="tip"><circle cx="46" cy="8" r="2.6" /></g></>}
      </svg>
      <span className="absolute inset-0 grid place-items-center font-display text-[21px] font-semibold tabular-nums">{Math.round(pct)}%</span>
    </div>
  );
}

/** A number that rolls to its new value in ten small steps. A full-speed animation here, repeated for every number on
    screen every two seconds, kept the graphics process busy all day. */
export function Rolling({ value, format }: { value: number | null; format: (v: number | null) => string }) {
  // It starts from nothing, so a page's numbers count up when it opens.
  const at = useRef(0);
  const text = useRef<HTMLSpanElement>(null);
  const write = useRef(format);
  write.current = format;
  useLayoutEffect(() => {
    const from = at.current, to = value ?? 0;
    // Written straight to the page: going through React ten times for each number cost more than the numbers did.
    const show = (v: number | null) => { const now = t(write.current(v)); if (text.current!.textContent !== now) text.current!.textContent = now; };
    // Nobody watches the steps in a window that isn't in front, or when the text would stay the same.
    if (value == null || !document.hasFocus() || write.current(from) === write.current(to) || matchMedia("(prefers-reduced-motion: reduce)").matches) { at.current = to; show(value); return; }
    show(from);
    let step = 0;
    const id = setInterval(() => {
      const left = (1 - ++step / 10) ** 3;
      at.current = step < 10 ? to + (from - to) * left : to;
      show(at.current);
      if (step >= 10) clearInterval(id);
    }, 45);
    return () => clearInterval(id);
  }, [value]);
  return <span ref={text} />;
}

export interface Question { title: string; body: ReactNode; action: string; run: () => Promise<unknown>; danger?: boolean }
/** Asks before anything that changes Windows. Nothing runs until the user presses the named button. */
export function useConfirm() {
  const dialog = useRef<HTMLDialogElement>(null);
  const [q, setQ] = useState<Question | null>(null);
  const [state, setState] = useState<{ busy: boolean; error: string | null }>({ busy: false, error: null });
  const ask = (question: Question) => { setQ(question); setState({ busy: false, error: null }); dialog.current?.showModal(); };
  const run = async () => {
    setState({ busy: true, error: null });
    try { await q!.run(); dialog.current?.close(); setState({ busy: false, error: null }); }
    catch (e) { setState({ busy: false, error: String(e) }); }
  };
  const element = (
    <dialog ref={dialog} aria-labelledby="ask-title">
      <h2 id="ask-title" className="mb-2 text-lg font-semibold">{q?.title}</h2>
      <div className="mb-6 text-ink-2">{q?.body}</div>
      {state.error && <p role="alert" className="mb-4 font-medium" style={{ color: "var(--bad)" }}>{state.error}</p>}
      <div className="flex justify-end gap-3">
        <button className="button press" autoFocus onClick={() => dialog.current?.close()}>Cancel</button>
        <button className={`button press ${q?.danger ? "danger" : "main"}`} disabled={state.busy} onClick={run}>{q?.action}</button>
      </div>
    </dialog>
  );
  return [ask, element] as const;
}

/** True while another window is in front, so endless animations can rest. */
export function useIdle() {
  const [idle, setIdle] = useState(!document.hasFocus());
  useEffect(() => {
    const update = () => setIdle(!document.hasFocus());
    addEventListener("focus", update);
    addEventListener("blur", update);
    return () => { removeEventListener("focus", update); removeEventListener("blur", update); };
  }, []);
  return idle;
}

const HEAT = { good: { word: "Cool", beat: 4 }, fair: { word: "Warm", beat: 3 }, low: { word: "Hot", beat: 1.8 }, bad: { word: "Too hot", beat: 0.9 } };

/** 0 to 100 °C round the circle. It turns red at the user's warning level, and glows faster the hotter it gets. */
const TICKS = Array.from({ length: 50 }, (_, i) => i * 2);
/** The colour of a temperature on the dial: cool, then through green, yellow and orange to red where the warning is. */
function heatAt(t: number, warn: number) {
  const stops: [number, string][] = [[0, "cool"], [warn - 40, "good"], [warn - 28, "fair"], [warn - 13, "low"], [warn, "bad"]];
  const i = stops.findIndex(([at]) => t < at);
  if (i < 1) return `var(--${i ? "bad" : "cool"})`;
  const [a, from] = stops[i - 1], [b, to] = stops[i];
  return `color-mix(in oklab, var(--${from}), var(--${to}) ${Math.round(((t - a) / (b - a)) * 100)}%)`;
}

export function TempRing({ temp, warn, label, missing = <>Open Core Temp<br />to see it</> }: { temp: number | null; warn: number; label: string; missing?: ReactNode }) {
  const idle = useIdle();
  const t = temp ?? 0;
  const heat = t >= warn ? "bad" : t >= warn - 15 ? "low" : t >= warn - 30 ? "fair" : "good";
  return (
    <div className={`temp relative grid size-40 shrink-0 place-items-center ${idle ? "idle" : ""}`} style={{ "--tone": `var(--${heat})`, "--beat": `${HEAT[heat].beat}s` } as React.CSSProperties} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={temp == null ? undefined : Math.round(t)} aria-valuetext={temp == null ? "No reading" : `${Math.round(t)} °C, ${HEAT[heat].word}`}>
      {temp != null && <span className="glow" aria-hidden />}
      <svg viewBox="0 0 160 160" className="absolute inset-0 -rotate-90" aria-hidden>
        {TICKS.map((at, i) => <line key={at} className="tick" data-on={temp != null && t > at} data-now={temp != null && t > at && t <= at + 2} x1="146" x2="153" y1="80" y2="80" transform={`rotate(${at * 3.6 + 3.6} 80 80)`} style={{ "--i": i, stroke: heatAt(at, warn) } as CSSProperties} />)}
      </svg>
      <span className="relative text-center">
        {temp == null ? <span className="text-[13px] text-ink-2">{missing}</span> : <><span className="block font-display text-[38px] font-semibold leading-none tabular-nums"><Rolling value={t} format={(v) => `${Math.round(v ?? 0)}°`} /></span><span className="mt-1 block text-[13px] text-ink-2">{HEAT[heat].word}</span></>}
      </span>
    </div>
  );
}

/** The two fades of a graph in one colour: along the line, brighter towards now, and down under it. */
export const Shade = ({ id, tone }: { id: string; tone: string }) => (
  <defs className="shade" style={{ "--tone": tone } as CSSProperties}>
    {/* Measured on the whole graph: a flat line has no height of its own, and would vanish. */}
    <linearGradient id={`${id}line`} gradientUnits="userSpaceOnUse" x1="0" x2="100%" y1="0" y2="0"><stop className="to" /><stop className="from" offset="1" /></linearGradient>
    <linearGradient id={`${id}area`} x1="0" x2="0" y1="0" y2="1"><stop className="from" stopOpacity="0.42" /><stop className="to" offset="1" stopOpacity="0.02" /></linearGradient>
  </defs>
);

/** The last minutes as a small filled line. Decoration beside the number it belongs to, so it has no axis. */
export function Spark({ points, lines, max }: { points: Point[]; lines: { key: Exclude<keyof Point, "t">; color: string }[]; max?: number }) {
  const id = useId();
  const paths = useMemo(() => {
    const from = points[0]?.t ?? 0, span = Math.max(1, (points.at(-1)?.t ?? 1) - from);
    const top = max ?? Math.max(1, ...points.flatMap((p) => lines.map((l) => p[l.key] ?? 0))) * 1.15;
    return lines.map((l) => {
      const runs: string[][] = [];
      let last = -Infinity;
      for (const p of points) {
        const v = p[l.key];
        if (v == null) continue;
        // A stretch with no recording is left open.
        if (p.t - last > 25_000) runs.push([]);
        runs.at(-1)!.push(`${(((p.t - from) / span) * 200).toFixed(1)},${(48 - (Math.min(top, v) / top) * 44).toFixed(1)}`);
        last = p.t;
      }
      const long = runs.filter((r) => r.length > 1);
      return { line: long.map((r) => `M${r.join("L")}`).join(""), area: long.map((r) => `M${r.join("L")}V50H${r[0].split(",")[0]}Z`).join("") };
    });
  }, [points, max]);
  return (
    <svg viewBox="0 0 200 50" preserveAspectRatio="none" className="block h-12 w-full" aria-hidden>
      {paths.map((p, i) => p.line && <g key={i}><Shade id={id + i} tone={lines[i].color} /><path d={p.area} fill={`url(#${id + i}area)`} /><path className="trace" style={{ "--tone": lines[i].color } as CSSProperties} d={p.line} fill="none" stroke={`url(#${id + i}line)`} strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" /></g>)}
    </svg>
  );
}

/** One figure in a pane washed in its own colour. */
export function Stat({ name, icon: Icon, logo: Logo, tone, value, note, children }: { name: string; icon?: LucideIcon; /** A maker's own mark in place of an icon. */ logo?: ComponentType; tone: string; value: ReactNode; note?: ReactNode; children?: ReactNode }) {
  return (
    <div className="pane tint min-w-0 p-4" style={{ "--tone": tone } as CSSProperties}>
      <p className="flex items-center gap-2.5">{Logo && <Logo />}{Icon && <span className="tile shrink-0"><Icon size={16} aria-hidden /></span>}<span className="truncate font-medium">{name}</span></p>
      <p className="mt-2.5 truncate font-display text-[27px] font-semibold leading-tight tracking-[-0.01em] tabular-nums" title={typeof value === "string" ? value : undefined}>{value}</p>
      {note && <div className="text-[13px] tabular-nums text-ink-2">{note}</div>}
      {children}
    </div>
  );
}

const icons = new Map<string, Promise<ImageData | null>>();
function iconOf(path: string) {
  let icon = icons.get(path);
  if (!icon) {
    icon = api.icon(path).then((dots) => (dots.byteLength ? new ImageData(new Uint8ClampedArray(dots), Math.sqrt(dots.byteLength / 4)) : null), () => null);
    icons.set(path, icon);
  }
  return icon;
}

/** A program's own icon. Without one, its first letter in a colour of its own, the same on every page. */
export function AppMark({ name, path }: { name: string; path?: string | null }) {
  const [icon, setIcon] = useState<ImageData | null>(null), canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let here = true;
    setIcon(null);
    if (path) void iconOf(path).then((i) => here && setIcon(i));
    return () => { here = false; };
  }, [path]);
  useEffect(() => { if (icon) canvas.current?.getContext("2d")?.putImageData(icon, 0, 0); }, [icon]);
  if (icon) return <canvas ref={canvas} width={icon.width} height={icon.height} className="size-7 shrink-0" aria-hidden />;
  const hue = [...name.toLowerCase()].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  return <span className="tile shrink-0 font-semibold uppercase" style={{ "--tone": `oklch(0.49 0.14 ${hue})` } as CSSProperties} aria-hidden>{name[0]}</span>;
}

/** Dashes running along a pipe, faster and brighter the more flows through it. */
export function Stream({ bps, tone, back = false }: { bps: number | null; tone: string; back?: boolean }) {
  const strip = useRef<HTMLElement>(null), run = useRef<Animation | null>(null);
  const strength = Math.min(1, Math.log10(1 + (bps ?? 0) / 1000) / 4.5);
  useEffect(() => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const a = (run.current = strip.current!.animate([{ transform: "translateX(-48px)" }, { transform: "translateX(0)" }], { duration: 1600, iterations: Infinity, direction: back ? "reverse" : "normal", easing: "steps(32)" }));
    const focus = () => (document.hasFocus() ? a.play() : a.pause());
    addEventListener("focus", focus);
    addEventListener("blur", focus);
    focus();
    return () => { removeEventListener("focus", focus); removeEventListener("blur", focus); a.cancel(); };
  }, [back]);
  useEffect(() => run.current?.updatePlaybackRate(0.25 + strength * 2.4), [strength]);
  return <span className="stream" style={{ "--tone": `var(--${tone})`, "--strength": 0.3 + strength * 0.7 } as CSSProperties} aria-hidden><i ref={strip} /></span>;
}

/** Named amounts, longest bar first. */
export function Bars({ rows, tone, empty }: { rows: { name: string; note?: string; value: number; text: string }[]; tone: string; empty: string }) {
  if (!rows.length) return <p className="py-3 text-ink-2">{empty}</p>;
  const most = Math.max(...rows.map((r) => r.value), 1);
  return (
    <ul className="space-y-2.5">
      {rows.map((r) => (
        <li key={r.name}>
          <div className="mb-1 flex justify-between gap-4"><span className="truncate" title={r.name}>{r.name}{r.note && <span className="text-ink-3"> {r.note}</span>}</span><span className="whitespace-nowrap tabular-nums text-ink-2">{r.text}</span></div>
          <div className="meter" style={{ "--tone": `var(--${tone})`, "--at": `${(r.value / most) * 100}%` } as CSSProperties} aria-hidden><i /></div>
        </li>
      ))}
    </ul>
  );
}

/**
 * An outline of glass that glides to the button under the pointer. Only its place changes, which the graphics card does alone.
 * The row needs a position of its own, and the outline comes last in it.
 */
export function useGlass(buttons: string) {
  const glass = useRef<HTMLSpanElement>(null);
  const over = (e: React.SyntheticEvent) => {
    const g = glass.current, b = (e.target as Element).closest<HTMLElement>(buttons);
    if (!g || !b || b.offsetParent !== g.offsetParent) return;
    // It appears where the pointer is, and glides only from there on.
    if (!g.dataset.on) g.style.transition = "opacity 0.2s";
    g.style.translate = `${b.offsetLeft}px ${b.offsetTop}px`;
    g.style.width = `${b.offsetWidth}px`;
    g.style.height = `${b.offsetHeight}px`;
    if (!g.dataset.on) {
      void g.offsetWidth;
      g.style.transition = "";
      g.dataset.on = "1";
    }
  };
  const out = () => void delete glass.current?.dataset.on;
  return { row: { onPointerOver: over, onPointerLeave: out }, glass: <span ref={glass} className="glass" aria-hidden /> };
}

export interface TabItem<T> { id: T; name: string; icon: LucideIcon; tone: string; live: string }
export function Tabs<T extends string>({ label, tabs, value, onChange }: { label: string; tabs: TabItem<T>[]; value: T; onChange: (t: T) => void }) {
  const { row, glass } = useGlass(".part-tab");
  const move = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    const next = tabs[(tabs.findIndex((t) => t.id === value) + step + tabs.length) % tabs.length].id;
    onChange(next);
    document.getElementById(`tab-${next}`)?.focus();
  };
  return (
    <div className="pane relative grid gap-1 p-1.5" style={{ gridTemplateColumns: `repeat(${tabs.length}, minmax(0, 1fr))` }} role="tablist" aria-label={label} onKeyDown={move} {...row}>
      {tabs.map(({ id, name, icon: Icon, tone, live }) => (
        <button key={id} id={`tab-${id}`} role="tab" aria-selected={value === id} aria-controls="part" tabIndex={value === id ? 0 : -1} className="part-tab press near" onClick={() => onChange(id)}>
          {value === id && <motion.span layoutId={`tabs-${label}`} className="absolute inset-0 rounded-2xl" style={{ background: `color-mix(in srgb, ${tone} 34%, var(--pane-raised))`, boxShadow: "inset 0 1px 0 var(--shine), inset 0 0 0 1px var(--edge)" }} transition={{ type: "spring", stiffness: 420, damping: 32 }} />}
          <span className="tile relative" style={{ "--tone": tone, width: 36, height: 36 } as CSSProperties}><Icon size={20} aria-hidden /></span>
          <span className="relative font-medium">{name}</span><span className="relative max-w-full truncate text-[12px] tabular-nums">{live}</span>
        </button>
      ))}
      {glass}
    </div>
  );
}

/** What the chosen tab shows. */
export const Panel = ({ id, children }: { id: string; children: ReactNode }) => (
  <motion.div key={id} id="part" role="tabpanel" aria-labelledby={`tab-${id}`} className="space-y-5" initial={{ opacity: 0, y: 14, scale: 0.97 }} animate={{ opacity: 1, y: 0, scale: 1 }} transition={{ type: "spring", stiffness: 340, damping: 30 }}>{children}</motion.div>
);

export function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-1.5">
      <dt className="text-ink-2">{label}</dt>
      <dd className="selectable text-right tabular-nums">{children}</dd>
    </div>
  );
}

export function Segments<T extends number>({ options, value, onChange, label }: { options: { label: string; ms: T }[]; value: T; onChange: (v: T) => void; label: string }) {
  return (
    <div role="group" aria-label={label} className="flex rounded-xl p-1" style={{ background: "var(--well)" }}>
      {options.map((o) => (
        <button key={o.ms} aria-pressed={o.ms === value} onClick={() => onChange(o.ms)} className={`near relative whitespace-nowrap rounded-lg px-3 py-1 text-[13px] ${o.ms === value ? "text-ink" : "text-ink-2 hover:text-ink"}`}>
          {o.ms === value && <motion.span layoutId={label} className="absolute inset-0 rounded-lg" style={{ background: "color-mix(in srgb, var(--accent) 38%, var(--pane-raised))", boxShadow: "inset 0 1px 0 var(--shine), inset 0 0 0 1px var(--edge)" }} transition={{ type: "spring", stiffness: 480, damping: 32 }} />}
          <span className="relative">{o.label}</span>
        </button>
      ))}
    </div>
  );
}

export interface Part { name: string; tone: string; reading: Reading }

/** What the total is made of. The parts always add up to the total on screen. */
export function parts(p: Snapshot["power"]): Part[] {
  const list: Part[] = [
    { name: "CPU", tone: "cpu", reading: p.cpu_package },
    { name: "GPU", tone: "gpu", reading: p.gpu_board },
  ];
  const estimated = (value: number, reason: string): Reading => ({ value, source: "estimated", reason });
  if (p.allowance_w != null && p.loss_w != null) {
    list.push({ name: "Other parts", tone: "rest", reading: estimated(p.allowance_w, "Your allowance for the board, memory, drives and fans") });
    list.push({ name: "Supply losses", tone: "heat", reading: estimated(p.loss_w, "Heat lost in the power supply, from the efficiency you set") });
  } else if (p.total.value != null) {
    const rest = p.total.value - (p.cpu_package.value ?? 0) - (p.gpu_board.value ?? 0);
    if (rest > 0) list.push({ name: "Everything else", tone: "rest", reading: estimated(rest, "Wall reading minus the measured CPU and GPU power") });
  }
  return list;
}

export function PowerRail({ power }: { power: Snapshot["power"] }) {
  const flow = useRef<HTMLElement>(null);
  const run = useRef<Animation | null>(null);
  const total = power.total.value;
  const list = parts(power).filter((p) => p.reading.value);
  const sum = list.reduce((n, p) => n + p.reading.value!, 0);

  useEffect(() => {
    if (!flow.current || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    run.current = flow.current.animate([{ transform: "translateX(-100%)", easing: "steps(72)" }, { transform: "translateX(300%)", offset: 0.4 }, { transform: "translateX(300%)" }], { duration: 6000, iterations: Infinity });
    // No point animating a window nobody is looking at.
    const focus = () => (document.hasFocus() ? run.current?.play() : run.current?.pause());
    addEventListener("focus", focus);
    addEventListener("blur", focus);
    focus();
    return () => {
      removeEventListener("focus", focus);
      removeEventListener("blur", focus);
      run.current?.cancel();
    };
  }, [total == null]);
  // A pulse, then a rest. It comes more often as the PC draws more.
  useEffect(() => run.current?.updatePlaybackRate(Math.min(5, 0.4 + (total ?? 0) / 110)), [total]);

  if (total == null) return <p className="text-ink-2">{power.total.reason}.</p>;
  return (
    <div>
      <div className="rail" role="list" aria-label="Power by component">
        {list.map((p, i) => {
          const share = Math.round((p.reading.value! / sum) * 100);
          return (
            <div key={p.name} role="listitem" tabIndex={0} className="part" style={{ flexGrow: p.reading.value, "--tone": `var(--${p.tone})`, "--next": list[i + 1] && `var(--${list[i + 1].tone})` } as CSSProperties} title={`${p.name}: ${watts(p.reading.value)}, ${share}%. ${p.reading.reason ?? "Read from a sensor"}`} aria-label={`${p.name}, ${watts(p.reading.value)}, ${share} percent, ${p.reading.source}`}><b aria-hidden translate="no">{share}%</b></div>
          );
        })}
        <div className="current" aria-hidden><i ref={flow} /></div>
      </div>
      <ul className="mt-4 flex flex-wrap gap-x-7 gap-y-1.5">
        {list.map((p) => (
          <li key={p.name} className="flex items-center gap-2">
            <span className="hue" style={{ "--tone": `var(--${p.tone})` } as CSSProperties} aria-hidden />
            <span className="text-ink-2">{p.name}</span>
            <span className="font-semibold tabular-nums">{watts(p.reading.value)}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function Row({ label, hint, error, wide, children }: { label: string; hint?: string; error?: string | null; wide?: boolean; children: ReactNode }) {
  return (
    <div className={`grid ${wide ? "grid-cols-[1fr_1.4fr]" : "grid-cols-[1fr_230px]"} items-center gap-6 border-t border-edge py-3 first:border-0 first:pt-0 last:pb-0 [header+&]:border-0 [header+&]:pt-0`}>
      <div><p>{label}</p>{hint && <p className="max-w-[60ch] text-[13px] text-ink-3">{hint}</p>}{error && <p role="alert" className="text-[13px]" style={{ color: "var(--bad)" }}>{error}. The old value is still in use.</p>}</div>
      {children}
    </div>
  );
}

export function Toggle({ label, hint, value, save }: { label: string; hint?: string; value: boolean; save: (v: boolean) => Promise<string | null> }) {
  const [error, setError] = useState<string | null>(null);
  return <Row label={label} hint={hint} error={error}><button className="switch justify-self-end" role="switch" aria-checked={value} aria-label={label} onClick={async () => setError(await save(!value))}><i /></button></Row>;
}
