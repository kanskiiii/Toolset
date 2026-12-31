import { getCurrentWindow } from "@tauri-apps/api/window";
import { AppWindow, ArrowDownUp, Bitcoin, Blocks, CalendarClock, Coins, Cpu, Earth, FileText, FlaskConical, HeartPulse, LayoutDashboard, Lightbulb, MessagesSquare, Satellite, Minus, MonitorDot, Network, Newspaper, Plus, Radar, ScanSearch, ReceiptText, Settings2, Shield, ShieldAlert, TriangleAlert, X, Zap } from "lucide-react";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { Fragment, Suspense, lazy, useCallback, useEffect, useRef, useState, type ComponentType, type CSSProperties } from "react";
import { api, degrees, speed, useSnapshot, useWarnings, type Settings, type Snapshot } from "./api";
import { Hardware, Overview, Power, SettingsPage, type PageId, type PageProps } from "./pages";
import { speak, spoken } from "./lang";
import { useGlass } from "./ui";
import { Snow, SnowTools } from "./snow";
import { Sky, wear } from "./themes";

/** A page's code is read when the pointer reaches its name, so the app opens without the maps and lists. */
function later(load: () => Promise<ComponentType<PageProps>>) {
  const read = () => load().then((view) => ({ default: view }));
  return { view: lazy(read) as ComponentType<PageProps>, ready: () => void read() };
}
const network = () => import("./network");

/** `group` starts a new block in the sidebar. `live` is the one number worth seeing from every page. */
const PAGES: { id: PageId; name: string; icon: typeof Cpu; tone: string; view: ComponentType<PageProps>; ready?: () => void; group?: string; live?: (s: Snapshot) => string | null }[] = [
  { id: "overview", name: "Overview", icon: LayoutDashboard, tone: "#3f7bf5", view: Overview },
  { id: "assistant", name: "Assistant", icon: MessagesSquare, tone: "#8a4df0", ...later(() => import("./assistant").then((m) => m.AssistantPage)) },
  { id: "devices", name: "Devices", icon: Network, tone: "#0a9a86", ...later(() => network().then((m) => m.DevicesPage)), group: "Network" },
  { id: "traffic", name: "Traffic", icon: ArrowDownUp, tone: "#7a5cf0", ...later(() => network().then((m) => m.TrafficPage)), live: (s) => (s.traffic.down_bps == null ? null : speed(s.traffic.down_bps + (s.traffic.up_bps ?? 0))) },
  { id: "packets", name: "Packets", icon: ScanSearch, tone: "#2f8f6b", ...later(() => import("./packets").then((m) => m.PacketsPage)) },
  { id: "ports", name: "Port check", icon: Radar, tone: "#c2572f", ...later(() => import("./ports").then((m) => m.PortsPage)) },
  { id: "map", name: "World map", icon: Earth, tone: "#1c7fd6", ...later(() => import("./map").then((m) => m.MapPage)) },
  { id: "security", name: "Security", icon: Shield, tone: "#d6455d", ...later(() => import("./security").then((m) => m.SecurityPage)) },
  { id: "hardware", name: "Hardware", icon: Cpu, tone: "#d63a9c", view: Hardware, group: "This PC", live: (s) => (s.cpu.temp == null ? null : degrees(s.cpu.temp)) },
  { id: "power", name: "Power", icon: Zap, tone: "#e06f1a", view: Power, live: (s) => (s.power.total.value == null ? null : `${Math.round(s.power.total.value)} W`) },
  { id: "bill", name: "Bill", icon: ReceiptText, tone: "#a87408", ...later(() => import("./bill").then((m) => m.BillPage)) },
  { id: "programs", name: "Programs", icon: AppWindow, tone: "#0f8a5f", ...later(() => import("./programs").then((m) => m.ProgramsPage)) },
  { id: "diagnostics", name: "Diagnostics", icon: HeartPulse, tone: "#0f9f8f", ...later(() => import("./diagnostics").then((m) => m.DiagnosticsPage)) },
  { id: "changes", name: "What changed", icon: CalendarClock, tone: "#3d7de0", ...later(() => import("./changes").then((m) => m.ChangesPage)) },
  { id: "space", name: "Disk space", icon: Blocks, tone: "#e0503a", ...later(() => import("./space").then((m) => m.SpacePage)) },
  { id: "lights", name: "Lighting", icon: Lightbulb, tone: "#c43ad0", ...later(() => import("./lights").then((m) => m.LightsPage)) },
  { id: "screen", name: "Cooler screen", icon: MonitorDot, tone: "#0a8fb0", ...later(() => import("./screen").then((m) => m.ScreenPage)) },
  { id: "bench", name: "Test bench", icon: FlaskConical, tone: "#6a5af0", ...later(() => import("./bench").then((m) => m.BenchPage)) },
  { id: "world", name: "OpenWorld", icon: Satellite, tone: "#b8860b", ...later(() => import("./openworld").then((m) => m.OpenWorldPage)), group: "More" },
  { id: "news", name: "AI news", icon: Newspaper, tone: "#e0457a", ...later(() => import("./news").then((m) => m.NewsPage)) },
  { id: "tokens", name: "AI tokens", icon: Coins, tone: "#d9643a", ...later(() => import("./tokens").then((m) => m.TokensPage)) },
  { id: "attacks", name: "Hacks and leaks", icon: ShieldAlert, tone: "#c23b3b", ...later(() => import("./news").then((m) => m.AttacksPage)) },
  { id: "crypto", name: "Crypto", icon: Bitcoin, tone: "#d9780c", ...later(() => import("./crypto").then((m) => m.CryptoPage)) },
  { id: "reports", name: "Reports", icon: FileText, tone: "#b0459a", ...later(() => import("./reports").then((m) => m.ReportsPage)) },
  { id: "settings", name: "Settings", icon: Settings2, tone: "#77719a", view: SettingsPage },
];

function WindowControls({ onClose }: { onClose: () => void }) {
  const win = getCurrentWindow();
  return (
    <div className="lights flex gap-2.5">
      <button className="light" style={{ background: "#ff5f57" }} aria-label="Close" onClick={onClose}><X size={13} strokeWidth={3.6} /></button>
      <button className="light" style={{ background: "#febc2e" }} aria-label="Minimise" onClick={() => win.minimize()}><Minus size={13} strokeWidth={3.6} /></button>
      <button className="light" style={{ background: "#28c840" }} aria-label="Maximise or restore" onClick={() => win.toggleMaximize()}><Plus size={13} strokeWidth={3.6} /></button>
    </div>
  );
}

/** Appears only when there is a newer version. Without internet it stays away and says nothing. */
function Update() {
  const [version, setVersion] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const look = () => void api.checkUpdate().then(setVersion, () => {});
    look();
    // The window can stay open for days.
    const id = setInterval(look, 4 * 3_600_000);
    return () => clearInterval(id);
  }, []);
  if (!version) return null;
  const install = () => {
    setBusy(true);
    setError(null);
    api.installUpdate().catch((e) => { setError(String(e)); setBusy(false); });
  };
  return (
    <motion.div initial={{ opacity: 0, y: 12 }} animate={{ opacity: 1, y: 0 }} className="mx-1 mt-3">
      <button className="button main press w-full" onClick={install} disabled={busy}>{busy ? "Downloading…" : `Update to ${version}`}</button>
      <p role="status" className="px-2 pt-1.5 text-[12px] text-ink-2">{error ?? "The app closes and opens again by itself."}</p>
    </motion.div>
  );
}

export function App() {
  const { snapshot, inventory, fatal } = useSnapshot();
  const [cfg, setCfg] = useState<Settings | null>(null);
  const [{ page, part }, setPlace] = useState<{ page: PageId; part?: string }>({ page: "overview" });
  const go = useCallback((page: PageId, part?: string) => setPlace({ page, part }), []);
  // Which way the new page comes in.
  const at = PAGES.findIndex((p) => p.id === page), last = useRef(at), way = useRef(1);
  if (at !== last.current) [way.current, last.current] = [at > last.current ? 1 : -1, at];
  const [closing, setClosing] = useState(false);
  const warnings = useWarnings(snapshot, cfg);

  useEffect(() => void api.settings().then(setCfg), []);
  useEffect(() => {
    if (cfg) wear(cfg.theme, cfg.glows);
  }, [cfg?.theme, String(cfg?.glows)]);

  // Remembered here too, so the window opens the right way round before the settings are read.
  const right = cfg?.right_side ?? localStorage.getItem("side") === "right";
  useEffect(() => localStorage.setItem("side", right ? "right" : "left"), [right]);
  const { row, glass } = useGlass("button");
  // The sections no longer all fit in a small window.
  // The braces matter: newer browsers return a promise here, which React would call as a clean-up.
  useEffect(() => { void document.querySelector("nav [aria-current]")?.scrollIntoView({ block: "nearest", behavior: "smooth" }); }, [page]);

  const [language, setLanguage] = useState(spoken);
  useEffect(() => {
    if (!cfg || cfg.language === spoken()) return;
    localStorage.setItem("language", cfg.language);
    void speak(cfg.language).then(() => {
      setLanguage(spoken());
      // Everything is drawn again, which would open the first tab.
      setPlace((p) => (p.page === "settings" ? { page: "settings", part: "general" } : p));
    });
  }, [cfg?.language]);

  // Behind another window everything stays up to date, but nothing glides there.
  useEffect(() => {
    const rest = () => document.documentElement.classList.toggle("resting", !document.hasFocus());
    rest();
    addEventListener("focus", rest);
    addEventListener("blur", rest);
    return () => { removeEventListener("focus", rest); removeEventListener("blur", rest); };
  }, []);

  // A soft light follows the pointer over the glass.
  useEffect(() => {
    let frame = 0;
    const move = (e: PointerEvent) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        // The sky is far away, so it moves a little against the pointer.
        document.querySelector<HTMLElement>(".aurora > .sky")?.style.setProperty("translate", `${(0.5 - e.clientX / innerWidth) * 22}px ${(0.5 - e.clientY / innerHeight) * 16}px`);
        const pane = (e.target as Element).closest?.<HTMLElement>(".pane");
        if (!pane) return;
        const box = pane.getBoundingClientRect();
        pane.style.setProperty("--mx", `${Math.round(e.clientX - box.x)}px`);
        pane.style.setProperty("--my", `${Math.round(e.clientY - box.y)}px`);
      });
    };
    addEventListener("pointermove", move, { passive: true });
    return () => { removeEventListener("pointermove", move); cancelAnimationFrame(frame); };
  }, []);

  /** Returns what is wrong, or null once saved. */
  const save = useCallback(async (change: Partial<Settings>) => {
    try {
      setCfg(await api.saveSettings({ ...(await api.settings()), ...change }));
      return null;
    } catch (e) {
      return String(e);
    }
  }, []);

  const close = () => {
    setClosing(true);
    setTimeout(() => getCurrentWindow().close(), 130);
  };

  const { view: View, name } = PAGES.find((p) => p.id === page)!;
  const notices = [...(snapshot?.storage_error ? [snapshot.storage_error] : []), ...warnings];

  return (
    <MotionConfig reducedMotion="user">
      <motion.div key={language} data-page={page} data-side={right ? "right" : "left"} className={`aurora flex h-full ${right ? "flex-row-reverse" : ""}`} initial={{ opacity: 0, scale: 0.985 }} animate={closing ? { opacity: 0, scale: 0.97 } : { opacity: 1, scale: 1 }} transition={{ duration: closing ? 0.12 : 0.35, ease: [0.22, 1, 0.36, 1] }}>
        <Sky page={page} />
        <Snow />
        <aside data-tauri-drag-region className={`side flex w-56 shrink-0 flex-col border-edge px-3 pb-4 pt-[18px] ${right ? "border-l" : "border-r"}`}>
          <div data-tauri-drag-region className="mb-6 px-2"><WindowControls onClose={close} /></div>
          <nav aria-label="Sections" className="arrive sections relative -mx-1 min-h-0 flex-1 space-y-0.5 overflow-y-auto px-1 pt-1" {...row}>
            {PAGES.map(({ id, name, icon: Icon, tone, group, live, ready }) => (
              <Fragment key={id}>
              {group && <p className="px-2.5 pb-1 pt-3 text-[12px] text-ink-2">{group}</p>}
              <button onClick={() => go(id)} onPointerEnter={ready} onFocus={ready} aria-current={id === page ? "page" : undefined} className={`press near relative flex w-full items-center gap-3 rounded-xl px-2.5 py-1.5 text-left ${id === page ? "nav-on font-medium" : "text-ink-2 hover:text-ink"}`}>
                {id === page && <motion.span layoutId="nav" className="nav-pill absolute inset-0 rounded-xl" transition={{ type: "spring", stiffness: 420, damping: 30 }} />}
                <span className="tile relative" style={{ "--tone": tone } as CSSProperties}><Icon size={16} aria-hidden /></span><span className="relative">{name}</span>
                {id === "security" && !!snapshot?.alerts && <span className="badge relative ml-auto tabular-nums" aria-label={`${snapshot.alerts} alerts`}>{snapshot.alerts}</span>}
                {live && snapshot && <span className="relative ml-auto whitespace-nowrap text-[12px] tabular-nums text-ink-2" aria-hidden>{live(snapshot)}</span>}
              </button>
              </Fragment>
            ))}
            {glass}
          </nav>
          {cfg?.check_updates && <Update />}
          <p data-tauri-drag-region className="px-3 pt-3 font-display text-[15px] font-semibold">Ultimate Toolset</p>
        </aside>

        <main className="flex min-w-0 flex-1 flex-col">
          <header data-tauri-drag-region className="flex h-14 shrink-0 items-center px-7"><div data-tauri-drag-region className="mx-auto flex w-full max-w-[1180px] items-center gap-4"><h1 key={page} data-tauri-drag-region className="title flex-1 text-[19px] font-semibold">{name}</h1><SnowTools /></div></header>
          <div key={page} className="min-h-0 flex-1 overflow-y-auto px-7 pb-8">
            <div className="mx-auto max-w-[1180px]">
              <AnimatePresence initial={false}>
                {notices.length > 0 && (
                  <motion.ul role="status" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} className="overflow-hidden">
                    {notices.map((n) => <li key={n} className="pane mb-4 flex items-center gap-3 px-5 py-3"><TriangleAlert size={18} style={{ color: "var(--warn)" }} aria-hidden />{n}</li>)}
                  </motion.ul>
                )}
              </AnimatePresence>
              {snapshot && cfg ? (
                <Suspense><div className="page space-y-5" style={{ "--way": way.current } as CSSProperties}><View s={snapshot} inv={inventory} cfg={cfg} save={save} go={go} part={part} /></div></Suspense>
              ) : (
                <div className="grid h-[60vh] place-items-center text-ink-2" role="status">
                  {fatal ?? <motion.p animate={{ opacity: [0.45, 1, 0.45] }} transition={{ duration: 1.8, repeat: Infinity }}>Reading your hardware…</motion.p>}
                </div>
              )}
            </div>
          </div>
        </main>
      </motion.div>
    </MotionConfig>
  );
}
