import { getVersion } from "@tauri-apps/api/app";
import { ArrowDown, ArrowUp, CalendarDays, CalendarRange, ChevronRight, Database, Hourglass, Palette, SlidersHorizontal, Sun, Timer, TriangleAlert, Zap, CircuitBoard, Cpu, Gpu, HardDrive, HeartPulse, LayoutGrid, MemoryStick, Network, Shield, ShieldAlert, type LucideIcon, Volume2 } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  MIN, RANGES, api, bytes, lastDiagnosis, today, degrees, duration, energy, money, percent, speed, useHistory, usePolled, watts, when,
  type Energy, type Inventory, type Settings, type Snapshot,
} from "./api";
import { verdict } from "./verdict";
import { Themes } from "./themes";
import { Chart, Fact, Meter, Pane, PowerRail, Ring, Rolling, Segments, Tabs, Tag, parts, Panel, Spark, Bars, TempRing, Slider, Stat, severity, type TabItem, Row, Toggle } from "./ui";
import { LANGUAGES, fixed, locale } from "./lang";

export interface PageProps { s: Snapshot; inv: Inventory | null; cfg: Settings; save: (change: Partial<Settings>) => Promise<string | null>; go: (page: PageId, part?: string) => void; /** The tab to open on. */ part?: string }
export type PageId = "overview" | "hardware" | "power" | "devices" | "traffic" | "packets" | "ports" | "map" | "world" | "news" | "attacks" | "crypto" | "security" | "diagnostics" | "space" | "programs" | "bill" | "lights" | "screen" | "bench" | "reports" | "settings";

const used = (v: { total: number; free: number }) => (v.total ? ((v.total - v.free) / v.total) * 100 : 0);

function BigWatts({ s }: { s: Snapshot }) {
  const { value, source } = s.power.total;
  return (
    <div className="mb-5 flex flex-wrap items-end justify-between gap-4">
      <div>
        <p className="text-ink-2">{source === "measured" ? "Drawn from the wall now" : "Whole PC, drawn from the wall now"}</p>
        <p className="font-display text-[76px] font-semibold leading-none tracking-[-0.035em] tabular-nums" aria-live="off">
          <Rolling value={value} format={(v) => (v == null ? "–" : String(Math.round(v)))} /><span className="ml-2 text-[30px] font-normal tracking-normal text-ink-2">W</span>
        </p>
      </div>
      <div className="text-right">
        <Tag source={source} />
        <p className="mt-1 max-w-72 text-[13px] text-ink-2">
          {source === "measured" ? "Read from your smart plug." : source === "estimated" ? "CPU and GPU are measured. The rest is an allowance you can change in Settings." : ""}
        </p>
      </div>
    </div>
  );
}

/** One measurement: the number now, the last five minutes behind it, and a way to the page about it. */
function LiveTile({ name, icon: Icon, tone, value, format, note, open, children }: { name: string; icon: LucideIcon; tone: string; value: number | null; format: (v: number | null) => string; note: string; open: () => void; children: ReactNode }) {
  return (
    <button className="pane tint lift flex min-w-0 flex-col overflow-hidden text-left" style={{ "--tone": tone } as CSSProperties} onClick={open} aria-label={`${name}, ${format(value)}. Open details`}>
      <span className="flex w-full items-center gap-2.5 px-4 pt-4"><span className="tile shrink-0"><Icon size={16} aria-hidden /></span><span className="font-medium">{name}</span></span>
      <span className="px-4 pt-2 font-display text-[34px] font-semibold leading-none tracking-[-0.02em] tabular-nums"><Rolling value={value} format={format} /></span>
      <span className="mb-3 w-full truncate px-4 pt-1.5 text-[13px] text-ink-2" title={note}>{note}</span>
      <span className="mt-auto block w-full">{children}</span>
    </button>
  );
}

function Glance({ icon: Icon, tone, title, note, open }: { icon: LucideIcon; tone: string; title: string; note: string; open: () => void }) {
  return (
    <button className="pane lift flex w-full items-center gap-4 p-4 text-left" style={{ "--tone": tone } as CSSProperties} onClick={open}>
      <span className="tile shrink-0" style={{ width: 42, height: 42 }}><Icon size={22} aria-hidden /></span>
      <span className="min-w-0 flex-1"><span className="block text-[15px] font-semibold">{title}</span><span className="block truncate text-[13px] text-ink-2" title={note}>{note}</span></span>
      <ChevronRight size={17} className="shrink-0 text-ink-3" aria-hidden />
    </button>
  );
}

export function Overview({ s, inv, cfg, go }: PageProps) {
  const { data: history } = usePolled(() => api.history(5 * MIN), "overview", 2000);
  const { data: security } = usePolled(api.security, "overview", 10_000);
  const { data: home } = usePolled(() => api.devices(false), "overview", 30_000);
  const { data: usedToday } = usePolled(() => api.trafficDays({ from: today(), to: today() }), "overview", 10_000);
  const cost = money(s.session.energy.wh, cfg);
  const points = history?.points ?? [];
  const p = security?.protection;
  const guarded = [p?.antivirus && "Antivirus on", p?.firewall && "firewall on"].filter(Boolean).join(", ");
  const here = home?.devices.filter((d) => d.here).length ?? 0;
  const health = lastDiagnosis();
  const worst = health?.checks.find((c) => c.state === "bad") ?? health?.checks.find((c) => c.state === "look");
  return (
    <>
      <Pane className="p-7">
        <div className="flex flex-wrap items-center gap-x-10 gap-y-6">
          <div className="min-w-80 flex-1"><BigWatts s={s} /><PowerRail power={s.power} /></div>
          <div className="mx-auto flex gap-6">
            <figure className="grid justify-items-center gap-2"><TempRing temp={s.cpu.temp} warn={cfg.warn_cpu_temp} label="CPU temperature, hottest core" /><figcaption className="text-ink-2">CPU</figcaption></figure>
            {s.gpu && <figure className="grid justify-items-center gap-2"><TempRing temp={s.gpu.temp} warn={cfg.warn_gpu_temp} label="Graphics card temperature" missing="No reading" /><figcaption className="text-ink-2">Graphics card</figcaption></figure>}
          </div>
        </div>
        <div className="mt-6 flex flex-wrap items-center justify-between gap-3 border-t border-edge pt-4 text-ink-2">
          <p className="tabular-nums">This session: {energy(s.session.energy.wh)} in {duration(s.session.energy.secs)}{cost && `, about ${cost}`}</p>
          <button className="button press text-ink" onClick={() => go("power")}>Open power details</button>
        </div>
      </Pane>

      <div className="grid grid-cols-2 gap-5 lg:grid-cols-4">
        <LiveTile name="CPU" icon={Cpu} tone="var(--cpu)" value={s.cpu.usage} format={percent} note={[s.cpu.mhz && `${fixed(s.cpu.mhz / 1000, 2)} GHz`, watts(s.power.cpu_package.value)].filter(Boolean).join(", ")} open={() => go("hardware", "cpu")}><Spark points={points} max={100} lines={[{ key: "cpu_pct", color: "var(--cpu)" }]} /></LiveTile>
        <LiveTile name="Graphics card" icon={Gpu} tone="var(--gpu)" value={s.gpu?.usage ?? null} format={percent} note={s.gpu ? `${bytes(s.gpu.vram_used)} of ${bytes(s.gpu.vram_total)}, ${watts(s.power.gpu_board.value)}` : "No graphics card found"} open={() => go("hardware", "gpu")}><Spark points={points} max={100} lines={[{ key: "gpu_pct", color: "var(--gpu)" }]} /></LiveTile>
        <LiveTile name="Memory" icon={MemoryStick} tone="var(--ram)" value={(s.memory.used / s.memory.total) * 100} format={percent} note={`${bytes(s.memory.used)} of ${bytes(s.memory.total)}`} open={() => go("hardware", "memory")}><Spark points={points} max={100} lines={[{ key: "ram_pct", color: "var(--ram)" }]} /></LiveTile>
        <LiveTile name="Download" icon={ArrowDown} tone="var(--down)" value={s.traffic.down_bps} format={speed} note={`Upload ${speed(s.traffic.up_bps)}`} open={() => go("traffic")}><Spark points={points} lines={[{ key: "down_bps", color: "var(--down)" }, { key: "up_bps", color: "var(--up)" }]} /></LiveTile>
      </div>

      <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
        <Pane title="Drives" side={<button className="button press" onClick={() => go("hardware", "drives")}>Open drives</button>}>
          <ul className="flex flex-wrap justify-around gap-x-6 gap-y-5">
            {s.volumes.map((v) => (
              <li key={v.mount} className="grid justify-items-center text-center">
                <Ring value={used(v)} tone={fullness(used(v), cfg.warn_disk_pct)} label={`${v.mount} space used`} />
                <span className="mt-2 max-w-32 truncate font-medium" title={v.label}>{v.mount} <span className="font-normal text-ink-2">{v.label}</span></span>
                <span className="text-[13px] tabular-nums text-ink-2">{bytes(v.free)} free</span>
              </li>
            ))}
          </ul>
        </Pane>
        <div className="grid gap-4">
          <Glance icon={s.alerts ? ShieldAlert : Shield} tone={s.alerts ? "var(--bad)" : "var(--good)"} title={s.alerts ? `${s.alerts} security ${s.alerts === 1 ? "alert" : "alerts"}` : security?.checked ? "No security alerts" : "Looking around…"} note={guarded || "See what is being watched"} open={() => go("security")} />
          <Glance icon={HeartPulse} tone={!health ? "#0f9f8f" : worst ? "var(--low)" : "var(--good)"} title={health ? verdict(health) : "Check this PC's health"} note={worst?.title ?? (health ? `Checked at ${new Date(health.at).toLocaleTimeString(locale())}` : "Heat, drives, crashes, updates and more")} open={() => go("diagnostics")} />
          <Glance icon={Network} tone="#0a86b8" title={home ? `${here} ${here === 1 ? "device" : "devices"} on your network` : "Reading your network…"} note={home?.last_scan ? `Last scan ${when(home.last_scan)}` : "Open Devices to look for all of them"} open={() => go("devices")} />
        </div>
      </div>

      <div className="grid gap-5 lg:grid-cols-2">
        <Pane title="Most data today" side={usedToday && <span className="tabular-nums text-ink-2">{bytes(usedToday.total.down)} down, {bytes(usedToday.total.up)} up</span>}>
          <Bars tone="down" empty="No app has used the network yet today." rows={(usedToday?.apps ?? []).slice(0, 5).map((a) => ({ name: a.name, value: a.bytes.down + a.bytes.up, text: bytes(a.bytes.down + a.bytes.up) }))} />
        </Pane>
        <Pane title="Most memory now" side={<span className="tabular-nums text-ink-2">{bytes(s.memory.available)} free</span>}>
          <Bars tone="ram" empty="Reading…" rows={s.apps.slice(0, 5).map((a) => ({ name: a.name, note: a.count > 1 ? `${a.count} processes` : undefined, value: a.memory, text: bytes(a.memory) }))} />
        </Pane>
      </div>
      <p className="px-1 text-[13px] text-ink-3">{[inv?.computer, inv?.windows, s.uptime != null && `on for ${duration(s.uptime)}`].filter(Boolean).join(", ")}</p>
    </>
  );
}

export function Speed({ name, tone, value }: { name: string; tone: "down" | "up"; value: number | null }) {
  const Icon = tone === "down" ? ArrowDown : ArrowUp;
  return (
    <div className="flex items-center gap-3">
      <span className="tile" style={{ "--tone": `var(--${tone})` } as React.CSSProperties}><Icon size={17} aria-hidden /></span>
      <div><p className="text-[13px] text-ink-2">{name}</p><p className="min-w-28 font-display text-[23px] font-semibold leading-tight tabular-nums"><Rolling value={value} format={speed} /></p></div>
    </div>
  );
}

function EnergyTile({ name, icon, tone, e, cfg }: { name: string; icon: LucideIcon; tone: string; e: Energy | undefined; cfg: Settings }) {
  const empty = !e || e.source === "unavailable", cost = !empty && money(e.wh, cfg);
  return <Stat name={name} icon={icon} tone={tone} value={empty ? "–" : energy(e.wh)} note={empty ? "Nothing recorded yet" : <>{cost && <p>About {cost}</p>}<p>{duration(e.secs)} recorded</p><p className="mt-1"><Tag source={e.source} /></p></>} />;
}

export function Power({ s, cfg, go }: PageProps) {
  const [range, setRange] = useState(RANGES[0].ms);
  const { data: history, error } = useHistory(range);
  const { data: totals } = usePolled(api.energy, "energy", 5000);
  const list = parts(s.power);
  const sum = list.reduce((n, p) => n + (p.reading.value ?? 0), 0);
  const limit = s.gpu?.limit_w;
  const st = history?.stats;
  const readings = [
    ...list.map((p) => ({ name: p.name === "CPU" ? "CPU package" : p.name === "GPU" ? "GPU board" : p.name, tone: p.tone, r: p.reading, share: p.reading.value != null && sum ? (p.reading.value / sum) * 100 : null, note: p.name === "GPU" && p.reading.value != null && limit ? `${percent((p.reading.value / limit) * 100)} of its ${Math.round(limit)} W limit` : "" })),
    { name: "CPU cores", tone: "cpu", r: s.power.cpu_cores, share: null, note: "Already part of the CPU package" },
    ...s.power.extras.map((e) => ({ name: e.label, tone: "rest", r: e.reading, share: null, note: "" })),
  ];
  const missing = readings.filter((x) => x.r.source === "unavailable");
  // The average is steadier than this second's reading.
  const steady = st?.avg_w ?? s.power.total.value;
  const kept = (hours: number) => (steady == null ? "–" : [energy(steady * hours), money(steady * hours, cfg)].filter(Boolean).join(", about "));
  return (
    <>
      <Pane className="p-7">
        <BigWatts s={s} />
        <PowerRail power={s.power} />
        {s.power.plug && "Err" in s.power.plug && <p className="mt-4 text-ink-2">Smart plug: {s.power.plug.Err}. Showing the estimate until it answers.</p>}
      </Pane>

      <Pane title="Power over time" side={<Segments label="Period" options={RANGES} value={range} onChange={setRange} />}>
        <dl className="mb-4 flex flex-wrap gap-x-9 gap-y-2">
          {([["Lowest", st?.min_w], ["Average", st?.avg_w], ["Highest", st?.max_w]] as const).map(([k, v]) => (
            <div key={k}><dt className="text-[13px] text-ink-2">{k}</dt><dd className="text-[19px] font-semibold tabular-nums">{watts(v)}</dd></div>
          ))}
          {st && st.secs > 0 && <div className="ml-auto self-end text-right text-[13px] text-ink-3"><Tag source={st.measured ? "measured" : "estimated"} /><br />{duration(st.secs)} recorded in this period</div>}
        </dl>
        {error ? <p className="text-ink-2">History could not be read: {error}</p> : (
          <Chart history={history} rangeMs={range} format={(v) => (v == null ? "–" : `${Math.round(v)} W`)} height={270} limit={{ value: cfg.warn_total_watts, name: "Warning at" }}
            series={[{ key: "total_w", name: "Whole PC", color: "var(--ink)", wash: true }, { key: "cpu_w", name: "CPU", color: "var(--cpu)" }, { key: "gpu_w", name: "GPU", color: "var(--gpu)" }]} />
        )}
      </Pane>

      <div className="grid grid-cols-2 gap-5 lg:grid-cols-4">
        <EnergyTile name="This session" icon={Timer} tone="var(--cpu)" e={s.session.energy} cfg={cfg} />
        <EnergyTile name="Today" icon={Sun} tone="var(--ram)" e={totals?.today} cfg={cfg} />
        <EnergyTile name="This week" icon={CalendarRange} tone="var(--gpu)" e={totals?.week} cfg={cfg} />
        <EnergyTile name="This month" icon={CalendarDays} tone="var(--rest)" e={totals?.month} cfg={cfg} />
      </div>

      <Pane title="If it kept running like this" side={cfg.price_per_kwh == null && <button className="button press" onClick={() => go("settings", "power")}>Add your electricity price</button>}>
        <dl className="grid gap-x-8 gap-y-3 sm:grid-cols-3">
          {([["For 3 hours", 3], ["All day and night", 24], ["For 30 days without a break", 720]] as const).map(([k, h]) => <div key={k} className="flex items-center gap-3"><Hourglass size={18} className="shrink-0 text-ink-3" aria-hidden /><div><dt className="text-[13px] text-ink-2">{k}</dt><dd className="text-[19px] font-semibold tabular-nums">{kept(h)}</dd></div></div>)}
        </dl>
        <p className="mt-4 text-[13px] text-ink-3">Worked out from the average of the period chosen above. The energy totals count only the time Ultimate Toolset is open.{cfg.price_per_kwh != null && " Costs use the price you entered."}</p>
      </Pane>

      <Pane title="Every reading">
        <table className="selectable w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Part</th><th className="pb-2 text-right font-normal">Power draw</th><th className="pb-2 text-right font-normal">Share</th><th className="w-[52%] pb-2 pl-8 font-normal">Where it comes from</th></tr></thead>
          <tbody>
            {readings.filter((x) => x.r.source !== "unavailable").map(({ name, tone, r, share, note }) => (
              <tr key={name} className="row border-t border-edge">
                <td className="py-2"><span className="flex items-center gap-3"><span className="w-28 shrink-0">{name}</span>{share != null && <span className="meter hidden max-w-40 flex-1 lg:block" style={{ "--tone": `var(--${tone})`, "--at": `${share}%` } as CSSProperties} aria-hidden><i /></span>}</span></td>
                <td className="text-right tabular-nums">{watts(r.value)}</td>
                <td className="text-right tabular-nums text-ink-2">{share == null ? "" : percent(share)}</td>
                <td className="pl-8 text-ink-2"><Tag source={r.source} /> <span className="ml-2 text-[13px]">{r.reason ?? note}</span></td>
              </tr>
            ))}
          </tbody>
        </table>
        {missing.length > 0 && (
          <details className="more mt-3 border-t border-edge pt-3">
            <summary>{missing.length} {missing.length === 1 ? "reading" : "readings"} this PC can't give</summary>
            <dl className="mt-2 grid gap-x-8 lg:grid-cols-2">{missing.map((x) => <div key={x.name} className="py-1.5"><dt>{x.name}</dt><dd className="text-[13px] text-ink-3">{x.r.reason}</dd></div>)}</dl>
          </details>
        )}
      </Pane>
    </>
  );
}

type Part = "all" | "cpu" | "gpu" | "memory" | "drives" | "board" | "network";
const LIFE = { good: "Good", fair: "Worn", low: "Getting old", bad: "Replace soon" };
/** Full is bad: red from the user's own warning level, with orange and yellow on the way there. */
const fullness = (pct: number, warn: number) => (pct >= warn ? "bad" : pct >= warn - 10 ? "low" : pct >= warn - 25 ? "fair" : "good");
const lifeLeft = (wear: number) => Math.max(0, 100 - wear);

export function Hardware({ s, inv, cfg, part: start }: PageProps) {
  const [range, setRange] = useState(RANGES[0].ms);
  const [part, setPart] = useState<Part>((start as Part) ?? "all");
  const { data: history } = useHistory(range);
  const g = s.gpu;
  const memory = (s.memory.used / s.memory.total) * 100;
  // Two equal modules read better as one line.
  const sticks = [...new Set(inv?.memory)].map((m) => { const n = inv!.memory.filter((x) => x === m).length; return n > 1 ? `${n} × ${m}` : m; });
  const lives = s.drive_health.map((d) => lifeLeft(d.wear_pct));
  const tabs: (TabItem<Part> & { model: string; pct?: number | null; bar?: string })[] = [
    { id: "all", name: "All parts", icon: LayoutGrid, tone: "var(--rest)", live: "Summary", model: "" },
    { id: "cpu", name: "CPU", icon: Cpu, tone: "var(--cpu)", live: [percent(s.cpu.usage), s.cpu.temp != null && degrees(s.cpu.temp)].filter(Boolean).join(", "), model: inv?.cpu ?? "–", pct: s.cpu.usage, bar: "cpu" },
    { id: "gpu", name: "GPU", icon: Gpu, tone: "var(--gpu)", live: [percent(g?.usage), g?.temp != null && degrees(g.temp)].filter(Boolean).join(", "), model: g?.name ?? "No graphics card is answering", pct: g?.usage, bar: "gpu" },
    { id: "memory", name: "Memory", icon: MemoryStick, tone: "var(--ram)", live: percent(memory), model: sticks.join(", ") || bytes(s.memory.total), pct: memory, bar: "ram" },
    { id: "drives", name: "Drives", icon: HardDrive, tone: "var(--down)", live: lives.length ? `${Math.min(...lives)}% life` : `${inv?.drives.length ?? 0}`, model: inv?.drives.map((d) => d.model).join(", ") || "–" },
    { id: "board", name: "Board", icon: CircuitBoard, tone: "#e06f1a", live: s.uptime != null ? duration(s.uptime) : "–", model: inv?.board ?? "–" },
    { id: "network", name: "Network", icon: Network, tone: "#0a86b8", live: speed((s.traffic.down_bps ?? 0) + (s.traffic.up_bps ?? 0)), model: inv?.adapters.map((x) => x.name).join(", ") || "–" },
  ];
  const period = <Segments label="Period" options={RANGES} value={range} onChange={setRange} />;
  return (
    <>
      <Tabs label="Parts of this PC" tabs={tabs} value={part} onChange={setPart} />
      <Panel id={part}>
        {part === "all" && (
          <>
            <ul className="grid gap-4 lg:grid-cols-2">
              {tabs.slice(1).map(({ id, name, icon: Icon, tone, live, model, pct, bar }) => (
                <li key={id}>
                  <button className="pane tint lift flex h-full w-full items-center gap-4 p-4 text-left" style={{ "--tone": tone } as CSSProperties} onClick={() => setPart(id)}>
                    <span className="tile shrink-0" style={{ width: 46, height: 46 }}><Icon size={24} aria-hidden /></span>
                    <span className="min-w-0 flex-1">
                      <span className="flex justify-between gap-3 text-[13px] text-ink-2"><span>{name}</span><span className="tabular-nums">{live}</span></span>
                      <span className="block truncate text-[15px] font-semibold" title={model}>{model}</span>
                      {pct != null && <span className="mt-2 block"><Meter value={pct} tone={bar!} label={`${name} load`} /></span>}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
            <Pane title="Load over time" side={period}>
              <Chart history={history} rangeMs={range} format={percent} max={100} series={[{ key: "cpu_pct", name: "CPU", color: "var(--cpu)" }, { key: "gpu_pct", name: "GPU", color: "var(--gpu)" }, { key: "ram_pct", name: "Memory", color: "var(--ram)" }]} />
            </Pane>
          </>
        )}

        {part === "cpu" && (
          <>
            <Pane title={inv?.cpu ?? "CPU"}>
              <div className="mb-4 flex items-center gap-8 px-3 pt-2">
              <TempRing temp={s.cpu.temp} warn={cfg.warn_cpu_temp} label="CPU temperature, hottest core" />
              <div className="flex h-32 min-w-0 flex-1 items-end gap-1" role="img" aria-label={`Load of ${s.cpu.cores.length} threads, ${percent(s.cpu.usage)} overall`}>
                {s.cpu.cores.map((c, i) => (
                  <div key={i} title={`Thread ${i}: ${percent(c)}`} className="flex h-full flex-1 items-end rounded" style={{ background: "color-mix(in srgb, var(--cpu) 14%, transparent)" }}>
                    <div className="w-full rounded-t" style={{ height: `${Math.max(2, c)}%`, background: "var(--cpu)", transition: "height .5s cubic-bezier(.22,1,.36,1)" }} />
                  </div>
                ))}
              </div>
              </div>
              <dl>
                <Fact label="Load">{percent(s.cpu.usage)}</Fact>
                <Fact label="Clock">{s.cpu.mhz ? `${fixed(s.cpu.mhz / 1000, 2)} GHz` : "–"}</Fact>
                <Fact label="Cores and threads">{inv?.cores ?? "–"} cores, {inv?.threads ?? s.cpu.cores.length} threads</Fact>
                <Fact label="Power draw">{watts(s.power.cpu_package.value)}</Fact>
                <Fact label="Temperature, hottest core">{s.cpu.temp != null ? degrees(s.cpu.temp) : <span className="text-ink-3">Open Core Temp to see it</span>}</Fact>
              </dl>
            </Pane>
            <Pane title="CPU load over time" side={period}><Chart history={history} rangeMs={range} format={percent} max={100} series={[{ key: "cpu_pct", name: "Load", color: "var(--cpu)", wash: true }]} /></Pane>
            <Pane title="CPU temperature"><Chart history={history} rangeMs={range} format={degrees} height={190} series={[{ key: "cpu_temp", name: "Hottest core", color: "var(--cpu)" }]} limit={{ value: cfg.warn_cpu_temp, name: "Warning at" }} /></Pane>
          </>
        )}

        {part === "gpu" && (
          <>
            <Pane title={g?.name ?? "GPU"}>
              {g ? (
                <>
                  <div className="mb-3 space-y-3">
                    <div><div className="mb-1.5 flex justify-between"><span className="text-ink-2">Load</span><span className="tabular-nums">{percent(g.usage)}</span></div><Meter value={g.usage} tone="gpu" label="GPU load" /></div>
                    <div><div className="mb-1.5 flex justify-between"><span className="text-ink-2">Video memory</span><span className="tabular-nums">{bytes(g.vram_used)} of {bytes(g.vram_total)}</span></div><Meter value={g.vram_used != null && g.vram_total ? (g.vram_used / g.vram_total) * 100 : null} tone="gpu" label="Video memory used" /></div>
                  </div>
                  <dl>
                    <Fact label="Temperature">{degrees(g.temp)}</Fact>
                    <Fact label="Core and memory clock">{g.core_mhz ?? "–"} / {g.memory_mhz ?? "–"} MHz</Fact>
                    <Fact label="Fan">{g.fan_pct === 0 || g.fan_rpm === 0 ? "Not spinning" : [g.fan_pct != null && percent(g.fan_pct), g.fan_rpm != null && `${g.fan_rpm.toLocaleString(locale())} RPM`].filter(Boolean).join(", ") || "No reading"}</Fact>
                    <Fact label="Power draw">{g.built_in ? "Counted with the processor" : watts(s.power.gpu_board.value)}{g.limit_w && ` of ${Math.round(g.limit_w)} W`}</Fact>
                  </dl>
                </>
              ) : <p className="text-ink-2">No graphics card is answering.</p>}
            </Pane>
            <Pane title="GPU load over time" side={period}><Chart history={history} rangeMs={range} format={percent} max={100} series={[{ key: "gpu_pct", name: "Load", color: "var(--gpu)", wash: true }]} /></Pane>
            <Pane title="GPU temperature"><Chart history={history} rangeMs={range} format={degrees} height={190} series={[{ key: "gpu_temp", name: "Temperature", color: "var(--gpu)" }]} limit={{ value: cfg.warn_gpu_temp, name: "Warning at" }} /></Pane>
          </>
        )}

        {part === "memory" && (
          <>
            <Pane title="Memory" side={<span className="tabular-nums text-ink-2">{bytes(s.memory.used)} of {bytes(s.memory.total)}</span>}>
              <Meter value={memory} tone="ram" label="Memory used" />
              <dl className="mt-3">{inv?.memory.map((m, i) => <Fact key={i} label={`Module ${i + 1}`}>{m}</Fact>)}</dl>
              <p className="mb-1 mt-4 text-[13px] text-ink-3">Apps using the most</p>
              <dl>{s.apps.map((a) => <Fact key={a.name} label={`${a.name}${a.count > 1 ? ` (${a.count} processes)` : ""}`}>{bytes(a.memory)}</Fact>)}</dl>
            </Pane>
            <Pane title="Memory use over time" side={period}><Chart history={history} rangeMs={range} format={percent} max={100} series={[{ key: "ram_pct", name: "Used", color: "var(--ram)", wash: true }]} /></Pane>
          </>
        )}

        {part === "drives" && (
          <>
            <div className="grid gap-5 lg:grid-cols-2">
              {inv?.drives.map((d) => {
                const h = s.drive_health.find((x) => x.number === d.number);
                const left = h && lifeLeft(h.wear_pct);
                return (
                  <Pane key={d.number}>
                    <div className="mb-5 flex items-center justify-between gap-4">
                      <div className="min-w-0">
                        <h2 className="text-[16px] font-semibold">{d.model}</h2>
                        <p className="text-ink-2">{d.kind}, {bytes(d.size)}</p>
                        <p className="text-ink-2">{[d.health, h && degrees(h.temp)].filter(Boolean).join(", ")}</p>
                      </div>
                      {left == null ? <p className="text-right text-[13px] text-ink-3">This drive does not<br />report its life</p> : (
                        <div className="grid justify-items-center gap-1"><Ring value={left} tone={severity(left)} label={`${d.model}, life left`} /><span className="text-[13px] text-ink-2">Life left: {LIFE[severity(left)].toLowerCase()}</span></div>
                      )}
                    </div>
                    {s.volumes.filter((v) => d.letters.includes(v.mount)).map((v) => (
                      <div key={v.mount} className="mt-4">
                        <div className="mb-1.5 flex justify-between gap-3 tabular-nums"><span className="font-medium">{v.mount} {v.label}</span><span>{percent(used(v))} full</span></div>
                        <Meter value={used(v)} tone={fullness(used(v), cfg.warn_disk_pct)} label={`${v.mount} space used`} />
                        <p className="mt-1.5 flex justify-between gap-3 text-[13px] tabular-nums text-ink-2"><span>{bytes(v.free)} free of {bytes(v.total)}</span><span className="whitespace-nowrap">read {speed(v.read_bps)}, write {speed(v.write_bps)}</span></p>
                      </div>
                    ))}
                  </Pane>
                );
              })}
            </div>
            <Pane title="Drive activity" side={period}><Chart history={history} rangeMs={range} format={speed} series={[{ key: "read_bps", name: "Read", color: "var(--down)" }, { key: "write_bps", name: "Write", color: "var(--up)" }]} /></Pane>
          </>
        )}

        {part === "board" && (
          <Pane title={inv?.board ?? "Motherboard"}>
            <dl>
              <Fact label="BIOS version">{inv?.bios ?? "–"}</Fact>
              <Fact label="Windows">{inv?.windows ?? "–"}</Fact>
              <Fact label="On for">{s.uptime != null ? duration(s.uptime) : "–"}</Fact>
              {inv?.battery_pct != null && <Fact label="Battery">{inv.battery_pct}%</Fact>}
              <Fact label="Motherboard and CPU fans"><span className="text-ink-3">Unavailable, needs a kernel driver</span></Fact>
            </dl>
          </Pane>
        )}

        {part === "network" && (
          <>
            {inv?.adapters.map((x) => (
              <Pane key={x.name} title={x.name}><dl><Fact label="Addresses">{x.addresses.map((ip) => <span key={ip} className="block">{ip}</span>)}</Fact><Fact label="Hardware address">{x.mac ?? "–"}</Fact></dl></Pane>
            ))}
            <Pane title="Network speed over time" side={period}><Chart history={history} rangeMs={range} format={speed} series={[{ key: "down_bps", name: "Download", color: "var(--down)" }, { key: "up_bps", name: "Upload", color: "var(--up)" }]} /></Pane>
          </>
        )}
      </Panel>
    </>
  );
}

function NumberField({ label, hint, unit, value, save, scale = 1, optional }: { label: string; hint?: string; unit: string; value: number | null; save: (v: number | null) => Promise<string | null>; scale?: number; optional?: boolean }) {
  const shown = value == null ? "" : String(+(value * scale).toFixed(4));
  const [error, setError] = useState<string | null>(null);
  const commit = async (el: HTMLInputElement) => {
    const text = el.value.trim().replace(",", ".");
    if (text === shown) return setError(null);
    const n = text === "" ? null : Number(text);
    if (n === null ? !optional : !Number.isFinite(n)) return setError("Enter a number");
    setError(await save(n === null ? null : n / scale));
  };
  return (
    <Row label={label} hint={hint} error={error}>
      <span className="flex items-center gap-2">
        <input key={shown} className="field text-right" inputMode="decimal" defaultValue={shown} placeholder={optional ? "Not set" : ""} aria-label={label} aria-invalid={!!error} onBlur={(e) => commit(e.currentTarget)} onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget)} />
        <span className="w-14 text-ink-2">{unit}</span>
      </span>
    </Row>
  );
}

/** The mark on the slider shows the reading now, so a sensible limit is easy to see. */
function Limit({ label, hint, unit, value, now, tone, min, max, save }: { label: string; hint?: string; unit: string; value: number; now: number | null | undefined; tone: string; min: number; max: number; save: (v: number) => Promise<string | null> }) {
  const [v, setV] = useState(value);
  const [error, setError] = useState<string | null>(null);
  const done = () => { if (v !== value) void save(v).then((e) => { setError(e); if (e) setV(value); }); };
  return <Row wide label={label} hint={hint ?? (now == null ? "No reading now" : `Now ${Math.round(now)} ${unit}`)} error={error}><Slider label={label} value={v} unit={unit} tone={tone} now={now} min={min} max={Math.max(max, value)} onChange={setV} onDone={done} /></Row>;
}

function Choice<T extends string | number>({ label, hint, value, options, save }: { label: string; hint?: string; value: T; options: [T, string][]; save: (v: T) => Promise<string | null> }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <Row label={label} hint={hint} error={error}>
      <select className="field" aria-label={label} value={value} onChange={async (e) => setError(await save(options[e.target.selectedIndex][0]))}>
        {options.map(([v, name]) => <option key={v} value={v}>{name}</option>)}
      </select>
    </Row>
  );
}

function PlugRow({ cfg, save }: Pick<PageProps, "cfg" | "save">) {
  const [address, setAddress] = useState(cfg.plug_address);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const connect = async () => {
    setBusy(true);
    try {
      const w = await api.testPlug(address);
      setMessage((await save({ plug_address: address })) ?? `Connected. The plug reads ${watts(w)}.`);
    } catch (e) {
      setMessage(String(e));
    }
    setBusy(false);
  };
  const disconnect = async () => {
    setAddress("");
    setMessage((await save({ plug_address: "" })) ?? "Disconnected. The total is estimated again.");
  };
  return (
    <Row label="Shelly smart plug" hint="Plug the PC into it, then enter its IP address. The app contacts only this address, over your home network.">
      <div>
        <input className="field selectable" aria-label="Plug IP address" placeholder="192.168.1.50" value={address} onChange={(e) => setAddress(e.target.value)} />
        <div className="mt-2 flex gap-2">
          <button className="button press" disabled={busy || !address.trim()} onClick={connect}>{busy ? "Connecting…" : "Connect"}</button>
          {cfg.plug_address && <button className="button press" onClick={disconnect}>Disconnect</button>}
        </div>
        {message && <p role="status" className="mt-2 text-[13px] text-ink-2">{message}</p>}
      </div>
    </Row>
  );
}

type SettingsTab = "look" | "general" | "power" | "warnings" | "history";
function Autostart() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => void api.autostart().then(setOn, () => setOn(false)), []);
  if (on == null) return null;
  return <Toggle label="Start with Windows" hint="Starts quietly as an icon near the clock when you sign in, so your lights come on. It uses a task in Task Scheduler with administrator rights, so Windows doesn't ask each time." value={on} save={(next) => api.setAutostart(next).then(() => { setOn(next); return null; }, String)} />;
}

function Updates(props: { value: boolean; save: (on: boolean) => Promise<string | null> }) {
  const [version, setVersion] = useState("");
  useEffect(() => void getVersion().then(setVersion), []);
  return <Toggle label="Look for updates" hint={`You have version ${version}. When the window opens and every few hours after that, the app asks GitHub for the newest one and shows a button if there is something new. GitHub sees your IP address, nothing else is sent.`} {...props} />;
}

export function SettingsPage({ s, cfg, save, part }: PageProps) {
  const [tab, setTab] = useState<SettingsTab>((part as SettingsTab) ?? "look");
  const dialog = useRef<HTMLDialogElement>(null);
  const [deleted, setDeleted] = useState<string | null>(null);
  const fullest = s.volumes.toSorted((a, b) => used(b) - used(a))[0];
  const num = (key: keyof Settings) => (v: number | null) => save({ [key]: v });
  return (
    <>
      <Tabs label="Settings" value={tab} onChange={setTab} tabs={[
        { id: "look", name: "Appearance", icon: Palette, tone: "#b0459a", live: "Colours and layout" },
        { id: "general", name: "General", icon: SlidersHorizontal, tone: "#1c7fd6", live: "Language, speed and updates" },
        { id: "power", name: "Electricity", icon: Zap, tone: "#e06f1a", live: cfg.price_per_kwh == null ? "Price not set" : `${cfg.price_per_kwh} ${cfg.currency}/kWh` },
        { id: "warnings", name: "Warnings", icon: TriangleAlert, tone: "#d6455d", live: "Heat, load and space" },
        { id: "history", name: "History", icon: Database, tone: "#0a9a86", live: `Kept for ${cfg.retention_days} ${cfg.retention_days === 1 ? "day" : "days"}` },
      ]} />
      <Panel id={tab}>
      {tab === "look" && <><Pane title="Theme"><Themes value={cfg.theme} glows={cfg.glows} save={save} /></Pane>
      <Pane title="Layout"><Choice label="Sections and window buttons" value={cfg.right_side ? 1 : 0} options={[[0, "On the left"], [1, "On the right"]]} save={(v) => save({ right_side: v === 1 })} /></Pane></>}
      {tab === "general" && <Pane title="General">
        <Choice label="Language" hint="Names of programs, files and devices stay as they are." value={cfg.language} options={LANGUAGES.map((l) => [l.id, l.name])} save={(language) => save({ language })} />
        <Choice label="Refresh readings" hint="Slower uses a little less of the PC." value={cfg.refresh_ms} options={[[500, "Twice a second"], [1000, "Every second"], [2000, "Every 2 seconds"], [5000, "Every 5 seconds"]]} save={(refresh_ms) => save({ refresh_ms })} />
        <Autostart />
        <Toggle label="Start Core Temp with the app" hint="It measures the CPU temperature. It runs out of sight and closes with the app." value={cfg.start_core_temp} save={(start_core_temp) => save({ start_core_temp })} />
        <Toggle label="Scan the home network by itself" hint="When you open Devices, and every two minutes while it stays open. Turn it off on a network that isn't yours." value={cfg.auto_scan} save={(auto_scan) => save({ auto_scan })} />
        <Toggle label="Load the news by itself" hint="After the start and every hour, so AI news and Hacks and leaks are ready when you open them. The news sites see your IP address. Turned off, they are asked only while one of those pages is open." value={cfg.auto_news} save={(auto_news) => save({ auto_news })} />
        <Updates value={cfg.check_updates} save={(check_updates) => save({ check_updates })} />
      </Pane>}
      {tab === "power" && <><Pane title="Electricity">
        <NumberField label="Price" hint="From your electricity bill. Costs stay hidden until you enter it." unit={`${cfg.currency}/kWh`} value={cfg.price_per_kwh} save={num("price_per_kwh")} optional />
        <Choice label="Currency" value={cfg.currency} options={[["PLN", "PLN, Polish złoty"], ["EUR", "EUR, euro"], ["USD", "USD, US dollar"]]} save={(currency) => save({ currency })} />
      </Pane>
      <Pane title="Whole-PC power">
        <NumberField label="Allowance for other parts" hint="Board, memory, drives and fans have no power sensor. 35 W is an assumption, not a reading." unit="W" value={cfg.base_watts} save={num("base_watts")} />
        <NumberField label="Power supply efficiency" hint="Your supply's 80 Plus rating suggests a figure. 88% is an assumption." unit="%" value={cfg.psu_efficiency} scale={100} save={num("psu_efficiency")} />
        <PlugRow cfg={cfg} save={save} />
      </Pane></>}
      {tab === "warnings" && <Pane title="Warn me above" side={<span className="text-[13px] text-ink-2">The thin line is the reading now</span>}>
        <Limit label="CPU temperature" unit="°C" tone="bad" min={40} max={110} value={cfg.warn_cpu_temp} now={s.cpu.temp} save={num("warn_cpu_temp")} />
        <Limit label="GPU temperature" unit="°C" tone="low" min={40} max={110} value={cfg.warn_gpu_temp} now={s.gpu?.temp} save={num("warn_gpu_temp")} />
        <Limit label="CPU load" unit="%" tone="cpu" min={1} max={100} value={cfg.warn_cpu_pct} now={s.cpu.usage} save={num("warn_cpu_pct")} />
        <Limit label="Memory use" unit="%" tone="ram" min={1} max={100} value={cfg.warn_ram_pct} now={(s.memory.used / s.memory.total) * 100} save={num("warn_ram_pct")} />
        <Limit label="Drive space used" hint={fullest ? `Fullest now: ${fullest.mount} at ${Math.round(used(fullest))} %` : undefined} unit="%" tone="down" min={1} max={100} value={cfg.warn_disk_pct} now={fullest && used(fullest)} save={num("warn_disk_pct")} />
        <Limit label="Whole-PC power" unit="W" tone="rest" min={50} max={1000} value={cfg.warn_total_watts} now={s.power.total.value} save={num("warn_total_watts")} />
        <Toggle label="Play a sound" hint="A soft chime when a limit has been passed for ten seconds, also in a game or with the window closed to the tray. The same limit rings at most once in five minutes." value={cfg.warn_sound} save={(warn_sound) => { if (warn_sound) void api.playChime(); return save({ warn_sound }); }} />
        <Row label="Hear it"><button className="button press flex items-center gap-2" onClick={() => void api.playChime()}><Volume2 size={16} aria-hidden />Play</button></Row>
      </Pane>}
      {tab === "history" && <Pane title="History">
        <Choice label="Keep detailed readings for" hint="Stored only on this PC. Daily energy totals are kept until you delete the history." value={cfg.retention_days} options={[[1, "1 day"], [7, "7 days"], [30, "30 days"], [90, "90 days"], [365, "1 year"]]} save={(retention_days) => save({ retention_days })} />
        <Row label="Delete history" hint="Removes all saved readings, energy and traffic totals, servers on the map, security alerts and known devices. Your settings stay.">
          <div><button className="button press" onClick={() => dialog.current?.showModal()}>Delete history…</button>{deleted && <p role="status" className="mt-2 text-[13px] text-ink-2">{deleted}</p>}</div>
        </Row>
      </Pane>}
      </Panel>
      <dialog ref={dialog} aria-labelledby="delete-title">
        <h2 id="delete-title" className="mb-2 text-lg font-semibold">Delete all history?</h2>
        <p className="mb-6 text-ink-2">Every saved reading, energy and traffic total, server on the map, security alert and known device will be removed from this PC. This can't be undone.</p>
        <div className="flex justify-end gap-3">
          <button className="button press" autoFocus onClick={() => dialog.current?.close()}>Cancel</button>
          <button className="button danger press" onClick={async () => { setDeleted(await api.deleteHistory().then(() => "History deleted.", (e) => `Not deleted: ${e}`)); dialog.current?.close(); }}>Delete history</button>
        </div>
      </dialog>
    </>
  );
}

