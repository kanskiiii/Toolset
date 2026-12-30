import * as FLAGS from "country-flag-icons/string/3x2";
import { geoArea, geoCentroid, geoNaturalEarth1, geoPath } from "d3-geo";
import { Crosshair, Globe, House, Maximize, Minus, Plus, TriangleAlert, X } from "lucide-react";
import { AnimatePresence, animate, motion } from "motion/react";
import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { feature } from "topojson-client";
import type { GeometryCollection, Topology } from "topojson-specification";
import { listen } from "@tauri-apps/api/event";
import atlas from "world-atlas/countries-50m.json";
import { api, bytes, daysAgo, today, usePolled, when, type Link, type LinkKind, type Place } from "./api";
import type { PageProps } from "./pages";
import { AppMark, Fact, Meter, Pane, Rolling, Segments, useIdle } from "./ui";
import { locale } from "./lang";

const W = 1000, H = 480;
export const topology = atlas as unknown as Topology<{ countries: GeometryCollection<{ name: string }> }>;
// Antarctica would take a fifth of the map and no server is there.
const LANDS = feature(topology, topology.objects.countries).features.filter((f) => f.id !== "010");
const projection = geoNaturalEarth1().fitExtent([[6, 6], [W - 6, H - 6]], { type: "FeatureCollection", features: LANDS });
const outline = geoPath(projection).digits(2);
/** A few islands share their country's number, so the largest shape stands for the country. */
const landOf = (id: string) => LANDS.filter((f) => String(f.id) === id).toSorted((a, b) => geoArea(b) - geoArea(a))[0];
const SHAPES = LANDS.map((f) => ({ id: f.id == null ? null : String(f.id), name: f.properties.name, d: outline(f) ?? "" }));

const regions = new Intl.DisplayNames("en", { type: "region" });
const countryName = (p: Place | null) => (p?.code ? (regions.of(p.code) ?? p.country) : null) ?? "Unknown place";
const cityName = (p: Place | null) => (p?.code ? [p.city, p.city !== p.region && p.region].filter(Boolean).join(", ") || countryName(p) : "Unknown place");
const size = (l: Link) => l.bytes.down + l.bytes.up;
export const total = (list: Link[]) => list.reduce((n, l) => ({ down: n.down + l.bytes.down, up: n.up + l.bytes.up, count: n.count + l.count }), { down: 0, up: 0, count: 0 });
const plural = (n: number, one: string, more: string) => (n === 1 ? one : more);
const isOpen = (l: Link) => !l.states.length || l.states.some((s) => s === "Established" || s === "Active");

type Look = LinkKind | "listed";
const LOOKS: Record<Look, { name: string; color: string; about: string }> = {
  out: { name: "Outgoing", color: "--cpu", about: "Outgoing, TCP" },
  in: { name: "Incoming", color: "--ram", about: "Incoming, TCP" },
  udp: { name: "UDP", color: "--gpu", about: "UDP, both ways" },
  listed: { name: "On the threat list", color: "--bad", about: "On the threat list" },
};
const KINDS = [{ label: "All", ms: 0 }, { label: "Outgoing", ms: 1 }, { label: "Incoming", ms: 2 }, { label: "UDP", ms: 3 }];
const KIND: (LinkKind | null)[] = [null, "out", "in", "udp"];
const PERIODS = [{ label: "Live", ms: 0 }, { label: "Today", ms: 1 }, { label: "7 days", ms: 7 }, { label: "30 days", ms: 30 }];

export function Flag({ code }: { code: string | null | undefined }) {
  const svg = code && (FLAGS as Record<string, string>)[code];
  return svg
    ? <img src={`data:image/svg+xml,${encodeURIComponent(svg)}`} alt="" className="h-3.5 w-[21px] shrink-0 rounded-[3px]" style={{ boxShadow: "0 0 0 1px var(--edge)" }} />
    : <Globe size={16} className="w-[21px] shrink-0 text-ink-3" aria-hidden />;
}

interface Spot { key: string; x: number; y: number; links: Link[]; look: Look; open: boolean; weight: number }
export type P = [number, number];

/** Servers in the same place share one dot, coloured by what they do most. */
function spotsOf(links: Link[]): Spot[] {
  const groups = Map.groupBy(links.filter((l) => l.place?.lat != null && l.place.lon != null), (l) => `${l.place!.lat} ${l.place!.lon}`);
  const spots = [...groups].flatMap(([key, list]): Spot[] => {
    const at = projection([list[0].place!.lon!, list[0].place!.lat!]);
    if (!at) return [];
    const by = (k: LinkKind) => list.filter((l) => l.kind === k).reduce((n, l) => n + size(l) + l.count, 0);
    const look = list.some((l) => l.listed) ? "listed" as const : (["out", "in", "udp"] as const).toSorted((a, b) => by(b) - by(a))[0];
    return [{ key, x: at[0], y: at[1], links: list, look, open: list.some(isOpen), weight: list.reduce((n, l) => n + size(l), 0) }];
  });
  return spots.sort((a, b) => b.weight - a.weight);
}

/** The line rises more the further it goes. */
function bend(a: P, b: P): P {
  const far = Math.hypot(b[0] - a[0], b[1] - a[1]);
  return [(a[0] + b[0]) / 2, Math.max(-60, Math.min(a[1], b[1]) - far * 0.22 + Math.abs(a[1] - b[1]) * 0.3)];
}
const along = (a: P, c: P, b: P, t: number): P => {
  const u = 1 - t;
  return [u * u * a[0] + 2 * u * t * c[0] + t * t * b[0], u * u * a[1] + 2 * u * t * c[1] + t * t * b[1]];
};

const Lands = memo(function Lands({ share, picked, pick }: { share: Map<string, number>; picked: string | null; pick: (id: string, name: string) => void }) {
  return SHAPES.map((s, i) => {
    const part = s.id ? share.get(s.id) : undefined;
    return (
      <path key={i} d={s.d} className={`land ${part == null ? "" : "used"} ${picked && picked === s.id ? "picked" : ""}`}
        style={part == null ? undefined : { "--part": `${Math.round(18 + 34 * part)}%` } as CSSProperties} onClick={part == null ? undefined : () => pick(s.id!, s.name)} />
    );
  });
});

/** Zooming and dragging for a map drawn `w` by `h`. `moved` runs after every change of the view. */
export function usePan(w: number, h: number, most: number, moved: () => void) {
  const box = useRef<HTMLDivElement>(null), svg = useRef<SVGSVGElement>(null), layer = useRef<SVGGElement>(null);
  const view = useRef({ k: 1, x: 0, y: 0 });
  const running = useRef<{ stop: () => void } | null>(null);
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const after = useRef(moved);
  after.current = moved;

  const show = (k: number, x: number, y: number) => {
    k = Math.min(most, Math.max(1, k));
    // The map never leaves an empty edge.
    view.current = { k, x: Math.min(0, Math.max(w - w * k, x)), y: Math.min(0, Math.max(h - h * k, y)) };
    layer.current?.setAttribute("transform", `translate(${view.current.x} ${view.current.y}) scale(${k})`);
    svg.current?.style.setProperty("--k", String(k));
    after.current();
  };
  const glide = (k: number, x: number, y: number) => {
    const from = { ...view.current };
    running.current?.stop();
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return show(k, x, y);
    running.current = animate(0, 1, { duration: 0.6, ease: [0.3, 0, 0.1, 1], onUpdate: (t) => show(from.k + (k - from.k) * t, from.x + (x - from.x) * t, from.y + (y - from.y) * t) });
  };
  const zoomAt = (factor: number, px: number, py: number, smooth: boolean) => {
    const { k, x, y } = view.current, next = Math.min(most, Math.max(1, k * factor)), f = next / k;
    (smooth ? glide : show)(next, px - (px - x) * f, py - (py - y) * f);
  };
  const point = (e: { clientX: number; clientY: number }): P => {
    const r = svg.current!.getBoundingClientRect();
    return [((e.clientX - r.x) / r.width) * w, ((e.clientY - r.y) / r.height) * h];
  };
  useEffect(() => {
    const el = box.current!;
    const wheel = (e: WheelEvent) => {
      // Fully zoomed out, scrolling moves the page again.
      if (e.deltaY > 0 && view.current.k <= 1) return;
      e.preventDefault();
      running.current?.stop();
      zoomAt(Math.exp(-e.deltaY * 0.0016), ...point(e), false);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => { el.removeEventListener("wheel", wheel); running.current?.stop(); };
  }, []);

  const hold = {
    onPointerDown: (e: React.PointerEvent) => { if (e.button === 0) drag.current = { x: e.clientX, y: e.clientY, moved: false }; },
    onPointerMove: (e: React.PointerEvent) => {
      const d = drag.current;
      if (!d || !(e.buttons & 1)) return;
      if (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) return;
      if (!d.moved) { d.moved = true; running.current?.stop(); e.currentTarget.setPointerCapture(e.pointerId); }
      const s = w / svg.current!.clientWidth, v = view.current;
      show(v.k, v.x + (e.clientX - d.x) * s, v.y + (e.clientY - d.y) * s);
      d.x = e.clientX; d.y = e.clientY;
    },
  };
  /** The end of a drag is not a click on what lies under it. */
  const dragged = (e: React.MouseEvent) => {
    if (!drag.current?.moved) return false;
    e.stopPropagation();
    drag.current = null;
    return true;
  };
  return { w, h, box, svg, layer, view, glide, zoomAt, point, hold, dragged };
}

export function ZoomButtons({ pan }: { pan: ReturnType<typeof usePan> }) {
  return (
    <div className="absolute bottom-3 left-3 flex flex-col gap-1.5">
      <button className="map-button press" aria-label="Zoom in" title="Zoom in" onClick={() => pan.zoomAt(1.8, pan.w / 2, pan.h / 2, true)}><Plus size={17} /></button>
      <button className="map-button press" aria-label="Zoom out" title="Zoom out" onClick={() => pan.zoomAt(1 / 1.8, pan.w / 2, pan.h / 2, true)}><Minus size={17} /></button>
      <button className="map-button press" aria-label="Show the whole world" title="Show the whole world" onClick={() => pan.glide(1, 0, 0)}><Maximize size={16} /></button>
    </div>
  );
}

function WorldMap({ spots, home, share, country, spot, pickCountry, pickSpot, placing, place, children }: {
  spots: Spot[]; home: P | null; share: Map<string, number>; country: string | null; spot: string | null;
  pickCountry: (id: string, name: string) => void; pickSpot: (key: string) => void; placing: boolean; place: (lat: number, lon: number) => void; children: ReactNode;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [hover, setHover] = useState<{ spot: Spot; x: number; y: number } | null>(null);
  const idle = useIdle();
  const pan = usePan(W, H, 14, () => setHover(null)), { view, glide } = pan;

  // Picking a country from the list brings it into view.
  useEffect(() => {
    const land = country && landOf(country);
    if (!land) return;
    const [[x0, y0], [x1, y1]] = outline.bounds(land);
    const k = Math.min(6, Math.max(1.6, 0.42 / Math.max((x1 - x0) / W, (y1 - y0) / H)));
    glide(k, W * 0.36 - ((x0 + x1) / 2) * k, H / 2 - ((y0 + y1) / 2) * k);
  }, [country]);

  // Lights that run along the busiest lines, drawn on one canvas so many of them cost little.
  useEffect(() => {
    const c = canvas.current, g = c?.getContext("2d");
    if (!c || !g || !home || idle || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const css = getComputedStyle(c);
    const runs = spots.filter((s) => s.open).slice(0, 28).map((s, i) => {
      const end: P = [s.x, s.y], mid = bend(home, end);
      return { color: css.getPropertyValue(LOOKS[s.look].color), a: home, mid, end, look: s.look, offset: (i * 0.37) % 1, time: 1500 + Math.hypot(end[0] - home[0], end[1] - home[1]) * 4 };
    });
    let frame = 0, last = 0;
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      // Half the screen's rate looks the same here and halves the work.
      if (now - last < 32) return;
      last = now;
      const scale = c.clientWidth / W, dpr = devicePixelRatio;
      if (c.width !== Math.round(c.clientWidth * dpr)) { c.width = Math.round(c.clientWidth * dpr); c.height = Math.round(c.clientHeight * dpr); }
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, c.clientWidth, c.clientHeight);
      const { k, x, y } = view.current;
      g.lineCap = "round";
      for (const r of runs) {
        const turn = now / r.time + r.offset, t = turn % 1;
        const back = r.look === "in" || (r.look === "udp" && Math.floor(turn) % 2 === 1);
        g.strokeStyle = g.fillStyle = r.color;
        let before: P | null = null;
        for (let i = 0; i <= 9; i++) {
          const at = t * 1.22 - (9 - i) * 0.022;
          if (at < 0 || at > 1) { before = null; continue; }
          const [px, py] = along(r.a, r.mid, r.end, back ? 1 - at : at);
          const p: P = [(px * k + x) * scale, (py * k + y) * scale];
          if (before) { g.globalAlpha = i / 9; g.lineWidth = 1 + (i / 9) * 2; g.beginPath(); g.moveTo(...before); g.lineTo(...p); g.stroke(); }
          if (i === 9) { g.globalAlpha = 1; g.beginPath(); g.arc(p[0], p[1], 2.6, 0, 7); g.fill(); }
          before = p;
        }
      }
    };
    frame = requestAnimationFrame(draw);
    return () => { cancelAnimationFrame(frame); g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, c.width, c.height); };
  }, [spots, home, idle]);

  const biggest = Math.max(1, ...spots.map((s) => s.weight));
  const radius = (s: Spot) => 3.6 + 5.4 * Math.sqrt(s.weight / biggest);
  return (
    <div ref={pan.box} className={`map relative overflow-hidden rounded-2xl ${placing ? "placing" : ""}`}>
      <svg ref={pan.svg} viewBox={`0 0 ${W} ${H}`} className="block w-full" role="img" aria-label={`World map with ${spots.length} places this PC exchanges data with. The lists below hold the same information.`}
        {...pan.hold}
        onClickCapture={(e) => {
          if (pan.dragged(e) || !placing) return;
          e.stopPropagation();
          const [px, py] = pan.point(e), { k, x, y } = view.current;
          const at = projection.invert?.([(px - x) / k, (py - y) / k]);
          if (at) place(at[1], at[0]);
        }}>
        <g ref={pan.layer}>
          <Lands share={share} picked={country} pick={pickCountry} />
          {home && spots.map((s) => {
            const mid = bend(home, [s.x, s.y]);
            return <path key={s.key} d={`M${home[0]} ${home[1]}Q${mid[0]} ${mid[1]} ${s.x} ${s.y}`} className={`arc-line ${s.open ? "" : "waiting"} ${spot === s.key ? "picked" : ""}`} style={{ "--tone": `var(${LOOKS[s.look].color})`, "--w": 0.9 + 1.5 * Math.sqrt(s.weight / biggest) } as CSSProperties} />;
          })}
          {/* The largest are drawn first, so small ones stay reachable on top. */}
          {spots.map((s) => (
            <circle key={s.key} cx={s.x} cy={s.y} className={`spot ${spot === s.key ? "picked" : ""}`} style={{ "--tone": `var(${LOOKS[s.look].color})`, "--r": radius(s) } as CSSProperties}
              onClick={() => pickSpot(s.key)} onPointerLeave={() => setHover(null)}
              onPointerEnter={() => { const v = view.current; setHover({ spot: s, x: ((s.x * v.k + v.x) / W) * 100, y: ((s.y * v.k + v.y) / H) * 100 }); }} />
          ))}
          {home && <><circle cx={home[0]} cy={home[1]} className="home-ring" /><circle cx={home[0]} cy={home[1]} className="home" /></>}
        </g>
      </svg>
      <canvas ref={canvas} className="pointer-events-none absolute inset-0 size-full" aria-hidden />
      {hover && (
        <div className="tip pointer-events-none absolute z-10" style={{ left: `${hover.x}%`, top: `${hover.y}%`, transform: `translate(${hover.x > 70 ? "calc(-100% - 14px)" : "14px"}, ${hover.y > 70 ? "-100%" : "0"})` }}>
          <p className="flex items-center gap-2 font-medium"><Flag code={hover.spot.links[0].place?.code} />{cityName(hover.spot.links[0].place)}</p>
          <p className="text-ink-2">{[...new Set(hover.spot.links.map((l) => l.name))].slice(0, 3).join(", ")}</p>
          <p className="tabular-nums text-ink-2">{total(hover.spot.links).count} {plural(total(hover.spot.links).count, "connection", "connections")}{hover.spot.weight > 0 && `, ${bytes(hover.spot.weight)}`}</p>
        </div>
      )}
      <ZoomButtons pan={pan} />
      {children}
    </div>
  );
}

const Kind = ({ look }: { look: Look }) => <span className="flex items-center gap-2 whitespace-nowrap"><span className="size-2.5 rounded-full" style={{ background: `var(${LOOKS[look].color})` }} aria-hidden />{LOOKS[look].name}</span>;

function Details({ title, code, links, live, measured, close }: { title: string; code: string | null | undefined; links: Link[]; live: boolean; measured: boolean; close: () => void }) {
  const sum = total(links);
  const group = (key: (l: Link) => string) => [...Map.groupBy(links, key)].map(([name, list]) => ({ name, ...total(list) })).sort((a, b) => b.down + b.up - a.down - a.up || b.count - a.count).slice(0, 5);
  const list = (label: string, rows: ReturnType<typeof group>) => (
    <div className="mt-3"><h3 className="mb-1 text-[13px] text-ink-3">{label}</h3>{rows.map((r) => <p key={r.name} className="flex justify-between gap-3 py-0.5"><span className="truncate" title={r.name}>{r.name}</span><span className="whitespace-nowrap tabular-nums text-ink-2">{r.down + r.up ? bytes(r.down + r.up) : `${r.count}×`}</span></p>)}</div>
  );
  return (
    <motion.aside aria-label={title} className="details selectable absolute inset-y-3 right-3 w-[310px] overflow-y-auto rounded-2xl p-4" initial={{ opacity: 0, x: 40 }} animate={{ opacity: 1, x: 0 }} exit={{ opacity: 0, x: 40 }} transition={{ type: "spring", stiffness: 380, damping: 32 }}>
      <header className="mb-2 flex items-center gap-2.5"><Flag code={code} /><h2 className="min-w-0 flex-1 text-[15px] font-semibold">{title}</h2><button className="press rounded-lg p-1.5 text-ink-2 hover:text-ink" aria-label="Close" onClick={close}><X size={17} /></button></header>
      {links.some((l) => l.listed) && <p className="mb-2 flex gap-2 font-medium" style={{ color: "var(--bad)" }}><TriangleAlert size={17} className="mt-0.5 shrink-0" aria-hidden />An address here is on the threat list. See Security.</p>}
      {!links.length ? <p className="text-ink-2">Nothing here with these filters now.</p> : (
        <>
          <dl>
            <Fact label="Connections">{sum.count}</Fact>{measured && <><Fact label="Downloaded">{bytes(sum.down)}</Fact><Fact label="Uploaded">{bytes(sum.up)}</Fact></>}
            <Fact label={live ? "Oldest opened" : "First seen"}>{when(Math.min(...links.map((l) => l.first)))}</Fact><Fact label="Last seen">{live ? "Now" : when(Math.max(...links.map((l) => l.last)))}</Fact>
          </dl>
          {list("Apps", group((l) => l.name))}
          {list("Network companies", group((l) => (l.place?.org ? `${l.place.org} (AS${l.place.asn})` : "Unknown")))}
          <div className="mt-3"><h3 className="mb-1 text-[13px] text-ink-3">Addresses</h3>
            {links.toSorted((a, b) => size(b) - size(a)).slice(0, 8).map((l) => (
              <div key={`${l.name} ${l.path} ${l.ip} ${l.kind}`} className="border-t border-edge py-1.5 first:border-0">
                {l.host && <p className="truncate font-medium" title={l.host}>{l.host}</p>}<p className="break-all tabular-nums text-ink-2">{l.ip}</p>
                <p className="flex flex-wrap gap-x-3 text-[13px] text-ink-2"><Kind look={l.listed ? "listed" : l.kind} />{l.ports.length > 0 && <span>port {l.ports.slice(0, 4).join(", ")}</span>}{l.states.length > 0 && <span>{l.states.join(", ")}</span>}</p>
              </div>
            ))}
            {links.length > 8 && <p className="text-[13px] text-ink-3">And {links.length - 8} more in the list below.</p>}
          </div>
          {links.some((l) => l.place?.spread_out) && <p className="mt-3 text-[13px] text-ink-2">Some of these companies answer from many places in the world, so the real server may be somewhere else.</p>}
        </>
      )}
    </motion.aside>
  );
}

function LocationData({ made, old, done }: { made: number | null; old: boolean; done: () => void }) {
  const [state, setState] = useState<{ busy: boolean; pct: number; text: string | null }>({ busy: false, pct: 0, text: null });
  useEffect(() => {
    const off = listen<{ done: number; size: number }>("download", (e) => setState((s) => ({ ...s, pct: e.payload.size ? (e.payload.done / e.payload.size) * 100 : 0 })));
    return () => void off.then((f) => f());
  }, []);
  const get = () => {
    setState({ busy: true, pct: 0, text: null });
    api.download("places").then(() => { setState({ busy: false, pct: 0, text: null }); done(); }, (e) => setState({ busy: false, pct: 0, text: `Not downloaded: ${e}` }));
  };
  if (made && !old && !state.busy && !state.text) return null;
  return (
    <Pane title={made ? "Newer location data is out" : "The map needs location data"}>
      <p className="mb-4 max-w-[72ch] text-ink-2">This is a free file from DB-IP that says roughly where internet addresses are, about 65 MB. Addresses are looked up in it on this PC and never sent anywhere.</p>
      <div className="flex items-center gap-4"><button className="button main press" disabled={state.busy} onClick={get}>{state.busy ? "Downloading…" : made ? "Update location data" : "Download location data"}</button>{state.busy && <div className="w-64"><Meter value={state.pct} tone="accent" label="Download" /></div>}</div>
      {state.text && <p role="alert" className="mt-3">{state.text}</p>}
    </Pane>
  );
}

const NONE: Link[] = [];

export function MapPage({ cfg, save }: PageProps) {
  const [days, setDays] = useState(0);
  const [kind, setKind] = useState(0);
  const [app, setApp] = useState("");
  const [picked, setPicked] = useState<{ country: string; name: string; code?: string | null } | { spot: string } | null>(null);
  const [placing, setPlacing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const [round, setRound] = useState(0);
  const { data, error } = usePolled(async () => ({ days, ...(await api.places(days ? { from: daysAgo(days - 1), to: today() } : null)) }), `${days} ${round}`, days ? 10_000 : 2000);
  // While another period loads, the old one must not pass for it.
  const live = days === 0, links = data?.days === days ? data.links : NONE;

  const apps = useMemo(() => [...new Set(links.map((l) => l.name))].sort((a, b) => a.localeCompare(b)), [links]);
  const shown = useMemo(() => links.filter((l) => (!app || l.name === app) && (!KIND[kind] || l.kind === KIND[kind])), [links, app, kind]);
  const spots = useMemo(() => spotsOf(shown), [shown]);
  const countries = useMemo(() => [...Map.groupBy(shown, (l) => l.place?.code ?? "")]
    .map(([code, list]) => ({ code, id: list[0].place?.number ?? null, name: countryName(list[0].place), ...total(list) }))
    .sort((a, b) => b.down + b.up - a.down - a.up || b.count - a.count), [shown]);
  const companies = useMemo(() => [...Map.groupBy(shown, (l) => String(l.place?.asn ?? ""))]
    .map(([asn, list]) => ({ asn, name: list[0].place?.org ? `${list[0].place.org} (AS${asn})` : "Unknown company", ...total(list) }))
    .sort((a, b) => b.down + b.up - a.down - a.up || b.count - a.count), [shown]);
  const measured = countries.some((c) => c.down + c.up > 0);
  const amount = (c: { down: number; up: number; count: number }) => (measured ? c.down + c.up : c.count);
  const share = useMemo(() => new Map(countries.filter((c) => c.id).map((c) => [c.id!, Math.sqrt(amount(c) / Math.max(1, amount(countries[0])))])), [countries]);

  const region = data?.region ?? null;
  const [lat, lon] = cfg.home ?? [null, null];
  const home = useMemo<P | null>(() => {
    if (lat != null && lon != null) return projection([lon, lat]);
    const land = region?.number && landOf(region.number);
    return land ? projection(geoCentroid(land)) : null;
  }, [lat, lon, region?.number]);

  const inside = picked && ("spot" in picked ? shown.filter((l) => l.place && `${l.place.lat} ${l.place.lon}` === picked.spot) : shown.filter((l) => (l.place?.code ?? "") === (picked.code ?? "") || (l.place?.number && l.place.number === picked.country)));
  const heading = !picked ? "" : "spot" in picked ? (inside?.[0] ? cityName(inside[0].place) : "This place") : picked.name;
  const rows = shown.toSorted((a, b) => size(b) - size(a) || b.count - a.count);
  const sum = total(shown), named = countries.filter((c) => c.code).length;
  const setHome = (at: [number, number] | null) => save({ home: at }).then((e) => { setProblem(e); setPlacing(false); });

  return (
    <>
      {data && <LocationData {...data.data} done={() => setRound(round + 1)} />}
      <Pane>
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <Segments label="Map period" options={PERIODS} value={days} onChange={(d) => { setDays(d); setPicked(null); }} />
          <Segments label="Kind of connection" options={KINDS} value={kind} onChange={setKind} />
          <select className="field" style={{ width: "auto", maxWidth: 230 }} aria-label="App" value={app} onChange={(e) => setApp(e.target.value)}>
            <option value="">All apps</option>{(app && !apps.includes(app) ? [app, ...apps] : apps).map((a) => <option key={a} value={a}>{a}</option>)}
          </select>
        </div>
        {error && <p className="mb-3">The connections could not be read: {error}</p>}
        <WorldMap spots={spots} home={home} share={share} country={picked && "country" in picked ? picked.country : null} spot={picked && "spot" in picked ? picked.spot : null}
          pickCountry={(country, name) => setPicked({ country, name, code: countries.find((c) => c.id === country)?.code })} pickSpot={(spot) => setPicked({ spot })} placing={placing} place={(a, b) => setHome([a, b])}>
          <dl className="map-stats">
            {([[plural(sum.count, "Connection", "Connections"), sum.count, (v: number | null) => String(Math.round(v ?? 0))], [plural(named, "Country", "Countries"), named, (v: number | null) => String(Math.round(v ?? 0))], ...(measured ? [["Data", sum.down + sum.up, (v: number | null) => bytes(v)] as const] : [])] as const).map(([k, v, f]) => <div key={k}><dt>{k}</dt><dd><Rolling value={v} format={f} /></dd></div>)}
          </dl>
          {placing && <p role="status" className="tip absolute left-1/2 top-4 -translate-x-1/2 font-medium">Click where you live. It stays on this PC.</p>}
          <AnimatePresence>{inside && <Details key={"spot" in picked! ? picked!.spot : (picked as { country: string }).country} title={heading} code={inside[0]?.place?.code ?? ("country" in picked! ? picked!.code : null)} links={inside} live={live} measured={measured} close={() => setPicked(null)} />}</AnimatePresence>
        </WorldMap>
        <div className="mt-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-[13px] text-ink-2">
          {(Object.keys(LOOKS) as Look[]).map((k) => <span key={k} className="flex items-center gap-2"><span className="size-2.5 rounded-full" style={{ background: `var(${LOOKS[k].color})` }} aria-hidden />{LOOKS[k].about}</span>)}
          <span className="flex items-center gap-1.5"><House size={14} aria-hidden />{cfg.home ? "The spot you picked" : region ? `Middle of ${countryName(region)}, from your Windows region` : "No home set"}</span>
          <span className="ml-auto flex gap-2">
            {cfg.home && <button className="button press" onClick={() => setHome(null)}>Forget my spot</button>}
            <button className="button press flex items-center gap-2" onClick={() => setPlacing(!placing)}><Crosshair size={15} aria-hidden />{placing ? "Cancel" : "Set my location"}</button>
          </span>
        </div>
        {problem && <p role="alert" className="mt-2">{problem}</p>}
        {data?.problem && <p className="mt-2 text-ink-2">{data.problem}. {live ? "The map shows open connections without data sizes." : "Nothing new is recorded until then."}</p>}
      </Pane>

      <div className="grid gap-5 lg:grid-cols-2">
        {([["Countries", countries.map((c) => ({ key: c.code, icon: <Flag code={c.code} />, pick: () => setPicked({ country: c.id ?? "", name: c.name, code: c.code }), ...c }))],
          ["Network companies", companies.map((c) => ({ key: c.asn, icon: null, pick: null, ...c }))]] as const).map(([title, list]) => (
          <Pane key={title} title={title} className="rows" side={<span className="text-[13px] text-ink-3">{list.length}</span>}>
            {!list.length && <p className="py-4 text-ink-2">{data?.days !== days ? "Loading…" : live ? "No connections to the internet with these filters." : "Nothing recorded for this period yet."}</p>}
            <ul className="space-y-1">
              {list.slice(0, 8).map((c) => {
                const inner = <><span className="mb-1.5 flex items-center gap-2.5">{c.icon}<span className="min-w-0 flex-1 truncate font-medium" title={c.name}>{c.name}</span><span className="whitespace-nowrap tabular-nums text-ink-2">{c.count}×{measured && <span className="ml-3 inline-block min-w-16 text-right text-ink">{bytes(c.down + c.up)}</span>}</span></span><Meter value={(amount(c) / Math.max(1, amount(list[0]))) * 100} tone={c.pick ? "accent" : "down"} label={`${c.name}, compared with the largest`} /></>;
                return <li key={c.key}>{c.pick ? <button className="press block w-full rounded-lg px-2 py-1.5 text-left hover:bg-[var(--well)]" onClick={c.pick}>{inner}</button> : <div className="px-2 py-1.5">{inner}</div>}</li>;
              })}
            </ul>
            {list.length > 8 && <p className="mt-2 px-2 text-[13px] text-ink-3">And {list.length - 8} more.</p>}
          </Pane>
        ))}
      </div>

      <Pane title={live ? "Servers connected now" : "Servers contacted"} side={<span className="text-[13px] text-ink-3">{shown.length}{data?.left_out ? ` of ${shown.length + data.left_out}, the biggest first` : ""}</span>}>
        <table className="selectable w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Place, estimated</th><th className="pb-2 font-normal">Server</th><th className="pb-2 font-normal">App</th><th className="pb-2 font-normal">Kind</th><th className="w-20 pb-2 text-right font-normal">Received</th><th className="w-20 pb-2 text-right font-normal">Sent</th></tr></thead>
          <tbody>
            {rows.slice(0, all ? 300 : 12).map((l) => (
              <tr key={`${l.name} ${l.path} ${l.ip} ${l.kind}`} className="row live border-t border-edge align-top">
                <td className="max-w-0 py-2 pr-3" style={{ width: "24%" }}>{l.place?.lat != null ? <button className="flex w-full items-center gap-2.5 text-left hover:underline" onClick={() => setPicked({ spot: `${l.place!.lat} ${l.place!.lon}` })}><Flag code={l.place.code} /><span className="truncate">{cityName(l.place)}</span></button> : <span className="flex items-center gap-2.5"><Flag code={l.place?.code} />{countryName(l.place)}</span>}</td>
                <td className="max-w-0 py-2 pr-3" style={{ width: "34%" }}><p className="truncate" title={l.host ?? l.ip}>{l.host ?? l.ip}</p><p className="truncate text-[13px] text-ink-3" title={l.place?.org ?? ""}>{[l.host && l.ip, l.place?.org].filter(Boolean).join(", ")}</p></td>
                <td className="max-w-0 py-2 pr-3" style={{ width: "20%" }} title={l.path ?? l.name}><span className="flex items-center gap-2.5"><AppMark name={l.name} path={l.path} /><span className="truncate">{l.name}</span></span></td>
                <td className="py-2 pr-3"><Kind look={l.listed ? "listed" : l.kind} /></td><td className="py-2 text-right tabular-nums">{measured ? bytes(l.bytes.down) : "–"}</td><td className="py-2 pl-3 text-right tabular-nums">{measured ? bytes(l.bytes.up) : "–"}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {rows.length > 12 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the first 12" : `Show ${rows.length > 300 ? "the first 300" : `all ${rows.length}`}`}</button>}
        <p className="mt-4 max-w-[95ch] text-[13px] text-ink-3">Places are estimates for a network, not for a person or an exact server, and a VPN hides the real path. Names come from what Windows last looked up. {live && data ? `${data.local} connections stay inside your home network and aren't on the map. ` : ""}IP Geolocation by DB-IP (db-ip.com){data?.data.made ? `, made ${new Date(data.data.made).toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" })}` : ""}.</p>
      </Pane>
    </>
  );
}
