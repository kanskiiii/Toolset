import { ArrowDown, ArrowUp, Cable, ChevronDown, ChevronRight, Globe, Monitor, Trophy, Radar, Router, Smartphone, Wifi } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { Fragment, useEffect, useState, type CSSProperties } from "react";
import { RANGES, api, bytes, daysAgo, duration, speed, today, useHistory, usePolled, when, type AppRow, type Bytes, type Connection, type Days, type Device, type DeviceView } from "./api";
import { Speed, type PageProps } from "./pages";
import { AppMark, Chart, Fact, Pane, Segments, Stat, Stream, useIdle } from "./ui";

type Sort = "name" | "connections" | "now" | "down" | "up";
interface Row { key: string; name: string; path: string | null; connections: Connection[]; now: Bytes | null; total: Bytes | null }

const CUSTOM = -1;
const PERIODS = [{ label: "Since opened", ms: 0 }, { label: "Today", ms: 1 }, { label: "7 days", ms: 7 }, { label: "30 days", ms: 30 }, { label: "Dates", ms: CUSTOM }];
const CHART_RANGES = [...RANGES, { label: "Dates", ms: CUSTOM }];
const sum = (b: Bytes | null) => (b ? b.down + b.up : 0);
const ORDER: Record<Sort, (a: Row, b: Row) => number> = {
  name: (a, b) => a.name.localeCompare(b.name),
  connections: (a, b) => b.connections.length - a.connections.length,
  now: (a, b) => sum(b.now) - sum(a.now),
  down: (a, b) => (b.total?.down ?? 0) - (a.total?.down ?? 0),
  up: (a, b) => (b.total?.up ?? 0) - (a.total?.up ?? 0),
};
const keyOf = (a: { name: string; path: string | null }) => a.path ?? a.name;

export function SortHead<T extends string>({ id, sort, setSort, children, className = "" }: { id: T; sort: T; setSort: (s: T) => void; children: string; className?: string }) {
  return (
    <th className={`pb-2 font-normal ${className}`} aria-sort={sort === id ? (id === "name" ? "ascending" : "descending") : undefined}>
      <button className={`sort ${sort === id ? "text-ink" : ""}`} onClick={() => setSort(id)}>{children}{sort === id && <ChevronDown size={13} aria-hidden />}</button>
    </th>
  );
}

export function Dates({ value, onChange }: { value: Days; onChange: (d: Days) => void }) {
  const field = (label: string, key: keyof Days, min?: string, max?: string) => (
    <label className="flex items-center gap-2 text-[13px] text-ink-2">{label}
      <input className="field" style={{ width: "auto" }} type="date" value={value[key]} min={min} max={max} onChange={(e) => e.target.validity.valid && e.target.value && onChange({ ...value, [key]: e.target.value })} />
    </label>
  );
  return <div className="flex items-center gap-3">{field("From", "from", undefined, value.to)}{field("to", "to", value.from, today())}</div>;
}

export function Connections({ list }: { list: Connection[] }) {
  const now = Date.now();
  if (!list.length) return <p className="px-9 pb-3 text-[13px] text-ink-3">No open connections now.</p>;
  return (
    <div className="mb-3 ml-9 rounded-xl px-4 py-2" style={{ background: "var(--well)" }}>
      <table className="selectable w-full text-[13px] tabular-nums">
        <thead className="text-left text-ink-3"><tr><th className="py-1 font-normal">Remote address</th><th className="font-normal">Port</th><th className="font-normal">Type</th><th className="font-normal">State</th><th className="text-right font-normal">Open for</th><th className="text-right font-normal">Received</th><th className="text-right font-normal">Sent</th></tr></thead>
        <tbody>
          {list.toSorted((a, b) => sum(b.bytes) - sum(a.bytes) || a.remote.localeCompare(b.remote)).map((c) => (
            <tr key={`${c.pid} ${c.protocol} ${c.local_port} ${c.remote} ${c.remote_port}`} className="border-t border-edge" title={`Process ${c.pid}, local port ${c.local_port}`}>
              <td className="max-w-72 truncate py-1">{c.remote}</td><td>{c.remote_port}</td><td>{c.protocol}</td><td>{c.state}</td>
              <td className="text-right">{c.started ? duration(Math.max(0, now - c.started) / 1000) : "–"}</td>
              <td className="text-right">{bytes(c.bytes?.down)}</td><td className="text-right">{bytes(c.bytes?.up)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function TrafficPage({ s }: PageProps) {
  const [range, setRange] = useState(RANGES[0].ms);
  const [days, setDays] = useState(0);
  const [sort, setSort] = useState<Sort>("down");
  const [find, setFind] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const [picked, setPicked] = useState({ from: daysAgo(6), to: today() });
  const [saved, setSaved] = useState<string | null>(null);
  const start = new Date(`${picked.from}T00:00`).getTime(), end = new Date(`${picked.to}T24:00`).getTime();
  const chart = range === CUSTOM ? { rangeMs: end - start, end } : { rangeMs: range, end: undefined };
  const span = days === CUSTOM ? picked : { from: daysAgo(Math.max(days, 1) - 1), to: today() };
  const { data: history } = useHistory(chart.rangeMs, chart.end);
  const { data: live, error } = usePolled(api.traffic, "traffic", 1000);
  const { data: usedToday } = usePolled(() => api.trafficDays({ from: today(), to: today() }), "traffic today", 5000);
  const { data: past } = usePolled(() => (days ? api.trafficDays(span) : Promise.resolve(null)), days && `${span.from} ${span.to}`, 10_000);

  const rows = new Map<string, Row>();
  live?.apps.forEach((a: AppRow) => rows.set(keyOf(a), {
    key: keyOf(a), name: a.name, path: a.path, connections: a.connections,
    now: a.down_bps == null || a.up_bps == null ? null : { down: a.down_bps, up: a.up_bps }, total: days ? { down: 0, up: 0 } : a.total,
  }));
  // Over a longer period, apps that are closed now still count.
  if (days) past?.apps.forEach((a) => {
    const row = rows.get(keyOf(a)) ?? { key: keyOf(a), name: a.name, path: a.path, connections: [], now: null, total: null };
    rows.set(row.key, { ...row, total: a.bytes });
  });
  const text = find.trim().toLowerCase();
  const list = [...rows.values()]
    .filter((r) => !text || `${r.name} ${r.path ?? ""}`.toLowerCase().includes(text) || r.connections.some((c) => c.remote.includes(text) || String(c.remote_port) === text))
    .sort((a, b) => ORDER[sort](a, b) || ORDER.name(a, b) || a.key.localeCompare(b.key));
  const shown = all || text ? list : list.slice(0, 12);
  const save = () => api.exportTraffic(span).then((file) => setSaved(`Saved as ${file}`), (e) => setSaved(`Not saved: ${e}`));
  const count = live?.apps.reduce((n, a) => n + a.connections.length, 0);
  const servers = new Set(live?.apps.flatMap((a) => a.connections.map((c) => c.remote))).size;
  const busiest = usedToday?.apps.toSorted((a, b) => sum(b.bytes) - sum(a.bytes))[0];
  const most = Math.max(1, ...list.map((r) => sum(r.total)));
  const peak = (key: "down_bps" | "up_bps") => { const all = (history?.points ?? []).flatMap((p) => p[key] ?? []); return all.length ? { top: Math.max(...all), average: all.reduce((a, b) => a + b) / all.length } : null; };
  const [downs, ups] = [peak("down_bps"), peak("up_bps")];

  return (
    <>
      <Pane className="p-7">
        <div className="flow">
          <span className="flow-end" style={{ "--tone": "var(--l1)" } as CSSProperties}><Globe size={34} aria-hidden /><span>Internet</span></span>
          <div className="grid min-w-0 flex-1 gap-5">
            <div><Speed name="Download" tone="down" value={s.traffic.down_bps} /><Stream bps={s.traffic.down_bps} tone="down" /></div>
            <div><Speed name="Upload" tone="up" value={s.traffic.up_bps} /><Stream bps={s.traffic.up_bps} tone="up" back /></div>
          </div>
          <span className="flow-end" style={{ "--tone": "var(--l2)" } as CSSProperties}><Monitor size={34} aria-hidden /><span className="text-center">This PC</span></span>
        </div>
      </Pane>

      <div className="grid grid-cols-2 gap-5 lg:grid-cols-4">
        <Stat name="Down today" icon={ArrowDown} tone="var(--down)" value={bytes(usedToday?.total.down)} note={`${bytes(s.traffic.session.down)} since opening`} />
        <Stat name="Up today" icon={ArrowUp} tone="var(--up)" value={bytes(usedToday?.total.up)} note={`${bytes(s.traffic.session.up)} since opening`} />
        <Stat name="Connections" icon={Cable} tone="var(--cpu)" value={count ?? "–"} note={live ? `To ${servers} ${servers === 1 ? "address" : "addresses"}` : "Reading…"} />
        <Stat name="Busiest today" icon={Trophy} tone="var(--ram)" value={busiest?.name.replace(/\.exe$/i, "") ?? "–"} note={busiest ? bytes(sum(busiest.bytes)) : "Nothing counted yet"} />
      </div>

      <Pane title="Speed over time" side={<div className="flex flex-wrap items-center justify-end gap-3">{range === CUSTOM && <Dates value={picked} onChange={setPicked} />}<Segments label="Chart period" options={CHART_RANGES} value={range} onChange={setRange} /></div>}>
        <dl className="mb-4 flex flex-wrap gap-x-9 gap-y-2">
          {([["Fastest down", downs?.top], ["Average down", downs?.average], ["Fastest up", ups?.top], ["Average up", ups?.average]] as const).map(([k, v]) => <div key={k}><dt className="text-[13px] text-ink-2">{k}</dt><dd className="text-[19px] font-semibold tabular-nums">{speed(v ?? null)}</dd></div>)}
        </dl>
        <Chart history={history} {...chart} format={speed} height={230} series={[{ key: "down_bps", name: "Download", color: "var(--down)", wash: true }, { key: "up_bps", name: "Upload", color: "var(--up)", wash: true }]} />
      </Pane>

      <Pane title="Apps using the network" side={<Segments label="Totals for" options={PERIODS} value={days} onChange={setDays} />}>
        {live?.problem && <p className="mb-4 text-ink-2">{live.problem}. Connections are still listed.</p>}
        {error && <p className="mb-4 text-ink-2">Connections could not be read: {error}</p>}
        <div className="mb-4 flex flex-wrap items-center gap-3">
        <input className="field selectable max-w-80" type="search" placeholder="Find an app, address or port" aria-label="Find an app, address or port" value={find} onChange={(e) => setFind(e.target.value)} />
          {days === CUSTOM && <Dates value={picked} onChange={setPicked} />}
          <button className="button press ml-auto" onClick={save}>{days ? "Save report" : "Save today's report"}</button>
        </div>
        {saved && <p role="status" className="selectable mb-4 text-ink-2">{saved}</p>}
        <table className="w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr>
            <SortHead id="name" {...{ sort, setSort }}>App</SortHead><th className="pb-2 pl-3 font-normal">Share</th><SortHead id="connections" className="text-right" {...{ sort, setSort }}>Connections</SortHead><SortHead id="now" className="text-right" {...{ sort, setSort }}>Speed now</SortHead>
            <SortHead id="down" className="text-right" {...{ sort, setSort }}>Downloaded</SortHead><SortHead id="up" className="text-right" {...{ sort, setSort }}>Uploaded</SortHead>
          </tr></thead>
          <tbody>
            {shown.map((r) => (
              <Fragment key={r.key}>
                <tr className="row border-t border-edge">
                  <td className="max-w-0 py-1">
                    <button className="press flex w-full items-center gap-2.5 rounded-lg px-1 py-1.5 text-left" aria-expanded={open === r.key} onClick={() => setOpen(open === r.key ? null : r.key)}>
                      <ChevronRight size={16} aria-hidden className="shrink-0 text-ink-3" style={{ transform: open === r.key ? "rotate(90deg)" : "none", transition: "transform .2s" }} />
                      <AppMark name={r.name} path={r.path} /><span className="min-w-0"><span translate={r.path ? "no" : undefined} className="block truncate font-medium">{r.name}</span><span className="block truncate text-[12px] text-ink-3" title={r.path ?? ""}>{r.path}</span></span>
                    </button>
                  </td>
                  <td className="w-32 pl-3">{r.total && <div className="meter" style={{ "--tone": "var(--down)", "--at": `${(sum(r.total) / most) * 100}%` } as CSSProperties} aria-hidden><i /></div>}</td>
                  <td className="w-28 text-right tabular-nums">{r.connections.length}</td>
                  <td className="w-32 text-right tabular-nums">{r.now ? speed(sum(r.now)) : "–"}</td>
                  <td className="w-28 text-right tabular-nums">{bytes(r.total?.down)}</td>
                  <td className="w-28 text-right tabular-nums">{bytes(r.total?.up)}</td>
                </tr>
                <tr><td colSpan={6} className="p-0">
                  <AnimatePresence initial={false}>
                    {open === r.key && <motion.div className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.26, ease: [0.22, 1, 0.36, 1] }}><Connections list={r.connections} /></motion.div>}
                  </AnimatePresence>
                </td></tr>
              </Fragment>
            ))}
          </tbody>
        </table>
        {live && !list.length && <p className="py-6 text-center text-ink-2">{text ? "No app, address or port matches." : "No app is using the network."}</p>}
        {!text && list.length > 12 && <button className="button press mt-4" onClick={() => setAll(!all)}>{all ? "Show the first 12" : `Show all ${list.length}`}</button>}
        <p className="mt-4 text-[13px] text-ink-3">Counts sizes and addresses only, never contents. Data inside this PC is left out. App totals also include your home network, and leave out some network overhead, so they differ a little from the totals above.</p>
      </Pane>
    </>
  );
}

const WIDTH = 900;
const title = (d: Device) => d.name?.split(".")[0] ?? d.maker ?? (d.private_mac ? "Private device" : "Unknown device");
const short = (t: string) => (t.length > 19 ? `${t.slice(0, 18)}…` : t);
type Pick = "pc" | string;

function NetworkMap({ devices, pc, picked, pick, scanning }: { devices: Device[]; pc: string; picked: Pick | null; pick: (p: Pick) => void; scanning: boolean }) {
  const idle = useIdle();
  const router = devices.find((d) => d.router);
  const others = devices.filter((d) => d !== router);
  const spots = [{ id: "pc", label: pc, sub: "This PC", here: true, isNew: false, tone: "--cpu", Icon: Monitor }, ...others.map((d) => ({ id: d.mac, label: title(d), sub: d.ips[0] ?? "", here: d.here, isNew: d.new, tone: d.new ? "--gpu" : "--rest", Icon: d.private_mac ? Smartphone : Wifi }))];
  // Two devices sit beside the router. More stand in rows of up to seven, shared between above and below it.
  const beside = spots.length <= 2;
  const rows = Math.max(2, Math.ceil(spots.length / 7)), above = Math.ceil(rows / 2);
  const cx = WIDTH / 2, cy = beside ? 103 : above * 105 + 50;
  const height = beside ? 230 : cy + 168 + (rows - above - 1) * 105;
  const place = (i: number) => {
    if (beside) return { x: i ? 825 : 75, y: cy };
    const row = i % rows, inRow = Math.ceil((spots.length - row) / rows);
    return { x: ((Math.floor(i / rows) + 0.5) / inRow) * WIDTH, y: row < above ? 40 + row * 105 : cy + 104 + (row - above) * 105 };
  };
  const button = (id: Pick) => ({
    className: "node", role: "button", tabIndex: 0, "aria-pressed": picked === id, onClick: () => pick(id),
    onKeyDown: (e: React.KeyboardEvent) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(id); } },
  });
  return (
    <svg viewBox={`0 0 ${WIDTH} ${height}`} className={`w-full ${idle ? "idle" : ""}`} role="group" aria-label="Map of your home network">
      {scanning && <circle className="sweep" cx={cx} cy={cy} r="180" fill="none" stroke="var(--down)" strokeWidth="3" />}
      {spots.map((n, i) => {
        const p = place(i);
        return (
          <g key={n.id} aria-hidden>
            <line x1={cx} y1={cy} x2={p.x} y2={p.y} stroke={`var(${n.here ? n.tone : "--loss"})`} strokeOpacity={n.here ? 0.6 : 0.3} strokeWidth="2" strokeDasharray={n.here ? undefined : "5 6"} />
            {n.here && <circle className="pulse" r="3.5" fill="var(--ink)" style={{ "--x1": `${cx}px`, "--y1": `${cy}px`, "--x2": `${p.x}px`, "--y2": `${p.y}px`, animationDelay: `${(i * -0.7) % 2.6}s` } as CSSProperties} />}
          </g>
        );
      })}
      <g {...button(router?.mac ?? "router")} aria-label={`Router, ${router ? title(router) : "not seen yet"}`}>
        <circle className="disc" cx={cx} cy={cy} r="36" fill="var(--down)" />
        <Router x={cx - 15} y={cy - 15} size={30} color="#fff" aria-hidden />
        <text x={cx} y={cy + 56} textAnchor="middle" fill="var(--ink)" fontSize="14" fontWeight="600">Router</text>
      </g>
      {spots.map((n, i) => {
        const p = place(i);
        return (
          <g key={n.id} {...button(n.id)} aria-label={`${n.label}, ${n.sub}${n.isNew ? ", new" : n.here ? "" : ", not here"}`} opacity={n.here ? 1 : 0.6}>
            <circle className="disc" cx={p.x} cy={p.y} r="24" fill={`var(${n.here ? n.tone : "--loss"})`} />
            <n.Icon x={p.x - 11} y={p.y - 11} size={22} color="#fff" aria-hidden />
            <text x={p.x} y={p.y + 41} textAnchor="middle" fill="var(--ink)" fontSize="13">{short(n.label)}</text>
            <text x={p.x} y={p.y + 56} textAnchor="middle" fill="var(--ink-2)" fontSize="12">{n.isNew ? "New, " : ""}{n.sub}</text>
          </g>
        );
      })}
    </svg>
  );
}

/** One scan at a time. Whoever comes back to the page while it runs waits for the same one. */
let running: Promise<DeviceView> | null = null;
const scanNow = () => (running ??= api.devices(true).finally(() => (running = null)));

export function DevicesPage({ inv, cfg }: PageProps) {
  const { data: polled, error } = usePolled(() => api.devices(false), "devices", 15_000);
  const [scanned, setScanned] = useState<DeviceView | null>(null);
  const [scanning, setScanning] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [picked, setPicked] = useState<Pick | null>(null);
  useEffect(() => setScanned(null), [polled]);
  const view = scanned ?? polled;
  const home = view?.networks.find((n) => n.gateways?.length);
  const pc = inv?.computer ?? "This PC";

  const scan = async () => {
    setScanning(true);
    setMessage(null);
    try {
      const v = await scanNow();
      setScanned(v);
      const [here, fresh] = [v.devices.filter((d) => d.here).length, v.devices.filter((d) => d.new).length];
      setMessage(`Found ${here} ${here === 1 ? "device" : "devices"} besides this PC${fresh ? `, ${fresh} new` : ""}.`);
    } catch (e) {
      setMessage(`Scan failed: ${e}`);
    }
    setScanning(false);
  };
  useEffect(() => {
    if (!cfg.auto_scan) return;
    const run = () => void (document.hidden || scan());
    run();
    const id = setInterval(run, 120_000);
    return () => clearInterval(id);
  }, [cfg.auto_scan]);

  if (!view) return <p className="text-ink-2">{error ? `Devices could not be read: ${error}` : "Reading your network…"}</p>;
  const device = view.devices.find((d) => d.mac === picked);
  return (
    <>
      <Pane title="Your home network" side={<div className="flex items-center gap-4"><span role="status" className="text-[13px] text-ink-2">{message ?? (view.last_scan ? `Last scan ${when(view.last_scan)}` : "Not scanned yet. Showing what Windows already knows.")}</span><button className="button main press flex items-center gap-2" style={{ "--tone": "var(--down)" } as CSSProperties} disabled={scanning} onClick={scan}><Radar size={16} aria-hidden />{scanning ? "Scanning…" : "Scan"}</button></div>}>
        <NetworkMap devices={view.devices} pc={pc} picked={picked} pick={(p) => setPicked(p === picked ? null : p)} scanning={scanning} />
        <AnimatePresence initial={false}>
          {picked && (
            <motion.div key={picked} className="overflow-hidden" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}>
              <div className="mt-3 rounded-2xl px-5 py-4" style={{ background: "var(--well)" }}>
                {device ? (
                  <><h3 className="mb-1 text-[16px] font-semibold">{device.router ? `Router, ${title(device)}` : title(device)}</h3>
                    <dl className="grid gap-x-12 lg:grid-cols-2">
                      <Fact label="Full name">{device.name ?? "Not given"}</Fact>
                      <Fact label="Maker">{device.maker ?? (device.private_mac ? "Hidden, it uses a private address" : "Not in the public list")}</Fact>
                      <Fact label="Hardware address">{device.mac}</Fact>
                      <Fact label="Status">{device.new ? "First seen in the last day" : device.here ? "Here" : "Not seen in the last 5 minutes"}</Fact>
                      <Fact label="First seen">{when(device.first_seen)}</Fact><Fact label="Last seen">{when(device.last_seen)}</Fact>
                      <Fact label="IP addresses">{device.ips.map((ip) => <span key={ip} className="block">{ip}</span>)}</Fact>
                    </dl></>
                ) : picked === "pc" ? (
                  <><h3 className="mb-1 text-[16px] font-semibold">{pc}</h3><dl className="grid gap-x-12 lg:grid-cols-2"><Fact label="Adapter">{home?.adapter ?? "–"}</Fact><Fact label="Hardware address">{home?.mac ?? "–"}</Fact><Fact label="IP addresses">{home?.addresses?.map((ip) => <span key={ip} className="block">{ip}</span>)}</Fact></dl></>
                ) : <p className="text-ink-2">Your router has not been seen yet. Press Scan to look for it.</p>}
              </div>
            </motion.div>
          )}
        </AnimatePresence>
        <p className="mt-3 text-[13px] text-ink-3">A scan asks each address on your home network who is there, and your DNS server for device names. {cfg.auto_scan ? "It runs when you open this page and every two minutes while it stays open." : "It only runs when you press the button."}</p>
      </Pane>

      <Pane title="Devices">
        {view.devices.length ? (
          <table className="selectable w-full">
            <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Device</th><th className="pb-2 font-normal">IP address</th><th className="pb-2 font-normal">Hardware address</th><th className="pb-2 font-normal">Maker</th><th className="pb-2 text-right font-normal">Status</th></tr></thead>
            <tbody>{view.devices.map((d) => (
              <tr key={d.mac} className="border-t border-edge">
                <td className="py-2 font-medium">{title(d)}{d.router && <span className="font-normal text-ink-3"> (router)</span>}</td><td className="tabular-nums">{d.ips[0]}</td><td className="tabular-nums text-ink-2">{d.mac}</td><td className="text-ink-2">{d.maker ?? (d.private_mac ? "Hidden" : "Unknown")}</td>
                <td className="text-right">{d.new ? "New" : d.here ? "Here" : <span className="text-ink-3">Last seen {when(d.last_seen)}</span>}</td>
              </tr>
            ))}</tbody>
          </table>
        ) : <p className="text-ink-2">Windows has not talked to any device yet. Press Scan to look for them.</p>}
      </Pane>

      <div className="grid gap-5 lg:grid-cols-2">
        {view.networks.toSorted((a, b) => (b.gateways?.length ?? 0) - (a.gateways?.length ?? 0)).map((n) => {
          const online = !!n.gateways?.length;
          return (
            <Pane key={n.adapter}>
              <div className="mb-3 flex items-center gap-3">
                <span className="tile shrink-0" style={{ "--tone": online ? "var(--down)" : "var(--loss)", width: 38, height: 38 } as CSSProperties}>{online ? <Router size={20} aria-hidden /> : <Monitor size={20} aria-hidden />}</span>
                <div className="min-w-0"><h2 className="truncate text-[15px] font-semibold" title={n.adapter}>{n.adapter}</h2><p className="text-[13px] text-ink-2">{online ? "Your way to the internet" : "Only inside this PC, no router"}</p></div>
              </div>
              <dl>
                <Fact label="This PC's addresses">{n.addresses?.map((a) => <span key={a} className="block">{a}</span>)}</Fact>
                {online && <Fact label="Router">{n.gateways!.join(", ")}</Fact>}{!!n.dns?.length && <Fact label="Name servers (DNS)">{n.dns.join(", ")}</Fact>}
              </dl>
            </Pane>
          );
        })}
      </div>
    </>
  );
}
