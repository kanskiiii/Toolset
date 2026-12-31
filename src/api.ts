import type { Design, Values } from "./screen-draw";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { fixed, locale, type Language } from "./lang";

export type Source = "measured" | "estimated" | "unavailable";
export interface Reading { value: number | null; source: Source; reason: string | null }
export interface Energy { wh: number; secs: number; source: Source }
export interface Point {
  t: number;
  total_w: number | null; cpu_w: number | null; gpu_w: number | null;
  cpu_pct: number | null; gpu_pct: number | null; ram_pct: number | null;
  gpu_temp: number | null; read_bps: number | null; write_bps: number | null;
  down_bps: number | null; up_bps: number | null; cpu_temp: number | null;
}
export interface Bytes { down: number; up: number }
export interface Connection {
  pid: number; protocol: "TCP" | "UDP"; kind: LinkKind; local_port: number; remote: string; remote_port: number;
  state: string; started: number | null; bytes: Bytes | null;
}
export interface AppRow {
  name: string; path: string | null; down_bps: number | null; up_bps: number | null; total: Bytes | null; connections: Connection[];
}
export type LinkKind = "out" | "in" | "udp";
export interface Place {
  code: string | null; number: string | null; country: string | null; region: string | null; city: string | null;
  lat: number | null; lon: number | null; asn: number | null; org: string | null; spread_out: boolean;
}
export interface Link {
  name: string; path: string | null; ip: string; kind: LinkKind; host: string | null; bytes: Bytes; count: number; first: number; last: number;
  ports: number[]; states: string[]; place: Place | null; listed: { range: string; record: string } | null;
}
export interface Places {
  links: Link[]; left_out: number; local: number; region: Place | null; data: { made: number | null; old: boolean }; problem: string | null;
}
export type Severity = "info" | "low" | "medium" | "high" | "critical";
export interface Alert {
  key: string; severity: Severity; title: string; why: string; subject: string; evidence: string[]; next: string;
  path: string | null; ip: string | null; first: number; last: number; dismissed: boolean;
}
export interface Signature { state: "signed" | "unsigned" | "changed" | "untrusted" | "unknown"; publisher: string | null }
export interface Proc {
  pid: number; parent: number | null; name: string; path: string | null; cpu: number; memory: number; started: number; signature: Signature; ports: number[];
}
/** `window`: it has a window to close. `keep` says why it can't be closed from here. */
export interface Running extends Proc { window: boolean; keep: "windows" | "self" | null }
/** `asked` are still open, maybe to ask about saving. */
export interface Closed { closed: number; asked: number; problems: string[] }
export interface BillDay { day: string; wh: number; secs: number; measured: boolean }
export interface Security {
  alerts: Alert[]; procs: Proc[];
  events: { t: number; started: boolean; pid: number; name: string; path: string | null; parent: string | null }[];
  startup: { name: string; place: string; command: string; path: string | null; on: boolean; windows: boolean; signature: Signature }[];
  protection: { antivirus: boolean | null; antivirus_names: string[]; firewall: boolean | null; uac: boolean | null };
  checked: number | null; threats: { made: number | null; ranges: number }; problem: string | null;
}
export interface Rule {
  id: string; name: string; app: string | null; incoming: boolean; blocks: boolean; on: boolean; protocol: string; ports: string; addresses: string; profiles: string; ours: boolean;
}
export interface Firewall {
  profiles: { name: string; on: boolean; active: boolean; blocks_incoming: boolean; blocks_outgoing: boolean }[]; rules: Rule[];
  blocked: { time: string; protocol: string; from: string; to: string; port: string; incoming: boolean }[] | null;
}
export type LayerId = "aircraft" | "ships" | "quakes" | "events" | "weather" | "rain";
/** One thing on the OpenWorld map. Which of the optional facts exist depends on the layer. */
export interface Item {
  id: string | number; name: string | null; lon: number; lat: number; t: number | null;
  country?: string; height?: number | null; ground?: boolean; plane?: string | null; sign?: string | null; military?: boolean | null; speed?: number | null; track?: number | null; climb?: number | null;
  to?: string | null; type?: number | null;
  size?: number | null; depth?: number | null; tsunami?: boolean; kind?: string; kind_name?: string; unit?: string | null; source?: string | null;
  number?: string | null; temp?: number; wind?: number | null; sky?: number | null; day?: boolean;
}
export interface Layer<T> { at: number; items: T; problem: string | null }
export interface CountryFacts {
  code: string; figures?: { id: string; value: number; year: string }[] | null; networks?: number | null; blocks?: number | null; blocks6?: number | null;
  exchanges?: { name: string; city: string; net_count: number }[] | null; problems: string[];
}
export interface Lookup {
  asn: number | null; holder: string | null; announced: boolean;
  ip?: string; place?: Place | null; block?: string; blocks?: number; some?: string[]; given?: string;
}
export interface Device {
  mac: string; ips: string[]; name: string | null; first_seen: number; last_seen: number; here: boolean; new: boolean;
  maker: string | null; private_mac: boolean; router: boolean;
}
export interface DeviceView {
  networks: { adapter: string; mac: string | null; addresses: string[] | null; gateways: string[] | null; dns: string[] | null }[];
  devices: Device[]; last_scan: number | null;
}
export interface History {
  bucket_ms: number;
  points: Point[];
  stats: { min_w: number | null; avg_w: number | null; max_w: number | null; secs: number; measured: boolean };
}
export interface Snapshot {
  t: number;
  uptime: number | null;
  cpu: { usage: number; cores: number[]; mhz: number | null; temp: number | null };
  gpu: {
    name: string; usage: number | null; vram_used: number | null; vram_total: number | null; temp: number | null;
    core_mhz: number | null; memory_mhz: number | null; fan_pct: number | null; fan_rpm: number | null; limit_w: number | null; built_in: boolean;
  } | null;
  memory: { total: number; used: number; available: number };
  volumes: { mount: string; label: string; total: number; free: number; read_bps: number; write_bps: number }[];
  drive_health: { number: number; temp: number; wear_pct: number }[];
  apps: { name: string; count: number; memory: number }[];
  power: {
    total: Reading; cpu_package: Reading; cpu_cores: Reading; gpu_board: Reading;
    allowance_w: number | null; loss_w: number | null;
    extras: { label: string; reading: Reading }[];
    plug: { Ok: number } | { Err: string } | null;
  };
  session: { energy: Energy; min_w: number | null; max_w: number | null };
  traffic: { down_bps: number | null; up_bps: number | null; session: Bytes };
  alerts: number;
  storage_error: string | null;
}
export interface Inventory {
  computer: string | null; windows: string | null; cpu: string | null; cores: number | null; threads: number | null;
  board: string | null; bios: string | null; memory: string[]; battery_pct: number | null;
  drives: { number: number; model: string; size: number; kind: string; health: string | null; letters: string[] }[];
  adapters: { name: string; mac: string | null; addresses: string[] }[];
}
export interface Check { name: string; state: "good" | "look" | "bad" | "unknown"; title: string; detail: string; tool: string | null }
export interface Problem { source: string; id: number; count: number; first: number; last: number; message: string; about: string | null; meaning: string | null }
/** Milliseconds of each try, null when nothing came back. */
export interface LineTest { good: boolean; title: string; detail: string; stops: { name: string; address: string | null; tries: (number | null)[] }[] }
export interface Diagnosis {
  at: number; windows: { name: string | null; version: string | null; build: string | null; installed: number | null }; checks: Check[]; errors: Problem[] | null;
  apps: { name: string; version: string | null; publisher: string | null; date: string | null; size: number | null }[];
  services: { name: string; id: string; running: boolean; start: string; path: string | null; failed: boolean }[];
  drivers: { name: string; maker: string | null; version: string | null; date: string | null; signed: boolean | null }[];
  updates: { id: string; kind: string; date: string | null }[]; ports: { port: number; pid: number; program: string | null }[];
  routes: { to: string; via: string | null; adapter: string; metric: number }[]; variables: [string, string][]; broken: string[];
}
export interface ReportTable { title: string | null; columns: string[]; units: string[]; rows: { text: string; value?: number }[][] }
export interface Section { id: string; title: string; note: string | null; tables: ReportTable[]; history: History | null }
export interface Report { computer: string | null; made: number; from: string; to: string; sections: Section[] }
export type ThemeId = "snow" | "dark" | "midnight" | "ember" | "reef" | "neon" | "mono" | "nebula" | "galaxy" | "hole" | "eclipse" | "planet" | "polar" | "warp" | "wave" | "light" | "sakura" | "own" | "own-light";
/** The user's three light colours, as #rrggbb. */
export type Glows = [string, string, string];
export type Effect = "off" | "steady" | "breathing" | "flashing" | "double_flash" | "heartbeat" | "cycle" | "random" | "spin" | "rainbow" | "flow" | "waves" | "comet" | "chase" | "wipe" | "twinkle" | "fire" | "temperature" | "load";
/** `more` are the colours after the first. `length` is after how many lights a pattern starts again. */
export interface Light { effect: Effect; color: string; more: string[]; brightness: number; speed: number; length: number; reverse: boolean }
/** `own` goes by the id of the device. One that isn't there follows `light`. */
export interface Lights { on: boolean; together: boolean; light: Light; own: Record<string, Light>; full_strips: boolean; openrgb: boolean; bluetooth: Strip[] }
/** A light on Bluetooth. */
export interface Strip { address: string; name: string }
/** `file` is null for a folder and for the small files together. `care` says who it belongs to. */
export interface Block { dir: number; file: number | null; name: string; /** What it takes on the drive, and how long it is. */ size: number; length: number; files: number; folders: number; kind: number; what: "folder" | "file" | "small"; care: "none" | "windows" | "programs"; inside: Block[]; place: string | null }
export interface Space { drive: string; used: number; root: Block; path: [number, string][]; kinds: number[]; scanned: number; files: number; folders: number; closed: number; /** Bytes of files that have a second name. */ twice: number; secs: number; done: boolean; stopped: boolean; now: string }
export interface Ending { ending: string; about: string; size: number; files: number }
export interface LightStatus { looked: boolean; devices: { id: string; name: string; about: string; lights: number; calm: boolean; through: "board" | "windows" | "openrgb" | "bluetooth"; ready: boolean }[]; board: string | null; openrgb: boolean; waiting: boolean; problem: string | null; others: string[]; asrock: boolean; details: string }
export interface Packet { n: number; at: number; out: boolean; protocol: string; service: string | null; from: string | null; from_port: number | null; to: string | null; to_port: number | null; app: string | null; host: string | null; size: number; info: string; dropped: boolean }
export interface PacketDetail { row: Packet; layers: { name: string; rows: [string, string][] }[]; bytes: number[]; cut: number }
/** `at` of a packet is in microseconds. `pace` is packets in each of the last 60 seconds. */
export interface PacketView { running: boolean; problem: string | null; wrong: string | null; contents: boolean; seen: number; kept: number; fitting: number; bytes: number; pace: number[]; list: Packet[]; kinds: { name: string; count: number; bytes: number }[]; ends: { address: string; host: string | null; app: string | null; count: number; bytes: number }[] }
export type Reach = "common" | "first1024" | "all";
export interface PortView { running: boolean; stopped: boolean; done: number; total: number; hosts: { address: string; ms: number | null; guess: string | null; open: { port: number; service: string | null; says: string | null; note: string | null }[] }[] }
/** `silent` are the sites that didn't answer. */
export interface Story { site: string; title: string; about: string; link: string; at: number }
export interface Leak { name: string; accounts: number; what: string[]; happened: string; link: string; at: number }
export interface News { at: number; stories: Story[]; leaks: Leak[]; silent: string[]; busy: boolean }
export interface Priced<T> { at: number; data: T; problem: string | null }
/** Changes are in percent. `best` is the highest price ever, `most` how many there can be. */
export interface Coin {
  id: string; symbol: string; name: string; rank: number | null; price: number | null; cap: number | null; volume: number | null; hour: number | null; day: number | null; week: number | null;
  high: number | null; low: number | null; best: number | null; best_at: string | null; logo: string | null; supply: number | null; most: number | null; line: number[] | null;
}
/** `to` is the id of an output. `turn` is in degrees. */
export interface ScreenConfig { on: boolean; to: string; turn: 0 | 90 | 180 | 270; round: boolean; design: string; own: Design[] }
export interface ScreenOutput { id: string; name: string; about: string; width: number; height: number; /** "numbers" draws its own digits and takes no picture. */ kind: "usb" | "numbers" | "monitor" | "web" }
export interface ScreenState { config: ScreenConfig; outputs: ScreenOutput[]; /** Connected, but only their maker's program can use them. */ closed: string[]; problem: string | null; address: string | null }
/** `version` changes with the design, which is only sent when the page has an older one. */
export interface ScreenView { version: number; design: string; own: Design | null; turn: number; width: number; height: number; format: "jpeg" | "rgb565" | "rows" | "bgr" | null; /** How many bytes a JPEG may have. */ most: number; values: Values }
export type Brain = "local" | "claude" | "chatgpt";
/** `cost` is in dollars, null when it was free. */
export interface Answer { model: string; tokens: number; cost: number | null; cut: boolean }
/** `models` are the ones on this PC, null while Ollama doesn't run. The other two say whether there is a key. */
export interface Ready { installed: boolean; models: { name: string; size: number }[] | null; claude: boolean; chatgpt: boolean }
export interface Settings {
  language: Language; auto_scan: boolean; auto_news: boolean; ask: { with: Brain; local: string; claude: string; chatgpt: string };
  theme: ThemeId; right_side: boolean; glows: Glows; lights: Lights; home: [number, number] | null; refresh_ms: number; retention_days: number; currency: "PLN" | "EUR" | "USD";
  start_core_temp: boolean; check_updates: boolean; coins: string[]; keep_lights: boolean; price_per_kwh: number | null; base_watts: number; psu_efficiency: number; plug_address: string;
  warn_cpu_pct: number; warn_ram_pct: number; warn_cpu_temp: number; warn_gpu_temp: number; warn_disk_pct: number; warn_total_watts: number; warn_sound: boolean;
}
export type EnergyPeriods = Record<"today" | "week" | "month", Energy>;

let diagnosis: Diagnosis | null = null;
/** The latest health check since the app was opened, if there was one. */
export const lastDiagnosis = () => diagnosis;

/** What one model used in one day. `cost` is in dollars, null without a public price. */
export interface Used { day: string; tool: "claude-code" | "claude-chat" | "codex" | "chatgpt"; model: string; calls: number; input: number; write5: number; write1: number; read: number; output: number; cost: number | null }

/** `day_only` when Windows wrote down no time. With `since` it happened some time between that and `t`. */
export interface Change { key: string; t: number; day_only: boolean; since: number | null; kind: "program" | "driver" | "update" | "startup" | "crash"; what: string; name: string; from: string | null; to: string | null }
export interface Changes { busy: boolean; error: string | null; refused: string[]; first: number | null; events: Change[] }
export interface Compared { before_days: number; after_days: number; others: number; rows: { name: string; unit: "degrees" | "percent" | "watts" | "crashes"; before: number | null; after: number | null; verdict: "worse" | "better" | "same" | "unknown" }[] }

/** Gives what comes in while a command still runs. */
const flow = <T,>(on: (v: T) => void) => { const c = new Channel<T>(); c.onmessage = on; return c; };

export const api = {
  assistant: () => invoke<Ready>("get_assistant"),
  ask: (turns: { mine: boolean; text: string }[], on: (text: string) => void) => invoke<Answer>("ask", { turns, on: flow(on) }),
  stopAnswer: () => invoke<void>("stop_answer"),
  readings: () => invoke<string>("get_readings"),
  setKey: (brain: Brain, key: string) => invoke<void>("set_key", { brain, key }),
  openKeyPage: (brain: Brain) => invoke<void>("open_key_page", { brain }),
  setupOllama: () => invoke<void>("setup_ollama"),
  startOllama: () => invoke<void>("start_ollama"),
  loadModel: (on: (done: number, total: number) => void) => invoke<void>("load_model", { on: flow<[number, number]>((v) => on(...v)) }),
  stopModel: () => invoke<void>("stop_model"),
  diagnose: () => invoke<Diagnosis>("get_diagnosis").then((d) => (diagnosis = d)),
  playChime: () => invoke<void>("play_chime"),
  openTool: (name: string) => invoke<void>("open_tool", { name }),
  makeReport: (sections: string[], days: Days) => invoke<Report>("make_report", { sections, ...days }),
  saveReport: (format: string, words: Record<string, string>) => invoke<string>("save_report", { format, words }),
  showReport: () => invoke<void>("show_report"),
  history: (rangeMs: number, end?: number) => invoke<History>("get_history", { rangeMs, end }),
  energy: () => invoke<EnergyPeriods>("get_energy"),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  autostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<void>("set_autostart", { on }),
  startSpace: (drive: string) => invoke<void>("start_space", { drive }),
  stopSpace: () => invoke<void>("stop_space"),
  space: (id: number, parts: number) => invoke<Space | null>("get_space", { id, parts }),
  spaceList: (id: number, biggest: boolean) => invoke<Block[] | null>("list_space", { id, biggest }),
  spaceEndings: (id: number) => invoke<Ending[] | null>("get_space_endings", { id }),
  spacePath: (dir: number, file: number | null) => invoke<string>("get_space_path", { dir, file }),
  showSpace: (dir: number, file: number | null) => invoke<void>("show_space", { dir, file }),
  findBluetoothLights: () => invoke<Strip[]>("find_bluetooth_lights"),
  testLine: () => invoke<LineTest>("test_line"),
  lightRivals: () => invoke<string[]>("light_rivals"),
  testLight: (id: string) => invoke<void>("test_light", { id }),
  findLights: () => invoke<void>("find_lights"),
  setupOpenRgb: () => invoke<void>("setup_openrgb"),
  lights: () => invoke<LightStatus>("get_lights"),
  drawLight: (light: Light, lights: number, from: number, frames: number) => invoke<ArrayBuffer>("draw_light", { light, lights, from, frames }),
  deleteHistory: () => invoke<void>("delete_history"),
  traffic: () => invoke<{ apps: AppRow[]; problem: string | null }>("get_traffic"),
  trafficDays: (days: Days) => invoke<{ total: Bytes; apps: { name: string; path: string | null; bytes: Bytes }[] }>("get_traffic_days", { ...days }),
  exportTraffic: (days: Days) => invoke<string>("export_traffic", { ...days }),
  devices: (scan: boolean) => invoke<DeviceView>("get_devices", { scan }),
  places: (period: Days | null) => invoke<Places>("get_places", { period }),
  download: (what: "places" | "threats") => invoke<void>("download_data", { what }),
  checkUpdate: () => invoke<string | null>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  layer: <T>(name: LayerId) => invoke<Layer<T>>("get_layer", { name }),
  country: (number: string, ask: boolean) => invoke<Layer<CountryFacts>>("get_country", { number, ask }),
  lookUp: (text: string) => invoke<Lookup>("look_up", { text }),
  satellite: (kind: "day" | "lights" | "earth", day: string, west: number, north: number, width: number) => invoke<ArrayBuffer>("get_satellite", { kind, day, west, north, width }),
  rainTile: (path: string, z: number, x: number, y: number) => invoke<ArrayBuffer>("get_rain", { path, z, x, y }),
  security: () => invoke<Security>("get_security"),
  dismiss: (key: string, dismissed: boolean) => invoke<void>("dismiss_alert", { key, dismissed }),
  dismissAll: (keys: string[]) => invoke<void>("dismiss_alerts", { keys }),
  programs: () => invoke<Running[]>("get_programs"),
  icon: (path: string) => invoke<ArrayBuffer>("get_icon", { path }),
  closePrograms: (which: { pid: number; started: number }[], force: boolean) => invoke<Closed>("close_programs", { which, force }),
  showProgram: (pid: number) => invoke<void>("show_program", { pid }),
  bill: () => invoke<BillDay[]>("get_bill"),
  saveBill: (head: string[]) => invoke<string>("save_bill", { head }),
  startPackets: (contents: boolean) => invoke<void>("start_packets", { contents }),
  stopPackets: () => invoke<void>("stop_packets"),
  clearPackets: () => invoke<void>("clear_packets"),
  packets: (filter: string) => invoke<PacketView>("get_packets", { filter }),
  packet: (n: number) => invoke<PacketDetail | null>("get_packet", { n }),
  savePackets: (filter: string) => invoke<string>("save_packets", { filter }),
  startPorts: (addresses: string[], reach: Reach) => invoke<void>("start_ports", { addresses, reach }),
  stopPorts: () => invoke<void>("stop_ports"),
  ports: () => invoke<PortView>("get_ports"),
  news: (attacks: boolean) => invoke<News>("get_news", { attacks }),
  changes: (from: number) => invoke<Changes>("get_changes", { from }),
  compareChange: (key: string) => invoke<Compared>("compare_change", { key }),
  tokens: () => invoke<{ busy: boolean; error: string | null; used: Used[] }>("get_tokens"),
  addChats: () => invoke<number | null>("add_chats"),
  openStory: (link: string) => invoke<void>("open_story", { link }),
  coins: (page: number) => invoke<Priced<Coin[]>>("get_coins", { page }),
  coinsOf: (ids: string[]) => invoke<Priced<Coin[]>>("get_coins_of", { ids }),
  findCoins: (text: string) => invoke<Priced<Coin[]>>("find_coins", { text }),
  coinDays: (id: string, days: number) => invoke<Priced<[number, number][]>>("get_coin_days", { id, days }),
  coinMarket: () => invoke<Priced<{ coins: number | null; cap: number | null; volume: number | null; change: number | null; bitcoin: number | null; ether: number | null }>>("get_coin_market"),
  screen: () => invoke<ScreenState>("get_screen"),
  saveScreen: (config: ScreenConfig) => invoke<ScreenState>("save_screen", { config }),
  screenView: (have: number) => invoke<ScreenView>("get_screen_view", { have }),
  screenFrame: (picture: Uint8Array) => invoke<void>("screen_frame", picture),
  firewall: () => invoke<Firewall>("get_firewall"),
  switchRule: (id: string, on: boolean) => invoke<void>("switch_rule", { id, on }),
  block: (what: { path: string } | { ip: string }) => invoke<void>("block", what),
  deleteRule: (name: string) => invoke<void>("delete_rule", { name }),
  testPlug: (address: string) => invoke<number>("test_plug", { address }),
};

export function useSnapshot() {
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [inventory, setInventory] = useState<Inventory | null>(null);
  const [fatal, setFatal] = useState<string | null>(null);
  useEffect(() => {
    invoke<Snapshot | null>("get_snapshot").then((s) => s && setSnapshot(s));
    const stop = [
      // Recording carries on in the background; only the drawing stops while minimised.
      listen<Snapshot>("snapshot", (e) => document.hidden || setSnapshot(e.payload)),
      listen<string>("fatal", (e) => setFatal(e.payload)),
    ];
    return () => stop.forEach((p) => p.then((off) => off()));
  }, []);
  // The first snapshot is only sent once the hardware list has been read.
  const ready = snapshot !== null;
  useEffect(() => {
    if (ready) invoke<Inventory | null>("get_inventory").then(setInventory);
  }, [ready]);
  return { snapshot, inventory, fatal };
}

/** Re-runs `load` when `key` changes and every `everyMs`, keeping the last answer on screen meanwhile. */
export function usePolled<T>(load: () => Promise<T>, key: string | number, everyMs: number) {
  const [state, setState] = useState<{ data: T | null; error: string | null }>({ data: null, error: null });
  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    let live = true;
    const run = () =>
      document.hidden || latest.current().then(
        (data) => live && setState({ data, error: null }),
        (e) => live && setState((s) => ({ ...s, error: String(e) })),
      );
    run();
    const id = setInterval(run, everyMs);
    return () => {
      live = false;
      clearInterval(id);
    };
  }, [key, everyMs]);
  return state;
}

export const MIN = 60_000;
export const RANGES = [
  { label: "5 min", ms: 5 * MIN },
  { label: "1 hour", ms: 60 * MIN },
  { label: "24 hours", ms: 1440 * MIN },
  { label: "7 days", ms: 7 * 1440 * MIN },
  { label: "30 days", ms: 30 * 1440 * MIN },
];
export const useHistory = (rangeMs: number, end?: number) =>
  usePolled(() => api.history(rangeMs, end), `${rangeMs} ${end}`, rangeMs <= 5 * MIN ? 2000 : 10_000);

/** First and last day, as 2026-12-29 in local time. */
export interface Days { from: string; to: string }
export const today = () => new Date().toLocaleDateString("sv");
export const daysAgo = (n: number) => {
  const d = new Date();
  d.setDate(d.getDate() - n);
  return d.toLocaleDateString("sv");
};

export const watts = (v: number | null | undefined) => (v == null ? "–" : `${v < 100 ? fixed(v, 1) : Math.round(v)} W`);
export const percent = (v: number | null | undefined) => (v == null ? "–" : `${Math.round(v)}%`);
export const degrees = (v: number | null | undefined) => (v == null ? "–" : `${Math.round(v)} °C`);
export const energy = (wh: number) => (wh < 1000 ? `${fixed(wh, wh < 10 ? 2 : 1)} Wh` : `${fixed(wh / 1000, 2)} kWh`);
export function bytes(v: number | null | undefined) {
  if (v == null) return "–";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (v >= 1024 && i < 4) (v /= 1024), i++;
  return `${i === 0 || v >= 100 ? Math.round(v) : fixed(v, 1)} ${units[i]}`;
}
export const speed = (v: number | null | undefined) => (v == null ? "–" : `${bytes(v)}/s`);
export const when = (t: number) => new Date(t).toLocaleString(locale(), { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
export function duration(secs: number) {
  const d = Math.floor(secs / 86400), h = Math.floor(secs / 3600) % 24, m = Math.floor(secs / 60) % 60;
  return d ? `${d} d ${h} h` : h ? `${h} h ${m} min` : m ? `${m} min` : `${Math.round(secs)} s`;
}
export function money(wh: number, s: Settings) {
  if (s.price_per_kwh == null) return null;
  const cost = (wh / 1000) * s.price_per_kwh;
  // Below a grosz or cent, two decimals would read as free.
  return new Intl.NumberFormat(locale(), { style: "currency", currency: s.currency, maximumFractionDigits: cost < 0.01 ? 4 : 2 }).format(cost);
}

/** Warnings that have held for ten seconds, so a short spike does not raise one. */
export function useWarnings(s: Snapshot | null, cfg: Settings | null) {
  const since = useRef(new Map<string, number>());
  if (!s || !cfg) return [];
  const checks: [string, boolean][] = [
    [`CPU load is at or above ${cfg.warn_cpu_pct}%`, s.cpu.usage >= cfg.warn_cpu_pct],
    [`Memory use is at or above ${cfg.warn_ram_pct}%`, (s.memory.used / s.memory.total) * 100 >= cfg.warn_ram_pct],
    [`CPU temperature is at or above ${cfg.warn_cpu_temp} °C`, (s.cpu.temp ?? 0) >= cfg.warn_cpu_temp],
    [`GPU temperature is at or above ${cfg.warn_gpu_temp} °C`, (s.gpu?.temp ?? 0) >= cfg.warn_gpu_temp],
    [`Power draw is at or above ${cfg.warn_total_watts} W`, (s.power.total.value ?? 0) >= cfg.warn_total_watts],
    ...s.volumes.map((v): [string, boolean] => [
      `Drive ${v.mount} is at least ${cfg.warn_disk_pct}% full`,
      v.total > 0 && ((v.total - v.free) / v.total) * 100 >= cfg.warn_disk_pct,
    ]),
  ];
  return checks.filter(([text, over]) => {
    if (!over) return since.current.delete(text), false;
    if (!since.current.has(text)) since.current.set(text, s.t);
    return s.t - since.current.get(text)! >= 10_000;
  }).map(([text]) => text);
}
