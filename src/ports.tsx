import { DoorOpen, Monitor, Radar, Router, Smartphone, Square, TriangleAlert } from "lucide-react";
import { useEffect, useState, type CSSProperties } from "react";
import { api, usePolled, type Device, type PortView, type Reach } from "./api";
import { fixed } from "./lang";
import type { PageProps } from "./pages";
import { Pane, Segments, useConfirm } from "./ui";

const REACH: { label: string; ms: number; id: Reach }[] = [{ label: "Common ports", ms: 0, id: "common" }, { label: "First 1,024", ms: 1, id: "first1024" }, { label: "All 65,535", ms: 2, id: "all" }];
const four = (ips: string[] | null | undefined) => ips?.find((ip) => ip.includes("."));
const nameOf = (d: Device) => d.name?.split(".")[0] ?? d.maker ?? (d.private_mac ? "Private device" : "Unknown device");
/** The question is asked once each time the app runs. */
let agreed = false;

export function PortsPage({ inv }: PageProps) {
  const { data: home } = usePolled(() => api.devices(false), "devices", 15_000);
  const [picked, setPicked] = useState<string[]>([]), [reach, setReach] = useState(0), [view, setView] = useState<PortView | null>(null), [error, setError] = useState<string | null>(null);
  const [ask, dialog] = useConfirm();
  const running = !!view?.running;
  useEffect(() => {
    const read = () => void api.ports().then(setView, () => {});
    read();
    const id = setInterval(read, running ? 300 : 2000);
    return () => clearInterval(id);
  }, [running]);

  const own = four(home?.networks.find((n) => n.gateways?.length)?.addresses);
  const places = [
    ...(own ? [{ ip: own, name: inv?.computer ?? "This PC", icon: Monitor, tone: "var(--cpu)" }] : []),
    ...(home?.devices.filter((d) => d.here && four(d.ips)).map((d) => ({ ip: four(d.ips)!, name: d.router ? "Router" : nameOf(d), icon: d.router ? Router : Smartphone, tone: d.router ? "var(--down)" : "var(--gpu)" })) ?? []),
  ];
  const chosen = picked.filter((ip) => places.some((p) => p.ip === ip));
  const start = async () => {
    await api.startPorts(chosen, REACH[reach].id);
    agreed = true;
    setError(null);
    setView(await api.ports());
  };
  const begin = () => agreed ? void start().catch((e) => setError(String(e))) : ask({
    title: "Check these devices?", action: "Check", run: start,
    body: <><p>The app knocks on each port and listens to who answers. It changes nothing on the devices.</p><p className="mt-2">Only your own home network can be checked. Do this only where you're allowed to: at work or as a guest, ask first. Some routers and antivirus programs report it.</p></>,
  });
  const open = view?.hosts.reduce((n, h) => n + h.open.length, 0) ?? 0;
  return (
    <>
      <Pane title="What to check" side={<Segments label="Which ports" options={REACH} value={reach} onChange={setReach} />}>
        <div className="flex flex-wrap gap-3">
          {places.map((p) => (
            <button key={p.ip} className="target press near" style={{ "--tone": p.tone } as CSSProperties} aria-pressed={chosen.includes(p.ip)} onClick={() => setPicked(chosen.includes(p.ip) ? chosen.filter((x) => x !== p.ip) : reach === 2 ? [p.ip] : [...chosen, p.ip])}>
              <span className="tile"><p.icon size={16} aria-hidden /></span><span className="min-w-0 text-left"><span className="block max-w-44 truncate font-medium">{p.name}</span><span className="block text-[12px] text-ink-2" translate="no">{p.ip}</span></span>
            </button>
          ))}
          {home && !places.length && <p className="text-ink-2">No home network with a router was found.</p>}
        </div>
        <div className="mt-5 flex flex-wrap items-center gap-3">
          {running ? <button className="button press flex items-center gap-2" onClick={() => void api.stopPorts()}><Square size={14} aria-hidden />Stop</button>
            : <button className="button main press flex items-center gap-2" disabled={!chosen.length || (reach === 2 && chosen.length > 1)} onClick={begin}><Radar size={15} aria-hidden />{chosen.length > 1 ? `Check ${chosen.length} devices` : "Check"}</button>}
          {places.length > 1 && !running && <button className="button press" disabled={reach === 2} onClick={() => setPicked(chosen.length === places.length ? [] : places.map((p) => p.ip))}>{chosen.length === places.length ? "Pick none" : "Pick all"}</button>}
          <span role="status" className="text-[13px] text-ink-2">{running ? `${Math.round((view!.done / Math.max(1, view!.total)) * 100)}% done` : reach === 2 ? "All ports take a minute or two, on one device at a time." : view?.total ? `${view.stopped ? "Stopped early. " : ""}${open} open ports found.` : "Missing a device? Scan on the Devices page first."}</span>
        </div>
        {view && view.total > 0 && <div className="meter mt-4" style={{ "--tone": "var(--down)", "--at": `${(view.done / view.total) * 100}%` } as CSSProperties} data-busy={running || undefined} aria-hidden><i /></div>}
        {error && <p role="alert" className="mt-3 font-medium" style={{ color: "var(--bad)" }}>{error}</p>}
      </Pane>

      {view?.hosts.map((h) => {
        const p = places.find((p) => p.ip === h.address);
        return (
          <Pane key={h.address}>
            <div className="mb-3 flex flex-wrap items-center gap-3">
              <span className="tile shrink-0" style={{ "--tone": p?.tone ?? "var(--loss)", width: 38, height: 38 } as CSSProperties}>{p ? <p.icon size={20} aria-hidden /> : <Smartphone size={20} aria-hidden />}</span>
              <div className="min-w-0"><h2 className="text-[16px] font-semibold">{p?.name ?? h.address}</h2><p className="text-[13px] text-ink-2"><span translate="no">{h.address}</span>{h.guess && <>, <span>{h.guess}</span></>}{h.ms != null && <>, <span>{`answers in ${fixed(h.ms, 1)} ms`}</span></>}</p></div>
              <span className="ml-auto text-[13px] text-ink-2">{h.open.length ? `${h.open.length} open` : running ? "Listening…" : "Nothing open"}</span>
            </div>
            {!!h.open.length && <ul className="grid gap-3 md:grid-cols-2">{h.open.map((o) => (
              <li key={o.port} className="door" data-look={o.note ? "" : undefined}>
                <span className="flex items-center gap-2.5">{o.note ? <TriangleAlert size={16} aria-hidden /> : <DoorOpen size={16} aria-hidden />}<b className="font-display text-[19px] tabular-nums">{o.port}</b>{o.service ? <span className="font-medium" translate="no">{o.service}</span> : <span className="text-ink-2">No usual meaning</span>}</span>
                {o.says && <span className="selectable block truncate text-[13px] text-ink-2" title={o.says} translate="no">{o.says}</span>}
                {o.note && <span className="block text-[13px]">{o.note}</span>}
              </li>
            ))}</ul>}
          </Pane>
        );
      })}
      <p className="text-[13px] text-ink-3">An open port isn't a danger by itself. It means a program there answers when it is called from your home network. The names are what a port is usually for, and the kind of device is a guess.</p>
      {dialog}
    </>
  );
}
