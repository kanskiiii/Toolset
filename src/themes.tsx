import { Dices, Moon, Sun } from "lucide-react";
import { useRef, useState } from "react";
import type { Glows, ThemeId } from "./api";

const THEMES: { id: ThemeId; name: string; about: string }[] = [
  { id: "dark", name: "Aurora", about: "Each section has its own colours" },
  { id: "midnight", name: "Midnight", about: "Black, with the strongest contrast" },
  { id: "ember", name: "Ember", about: "Warm red and orange" },
  { id: "reef", name: "Reef", about: "Teal and sea green" },
  { id: "neon", name: "Neon", about: "Hot pink and electric blue" },
  { id: "mono", name: "Graphite", about: "Calm grey" },
  { id: "light", name: "Daylight", about: "Light, with soft colour" },
  { id: "sakura", name: "Sakura", about: "Light pink" },
];

/** Puts a theme on the whole app. The own themes read their lights from these three variables. */
export function wear(theme: ThemeId, glows: Glows) {
  const root = document.documentElement;
  root.dataset.theme = theme;
  glows.forEach((c, i) => root.style.setProperty(`--own-${i + 1}`, c));
}

const hex = (n: number) => Math.round(n * 255).toString(16).padStart(2, "0");
/** Hue in degrees, the rest from 0 to 1. */
function hsl(h: number, s: number, l: number) {
  const f = (n: number) => { const k = (n + h / 30) % 12; return hex(l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1))); };
  return `#${f(0)}${f(8)}${f(4)}`;
}
/** Neighbouring hues with one that stands apart, which always look right together. */
const lucky = (): Glows => {
  const h = Math.random() * 360, step = 30 + Math.random() * 40;
  return [hsl(h, 0.9, 0.52), hsl(h + step, 0.88, 0.55), hsl(h + step + 90 + Math.random() * 60, 0.85, 0.42)];
};

/** The new theme grows as a circle from the card that was pressed. */
function spread(from: Element, change: () => void) {
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return change();
  const box = from.getBoundingClientRect(), x = box.x + box.width / 2, y = box.y + box.height / 2;
  const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  document.startViewTransition(change).ready.then(
    () => document.documentElement.animate(
      { clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${radius}px at ${x}px ${y}px)`] },
      { duration: 650, easing: "cubic-bezier(0.3, 0, 0.1, 1)", pseudoElement: "::view-transition-new(root)" },
    ),
    () => {},
  );
}

type Save = (change: { theme: ThemeId; glows?: Glows }) => Promise<string | null>;
const LIGHTS = ["Left light", "Right light", "Bottom light"];
function Own({ value, glows, save }: { value: ThemeId; glows: Glows; save: Save }) {
  const [mine, setMine] = useState(glows);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const theme: ThemeId = value === "own-light" ? "own-light" : "own";
  /** Seen at once, saved when the dragging stops. */
  const wearNow = (next: Glows, as = theme) => {
    setMine(next);
    wear(as, next);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => void save({ theme: as, glows: next }).then(setError), 350);
  };
  const on = value === "own" || value === "own-light";
  return (
    <div className="own mt-3" data-on={on}>
      <span data-theme={theme} className="block" aria-hidden><span className="theme-preview aurora block" style={{ height: "100%", minHeight: 104 }}>
        {[1, 2, 3].map((i) => <span key={i} className="absolute left-3 size-4 rounded-md" style={{ top: i * 24 - 8, background: `var(--l${i})` }} />)}
        <span className="pane block"><span className="block h-2 w-3/5 rounded-full" style={{ background: "var(--ink)" }} /><span className="mt-2 block h-1.5 w-4/5 rounded-full" style={{ background: "var(--ink-3)" }} /><span className="mt-3 block h-3.5 w-2/5 rounded-full" style={{ background: "var(--accent)" }} /></span>
      </span></span>
      <div className="min-w-0">
        <p className="font-medium">Your own</p>
        <p className="text-[13px] text-ink-2">Pick three lights. The rest of the colours follow, and text stays readable.</p>
        <div className="mt-3 flex flex-wrap items-center gap-x-5 gap-y-3">
          {LIGHTS.map((name, i) => <label key={name} className="flex items-center gap-2 text-[13px]"><input type="color" className="swatch" value={mine[i]} onChange={(e) => wearNow(mine.with(i, e.target.value) as Glows)} />{name}</label>)}
          <span className="ml-auto flex gap-2">
            {on && <button className="button press flex items-center gap-2" onClick={(e) => { const as = theme === "own" ? "own-light" : "own"; spread(e.currentTarget, () => wearNow(mine, as)); }}>{theme === "own" ? <Sun size={15} aria-hidden /> : <Moon size={15} aria-hidden />}{theme === "own" ? "Make it light" : "Make it dark"}</button>}
            <button className="button press flex items-center gap-2" onClick={(e) => spread(e.currentTarget, () => wearNow(lucky()))}><Dices size={15} aria-hidden />Surprise me</button>
            {!on && <button className="button main press" onClick={(e) => spread(e.currentTarget, () => wearNow(mine))}>Use mine</button>}
          </span>
        </div>
        {error && <p role="alert" className="mt-2 text-[13px]">Not saved: {error}</p>}
      </div>
    </div>
  );
}

export function Themes({ value, glows, save }: { value: ThemeId; glows: Glows; save: Save }) {
  const pick = (id: ThemeId, card: Element) => {
    if (id === value) return;
    const root = document.documentElement;
    spread(card, () => void (root.dataset.theme = id));
    save({ theme: id }).then((error) => error && (root.dataset.theme = value));
  };
  const move = (e: React.KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = THEMES[(THEMES.findIndex((t) => t.id === value) + step + THEMES.length) % THEMES.length].id;
    const card = document.getElementById(`theme-${next}`)!;
    card.focus();
    pick(next, card);
  };
  // With their own theme on, no card is chosen, yet the Tab key must still reach the row.
  const reach = THEMES.some((t) => t.id === value) ? value : THEMES[0].id;
  return (
    <>
    <div role="radiogroup" aria-label="Theme" className="grid grid-cols-2 gap-3 lg:grid-cols-4" onKeyDown={move}>
      {THEMES.map((t) => (
        <button key={t.id} id={`theme-${t.id}`} role="radio" aria-checked={t.id === value} tabIndex={t.id === reach ? 0 : -1} className="theme press" onClick={(e) => pick(t.id, e.currentTarget)}>
          <span data-theme={t.id} className="block" aria-hidden>
            <span className="theme-preview aurora block">
              {["var(--l1)", "var(--l2)", "var(--l3)"].map((c, i) => <span key={c} className="absolute left-3 size-4 rounded-md" style={{ top: 13 + i * 24, background: c }} />)}
              <span className="pane block">
                <span className="block h-2 w-3/5 rounded-full" style={{ background: "var(--ink)" }} />
                <span className="mt-2 block h-1.5 w-4/5 rounded-full" style={{ background: "var(--ink-3)" }} />
                <span className="mt-3 block h-3.5 w-2/5 rounded-full" style={{ background: "var(--accent)" }} />
              </span>
            </span>
          </span>
          <span className="block px-2 pb-1.5 pt-2.5"><span className="block font-medium">{t.name}</span><span className="block text-[13px] text-ink-2">{t.about}</span></span>
        </button>
      ))}
    </div>
    <Own value={value} glows={glows} save={save} />
    </>
  );
}
