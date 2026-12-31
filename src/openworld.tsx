import { geoArea, geoEquirectangular, geoPath } from "d3-geo";
import { Activity, CloudRain, Flame, LoaderCircle, MoonStar, Network, Plane, Satellite, Search, Ship, SunMoon, Thermometer, TriangleAlert, X, type LucideIcon } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { feature } from "topojson-client";
import { api, bytes, daysAgo, today, usePolled, when, type CountryFacts, type Item, type Layer, type LayerId, type Link, type Lookup } from "./api";
import { Flag, topology, total, usePan, ZoomButtons, type P } from "./map";
import type { PageProps } from "./pages";
import { Fact, Pane, Segments, useIdle } from "./ui";
import { locale } from "./lang";

// Longitude and latitude map straight to x and y here, as in the satellite pictures.
const W = 1000, H = 500;
const LANDS = feature(topology, topology.objects.countries).features;
const outline = geoPath(geoEquirectangular().scale(W / (2 * Math.PI)).translate([W / 2, H / 2])).digits(2);
const SHAPES = LANDS.map((f) => ({ id: f.id == null ? null : String(f.id), name: f.properties.name, d: outline(f) ?? "" }));
const AREA = new Map<string, number>();
for (const f of LANDS) if (f.id != null) AREA.set(String(f.id), Math.max(AREA.get(String(f.id)) ?? 0, geoArea(f)));
const at = (lon: number, lat: number): P => [((lon + 180) / 360) * W, ((90 - lat) / 180) * H];

type Id = LayerId | "satellite" | "lights" | "networks";
const LAYERS: { id: Id; name: string; icon: LucideIcon; tone: string; source: string; every: string }[] = [
  { id: "aircraft", name: "Aircraft", icon: Plane, tone: "--fair", source: "OpenSky Network", every: "Every 5 minutes" },
  { id: "ships", name: "Ships, Baltic only", icon: Ship, tone: "--down", source: "Fintraffic Digitraffic", every: "Every minute" },
  { id: "weather", name: "Weather in capitals", icon: Thermometer, tone: "--cpu", source: "Open-Meteo", every: "Every 30 minutes" },
  { id: "rain", name: "Rain radar", icon: CloudRain, tone: "--up", source: "RainViewer", every: "Every 5 minutes" },
  { id: "quakes", name: "Earthquakes", icon: Activity, tone: "--bad", source: "US Geological Survey", every: "Every 5 minutes" },
  { id: "events", name: "Storms, fires and ice", icon: Flame, tone: "--low", source: "NASA EONET", every: "Every 30 minutes" },
  { id: "satellite", name: "Satellite picture", icon: Satellite, tone: "--good", source: "NASA GIBS", every: "One picture a day" },
  { id: "lights", name: "City lights", icon: MoonStar, tone: "--ram", source: "NASA Black Marble", every: "Made in 2016" },
  { id: "networks", name: "Countries and networks", icon: Network, tone: "--gpu", source: "World Bank, RIPE, PeeringDB", every: "When you click a country" },
];
const TONE = Object.fromEntries(LAYERS.map((l) => [l.id, l.tone])) as Record<Id, string>;
const KINDS: Record<string, string> = { severeStorms: "--cpu", wildfires: "--low", seaLakeIce: "--loss", volcanoes: "--bad" };

// Kept while the app is open, so changing pages doesn't switch the layers off. Nothing is on when the app starts.
let kept: ReadonlySet<Id> = new Set();

type Picked = { layer: LayerId; item: Item } | { country: string | null; name: string } | { lookup: Lookup };
const clock = (t: number) => new Date(t).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
const number = (v: number, digits = 0) => v.toLocaleString(locale(), { maximumFractionDigits: digits });
const label = (layer: LayerId, i: Item) => layer === "aircraft" ? i.plane ?? (i.name ? `Flight ${i.name}` : "Unknown plane") : i.name ?? (layer === "ships" ? `Ship ${i.id}` : "No name");
/** Which planes the map shows. Without the list of planes nobody knows which are military. */
const PLANES = ["All planes", "Civilian", "Military"];
let keptPlanes = 0;
// The satellite passes during the day, so today's picture is still full of gaps.
const yesterday = () => new Date(Date.now() - 86_400_000).toISOString().slice(0, 10);

const SKY: [number, string][] = [[0, "Clear"], [2, "Partly cloudy"], [3, "Cloudy"], [48, "Fog"], [57, "Drizzle"], [67, "Rain"], [77, "Snow"], [82, "Rain showers"], [86, "Snow showers"], [99, "Thunderstorm"]];
const sky = (code: number | null | undefined) => (code == null ? "–" : SKY.find(([to]) => code <= to)?.[1] ?? "–");
const SHIPS: [number, number, string][] = [[30, 30, "Fishing"], [31, 32, "Towing"], [35, 35, "Military"], [36, 37, "Sailing or pleasure"], [40, 49, "High-speed"], [50, 50, "Pilot"], [51, 51, "Search and rescue"], [52, 52, "Tug"], [60, 69, "Passenger"], [70, 79, "Cargo"], [80, 89, "Tanker"]];
const shipType = (n: number | null | undefined) => SHIPS.find(([a, b]) => n != null && n >= a && n <= b)?.[2] ?? "Not given";

/** Aircraft by height, deep to pale. */
const HEIGHTS = [{ name: "On the ground", tone: "--loss", pale: 0 }, { name: "Below 3 km", tone: "--low", pale: 0 }, { name: "3 to 9 km", tone: "--fair", pale: 0 }, { name: "Above 9 km", tone: "--fair", pale: 65 }];
const heightBand = (i: Item) => (i.ground ? 0 : i.height == null || i.height < 3000 ? 1 : i.height < 9000 ? 2 : 3);
const warmth = (t: number) => (t <= 0 ? "--cpu" : t <= 12 ? "--down" : t <= 22 ? "--good" : t <= 30 ? "--fair" : "--bad");

/** What the colours mean, for the layers that are on. */
function Legend({ on, loaded }: { on: ReadonlySet<Id>; loaded: Loaded }) {
  const kinds = [...new Map(loaded.events?.map((i) => [i.kind, i.kind_name])).entries()];
  const key = (name: string, color: string, shape = "dot") => <span key={name} className="flex items-center gap-1.5"><i className={`key ${shape}`} style={{ background: color }} aria-hidden />{name}</span>;
  const rows: [string, ReactNode][] = [];
  if (loaded.aircraft) rows.push(["Aircraft", [...HEIGHTS.map((h) => key(h.name, h.pale ? `color-mix(in oklab, var(${h.tone}), var(--ink) ${h.pale}%)` : `var(${h.tone})`, "arrow")), ...(loaded.aircraft.some((i) => i.military) ? [key("Military", "var(--bad)", "arrow")] : [])]]);
  if (loaded.ships) rows.push(["Ships", key("In and near the Baltic", `var(${TONE.ships})`, "arrow")]);
  if (loaded.weather) rows.push(["Temperature", [[0, "Freezing"], [12, "Up to 12°"], [22, "Up to 22°"], [30, "Up to 30°"], [31, "Hotter"]].map(([t, n]) => key(n as string, `var(${warmth(t as number)})`))]);
  if (on.has("rain")) rows.push(["Rain", <span key="rain" className="flex items-center gap-2">Light<i className="key rain" aria-hidden />Heavy</span>]);
  if (loaded.quakes) rows.push(["Earthquakes", key("Bigger is stronger", `var(${TONE.quakes})`)]);
  if (kinds.length) rows.push(["Events", kinds.map(([k, n]) => key(n ?? "Other", `var(${KINDS[k ?? ""] ?? TONE.events})`))]);
  if (!rows.length) return null;
  return <dl className="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-[13px] text-ink-2">{rows.map(([name, body]) => <div key={name} className="contents"><dt className="font-medium text-ink">{name}</dt><dd className="flex flex-wrap gap-x-4 gap-y-1">{body}</dd></div>)}</dl>;
}

const Lands = memo(function Lands({ picked, over, pick }: { picked: string | null; over: boolean; pick: (id: string | null, name: string) => void }) {
  return SHAPES.map((s, i) => <path key={i} d={s.d} className={`land open ${over ? "over" : ""} ${picked === (s.id ?? s.name) ? "picked" : ""}`} onClick={() => pick(s.id, s.name)} />);
});

const useLayer = (id: LayerId, on: boolean, every: number) => usePolled<Layer<Item[]> | null>(() => (on ? api.layer<Item[]>(id) : Promise.resolve(null)), `${on}`, every);
type Loaded = Partial<Record<LayerId, Item[]>>;

interface Tile { image: CanvasImageSource; west: number; north: number; east: number; south: number }
const bitmap = (data: ArrayBuffer) => createImageBitmap(new Blob([data]));

/**
 * Where the sun didn't rise, the day's picture is plain black. That part is cut away with a soft edge, and NASA's
 * cloud-free Earth goes under it.
 */
async function photograph(day: string, west: number, north: number, width: number): Promise<CanvasImageSource> {
  const image = await bitmap(await api.satellite("day", day, west, north, width)), { width: w, height: h } = image;
  const c = new OffscreenCanvas(w, h), g = c.getContext("2d", { willReadFrequently: true })!;
  g.drawImage(image, 0, 0);
  image.close();
  const data = g.getImageData(0, 0, w, h), px = data.data, soft = Math.round((9 / width) * w);
  let cut = 0;
  const dark = (i: number) => px[i] + px[i + 1] + px[i + 2] < 30;
  for (let x = 0; x < w; x++) for (const [from, step] of [[0, 1], [h - 1, -1]]) {
    let run = 0;
    while (run < h && dark(((from + run * step) * w + x) * 4)) run++;
    if (run < 4) continue;
    cut += run;
    for (let n = 0; n < Math.min(h, run + soft); n++) px[((from + n * step) * w + x) * 4 + 3] = n < run ? 0 : ((n - run) / soft) * 255;
  }
  if (cut < 50) return c;
  g.putImageData(data, 0, 0);
  g.globalCompositeOperation = "destination-over";
  // Without the filler the gap stays dark, which is still a true picture.
  await api.satellite("earth", day, west, north, width).then(bitmap).then((earth) => g.drawImage(earth, 0, 0), () => {});
  return c;
}
const latitude = (y: number, n: number) => (Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / n))) * 180) / Math.PI;

/** Radar pictures use the Mercator shape of most web maps, so each is stretched row by row to fit this map. */
async function rainTile(path: string, z: number, x: number, y: number): Promise<Tile> {
  const image = await bitmap(await api.rainTile(path, z, x, y)), n = 2 ** z, size = 512;
  const north = latitude(y, n), south = latitude(y + 1, n);
  const c = new OffscreenCanvas(size, size), g = c.getContext("2d")!;
  for (let row = 0; row < size; row++) {
    const lat = ((north + ((south - north) * (row + 0.5)) / size) * Math.PI) / 180;
    const from = (((1 - Math.asinh(Math.tan(lat)) / Math.PI) / 2) * n - y) * size;
    g.drawImage(image, 0, Math.min(size - 1, Math.max(0, from)), size, 1, 0, row, size, 1);
  }
  image.close();
  return { image: c, west: (x / n) * 360 - 180, east: ((x + 1) / n) * 360 - 180, north, south };
}

function WorldCanvas({ night, on, loaded, rain, day, picked, pick, fail, children }: {
  night: boolean; on: ReadonlySet<Id>; loaded: Loaded; rain: string | null; day: string; picked: Picked | null; pick: (p: Picked) => void; fail: (id: Id, text: string | null) => void; children: ReactNode;
}) {
  const under = useRef<HTMLCanvasElement>(null), over = useRef<HTMLCanvasElement>(null), pulse = useRef<HTMLCanvasElement>(null);
  const tiles = useRef({ path: "", have: new Map<string, Tile | null>() });
  const photo = useRef<{ key: string; whole: Tile | null; part: Tile | null }>({ key: "", whole: null, part: null });
  const shownCities = useRef<{ item: Item; x: number; y: number; w: number }[]>([]);
  const asked = useRef(0), settled = useRef(0), alive = useRef(true);
  const [hover, setHover] = useState<{ layer: LayerId; item: Item; x: number; y: number } | null>(null);
  const idle = useIdle();
  const base = on.has("satellite") ? "satellite" : on.has("lights") ? "lights" : null;

  const pan = usePan(W, H, 14, () => { setHover(null); repaint(); clearTimeout(settled.current); settled.current = window.setTimeout(() => latest.current.fetchView(), 350); });
  const { view } = pan;
  const item = picked && "item" in picked ? picked : null;
  const planes = useMemo(() => HEIGHTS.map((_, n) => (loaded.aircraft ?? []).filter((i) => !i.military && heightBand(i) === n)), [loaded.aircraft]);
  const military = useMemo(() => loaded.aircraft?.filter((i) => i.military), [loaded.aircraft]);
  const spot = picked && "lookup" in picked && picked.lookup.place?.lat != null && picked.lookup.place.lon != null ? picked.lookup.place : null;

  /** What is on screen, in degrees. */
  const seen = () => { const { k, x, y } = view.current; return { west: (-x / k / W) * 360 - 180, north: 90 - (-y / k / H) * 180, width: 360 / k }; };
  const prepare = (c: HTMLCanvasElement) => {
    const dpr = devicePixelRatio, w = Math.round(c.clientWidth * dpr), h = Math.round(c.clientHeight * dpr);
    if (c.width !== w || c.height !== h) { c.width = w; c.height = h; }
    const g = c.getContext("2d")!, { k, x, y } = view.current, s = c.clientWidth / W;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, c.clientWidth, c.clientHeight);
    const css = getComputedStyle(c);
    return { g, k, w: c.clientWidth, h: c.clientHeight, tone: (n: string) => css.getPropertyValue(n), to: (lon: number, lat: number): P => { const [px, py] = at(lon, lat); return [(px * k + x) * s, (py * k + y) * s]; } };
  };

  /** Rain tiles sharp enough for the zoom, and the coarse ones that stand in until those arrive. */
  const wanted = (z: number) => {
    const { west, north, width } = seen(), n = 2 ** z, south = north - width / 2;
    const row = (lat: number) => { const r = (Math.min(85, Math.max(-85, lat)) * Math.PI) / 180; return Math.min(n - 1, Math.max(0, Math.floor(((1 - Math.asinh(Math.tan(r)) / Math.PI) / 2) * n))); };
    const col = (lon: number) => Math.min(n - 1, Math.max(0, Math.floor(((lon + 180) / 360) * n)));
    const out: { key: string; x: number; y: number }[] = [];
    for (let y = row(north); y <= row(south); y++) for (let x = col(west); x <= col(west + width); x++) out.push({ key: `${z}/${x}/${y}`, x, y });
    return out;
  };
  const depth = () => Math.min(7, Math.max(1, Math.ceil(Math.log2((view.current.k * (under.current?.clientWidth ?? W)) / 512))));

  const paint = () => {
    if (!under.current || !over.current) return;
    {
      const { g, to } = prepare(under.current);
      const place = (t: Tile | null | undefined) => { if (!t) return; const a = to(t.west, t.north), b = to(t.east, t.south); g.drawImage(t.image, a[0], a[1], b[0] - a[0], b[1] - a[1]); };
      if (base) { place(photo.current.whole); place(photo.current.part); }
      if (rain && on.has("rain")) {
        g.globalAlpha = 0.8;
        const have = tiles.current.have, sharp = wanted(depth());
        (sharp.every((t) => have.has(t.key)) ? sharp : wanted(1)).forEach((t) => place(have.get(t.key)));
      }
    }
    const { g, k, w, h, tone, to } = prepare(over.current);
    const mix = (name: string, pale: number) => (pale ? `color-mix(in oklab, ${tone(name)}, ${tone("--ink")} ${pale}%)` : tone(name));
    const inside = ([x, y]: P) => x > -20 && y > -20 && x < w + 20 && y < h + 20;
    // One path for a whole layer keeps eleven thousand aircraft quick to draw.
    const arrows = (list: Item[] | undefined, color: string, size: number) => {
      if (!list?.length) return;
      g.beginPath();
      for (const i of list) {
        const p = to(i.lon, i.lat);
        if (!inside(p)) continue;
        if (i.track == null) { g.moveTo(p[0] + size * 0.6, p[1]); g.arc(p[0], p[1], size * 0.6, 0, 7); continue; }
        const a = (i.track * Math.PI) / 180, sin = Math.sin(a) * size, cos = Math.cos(a) * size;
        g.moveTo(p[0] + sin * 1.3, p[1] - cos * 1.3);
        g.lineTo(p[0] - sin * 0.8 + cos * 0.75, p[1] + cos * 0.8 + sin * 0.75);
        g.lineTo(p[0] - sin * 0.35, p[1] + cos * 0.35);
        g.lineTo(p[0] - sin * 0.8 - cos * 0.75, p[1] + cos * 0.8 - sin * 0.75);
        g.closePath();
      }
      g.fillStyle = color; g.strokeStyle = tone("--solid"); g.lineJoin = "round"; g.lineWidth = k > 2 ? 1.2 : 0.4;
      g.stroke(); g.fill();
    };
    HEIGHTS.forEach((h, n) => arrows(planes[n], mix(h.tone, h.pale), Math.min(9, 1.1 + k * 0.9)));
    // Few among thousands, so they are bigger and on top.
    arrows(military, tone("--bad"), Math.min(12, 4 + k * 0.9));
    arrows(loaded.ships, tone(TONE.ships), Math.min(9, 2.2 + k * 0.6));
    const dot = (i: Item, r: number, color: string) => { const p = to(i.lon, i.lat); if (!inside(p)) return; g.beginPath(); g.arc(p[0], p[1], r, 0, 7); g.fillStyle = tone(color); g.fill(); g.lineWidth = 1.6; g.strokeStyle = tone("--solid"); g.stroke(); };
    loaded.events?.forEach((i) => dot(i, 6, KINDS[i.kind ?? ""] ?? TONE.events));
    loaded.quakes?.forEach((i) => dot(i, 2 + (i.size ?? 0) * 1.1, TONE.quakes));
    // Large countries first, then only labels that don't cover another.
    shownCities.current = [];
    g.font = "600 12px 'Segoe UI Variable Text', 'Segoe UI', sans-serif"; g.textAlign = "center"; g.textBaseline = "middle";
    for (const i of loaded.weather ?? []) {
      const [x, y] = to(i.lon, i.lat), text = k > 4 ? `${i.name} ${Math.round(i.temp!)}°` : `${Math.round(i.temp!)}°`, wide = g.measureText(text).width + 14;
      if (!inside([x, y]) || shownCities.current.some((c) => Math.abs(c.x - x) < (c.w + wide) / 2 + 3 && Math.abs(c.y - y) < 24)) continue;
      shownCities.current.push({ item: i, x, y, w: wide });
      g.beginPath(); g.roundRect(x - wide / 2, y - 10.5, wide, 21, 8); g.fillStyle = tone("--solid"); g.fill(); g.lineWidth = 2; g.strokeStyle = tone(warmth(Math.round(i.temp!))); g.stroke();
      g.fillStyle = tone("--ink"); g.fillText(text, x, y + 0.5);
    }
    for (const i of [item?.item, spot] as ({ lon: number | null; lat: number | null } | null | undefined)[]) {
      if (i?.lon == null || i.lat == null) continue;
      const p = to(i.lon, i.lat);
      for (const [r, c, l] of [[15, "--solid", 5], [15, "--ink", 2.4]] as const) { g.beginPath(); g.arc(p[0], p[1], r, 0, 7); g.lineWidth = l; g.strokeStyle = tone(c); g.stroke(); }
      if (i === spot) { g.beginPath(); g.arc(p[0], p[1], 4.5, 0, 7); g.fillStyle = tone(TONE.networks); g.fill(); }
    }
  };

  const fetchView = () => {
    if (base) {
      const key = `${base} ${day}`, { west, north, width } = seen();
      const take = (w: number, n: number, wide: number): Promise<CanvasImageSource> => (base === "lights" ? api.satellite("lights", day, w, n, wide).then(bitmap) : photograph(day, w, n, wide));
      if (photo.current.key !== key) {
        photo.current = { key, whole: null, part: null };
        take(-180, 90, 360).then(
          (image) => { if (alive.current && photo.current.key === key) { under.current?.animate([{ opacity: 0 }, { opacity: 1 }], 500); photo.current.whole = { image, west: -180, east: 180, north: 90, south: -90 }; fail(base, null); repaint(); } },
          (e) => { if (alive.current && photo.current.key === key) { photo.current.key = ""; fail(base, String(e)); } },
        );
      }
      const part = photo.current.part;
      if (view.current.k > 1.5 && !(part && part.west === west && part.north === north && part.east === west + width)) {
        const turn = ++asked.current;
        // A sharper picture of just this part. The whole-world one stays if this fails.
        take(west, north, width).then((image) => {
          if (!alive.current || turn !== asked.current || photo.current.key !== key) return;
          photo.current.part = { image, west, east: west + width, north, south: north - width / 2 }; repaint();
        }, () => {});
      }
    }
    if (rain && on.has("rain")) {
      if (tiles.current.path !== rain) tiles.current = { path: rain, have: new Map() };
      const { have } = tiles.current, waiting = asking.current;
      for (const z of new Set([1, depth()])) for (const { key, x, y } of wanted(z)) {
        const full = `${rain}/${key}`;
        if (have.has(key) || waiting.has(full)) continue;
        waiting.add(full);
        rainTile(rain, z, x, y).then((t) => { have.set(key, t); fail("rain", null); }, (e) => { fail("rain", String(e)); retry.current = window.setTimeout(() => alive.current && latest.current.fetchView(), 5000); }).finally(() => { waiting.delete(full); if (alive.current) repaint(); });
      }
    }
  };
  const asking = useRef(new Set<string>()), retry = useRef(0);
  const latest = useRef({ paint, fetchView });
  latest.current = { paint, fetchView };
  const frame = useRef(0);
  function repaint() { if (!frame.current) frame.current = requestAnimationFrame(() => { frame.current = 0; latest.current.paint(); }); }

  useEffect(() => { alive.current = true; const size = new ResizeObserver(repaint); size.observe(over.current!); return () => { alive.current = false; size.disconnect(); cancelAnimationFrame(frame.current); frame.current = 0; clearTimeout(settled.current); clearTimeout(retry.current); }; }, []);
  useEffect(() => { repaint(); setHover(null); }, [loaded, picked, base, on, rain]);
  useEffect(() => latest.current.fetchView(), [base, day, rain, on]);

  // Bring what was found by name, or a looked-up address, into view.
  const goal = picked && "item" in picked ? picked.item : spot;
  const inView = useRef(false);
  useEffect(() => {
    if (!goal || inView.current) { inView.current = false; return; }
    const [x, y] = at(goal.lon!, goal.lat!), k = Math.max(5, view.current.k);
    pan.glide(k, W * 0.36 - x * k, H / 2 - y * k);
  }, [goal]);

  // Rings leave each earthquake of the last hours, on their own canvas so the rest needn't be drawn again.
  const quakes = loaded.quakes;
  useEffect(() => {
    const c = pulse.current;
    if (!c || !quakes?.length || idle || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let id = 0, last = 0;
    const draw = (now: number) => {
      id = requestAnimationFrame(draw);
      if (now - last < 32) return;
      last = now;
      const { g, tone, to } = prepare(c);
      g.strokeStyle = tone(TONE.quakes); g.lineWidth = 2;
      quakes.forEach((q, i) => {
        const t = (now / 2600 + i * 0.21) % 1, [x, y] = to(q.lon, q.lat), r = 2 + (q.size ?? 0) * 1.1;
        g.globalAlpha = (1 - t) * 0.8; g.beginPath(); g.arc(x, y, r + t * r * 2.4, 0, 7); g.stroke();
      });
    };
    id = requestAnimationFrame(draw);
    return () => { cancelAnimationFrame(id); prepare(c); };
  }, [quakes, idle]);

  /** The nearest thing under the pointer. What is drawn on top wins. */
  const near = (e: { clientX: number; clientY: number }) => {
    const box = over.current!.getBoundingClientRect(), mx = e.clientX - box.x, my = e.clientY - box.y;
    const city = shownCities.current.find((c) => Math.abs(c.x - mx) < c.w / 2 && Math.abs(c.y - my) < 11);
    if (city) return { layer: "weather" as const, ...city };
    const { k, x, y } = view.current, s = box.width / W;
    for (const [layer, reach] of [["quakes", 10], ["events", 9], ["ships", 8], ["aircraft", 8]] as const) {
      let best = reach * reach, found: { layer: LayerId; item: Item; x: number; y: number } | null = null;
      for (const i of loaded[layer] ?? []) {
        const [px, py] = at(i.lon, i.lat), sx = (px * k + x) * s, sy = (py * k + y) * s, d = (sx - mx) ** 2 + (sy - my) ** 2;
        if (d < best) (best = d), (found = { layer, item: i, x: sx, y: sy });
      }
      if (found) return found;
    }
    return null;
  };

  const country = picked && "country" in picked ? (picked.country ?? picked.name) : null;
  const wide = over.current?.clientWidth ?? 1, tall = over.current?.clientHeight ?? 1;
  return (
    <div ref={pan.box} className={`map open-map relative overflow-hidden rounded-2xl ${hover ? "pointing" : ""}`}>
      <canvas ref={under} className="pointer-events-none absolute inset-0 size-full" aria-hidden />
      <svg ref={pan.svg} viewBox={`0 0 ${W} ${H}`} className="relative block w-full" role="img" aria-label="World map. Click a country for its details. The lists below hold what the layers show."
        {...pan.hold} onPointerLeave={() => setHover(null)}
        onPointerMove={(e) => { pan.hold.onPointerMove(e); if (!e.buttons) { const n = near(e); if (n?.item !== hover?.item) setHover(n); } }}
        onClickCapture={(e) => { if (pan.dragged(e)) return; const n = near(e); if (n) { e.stopPropagation(); inView.current = n.item !== goal; pick({ layer: n.layer, item: n.item }); } }}>
        <g ref={pan.layer}><Lands picked={country} over={!!base} pick={pickCountry(pick)} />{night && <Night />}</g>
      </svg>
      <canvas ref={pulse} className="pointer-events-none absolute inset-0 size-full" aria-hidden />
      <canvas ref={over} className="pointer-events-none absolute inset-0 size-full" aria-hidden />
      {hover && (
        <div className="tip pointer-events-none absolute z-10" style={{ left: hover.x, top: hover.y, transform: `translate(${hover.x > wide * 0.7 ? "calc(-100% - 14px)" : "14px"}, ${hover.y > tall * 0.7 ? "-100%" : "0"})` }}>
          <p className="font-medium">{label(hover.layer, hover.item)}</p><p className="text-ink-2">{brief(hover.layer, hover.item)}</p>
        </div>
      )}
      <ZoomButtons pan={pan} />
      {children}
    </div>
  );
}
// Stable per `pick`, so moving the pointer doesn't redraw every country.
const pickers = new WeakMap<object, (id: string | null, name: string) => void>();
const pickCountry = (pick: (p: Picked) => void) => { if (!pickers.has(pick)) pickers.set(pick, (country, name) => pick({ country, name })); return pickers.get(pick)!; };

const kmh = (ms: number | null | undefined) => (ms == null ? "Not known" : `${number(ms * 3.6)} km/h`);
function brief(layer: LayerId, i: Item) {
  switch (layer) {
    case "aircraft": return `${i.military ? "Military. " : ""}${i.name && i.plane ? `Flight ${i.name}. ` : ""}${i.ground ? "On the ground" : `${i.height == null ? "Height not known" : `${number(i.height)} m`}, ${kmh(i.speed)}`}`;
    case "ships": return `${shipType(i.type)}, ${i.speed == null ? "speed not known" : `${number(i.speed, 1)} knots`}`;
    case "quakes": return `Magnitude ${number(i.size ?? 0, 1)}, ${when(i.t!)}`;
    case "events": return i.kind_name ?? "";
    default: return `${sky(i.sky)}, ${number(i.temp!)} °C, wind ${number(i.wind ?? 0)} km/h`;
  }
}

/** This PC's own record, read here and never sent. */
function MyApps({ match, what }: { match: (l: Link) => boolean; what: string }) {
  const { data, error } = usePolled(() => api.places({ from: daysAgo(29), to: today() }), "30 days", 60_000);
  const links = data?.links.filter(match) ?? [];
  const apps = [...Map.groupBy(links, (l) => l.name)].map(([name, list]) => ({ name, ...total(list) })).sort((a, b) => b.down + b.up - a.down - a.up).slice(0, 6);
  return (
    <div className="mt-4"><h3 className="mb-1 text-[13px] text-ink-3">Your apps and {what}, last 30 days</h3>
      {error ? <p>{error}</p> : !data ? <p className="text-ink-2">Looking…</p> : !data.data.made ? <p className="text-ink-2">Needs the location data from the World map page.</p> : !apps.length ? <p className="text-ink-2">No connection recorded.</p>
        : apps.map((a) => <p key={a.name} className="flex justify-between gap-3 py-0.5"><span className="truncate" title={a.name}>{a.name}</span><span className="whitespace-nowrap tabular-nums text-ink-2">{bytes(a.down + a.up)}</span></p>)}
    </div>
  );
}

const FIGURES: Record<string, [string, (v: number) => string]> = {
  "SP.POP.TOTL": ["Population", (v) => number(v)], "NY.GDP.PCAP.CD": ["Output per person", (v) => `$${number(v)}`],
  "IT.NET.USER.ZS": ["Use the internet", (v) => `${number(v, 1)}%`], "IT.NET.SECR.P6": ["Secure servers per million", (v) => number(v)],
};
function Country({ id, ask, code }: { id: string | null; ask: boolean; code: (c: string) => void }) {
  const [state, setState] = useState<{ facts: CountryFacts | null; error: string | null }>({ facts: null, error: null });
  useEffect(() => {
    if (!id) return;
    let live = true;
    setState({ facts: null, error: null });
    api.country(id, ask).then((l) => { if (live) { setState({ facts: l.items, error: null }); code(l.items.code); } }, (e) => live && setState({ facts: null, error: String(e) }));
    return () => { live = false; };
  }, [id, ask]);
  const f = state.facts;
  return (
    <>
      {!id || state.error ? <p className="text-ink-2">{state.error ?? "This place has no country number, so there are no figures for it."}</p> : !f ? <p className="text-ink-2" role="status">Asking the sources…</p> : !ask ? <p className="text-ink-2">Turn on “Countries and networks” for figures about this country.</p> : (
        <>
          <dl>
            {f.figures?.map((x) => FIGURES[x.id] && <Fact key={x.id} label={FIGURES[x.id][0]}>{FIGURES[x.id][1](x.value)} <span className="text-[13px] text-ink-3">in {x.year}</span></Fact>)}
            {f.networks != null && <Fact label="Networks online">{number(f.networks)}</Fact>}
            {f.blocks != null && <Fact label="Address blocks">{number(f.blocks)} IPv4, {number(f.blocks6 ?? 0)} IPv6</Fact>}
          </dl>
          {f.exchanges && <div className="mt-3"><h3 className="mb-1 text-[13px] text-ink-3">Internet exchanges, by members</h3>{!f.exchanges.length && <p className="text-ink-2">None listed.</p>}{f.exchanges.slice(0, 5).map((x) => <p key={x.name} className="flex justify-between gap-3 py-0.5"><span className="truncate" title={`${x.name}, ${x.city}`}>{x.name}</span><span className="tabular-nums text-ink-2">{x.net_count}</span></p>)}{f.exchanges.length > 5 && <p className="text-[13px] text-ink-3">And {f.exchanges.length - 5} more.</p>}</div>}
          {f.problems.map((p) => <p key={p} className="mt-2 text-[13px] text-ink-2">{p}</p>)}
          <p className="mt-3 text-[13px] text-ink-3">Sources: World Bank, RIPE NCC, PeeringDB</p>
        </>
      )}
      {f && <MyApps what="this country" match={(l) => l.place?.number === id} />}
    </>
  );
}

function Details({ picked, networks, close }: { picked: Picked; networks: boolean; close: () => void }) {
  const [code, setCode] = useState<string | null>(null);
  let title: string, flag: string | null | undefined, body: ReactNode;
  if ("country" in picked) {
    title = picked.name; flag = code;
    body = <Country id={picked.country} ask={networks} code={setCode} />;
  } else if ("lookup" in picked) {
    const l = picked.lookup, p = l.place;
    title = l.ip ?? `AS${l.asn}`; flag = p?.code;
    body = (
      <>
        <dl>
          <Fact label="Network">{l.asn ? `AS${l.asn}` : "None"}</Fact><Fact label="Run by">{l.holder ?? "Not known"}</Fact><Fact label="On the internet">{l.announced ? "Yes" : "No"}</Fact>
          {l.ip && <><Fact label="Address block">{l.block ?? "Not known"}</Fact><Fact label="Place, estimated">{p?.country ? [p.city, p.country].filter(Boolean).join(", ") : "Unknown"}</Fact></>}
          {l.blocks != null && <Fact label="Address blocks">{number(l.blocks)}</Fact>}{l.given && <Fact label="Number">{l.given}</Fact>}
        </dl>
        {!!l.some?.length && <div className="mt-3"><h3 className="mb-1 text-[13px] text-ink-3">Some of its blocks</h3><p className="tabular-nums">{l.some.join(", ")}</p></div>}
        {p?.spread_out && <p className="mt-3 text-[13px] text-ink-2">This company answers from many places, so the real server may be somewhere else.</p>}
        <p className="mt-3 text-[13px] text-ink-3">Source: RIPE NCC{p && ". Place from DB-IP, on this PC"}</p>
        {l.asn != null && <MyApps what="this network" match={(x) => x.place?.asn === l.asn} />}
      </>
    );
  } else {
    const { layer, item: i } = picked, source = LAYERS.find((l) => l.id === layer)!;
    title = label(layer, i); flag = layer === "weather" ? String(i.id) : null;
    const course = i.track == null ? "Not known" : `${Math.round(i.track)}°`;
    body = (
      <>
        <dl>
          {layer === "aircraft" && <><Fact label="Flight">{i.name ?? "Not given"}</Fact>{i.military != null && <Fact label="Use">{i.military ? "Military" : "Civilian"}</Fact>}{i.sign && <Fact label="Painted on it">{i.sign}</Fact>}<Fact label="Registered in">{i.country}</Fact><Fact label="Height">{i.ground ? "On the ground" : i.height == null ? "Not known" : `${number(i.height)} m`}</Fact><Fact label="Speed">{kmh(i.speed)}</Fact><Fact label="Heading">{course}</Fact><Fact label="Climbing">{i.climb == null ? "Not known" : `${number(i.climb, 1)} m/s`}</Fact></>}
          {layer === "ships" && <><Fact label="Type">{shipType(i.type)}</Fact><Fact label="Going to">{i.to ?? "Not given"}</Fact><Fact label="Speed">{i.speed == null ? "Not known" : `${number(i.speed, 1)} knots`}</Fact><Fact label="Course">{course}</Fact><Fact label="Ship number (MMSI)">{i.id}</Fact></>}
          {layer === "quakes" && <><Fact label="Magnitude">{number(i.size ?? 0, 1)}</Fact><Fact label="Depth">{number(i.depth ?? 0)} km</Fact>{i.tsunami && <Fact label="Tsunami">See the official warnings</Fact>}</>}
          {layer === "events" && <><Fact label="Kind">{i.kind_name}</Fact>{i.size != null && <Fact label="Size">{number(i.size)} {i.unit}</Fact>}<Fact label="Reported by">{i.source}</Fact></>}
          {layer === "weather" && <><Fact label="Country">{i.country}</Fact><Fact label="Sky">{sky(i.sky)}</Fact><Fact label="Temperature">{number(i.temp!, 1)} °C</Fact><Fact label="Wind">{number(i.wind ?? 0)} km/h</Fact><Fact label="Now">{i.day ? "Day" : "Night"}</Fact></>}
          <Fact label={layer === "quakes" ? "Happened" : "Reported"}>{i.t ? when(i.t) : "Not known"}</Fact><Fact label="Position">{Math.abs(i.lat).toFixed(2)}° {i.lat < 0 ? "S" : "N"}, {Math.abs(i.lon).toFixed(2)}° {i.lon < 0 ? "W" : "E"}</Fact>
        </dl>
        <p className="mt-3 text-[13px] text-ink-3">Source: {source.source}{layer === "aircraft" && i.plane && ". Name from the Mictronics aircraft database"}</p>
      </>
    );
  }
  return (
    <motion.aside aria-label={title} className="details selectable absolute inset-y-3 right-3 w-[310px] overflow-y-auto rounded-2xl p-4" initial={{ opacity: 0, x: 40 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0, x: 40 }} transition={{ type: "spring", stiffness: 380, damping: 32 }}>
      <header className="mb-2 flex items-center gap-2.5">{flag && <Flag code={flag} />}<h2 className="min-w-0 flex-1 break-words text-[15px] font-semibold">{title}</h2><button className="press rounded-lg p-1.5 text-ink-2 hover:text-ink" aria-label="Close" onClick={close}><X size={17} /></button></header>
      {body}
    </motion.aside>
  );
}

function Finder({ loaded, pick }: { loaded: Loaded; pick: (p: Picked) => void }) {
  const [text, setText] = useState("");
  const [state, setState] = useState<{ busy: boolean; error: string | null }>({ busy: false, error: null });
  const find = async () => {
    const wanted = text.trim().toLowerCase().replace(/\s+/g, "");
    if (!wanted) return;
    for (const layer of ["aircraft", "ships"] as const) {
      const names = (loaded[layer] ?? []).filter((i) => i.name), plain = (i: Item) => i.name!.toLowerCase().replace(/\s+/g, "");
      const item = names.find((i) => plain(i) === wanted) ?? (wanted.length > 2 ? names.find((i) => plain(i).startsWith(wanted)) : undefined);
      if (item) { setState({ busy: false, error: null }); return pick({ layer, item }); }
    }
    // Only something that reads as an address or network number leaves this PC.
    if (!/^(as)?\d+$|^[\da-f:.]*[:.][\da-f:.]*$/.test(wanted)) return setState({ busy: false, error: "No flight or ship by that name in the layers that are on. You can also type an IP address or a network number such as AS15169." });
    setState({ busy: true, error: null });
    try { pick({ lookup: await api.lookUp(text) }); setState({ busy: false, error: null }); } catch (e) { setState({ busy: false, error: String(e) }); }
  };
  return (
    <form className="mb-4 min-w-80 flex-1" onSubmit={(e) => { e.preventDefault(); void find(); }}>
      <div className="flex gap-2"><input className="field selectable" style={{ maxWidth: 420 }} type="search" spellCheck={false} placeholder="Find a flight, ship, IP address or network" aria-label="Find a flight, ship, IP address or network" value={text} onChange={(e) => setText(e.target.value)} />
        <button className="button press flex items-center gap-2" disabled={state.busy}><Search size={15} aria-hidden />{state.busy ? "Asking RIPE NCC…" : "Find"}</button></div>
      {state.error && <p role="alert" className="mt-2 max-w-[80ch]">{state.error}</p>}
    </form>
  );
}

function Top({ title, items, layer, pick, side, text }: { title: string; items: Item[]; layer: LayerId; pick: (p: Picked) => void; side: (i: Item) => string; text: (i: Item) => string }) {
  const [all, setAll] = useState(false);
  return (
    <Pane title={title} side={<span className="text-[13px] text-ink-3">{items.length}</span>}>
      {!items.length && <p className="text-ink-2">Nothing reported.</p>}
      <ul>{items.slice(0, all ? 200 : 6).map((i) => (
        <li key={i.id} className="border-t border-edge first:border-0"><button className="press flex w-full items-baseline gap-3 rounded-lg px-2 py-2 text-left hover:bg-[var(--well)]" onClick={() => pick({ layer, item: i })}>
          <span className="w-14 shrink-0 font-semibold tabular-nums">{side(i)}</span><span className="min-w-0 flex-1 truncate" title={label(layer, i)}>{label(layer, i)}</span><span className="whitespace-nowrap text-[13px] tabular-nums text-ink-2">{text(i)}</span>
        </button></li>
      ))}</ul>
      {items.length > 6 && <button className="button press mt-3" onClick={() => setAll(!all)}>{all ? "Show the first 6" : `Show all ${items.length}`}</button>}
    </Pane>
  );
}

/** Where it is night, as a shape on the map. Worked out here from the time, to well within a degree. */
function nightShape(now: number) {
  const rad = Math.PI / 180, d = now / 86_400_000 - 10_957.5;
  const g = (357.529 + 0.98560028 * d) * rad, q = 280.459 + 0.98564736 * d, l = (q + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g)) * rad, e = 23.439 * rad;
  const tilt = Math.asin(Math.sin(e) * Math.sin(l)), across = Math.atan2(Math.cos(e) * Math.sin(l), Math.cos(l)) / rad;
  // The place where the sun stands right overhead.
  const sun = across - (280.46062 + 360.98564737 * d);
  const edge = Array.from({ length: 181 }, (_, i) => { const lon = i * 2 - 180; return at(lon, Math.atan(-Math.cos((lon - sun) * rad) / Math.tan(tilt)) / rad).map((v) => v.toFixed(1)).join(","); });
  // The pole that points away from the sun is in the dark part.
  return `M${edge.join("L")}L${W},${tilt > 0 ? H : 0}L0,${tilt > 0 ? H : 0}Z`;
}
function Night() {
  const [now, setNow] = useState(Date.now);
  useEffect(() => { const id = setInterval(() => setNow(Date.now()), 60_000); return () => clearInterval(id); }, []);
  return <path className="night" d={nightShape(now)} />;
}

const SETS: { name: string; ids: Id[] }[] = [{ name: "Sky and sea", ids: ["aircraft", "ships"] }, { name: "Weather", ids: ["weather", "rain"] }, { name: "Restless Earth", ids: ["quakes", "events"] }];
let keptNight = true;
export function OpenWorldPage(_: PageProps) {
  const [night, setNight] = useState(keptNight);
  const [on, setOn] = useState(kept);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [failed, setFailed] = useState<Partial<Record<Id, string | null>>>({});
  const map = useRef<HTMLDivElement>(null);
  const layers = {
    aircraft: useLayer("aircraft", on.has("aircraft"), 300_000), ships: useLayer("ships", on.has("ships"), 60_000), quakes: useLayer("quakes", on.has("quakes"), 300_000),
    events: useLayer("events", on.has("events"), 1_800_000), weather: useLayer("weather", on.has("weather"), 1_800_000),
  };
  const rain = usePolled<Layer<string[]> | null>(() => (on.has("rain") ? api.layer<string[]>("rain") : Promise.resolve(null)), `${on.has("rain")}`, 300_000);
  const [show, setShow] = useState(keptPlanes);
  const all = on.has("aircraft") ? layers.aircraft.data?.items : undefined, unknown = !!all?.length && all.every((i) => i.military == null);
  const shown = useMemo(() => (show && !unknown ? all?.filter((i) => !!i.military === (show === 2)) : all), [all, show, unknown]);
  const parts = (["aircraft", "ships", "quakes", "events", "weather"] as const).map((id) => (on.has(id) ? layers[id].data?.items : undefined));
  const loaded = useMemo<Loaded>(() => ({
    aircraft: shown, ships: parts[1], quakes: parts[2]?.toSorted((a, b) => (b.size ?? 0) - (a.size ?? 0)), events: parts[3]?.toSorted((a, b) => (b.t ?? 0) - (a.t ?? 0)),
    weather: parts[4]?.toSorted((a, b) => (AREA.get(b.number ?? "") ?? 0) - (AREA.get(a.number ?? "") ?? 0)),
  }), [shown, ...parts]);
  const day = yesterday();

  const toggle = (id: Id) => {
    const next = new Set(on);
    if (!next.delete(id)) next.add(id);
    // Two pictures of the ground would hide each other.
    if (next.has(id) && id === "satellite") next.delete("lights");
    if (next.has(id) && id === "lights") next.delete("satellite");
    kept = next;
    setOn(next);
    // Not in the list means the picture is still on its way.
    setFailed(({ [id]: _, ...rest }) => rest);
    setPicked((p) => (p && "layer" in p && p.layer === id && !next.has(id) ? null : p));
  };
  /** Turns exactly these on. Each source is still asked only while its layer is on. */
  const only = (ids: Id[]) => {
    kept = new Set(ids);
    setOn(kept);
    setFailed((f) => Object.fromEntries(Object.entries(f).filter(([id]) => on.has(id as Id) && ids.includes(id as Id))));
    setPicked((p) => (p && "layer" in p && !ids.includes(p.layer) ? null : p));
  };
  const fail = useRef((id: Id, text: string | null) => setFailed((f) => (f[id] === text ? f : { ...f, [id]: text }))).current;
  const fromList = (p: Picked) => { setPicked(p); map.current?.scrollIntoView({ block: "center", behavior: "smooth" }); };

  /** One line under each layer's name: what it shows and from when, or what went wrong. */
  const status = (id: Id): { text: string; bad?: boolean; busy?: boolean } => {
    const l = LAYERS.find((x) => x.id === id)!;
    if (!on.has(id)) return { text: l.source };
    if (failed[id]) return { text: failed[id]!, bad: true };
    if ((id === "satellite" || id === "lights") && !(id in failed)) return { text: "Loading…", busy: true };
    if (id === "satellite") return { text: `Taken ${new Date(day).toLocaleDateString(locale(), { day: "numeric", month: "long" })}` };
    if (id === "lights" || id === "networks") return { text: id === "lights" ? "Taken in 2016" : "Click a country" };
    const s = id === "rain" ? rain : layers[id];
    const problem = s.error ?? s.data?.problem;
    if (problem) return { text: s.data?.at ? `Old, from ${clock(s.data.at)}. ${problem}` : problem, bad: true };
    if (!s.data) return { text: "Loading…", busy: true };
    return { text: id === "rain" ? `Measured ${clock(s.data.at)}` : `${number(id === "aircraft" ? shown?.length ?? 0 : s.data.items.length)} shown, from ${clock(s.data.at)}` };
  };

  const capitals = loaded.weather?.toSorted((a, b) => b.temp! - a.temp!);
  const key = !picked ? "" : "item" in picked ? `${picked.layer} ${picked.item.id}` : "lookup" in picked ? `find ${picked.lookup.ip ?? picked.lookup.asn}` : `land ${picked.name}`;
  // A refreshed layer brings newer facts for what is open.
  const current = picked && "item" in picked ? { ...picked, item: loaded[picked.layer]?.find((i) => i.id === picked.item.id) ?? picked.item } : picked;
  return (
    <>
      <Pane>
        <div className="mb-4 grid gap-2 sm:grid-cols-2 lg:grid-cols-3" role="group" aria-label="Map layers">
          {LAYERS.map(({ id, name, icon: Icon, tone }) => {
            const s = status(id);
            return (
              <button key={id} role="switch" aria-checked={on.has(id)} aria-label={name} title={s.text} className="layer press" style={{ "--tone": `var(${tone})` } as CSSProperties} onClick={() => toggle(id)}>
                <span className="tile shrink-0" style={{ width: 34, height: 34 }}>{s.busy ? <LoaderCircle size={18} className="animate-spin" aria-hidden /> : s.bad ? <TriangleAlert size={18} aria-hidden /> : <Icon size={18} aria-hidden />}</span>
                <span className="min-w-0 flex-1"><span className="block truncate font-medium">{name}</span><span className="block truncate text-[12px] tabular-nums text-ink-2">{s.text}</span></span>
                <span className="switch shrink-0" data-on={on.has(id)} aria-hidden><i /></span>
              </button>
            );
          })}
        </div>
        {all && (
          <div className="mb-4 flex flex-wrap items-center gap-3">
            {unknown ? <p role="status" className="text-[13px] text-ink-2">The list with the names of planes couldn't be loaded, so the military ones can't be told apart now.</p>
              : <Segments label="Which planes" options={PLANES.map((label, ms) => ({ label, ms }))} value={show} onChange={(v) => { keptPlanes = v; setShow(v); setPicked((p) => (p && "layer" in p && p.layer === "aircraft" ? null : p)); }} />}
            {show === 2 && !unknown && <p className="text-[13px] text-ink-2">Only those that send their position. Many military planes don't.</p>}
          </div>
        )}
        <div className="flex flex-wrap items-start justify-between gap-x-6">
          <Finder loaded={loaded} pick={setPicked} />
          <div className="mb-4 flex flex-wrap items-center gap-2">
            {SETS.map((s) => <button key={s.name} className="button press" aria-pressed={s.ids.length === on.size && s.ids.every((i) => on.has(i))} onClick={() => only(s.ids)}>{s.name}</button>)}
            <button className="button press" disabled={!on.size} onClick={() => only([])}>All off</button>
            <button className="button press flex items-center gap-2" aria-pressed={night} onClick={() => { keptNight = !night; setNight(!night); }}><SunMoon size={15} aria-hidden />Night shade</button>
          </div>
        </div>
        <div ref={map}>
          <WorldCanvas night={night} on={on} loaded={loaded} rain={rain.data?.items[0] ?? null} day={day} picked={current} pick={setPicked} fail={fail}>
            <AnimatePresence>{current && <Details key={key} picked={current} networks={on.has("networks")} close={() => setPicked(null)} />}</AnimatePresence>
          </WorldCanvas>
        </div>
        <Legend on={on} loaded={loaded} />
        <p className="mt-3 max-w-[100ch] text-[13px] text-ink-2">{on.size ? "Layers that are on ask their source for new data while this page is open. The source sees your IP address and which part of the map you look at, never your connections." : "Every layer is off, so nothing is being contacted. Turn one on to load it."}{on.has("satellite") && " Near the pole where it is winter the sun doesn't rise, so that part comes from Blue Marble, an older NASA picture without clouds."}</p>
      </Pane>
      {show === 2 && !unknown && loaded.aircraft && <Top title="Military planes now" items={loaded.aircraft} layer="aircraft" pick={fromList} side={(i) => (i.ground ? "0 km" : i.height == null ? "–" : `${number(i.height / 1000, 1)} km`)} text={(i) => i.country ?? ""} />}
      {(loaded.quakes || loaded.events || capitals) && (
        <div className="grid items-start gap-5 lg:grid-cols-2">
          {loaded.quakes && <Top title="Strongest earthquakes, last 24 hours" items={loaded.quakes} layer="quakes" pick={fromList} side={(i) => number(i.size ?? 0, 1)} text={(i) => clock(i.t!)} />}
          {loaded.events && <Top title="Storms, fires and ice" items={loaded.events} layer="events" pick={fromList} side={(i) => ({ severeStorms: "Storm", wildfires: "Fire", seaLakeIce: "Ice", volcanoes: "Volcano" })[i.kind ?? ""] ?? "Event"} text={(i) => when(i.t!)} />}
          {capitals && <Top title="Warmest capitals now" items={capitals} layer="weather" pick={fromList} side={(i) => `${Math.round(i.temp!)}°`} text={(i) => i.country ?? ""} />}
        </div>
      )}
      <Pane>
        <details className="more"><summary>Where the data comes from</summary>
        <table className="selectable mt-3 w-full"><tbody>{LAYERS.map((l) => <tr key={l.id} className="border-t border-edge first:border-0"><td className="py-1.5 pr-3 font-medium">{l.name}</td><td className="pr-3">{l.source}</td><td className="text-right text-ink-2">{l.every}</td></tr>)}</tbody></table>
        <p className="mt-4 max-w-[100ch] text-[13px] text-ink-3">Aircraft and ships send out these positions themselves, and volunteers and authorities receive them. Some are missing, and military ones often are. Free for personal use. Weather data by Open-Meteo.com, ship data by Fintraffic / digitraffic.fi (CC BY 4.0), names of planes and which are military from the Mictronics aircraft database (ODC-By 1.0), imagery by NASA EOSDIS GIBS. The night shade is worked out on this PC.</p>
        </details>
      </Pane>
    </>
  );
}
