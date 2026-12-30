import { Bluetooth, Check, Hand, Lightbulb, Plug, Radio, RefreshCw, Smartphone, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { api, type LightStatus, type Strip } from "./api";
import { Pane } from "./ui";

type Way = "remote" | "phone" | "button" | "none";
const WAYS: { id: Way; name: string; icon: typeof Radio }[] = [
  { id: "remote", name: "With a remote", icon: Radio }, { id: "phone", name: "With a phone app", icon: Smartphone },
  { id: "button", name: "A button on the PC", icon: Hand }, { id: "none", name: "I never could", icon: Plug },
];

const Cable = () => <p><b className="text-ink">Look for a loose 3-pin plug.</b> Many fan boxes come with one that nobody plugged in. With the PC off at the wall, it goes on the motherboard's 3-pin 5 V header, often named ARGB, JRAINBOW, ADD_GEN2 or D_LED. Never on the 4-pin one: its 12 V would destroy the lights.</p>;
const ADVICE: Record<Way, ReactNode> = {
  remote: <>
    <p><b className="text-ink">The box behind your fans listens to the remote.</b> Its signal is a kind of radio or infrared that no PC can send, so the app can't copy it.</p>
    <p><b className="text-ink">Look for a button named MB, M/B, SYNC or AUTO on the remote.</b> One press hands the lights to the motherboard, and from there the app reaches them.</p>
    <Cable /><p>Some of these boxes also listen over Bluetooth. Search for them below.</p>
  </>,
  phone: <p><b className="text-ink">Then they most likely use Bluetooth.</b> Close the app on your phone, because these lights talk to one device at a time. Then search below.</p>,
  button: <><p><b className="text-ink">Some cases can hand their lights over, others can't.</b> If the manual mentions "motherboard sync" or "MB sync", a long press on that button usually switches it. If it doesn't, the button changes the lights inside the case only, and no program can reach them.</p><Cable /></>,
  none: <><p><b className="text-ink">Fans with one fixed colour, or colours that never change, have nothing to control.</b> Only fans with a second, 3-pin plug can change their colours.</p><Cable /></>,
};

/** Blinks one light after the other and asks what the user saw. Help comes only for what didn't blink, and only what fits. */
export function LightCheck({ status, on, turnOn, kept, keep }: { status: LightStatus | null; on: boolean; turnOn: () => void; kept: Strip[]; keep: (all: Strip[]) => void }) {
  const [at, setAt] = useState(-1), [saw, setSaw] = useState<Record<string, boolean>>({}), [way, setWay] = useState<Way | null>(null);
  const [found, setFound] = useState<Strip[] | null>(null), [busy, setBusy] = useState(false), [error, setError] = useState<string | null>(null);
  const devices = status?.devices ?? [], now = devices[at], over = at >= 0 && !now;
  const dark = devices.filter((d) => saw[d.id] === false), good = devices.length - dark.length;
  const blink = (i: number) => { setAt(i); if (devices[i]) void api.testLight(devices[i].id); };
  const start = () => {
    setSaw({}); setWay(null);
    if (!on && devices.length) turnOn();
    // The engine has to have the lights before one of them can blink.
    setTimeout(() => blink(0), on || !devices.length ? 0 : 700);
  };
  const answer = (yes: boolean) => { setSaw({ ...saw, [now.id]: yes }); blink(at + 1); };
  const search = async () => {
    setBusy(true); setError(null);
    try { setFound(await api.findBluetoothLights()); } catch (e) { setFound(null); setError(String(e)); }
    setBusy(false);
  };
  const listed = [...kept, ...(found ?? []).filter((f) => !kept.some((k) => k.address === f.address))];

  return (
    <Pane title="Can the app reach your lights?">
      {at < 0 && <div className="flex flex-wrap items-center gap-4"><p className="min-w-0 max-w-[64ch] flex-1 basis-80 text-ink-2">Each light blinks white, one after the other, and you say whether you saw it. If one stays dark, the app shows what helps with that one.{!on && devices.length > 0 && " This turns your lights on."}</p><button className="button main press flex items-center gap-2" disabled={!status?.looked} onClick={start}><Lightbulb size={16} aria-hidden />Check my lights</button></div>}
      {now && (
        <div className="check-now" key={now.id}>
          <span className="blinker" aria-hidden />
          <div className="min-w-0 flex-1 basis-60"><p className="text-[13px] text-ink-2">{at + 1} of {devices.length}</p><p className="text-[18px] font-semibold" role="status">Is {now.name} blinking white?</p><p className="text-[13px] text-ink-2">{now.about}</p></div>
          <div className="flex flex-wrap gap-2"><button className="button main press flex items-center gap-2" onClick={() => answer(true)}><Check size={16} strokeWidth={3} aria-hidden />Yes</button><button className="button press flex items-center gap-2" onClick={() => answer(false)}><X size={16} strokeWidth={3} aria-hidden />No, or I don't have it</button><button className="button press flex items-center gap-2" onClick={() => blink(at)}><RefreshCw size={15} aria-hidden />Blink again</button></div>
        </div>
      )}
      {over && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3"><p className="font-semibold" role="status">{!devices.length ? "The app found nothing it can blink" : !dark.length ? "All of them listen. You're set." : `${good} of ${devices.length} listen`}</p><button className="button press" onClick={() => setAt(-1)}>Close</button></div>
          {(dark.length > 0 || !devices.length) && <>
            {dark.length > 0 && <p className="text-ink-2">Stayed dark: {dark.map((d) => d.name).join(", ")}. If nothing is plugged in there, that's fine.</p>}
            <p className="font-medium">Do other lights in your PC still ignore the app? How did you change them until now?</p>
            <div className="flex flex-wrap gap-2">{WAYS.map(({ id, name, icon: Icon }) => <button key={id} className="bubble press near" aria-pressed={way === id} onClick={() => setWay(way === id ? null : id)}><Icon size={16} aria-hidden />{name}</button>)}</div>
            {way && <div className="max-w-[80ch] space-y-2 text-ink-2" key={way}>{ADVICE[way]}</div>}
          </>}
        </div>
      )}
      {(way === "remote" || way === "phone" || kept.length > 0) && (
        <div className="mt-5 space-y-3">
          <div className="flex flex-wrap items-center gap-3"><button className="button press flex items-center gap-2" disabled={busy} onClick={search}><Bluetooth size={16} aria-hidden />{busy ? "Listening for 7 seconds…" : "Search for Bluetooth lights"}</button><span className="text-[13px] text-ink-2">Works with ELK-BLEDOM, MELK, LEDBLE, Triones and HappyLighting boxes.</span></div>
          {error && <p role="alert">{error}</p>}
          {found && !listed.length && <p className="text-ink-2">No known light answered. Is it on, and is its phone app closed?</p>}
          {listed.length > 0 && <ul className="found">{listed.map((s) => { const has = kept.some((k) => k.address === s.address); return <li key={s.address} className="flex items-stretch gap-2"><div className="place"><span className="min-w-0"><span className="block font-medium" translate="no">{s.name}</span><span className="block text-[12px] text-ink-2">Ends with <span translate="no">{s.address.slice(-4)}</span></span></span></div><button className={`button press ${has ? "" : "main"}`} onClick={() => keep(has ? kept.filter((k) => k.address !== s.address) : [...kept, s])}>{has ? "Remove" : "Use this one"}</button></li>; })}</ul>}
        </div>
      )}
    </Pane>
  );
}
