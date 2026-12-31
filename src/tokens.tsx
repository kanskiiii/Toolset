import { Bot, FileUp, MessageCircle, SquareTerminal, type LucideIcon } from "lucide-react";
import { useEffect, useState, type CSSProperties } from "react";
import { api, today, usePolled, type Used } from "./api";
import { locale } from "./lang";
import { Pane, Rolling, Segments, Stat, Tag } from "./ui";

const TOOLS: { id: Used["tool"]; name: string; icon: LucideIcon; tone: string; chat?: string }[] = [
  { id: "claude-code", name: "Claude Code", icon: SquareTerminal, tone: "#d9643a" },
  { id: "claude-chat", name: "Claude chats", icon: MessageCircle, tone: "#c98a12", chat: "claude.ai: Settings, Privacy, Export data" },
  { id: "codex", name: "Codex", icon: Bot, tone: "#0f9f8f" },
  { id: "chatgpt", name: "ChatGPT chats", icon: MessageCircle, tone: "#3f7bf5", chat: "chatgpt.com: Settings, Data controls, Export data" },
];
const PERIODS = [{ label: "Today", ms: 1 }, { label: "7 days", ms: 7 }, { label: "30 days", ms: 30 }, { label: "All time", ms: 0 }] as const;
const iso = (d: Date) => d.toLocaleDateString("sv");
const back = (days: number) => { const d = new Date(); d.setDate(d.getDate() - days); return iso(d); };

// British English would write 2.33bn, but tokens are counted in M and B everywhere.
const count = (n: number | null) => (n == null ? "–" : new Intl.NumberFormat(locale().replace("en-GB", "en"), { notation: "compact", maximumFractionDigits: n >= 1e9 ? 2 : 1 }).format(n));
const whole = (n: number) => n.toLocaleString(locale());
const dollars = (n: number | null) => (n == null ? "–" : new Intl.NumberFormat(locale(), { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", maximumFractionDigits: n >= 1000 ? 0 : 2 }).format(n));

const tokens = (u: Used) => u.input + u.write5 + u.write1 + u.read + u.output;
export function sum(list: Used[]) {
  const add = (of: (u: Used) => number) => list.reduce((n, u) => n + of(u), 0);
  const priced = list.filter((u) => u.cost != null);
  return { tokens: add(tokens), input: add((u) => u.input + u.write5 + u.write1), read: add((u) => u.read), output: add((u) => u.output), calls: add((u) => u.calls), cost: priced.length ? priced.reduce((n, u) => n + u.cost!, 0) : null, unpriced: add((u) => (u.cost == null ? tokens(u) : 0)) };
}

/** A bar for each day, or for each month once there are too many days to tell apart. */
function bars(used: Used[], from: string) {
  const months = Date.now() - +new Date(`${from}T00:00`) > 62 * 86_400_000, list: { key: string; name: string; short: string; used: Used[] }[] = [];
  const d = new Date(`${from}T12:00`);
  if (months) d.setDate(1);
  for (; iso(d) <= today(); months ? d.setMonth(d.getMonth() + 1) : d.setDate(d.getDate() + 1)) {
    const key = iso(d).slice(0, months ? 7 : 10);
    list.push({ key, name: d.toLocaleDateString(locale(), months ? { month: "long", year: "numeric" } : { weekday: "short", day: "numeric", month: "long" }), short: months ? d.toLocaleDateString(locale(), { month: "short" }) : String(d.getDate()), used: used.filter((u) => u.day.startsWith(key)) });
  }
  return list;
}

function Days({ used, from, cost }: { used: Used[]; from: string; cost: boolean }) {
  const [on, setOn] = useState<string | null>(null);
  const all = bars(used, from).map((b) => ({ ...b, ...sum(b.used) })), of = (b: (typeof all)[number]) => (cost ? b.cost ?? 0 : b.tokens);
  const most = all.reduce((a, b) => (of(b) > of(a) ? b : a)), told = all.find((b) => b.key === on) ?? most;
  return (
    <div onPointerLeave={() => setOn(null)}>
      <p className="mb-3 text-[13px] text-ink-2">{of(most) ? <><span className="font-medium text-ink">{count(told.tokens)} tokens, {dollars(told.cost)}</span> <span translate="no">{told.name}</span>{told === most && !on ? ", the most so far" : ""}</> : "Nothing recorded in this period yet"}</p>
      <div className="flex h-48 items-end gap-[3px]" role="list" aria-label="Day by day">
        {all.map((b) => (
          <div key={b.key} role="listitem" aria-label={`${b.name}: ${count(b.tokens)} tokens, ${dollars(b.cost)}`} onPointerEnter={() => setOn(b.key)} className="bill-day flex h-full min-w-0 flex-1 items-end" data-on={told === b && !!on} data-today={today().startsWith(b.key)}>
            <i style={{ height: of(b) ? `max(3px, ${(of(b) / of(most)) * 100}%)` : 0 }} />
          </div>
        ))}
      </div>
      <div className="mt-1.5 flex gap-[3px] text-[12px] text-ink-3" aria-hidden translate="no">{all.map((b) => <span key={b.key} className="min-w-0 flex-1 whitespace-nowrap text-center">{b.short}</span>)}</div>
    </div>
  );
}

export function TokensPage() {
  const [busy, setBusy] = useState(true), [first, setFirst] = useState(true), [days, setDays] = useState<0 | 1 | 7 | 30>(0), [view, setView] = useState<0 | 1>(0), [said, setSaid] = useState<{ text: string; ok: boolean } | null>(null);
  const { data, error } = usePolled(api.tokens, "tokens", busy ? 700 : 15_000);
  // Short breaths while it is still counting.
  useEffect(() => { if (data) { setBusy(data.busy); if (!data.busy) setFirst(false); } }, [data]);
  if (!data) return error ? <Pane><p role="alert">{error}</p></Pane> : null;

  const from = days ? back(days - 1) : data.used[0]?.day ?? today();
  const used = data.used.filter((u) => u.day >= from), all = sum(used);
  const byTool = TOOLS.map((tool) => ({ ...tool, ...sum(used.filter((u) => u.tool === tool.id)), ever: data.used.some((u) => u.tool === tool.id) }));
  const models = Object.values(Object.groupBy(used, (u) => `${u.tool} ${u.model}`)).map((list) => ({ tool: TOOLS.find((x) => x.id === list![0].tool)!, model: list![0].model, ...sum(list!) })).sort((a, b) => (b.cost ?? 0) - (a.cost ?? 0) || b.tokens - a.tokens);
  const add = () => api.addChats().then((n) => n != null && setSaid({ text: `${whole(n)} messages counted`, ok: true }), (e) => setSaid({ text: String(e), ok: false }));

  return (
    <>
      <Pane>
        <div className="mb-5 flex flex-wrap items-start justify-between gap-4">
          <div className="flex flex-wrap gap-x-14 gap-y-4">
            <div>
              <p className="text-ink-2">Tokens used</p>
              <p className="font-display text-[64px] font-semibold leading-none tracking-[-0.035em] tabular-nums" title={whole(all.tokens)}><Rolling value={all.tokens} format={count} /></p>
            </div>
            <div>
              <p className="text-ink-2">Cost at API prices</p>
              <p className="font-display text-[64px] font-semibold leading-none tracking-[-0.035em] tabular-nums"><Rolling value={all.cost} format={dollars} /></p>
            </div>
          </div>
          <Segments label="Period" options={[...PERIODS]} value={days} onChange={setDays} />
        </div>
        {all.tokens > 0 && (
          <div className="rail" role="img" aria-label={byTool.filter((x) => x.tokens).map((x) => `${x.name}: ${count(x.tokens)}`).join(", ")}>
            {byTool.filter((x) => x.tokens).map((x, i, shown) => (
              <div key={x.id} className="part" style={{ flexGrow: Math.max(0.02, x.tokens / all.tokens), "--tone": x.tone, ...(shown[i + 1] && { "--next": shown[i + 1].tone }) } as CSSProperties}><b aria-hidden translate="no">{Math.round((x.tokens / all.tokens) * 100)}%</b></div>
            ))}
            <div className="current" aria-hidden />
          </div>
        )}
        <p className="mt-4 max-w-[95ch] text-[13px] text-ink-2">This is what the same tokens would cost through the API. With a subscription like Claude Max or ChatGPT Plus you pay its fixed price, not this.{all.unpriced > 0 ? ` ${count(all.unpriced)} tokens are of models without a public price, so they are not in the cost.` : ""}</p>
        {first && data.busy && <p role="status" className="mt-3 text-[13px]">Counting the sessions on this PC…</p>}
        {data.error && <p role="alert" className="mt-3">{data.error}</p>}
      </Pane>

      <div className="grid grid-cols-2 gap-5 xl:grid-cols-4">
        {byTool.map((x) => (
          <Stat key={x.id} name={x.name} icon={x.icon} tone={x.tone} value={x.ever ? count(x.tokens) : "–"} note={x.ever ? `${dollars(x.cost)}, ${whole(x.calls)} ${x.chat ? "messages" : "answers"}` : x.chat ? "Waits for your chat file" : "No sessions on this PC"}>
            {x.chat && x.ever && <div className="mt-2"><Tag source="estimated" /></div>}
          </Stat>
        ))}
      </div>

      <Pane title="Over time" side={<Segments label="What the bars show" options={[{ label: "Tokens", ms: 0 }, { label: "Cost", ms: 1 }]} value={view} onChange={setView} />}>
        <Days used={used} from={from} cost={view === 1} />
      </Pane>

      {models.length > 0 && (
        <Pane title="By model">
          <table className="selectable w-full">
            <thead className="text-left text-[13px] text-ink-3"><tr><th className="pb-2 font-normal">Model</th><th className="pb-2 text-right font-normal">Sent</th><th className="pb-2 text-right font-normal">From the cache</th><th className="pb-2 text-right font-normal">Received</th><th className="pb-2 text-right font-normal">All tokens</th><th className="pb-2 text-right font-normal">Cost</th></tr></thead>
            <tbody>{models.map((m) => (
              <tr key={`${m.tool.id} ${m.model}`} className="row border-t border-edge">
                <td className="py-2"><span className="mr-2.5 inline-block size-2.5 rounded-full" style={{ background: m.tool.tone }} aria-hidden /><span className="font-medium" translate="no">{m.model || "–"}</span><span className="ml-2 text-[13px] text-ink-2">{m.tool.name}</span></td>
                {[m.input, m.read, m.output].map((n, i) => <td key={i} className="text-right tabular-nums text-ink-2" title={whole(n)}>{count(n)}</td>)}
                <td className="text-right font-medium tabular-nums" title={whole(m.tokens)}>{count(m.tokens)}</td>
                <td className="text-right font-medium tabular-nums">{m.cost == null ? <span className="text-[13px] font-normal text-ink-2">No public price</span> : dollars(m.cost)}</td>
              </tr>
            ))}</tbody>
          </table>
        </Pane>
      )}

      <Pane title="Your normal chats" side={<button className="button main press flex items-center gap-2" onClick={() => void add()}><FileUp size={16} aria-hidden />Choose the file</button>}>
        <p className="max-w-[95ch] text-ink-2">Chats on the website and in the apps leave no count on this PC. Ask for your data there and save the ZIP file in Downloads. It is found and counted by itself, or you choose it here. It stays on this PC, and only the length of each message is kept.</p>
        <ul className="mt-3 space-y-1.5">{TOOLS.filter((x) => x.chat).map((x) => <li key={x.id} className="flex items-center gap-2.5"><span className="size-2.5 rounded-full" style={{ background: x.tone }} aria-hidden />{x.chat}</li>)}</ul>
        {said && <p role={said.ok ? "status" : "alert"} className="mt-3 font-medium">{said.text}</p>}
        <p className="mt-4 max-w-[95ch] text-[13px] text-ink-3">These files have no token counts, so chats are estimated at one token for four letters, each message once. The real use was higher, because a chat is sent again with every question.</p>
      </Pane>
    </>
  );
}
