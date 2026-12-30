import { getCurrentWindow } from "@tauri-apps/api/window";
import { Gamepad2, Keyboard as KeyboardIcon, Mic, Monitor, Mouse as MouseIcon, Play, RotateCcw, Square, Volume2 } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { PageProps } from "./pages";
import { Pane, Panel, Slider, Tabs, useIdle } from "./ui";
import { fixed } from "./lang";

/** Nobody releases and presses again this fast on purpose, so it is a worn switch that bounces. */
const BOUNCE_MS = 40;

const Result = ({ tone, children }: { tone: "good" | "low" | "bad" | "ink-3"; children: ReactNode }) => (
  <p role="status" className="flex items-start gap-2.5"><span className="mt-1.5 size-2.5 shrink-0 rounded-full" style={{ background: `var(--${tone})` }} aria-hidden /><span>{children}</span></p>
);
const Figure = ({ name, value, note }: { name: string; value: ReactNode; note?: string }) => (
  <div className="min-w-24"><p className="text-[13px] text-ink-2">{name}</p><p className="font-display text-[25px] font-semibold leading-tight tabular-nums">{value}</p>{note && <p className="text-[13px] text-ink-3">{note}</p>}</div>
);

// ── Keyboard ──────────────────────────────────────────────────────────────────

interface Key { code: string; name: string; x: number; y: number; w: number; h: number }
const KEYS: Key[] = [];
/** `row` holds names split by spaces: code, or code=name, or code=name*width. A number alone is a gap. */
function row(y: number, x: number, text: string) {
  for (const part of text.split(" ")) {
    if (/^[\d.]+$/.test(part)) { x += Number(part); continue; }
    const [, code, name, w, h] = /^(\w+)(?:=(.+?))?(?:\*([\d.]+))?(?:\^(\d))?$/.exec(part)!;
    KEYS.push({ code, name: (name ?? code.replace(/^(Key|Digit|Numpad)/, "")).replace("_", " "), x, y, w: Number(w ?? 1), h: Number(h ?? 1) });
    x += Number(w ?? 1);
  }
}
row(0, 0, "Escape=Esc 1 F1 F2 F3 F4 0.5 F5 F6 F7 F8 0.5 F9 F10 F11 F12 0.25 PrintScreen=PrtSc ScrollLock=ScrLk Pause");
row(1.25, 0, "Backquote=` Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus=- Equal== Backspace*2 0.25 Insert=Ins Home PageUp=PgUp 0.25 NumLock=Num NumpadDivide=/ NumpadMultiply=× NumpadSubtract=-");
row(2.25, 0, "Tab*1.5 KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft=[ BracketRight=] Backslash=\\*1.5 0.25 Delete=Del End PageDown=PgDn 0.25 Numpad7 Numpad8 Numpad9 NumpadAdd=+^2");
row(3.25, 0, "CapsLock=Caps*1.75 KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon=; Quote=' Enter*2.25 3.5 Numpad4 Numpad5 Numpad6");
row(4.25, 0, "ShiftLeft=Shift*2.25 KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma=, Period=. Slash=/ ShiftRight=Shift*2.75 1.25 ArrowUp=↑ 1.25 Numpad1 Numpad2 Numpad3 NumpadEnter=Enter^2");
row(5.25, 0, "ControlLeft=Ctrl*1.25 MetaLeft=Win*1.25 AltLeft=Alt*1.25 Space*6.25 AltRight=Alt*1.25 MetaRight=Win*1.25 ContextMenu=Menu*1.25 ControlRight=Ctrl*1.25 0.25 ArrowLeft=← ArrowDown=↓ ArrowRight=→ 0.25 Numpad0*2 NumpadDecimal=.");
const WIDE = 22.5, TALL = 6.25;
const KNOWN = new Map(KEYS.map((k) => [k.code, k]));
/** The theme's three lights, blended from the left of the board to the right. */
const across = (x: number) => (x < 0.5 ? `color-mix(in oklab, var(--l2) ${Math.round(x * 200)}%, var(--l1))` : `color-mix(in oklab, var(--l3) ${Math.round((x - 0.5) * 200)}%, var(--l2))`);

const FRESH = { down: new Set<string>(), seen: new Set<string>(), most: 0, bounced: new Map<string, number>(), last: "" };
function KeyboardTest() {
  const [on, setOn] = useState(false);
  const [k, setK] = useState(FRESH);
  const up = useRef(new Map<string, number>());
  const pressed = useRef(new Map<string, number>());
  const board = useRef<HTMLDivElement>(null);

  const press = (e: React.KeyboardEvent) => {
    e.preventDefault();
    if (e.repeat || !e.code) return;
    // Esc is a key to test too, so only a second one straight after the first leaves the board.
    if (e.code === "Escape" && k.last === "Escape") return board.current?.blur();
    const at = e.timeStamp, bounce = at - (up.current.get(e.code) ?? -Infinity) < BOUNCE_MS;
    // Windows sends a made-up left Ctrl together with AltGr.
    const fake = e.code === "AltRight" && at - (pressed.current.get("ControlLeft") ?? -Infinity) < 5;
    pressed.current.set(e.code, at);
    setK((k) => {
      const down = new Set(k.down).add(e.code), seen = new Set(k.seen).add(e.code), bounced = new Map(k.bounced);
      if (fake) { down.delete("ControlLeft"); if (!up.current.has("ControlLeft")) seen.delete("ControlLeft"); }
      if (bounce) bounced.set(e.code, (bounced.get(e.code) ?? 0) + 1);
      return { down, seen, bounced, most: Math.max(k.most, down.size), last: e.code };
    });
  };
  const release = (e: React.KeyboardEvent) => {
    e.preventDefault();
    if (e.code !== "ControlLeft" || k.down.has("ControlLeft")) up.current.set(e.code, e.timeStamp);
    // Windows reports Print Screen only when it is let go.
    setK((k) => { const down = new Set(k.down); down.delete(e.code); return { ...k, down, seen: new Set(k.seen).add(e.code === "ControlLeft" && !k.down.has(e.code) ? "" : e.code) }; });
  };
  const name = (code: string) => KNOWN.get(code)?.name ?? code;
  const done = KEYS.filter((key) => k.seen.has(key.code)).length, other = [...k.seen].filter((c) => c && !KNOWN.has(c));
  return (
    <Pane title="Press every key" side={<div className="flex gap-2">
      <button className="button press flex items-center gap-2" onClick={() => { setK(FRESH); up.current.clear(); pressed.current.clear(); }}><RotateCcw size={15} aria-hidden />Start over</button>
      <button className={`button press ${on ? "" : "main"}`} onMouseDown={(e) => e.preventDefault()} onClick={() => (on ? board.current?.blur() : board.current?.focus())}>{on ? "Stop" : "Start"}</button>
    </div>}>
      <div ref={board} tabIndex={0} role="application" aria-label="Keyboard test. Press keys to test them, Escape twice to leave." className="board" data-on={on} style={{ aspectRatio: `${WIDE} / ${TALL}` }}
        onFocus={() => setOn(true)} onBlur={() => { setOn(false); setK((k) => ({ ...k, down: new Set(), last: "" })); }} onKeyDown={press} onKeyUp={release}>
        {KEYS.map((key) => (
          <span key={key.code} className="cap" data-down={k.down.has(key.code)} data-seen={k.seen.has(key.code)} data-bad={k.bounced.has(key.code)} style={{ left: `${(key.x / WIDE) * 100}%`, top: `${(key.y / TALL) * 100}%`, width: `${(key.w / WIDE) * 100}%`, height: `${(key.h / TALL) * 100}%`, "--tone": across(key.x / WIDE) } as CSSProperties}><i translate="no">{key.name}</i></span>
        ))}
        {!on && <span className="board-hint">{done ? "Paused. Click here to go on." : "Click here, then press your keys"}</span>}
      </div>
      <div className="mt-5 flex flex-wrap items-start gap-x-12 gap-y-4">
        <Figure name="Keys that work" value={<>{done}<span className="text-[16px] font-normal text-ink-2"> of {KEYS.length}</span></>} />
        <Figure name="Most at once" value={k.most} />
        <div className="min-w-64 flex-1 space-y-1.5 self-center">
          {k.bounced.size ? <Result tone="bad">{[...k.bounced].map(([c, n]) => `${name(c)} (${n}×)`).join(", ")} pressed twice by itself. That switch is dirty or worn.</Result> : <Result tone={done ? "good" : "ink-3"}>{done ? "No key has pressed twice by itself" : "Keys light up and stay lit once they work"}</Result>}
          {other.length > 0 && <p className="text-[13px] text-ink-2">Also works: {other.join(", ")}</p>}
        </div>
      </div>
      <p className="mt-4 max-w-[95ch] text-[13px] text-ink-3">To test for ghosting, hold several keys together, such as W, A, Shift and Space: each one should light up. The picture is a full-size US layout, so yours may have fewer keys. The Fn key never reaches Windows. Win still opens the Start menu, and Alt+F4 still closes the app. Press Esc twice to stop.</p>
    </Pane>
  );
}

// ── Mouse ─────────────────────────────────────────────────────────────────────

const BUTTONS = ["Left", "Wheel click", "Right", "Back", "Forward"];
function MouseTest() {
  const area = useRef<HTMLDivElement>(null);
  const [m, setM] = useState({ down: new Set<number>(), seen: new Set<number>(), bounced: new Map<number, number>(), wheel: 0, turns: new Set<string>() });
  const [rate, setRate] = useState({ now: 0, best: 0 });
  const [rings, setRings] = useState<{ id: number; x: number; y: number }[]>([]);
  useEffect(() => {
    const el = area.current!, up = new Map<number, number>();
    let count = 0, since = performance.now(), next = 0, still: ReturnType<typeof setTimeout>;
    const down = (e: MouseEvent) => {
      e.preventDefault();
      const bounce = e.timeStamp - (up.get(e.button) ?? -Infinity) < BOUNCE_MS, box = el.getBoundingClientRect();
      setM((m) => ({ ...m, down: new Set(m.down).add(e.button), seen: new Set(m.seen).add(e.button), bounced: bounce ? new Map(m.bounced).set(e.button, (m.bounced.get(e.button) ?? 0) + 1) : m.bounced }));
      setRings((r) => [...r.slice(-7), { id: next++, x: e.clientX - box.x, y: e.clientY - box.y }]);
    };
    // A button can be let go outside the area.
    const lift = (e: MouseEvent) => { if (el.contains(e.target as Node)) e.preventDefault(); up.set(e.button, e.timeStamp); setM((m) => { if (!m.down.has(e.button)) return m; const down = new Set(m.down); down.delete(e.button); return { ...m, down }; }); };
    const wheel = (e: WheelEvent) => { e.preventDefault(); const way = e.deltaY < 0 ? "up" : "down"; setM((m) => ({ ...m, wheel: m.wheel + Math.sign(e.deltaY), turns: new Set(m.turns).add(way) })); };
    const move = (e: Event) => {
      // One event can carry several reports.
      count += (e as PointerEvent).getCoalescedEvents().length || 1;
      const now = performance.now();
      if (now - since > 1000) { count = 0; since = now; }
      else if (now - since >= 250) { const hz = Math.round((count / (now - since)) * 1000); setRate((r) => ({ now: hz, best: Math.max(r.best, hz) })); count = 0; since = now; }
      clearTimeout(still);
      still = setTimeout(() => setRate((r) => ({ ...r, now: 0 })), 400);
    };
    const stop = (e: Event) => e.preventDefault();
    el.addEventListener("mousedown", down); addEventListener("mouseup", lift); el.addEventListener("wheel", wheel, { passive: false }); el.addEventListener("pointerrawupdate", move); el.addEventListener("contextmenu", stop);
    return () => { el.removeEventListener("mousedown", down); removeEventListener("mouseup", lift); el.removeEventListener("wheel", wheel); el.removeEventListener("pointerrawupdate", move); el.removeEventListener("contextmenu", stop); clearTimeout(still); };
  }, []);
  const look = (b: number) => ({ "data-down": m.down.has(b), "data-seen": m.seen.has(b), "data-bad": m.bounced.has(b) });
  return (
    <Pane title="Click, scroll and move in here">
      <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
        <div ref={area} className="mouse-area">
          {rings.map((r) => <span key={r.id} className="ripple" style={{ left: r.x, top: r.y }} aria-hidden />)}
          <svg viewBox="0 0 200 300" className="relative h-72" role="img" aria-label={`Tested: ${[...m.seen].map((b) => BUTTONS[b]).join(", ") || "nothing yet"}`}>
            <path className="mouse-part" {...look(0)} d="M94 12V118H22V84A72 72 0 0 1 94 12Z" />
            <path className="mouse-part" {...look(2)} d="M106 12V118H178V84A72 72 0 0 0 106 12Z" />
            <path className="mouse-body" d="M22 128H178V216A78 78 0 0 1 22 216Z" />
            <clipPath id="wheel"><rect x="87" y="42" width="26" height="54" rx="13" /></clipPath>
            <rect className="mouse-part" {...look(1)} x="87" y="42" width="26" height="54" rx="13" />
            <g style={{ transform: `translateY(${(((m.wheel * 7) % 21) + 21) % 21}px)`, transition: "transform .1s" }} clipPath="url(#wheel)">{[-21, 0, 21].map((y) => <rect key={y} x="93" y={y + 50} width="14" height="3" rx="1.5" fill="var(--ink-2)" />)}</g>
            <rect className="mouse-part" {...look(4)} x="8" y="136" width="11" height="34" rx="5.5" /><rect className="mouse-part" {...look(3)} x="8" y="176" width="11" height="34" rx="5.5" />
          </svg>
        </div>
        <div className="flex flex-col gap-5">
          <div className="flex gap-10"><Figure name="Reports a second" value={rate.now || "–"} note="Move in circles, fast" /><Figure name="Highest" value={rate.best || "–"} /></div>
          <ul className="grid grid-cols-2 gap-2">
            {BUTTONS.map((name, b) => <li key={name} className="chip" {...look(b)}>{name}</li>)}
            <li className="chip" data-seen={m.turns.has("up")}>Scroll up</li><li className="chip" data-seen={m.turns.has("down")}>Scroll down</li>
          </ul>
          {m.bounced.size ? <Result tone="bad">{[...m.bounced].map(([b, n]) => `${BUTTONS[b] ?? `Button ${b + 1}`} (${n}×)`).join(", ")} clicked twice by itself. That switch is wearing out.</Result> : <Result tone={m.seen.size ? "good" : "ink-3"}>{m.seen.size ? "No button has clicked twice by itself" : "Click a button many times to check for double clicks"}</Result>}
          <p className="mt-auto text-[13px] text-ink-3">Windows can join reports together when it is busy, so your mouse is at least this fast.</p>
        </div>
      </div>
    </Pane>
  );
}

function Reaction() {
  const [stage, setStage] = useState<"rest" | "wait" | "go" | "early">("rest");
  const [times, setTimes] = useState<number[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined), shown = useRef(0);
  useEffect(() => () => clearTimeout(timer.current), []);
  // The clock starts when the green has been drawn, not when it was asked for.
  useEffect(() => { if (stage === "go") requestAnimationFrame(() => requestAnimationFrame((t) => (shown.current = t))); }, [stage]);
  const hit = (at: number) => {
    if (stage === "wait") { clearTimeout(timer.current); return setStage("early"); }
    if (stage === "go") { if (shown.current && at > shown.current) setTimes((t) => [...t.slice(-4), Math.round(at - shown.current)]); return setStage("rest"); }
    shown.current = 0;
    setStage("wait");
    timer.current = setTimeout(() => setStage("go"), 1500 + Math.random() * 2500);
  };
  const last = times.at(-1), average = times.length ? Math.round(times.reduce((a, b) => a + b) / times.length) : null;
  const text = { rest: last ? `${last} ms` : "Click to start", wait: "Wait for green…", go: "Click!", early: "Too early" }[stage];
  return (
    <Pane title="Reaction time" side={average != null && <span className="tabular-nums text-ink-2">Average of {times.length}: <span className="font-medium text-ink">{average} ms</span></span>}>
      <button className="reaction" data-stage={stage} onPointerDown={(e) => hit(e.timeStamp)} onKeyDown={(e) => { if ((e.key === "Enter" || e.key === " ") && !e.repeat) { e.preventDefault(); hit(e.timeStamp); } }}>
        <span className="font-display text-[34px] font-semibold tabular-nums">{text}</span>
        <span>{stage === "rest" ? (last ? "Click to try again" : "It turns green after a few seconds") : stage === "early" ? "Click to try again" : "\u00a0"}</span>
      </button>
      <p className="mt-3 text-[13px] text-ink-3">Your mouse and screen add some of this time. Most people get 200 to 300 ms.</p>
    </Pane>
  );
}

// ── Screen ────────────────────────────────────────────────────────────────────

const FILLS: [string, string, string][] = [
  ["White", "#fff", "Look for dark or coloured dots"], ["Black", "#000", "Look for bright dots, and light leaking in at the edges"], ["Red", "#f00", "Look for dots of another colour"], ["Green", "#0f0", "Look for dots of another colour"], ["Blue", "#00f", "Look for dots of another colour"],
  ["Grey", "#808080", "Look for stains and uneven brightness"], ["Smooth shades", "linear-gradient(90deg, #000, #fff)", "The change should have no visible steps"], ["Fine pattern", "repeating-conic-gradient(#000 0 25%, #fff 0 50%) 0 0 / 2px 2px", "It should look evenly grey. Coloured shimmer means a wrong resolution or cable setting"],
];
function Fills({ close }: { close: () => void }) {
  const [at, setAt] = useState(0);
  const [hint, setHint] = useState(true);
  const box = useRef<HTMLDivElement>(null);
  const step = (n: number) => (at + n >= FILLS.length ? close() : setAt(Math.max(0, at + n)));
  useEffect(() => {
    box.current?.focus();
    const win = getCurrentWindow();
    win.setFullscreen(true).catch(() => {});
    return () => void win.setFullscreen(false).catch(() => {});
  }, []);
  useEffect(() => { setHint(true); const id = setTimeout(() => setHint(false), 3500); return () => clearTimeout(id); }, [at]);
  const [name, fill, about] = FILLS[at];
  return createPortal(
    <div ref={box} tabIndex={-1} role="dialog" aria-label={`${name}. ${about}`} className="fills" data-hint={hint} style={{ background: fill }} onClick={() => step(1)}
      onKeyDown={(e) => { if (e.key === "Escape") close(); else if (e.key === "ArrowLeft") step(-1); else if (["ArrowRight", " ", "Enter"].includes(e.key)) step(1); else return; e.preventDefault(); }}>
      <p>{at + 1} of {FILLS.length}. {about}.<br /><span>Click for the next one, Esc to leave.</span></p>
    </div>, document.body);
}

/** Frames really drawn in about a second. The middle gap is used, so one slow frame doesn't spoil it. */
function measureHz(done: (hz: number | null) => void) {
  const gaps: number[] = [];
  let last = 0, id = 0;
  const frame = (t: number) => { if (last) gaps.push(t - last); last = t; id = requestAnimationFrame(frame); };
  id = requestAnimationFrame(frame);
  const timer = setTimeout(() => { cancelAnimationFrame(id); gaps.sort((a, b) => a - b); done(gaps.length > 20 ? 1000 / gaps[gaps.length >> 1] : null); }, 1200);
  return () => { cancelAnimationFrame(id); clearTimeout(timer); };
}
function ScreenTest() {
  const [open, setOpen] = useState(false);
  const [hz, setHz] = useState<number | null | undefined>(undefined);
  const [moving, setMoving] = useState(false);
  const idle = useIdle();
  useEffect(() => (hz === undefined ? measureHz(setHz) : undefined), [hz]);
  const scale = devicePixelRatio;
  return (
    <>
      <Pane title="This screen" side={<button className="button press flex items-center gap-2" disabled={hz === undefined} onClick={() => setHz(undefined)}><RotateCcw size={15} aria-hidden />Measure again</button>}>
        <div className="flex flex-wrap gap-x-14 gap-y-4">
          <Figure name="Refresh rate, measured" value={hz === undefined ? "Measuring…" : hz === null ? "–" : `${Math.round(hz)} Hz`} note={hz === null ? "Too few pictures were drawn" : "Pictures drawn each second"} />
          <Figure name="Resolution" value={`${Math.round(screen.width * scale)} × ${Math.round(screen.height * scale)}`} note={`Scaled to ${Math.round(scale * 100)}%`} />
          <Figure name="Colour" value={`${screen.colorDepth} bit`} note={matchMedia("(dynamic-range: high)").matches ? "HDR is on" : "HDR is off"} />
        </div>
        <p className="mt-4 max-w-[95ch] text-[13px] text-ink-3">If your monitor promises more than it shows here, choose the higher rate in Windows under Settings, Display, Advanced display.</p>
      </Pane>
      <div className="grid items-start gap-5 lg:grid-cols-2">
        <Pane title="Dead pixels and colours">
          <button className="fill-row press" onClick={() => setOpen(true)} aria-label="Start the full-screen check">{FILLS.map(([name, fill]) => <span key={name} style={{ background: fill }} />)}</button>
          <p className="my-4 text-ink-2">Fills the whole screen with eight pictures, one after another. Wipe the screen first, or dust looks like a dead pixel.</p>
          <button className="button main press flex items-center gap-2" onClick={() => setOpen(true)}><Play size={15} aria-hidden />Start the check</button>
        </Pane>
        <Pane title="Movement">
          <div className={`lanes ${idle ? "idle" : ""}`} data-on={moving} aria-hidden>{[2.4, 1.6, 0.9].map((s) => <span key={s}><i style={{ animationDuration: `${s}s` }} /></span>)}</div>
          <p className="my-4 text-ink-2">Follow a block with your eyes. A long smear behind it means a slow screen, and jumps mean lost pictures.</p>
          <button className="button press flex items-center gap-2" aria-pressed={moving} onClick={() => setMoving(!moving)}>{moving ? <Square size={14} aria-hidden /> : <Play size={15} aria-hidden />}{moving ? "Stop" : "Start moving"}</button>
        </Pane>
      </div>
      {open && <Fills close={() => setOpen(false)} />}
    </>
  );
}

// ── Sound ─────────────────────────────────────────────────────────────────────

const pitch = (hz: number) => (hz < 1000 ? `${Math.round(hz)} Hz` : `${fixed(hz / 1000, 1)} kHz`);
const SWEEP = 22;
function Speakers() {
  const ctx = useRef<AudioContext>(null), tone = useRef<{ osc: OscillatorNode; gain: GainNode; started: number }>(null);
  const [playing, setPlaying] = useState<"left" | "right" | "both" | "sweep" | null>(null);
  const [volume, setVolume] = useState(20);
  const [hz, setHz] = useState<number | null>(null);
  const now = () => 20 * 1000 ** (Math.min(SWEEP, ctx.current!.currentTime - tone.current!.started) / SWEEP);
  const stop = () => {
    const t = tone.current;
    if (!t) return;
    const c = ctx.current!;
    // Cutting a tone off at once makes a click.
    t.gain.gain.cancelScheduledValues(c.currentTime); t.gain.gain.setTargetAtTime(0, c.currentTime, 0.02);
    t.osc.onended = null; t.osc.stop(c.currentTime + 0.15);
    tone.current = null;
    setPlaying(null);
  };
  const play = (what: NonNullable<typeof playing>) => {
    stop();
    const c = (ctx.current ??= new AudioContext());
    void c.resume();
    const osc = c.createOscillator(), gain = c.createGain(), pan = c.createStereoPanner(), start = c.currentTime + 0.03, length = what === "sweep" ? SWEEP : 1.6;
    pan.pan.value = what === "left" ? -1 : what === "right" ? 1 : 0;
    gain.gain.setValueAtTime(0, start); gain.gain.linearRampToValueAtTime(volume / 100, start + 0.05);
    osc.frequency.setValueAtTime(what === "sweep" ? 20 : 440, start);
    if (what === "sweep") osc.frequency.exponentialRampToValueAtTime(20_000, start + SWEEP);
    osc.connect(gain).connect(pan).connect(c.destination);
    osc.start(start); osc.stop(start + length);
    osc.onended = () => { tone.current = null; setPlaying(null); };
    tone.current = { osc, gain, started: start };
    setPlaying(what);
    if (what !== "sweep") setHz(null);
  };
  useEffect(() => {
    if (playing !== "sweep") return;
    const id = setInterval(() => tone.current && setHz(Math.max(20, now())), 80);
    return () => clearInterval(id);
  }, [playing]);
  useEffect(() => () => { stop(); void ctx.current?.close(); }, []);
  const lit = (side: "left" | "right") => playing === side || playing === "both" || playing === "sweep";
  return (
    <Pane title="Speakers or headphones" side={<div className="w-56"><Slider label="Volume of the test" value={volume} min={2} max={60} unit="%" onChange={(v) => { setVolume(v); if (tone.current) tone.current.gain.gain.setTargetAtTime(v / 100, ctx.current!.currentTime, 0.03); }} /></div>}>
      <div className="flex flex-wrap items-center justify-center gap-x-14 gap-y-6 py-4">
        {(["left", "right"] as const).map((side) => (
          <button key={side} className="speaker press" data-on={lit(side)} style={{ "--tone": side === "left" ? "var(--l1)" : "var(--l3)", order: side === "left" ? 0 : 2 } as CSSProperties} onClick={() => play(side)}>
            <span><i /><i /><Volume2 size={40} aria-hidden style={{ transform: side === "left" ? "scaleX(-1)" : undefined }} /></span>{side === "left" ? "Play left" : "Play right"}
          </button>
        ))}
        <button className="button press" style={{ order: 1 }} onClick={() => play("both")}>Play both</button>
      </div>
      <div className="mt-2 flex flex-wrap items-center gap-x-6 gap-y-3 border-t border-edge pt-4">
        <button className="button press flex items-center gap-2" onClick={() => (playing === "sweep" ? stop() : play("sweep"))}>{playing === "sweep" ? <Square size={14} aria-hidden /> : <Play size={15} aria-hidden />}{playing === "sweep" ? "Stop here" : "Play every pitch"}</button>
        <p className="font-display text-[25px] font-semibold tabular-nums" aria-live="off">{hz == null ? "20 Hz to 20 kHz" : pitch(hz)}</p>
        <p className="min-w-60 flex-1 text-[13px] text-ink-3">It should rise smoothly without a rattle. Stop when you can't hear it any more: many adults lose it at around 15 to 17 kHz.</p>
      </div>
    </Pane>
  );
}

const BARS = 40;
function Microphone() {
  const [mic, setMic] = useState<{ stream: MediaStream; ctx: AudioContext; name: string } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [levels, setLevels] = useState<number[]>(() => Array(BARS).fill(0));
  const [peak, setPeak] = useState(0);
  const gone = useRef(false);
  useEffect(() => { gone.current = false; return () => void (gone.current = true); }, []);
  const start = async () => {
    setAsking(true); setProblem(null);
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false } });
      // Leaving the page while Windows asks must not leave the microphone on.
      if (gone.current) return stream.getTracks().forEach((t) => t.stop());
      setPeak(0);
      setMic({ stream, ctx: new AudioContext(), name: stream.getAudioTracks()[0].label });
    } catch (e) {
      const kind = (e as DOMException).name;
      setProblem(kind === "NotFoundError" ? "No microphone is connected." : kind === "NotAllowedError" ? "The microphone was not allowed. Windows has a switch for it under Settings, Privacy and security, Microphone." : kind === "NotReadableError" ? "Another program is holding the microphone. Close it and try again." : `The microphone could not be opened: ${(e as Error).message}`);
    } finally { setAsking(false); }
  };
  useEffect(() => {
    if (!mic) return;
    const read = mic.ctx.createAnalyser(), data = new Float32Array(2048);
    mic.ctx.createMediaStreamSource(mic.stream).connect(read);
    mic.stream.getAudioTracks()[0].onended = () => { setMic(null); setProblem("The microphone was unplugged."); };
    const id = setInterval(() => {
      read.getFloatTimeDomainData(data);
      const top = data.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
      setLevels((l) => [...l.slice(1), top]); setPeak((p) => Math.max(p, top));
    }, 60);
    return () => { clearInterval(id); mic.stream.getTracks().forEach((t) => t.stop()); void mic.ctx.close(); setLevels(Array(BARS).fill(0)); };
  }, [mic]);
  return (
    <Pane title="Microphone" side={<button className={`button press flex items-center gap-2 ${mic ? "" : "main"}`} disabled={asking} onClick={() => (mic ? setMic(null) : start())}>{mic ? <Square size={14} aria-hidden /> : <Mic size={15} aria-hidden />}{mic ? "Stop listening" : asking ? "Waiting for permission…" : "Start listening"}</button>}>
      <div className="voice" aria-hidden>{levels.map((v, i) => <i key={i} style={{ transform: `scaleY(${Math.max(0.03, Math.min(1, Math.sqrt(v)))})`, "--tone": v > 0.97 ? "var(--bad)" : across(i / BARS) } as CSSProperties} />)}</div>
      <div className="mt-4">{problem ? <Result tone="low">{problem}</Result> : !mic ? <Result tone="ink-3">Shows how loud you are. Nothing is recorded or sent.</Result>
        : peak > 0.97 ? <Result tone="bad">Too loud, so your voice gets distorted. Turn the microphone down in Windows.</Result> : peak > 0.08 ? <Result tone="good">It hears you well</Result> : peak > 0.004 ? <Result tone="low">Very quiet. Speak up, or turn the microphone up in Windows.</Result> : <Result tone="low">Silent so far. Say something, and check its mute button.</Result>}</div>
      {mic && <p className="mt-2 text-[13px] text-ink-2">{mic.name}</p>}
    </Pane>
  );
}

// ── Controller ────────────────────────────────────────────────────────────────

const PAD = ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "View", "Menu", "Left stick", "Right stick", "Up", "Down", "Left", "Right", "Guide"];
interface PadState { name: string; index: number; standard: boolean; axes: number[]; buttons: number[]; rumble: boolean }
const readPad = (): PadState | null => {
  const p = navigator.getGamepads().find((p) => p?.connected);
  return p ? { name: p.id.replace(/\s*\((?:STANDARD GAMEPAD|Vendor).*$/i, ""), index: p.index, standard: p.mapping === "standard", axes: [...p.axes], buttons: p.buttons.map((b) => b.value), rumble: !!p.vibrationActuator } : null;
};
function Stick({ name, x, y, drift }: { name: string; x: number; y: number; drift?: number }) {
  return (
    <figure className="grid justify-items-center gap-2">
      <svg viewBox="-60 -60 120 120" className="size-40" role="img" aria-label={`${name}: ${x.toFixed(2)}, ${y.toFixed(2)}`}>
        <circle r="56" fill="var(--well)" stroke="var(--edge)" strokeWidth="1.5" /><path d="M-56 0H56M0-56V56" stroke="var(--edge)" />
        <circle r={56 * 0.08} fill="none" stroke="var(--good)" /><line x2={x * 50} y2={y * 50} stroke="var(--accent)" strokeWidth="3" /><circle cx={x * 50} cy={y * 50} r="9" fill="var(--accent)" stroke="var(--solid)" strokeWidth="2" />
      </svg>
      <figcaption className="text-center text-[13px] text-ink-2">{name}<br /><span className="tabular-nums">{Math.round(Math.hypot(x, y) * 100)}% from the middle{drift != null && `, rested at ${Math.round(drift * 100)}%`}</span></figcaption>
    </figure>
  );
}
function Controller() {
  const [pad, setPad] = useState<PadState | null>(readPad);
  const [seen, setSeen] = useState<ReadonlySet<number>>(new Set());
  const [checking, setChecking] = useState(false);
  const [drift, setDrift] = useState<[number, number] | null>(null);
  const worst = useRef<[number, number]>([0, 0]);
  useEffect(() => {
    const look = () => {
      const p = readPad();
      setPad((old) => (JSON.stringify(old) === JSON.stringify(p) ? old : p));
      if (!p) return;
      worst.current = [Math.max(worst.current[0], Math.hypot(p.axes[0] ?? 0, p.axes[1] ?? 0)), Math.max(worst.current[1], Math.hypot(p.axes[2] ?? 0, p.axes[3] ?? 0))];
      const on = p.buttons.flatMap((v, i) => (v > 0.3 ? [i] : []));
      setSeen((s) => (on.every((i) => s.has(i)) ? s : new Set([...s, ...on])));
    };
    const id = setInterval(look, 33);
    return () => clearInterval(id);
  }, []);
  useEffect(() => { setSeen(new Set()); setDrift(null); setChecking(false); }, [pad?.name]);
  useEffect(() => {
    if (!checking) return;
    worst.current = [0, 0];
    const id = setTimeout(() => { setDrift(worst.current); setChecking(false); }, 3000);
    return () => clearTimeout(id);
  }, [checking]);
  if (!pad)
    return (
      <Pane><div className="grid justify-items-center gap-3 py-16 text-center">
        <span className="searching"><i /><i /><Gamepad2 size={44} aria-hidden /></span>
        <p className="font-display text-[20px] font-semibold">Connect a controller, then press a button on it</p>
        <p className="max-w-[60ch] text-ink-2">It appears here only after a button is pressed while this window is in front.</p>
      </div></Pane>
    );
  const [lx = 0, ly = 0, rx = 0, ry = 0] = pad.axes, most = drift && Math.max(...drift);
  return (
    <Pane title={pad.name || "Controller"} side={<div className="flex gap-2">
      {pad.rumble && <button className="button press" onClick={() => void navigator.getGamepads()[pad.index]?.vibrationActuator?.playEffect("dual-rumble", { duration: 600, strongMagnitude: 0.8, weakMagnitude: 0.6 })}>Shake it</button>}
      <button className="button main press" disabled={checking} onClick={() => { setDrift(null); setChecking(true); }}>{checking ? "Don't touch the sticks…" : "Check for drift"}</button>
    </div>}>
      <div className="flex flex-wrap items-center justify-around gap-6">
        <Stick name="Left stick" x={lx} y={ly} drift={drift?.[0]} />
        <div className="grid w-44 gap-3">{[6, 7].map((i) => <div key={i}><div className="mb-1 flex justify-between text-[13px] text-ink-2"><span>{PAD[i]}</span><span className="tabular-nums">{Math.round((pad.buttons[i] ?? 0) * 100)}%</span></div><div className="trigger"><i style={{ transform: `scaleX(${pad.buttons[i] ?? 0})` }} /></div></div>)}</div>
        <Stick name="Right stick" x={rx} y={ry} drift={drift?.[1]} />
      </div>
      <ul className="mt-6 grid grid-cols-3 gap-2 sm:grid-cols-6">{pad.buttons.map((v, i) => <li key={i} className="chip" data-down={v > 0.3} data-seen={seen.has(i)}>{(pad.standard && PAD[i]) || `Button ${i + 1}`}</li>)}</ul>
      <div className="mt-5">{most == null ? <Result tone="ink-3">{checking ? "Measuring for three seconds" : "Pressed buttons stay lit. Drift means a stick moves while nobody touches it."}</Result>
        : most < 0.08 ? <Result tone="good">No drift worth mentioning</Result> : most < 0.2 ? <Result tone="low">A little drift. Most games hide this with their dead zone.</Result> : <Result tone="bad">{drift!.every((d) => d >= 0.2) ? "Both sticks drift" : `The ${drift![0] >= 0.2 ? "left" : "right"} stick drifts`}. A bigger dead zone in the game helps, a new stick fixes it.</Result>}</div>
    </Pane>
  );
}

type Tab = "keyboard" | "mouse" | "screen" | "sound" | "controller";
export function BenchPage({ part }: PageProps) {
  const [tab, setTab] = useState<Tab>((part as Tab) ?? "keyboard");
  return (
    <>
      <Tabs label="Test bench" value={tab} onChange={setTab} tabs={[
        { id: "keyboard", name: "Keyboard", icon: KeyboardIcon, tone: "#7a5cf0", live: "Every key" },
        { id: "mouse", name: "Mouse", icon: MouseIcon, tone: "#1c7fd6", live: "Buttons and speed" },
        { id: "screen", name: "Screen", icon: Monitor, tone: "#0a9a86", live: "Pixels and speed" },
        { id: "sound", name: "Sound", icon: Volume2, tone: "#d63a9c", live: "Out and in" },
        { id: "controller", name: "Controller", icon: Gamepad2, tone: "#e06f1a", live: "Buttons and drift" },
      ]} />
      <Panel id={tab}>
        {tab === "keyboard" && <KeyboardTest />}
        {tab === "mouse" && <><MouseTest /><Reaction /></>}
        {tab === "screen" && <ScreenTest />}
        {tab === "sound" && <><Speakers /><Microphone /></>}
        {tab === "controller" && <Controller />}
      </Panel>
    </>
  );
}
