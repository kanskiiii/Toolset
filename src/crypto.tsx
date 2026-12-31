import { ArrowDown, ArrowUp, ChevronLeft, ChevronRight, Coins, Globe, Layers, Star, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useEffect, useId, useMemo, useState, type CSSProperties } from "react";
import { api, usePolled, type Coin, type Settings } from "./api";
import { fixed, locale } from "./lang";
import { SortHead } from "./network";
import type { PageProps } from "./pages";
import { AppMark, Fact, Pane, Segments, Shade, Stat } from "./ui";

const PAGE = 100;
/** Small coins cost a tiny part of a cent, so they get as many digits as they need. */
export function price(v: number | null, cfg: Settings) {
  if (v == null) return "–";
  const size = Math.abs(v), digits = size === 0 || size >= 1 ? 2 : Math.min(14, 3 - Math.floor(Math.log10(size)));
  return new Intl.NumberFormat(locale(), { style: "currency", currency: cfg.currency, minimumFractionDigits: 2, maximumFractionDigits: digits }).format(v);
}
const short = (v: number | null, cfg?: Settings) => (v == null ? "–" : new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 2, ...(cfg && { style: "currency", currency: cfg.currency }) }).format(v));

/** The coin's own logo, or its first letter when there is none. */
function Logo({ coin }: { coin: Coin }) {
  const [failed, setFailed] = useState(false);
  if (!coin.logo || failed) return <AppMark name={coin.symbol || coin.name} />;
  return <img src={coin.logo} alt="" width={28} height={28} loading="lazy" decoding="async" referrerPolicy="no-referrer" className="size-7 shrink-0 rounded-full" onError={() => setFailed(true)} />;
}

function Change({ v }: { v: number | null }) {
  if (v == null) return <span className="text-ink-3">–</span>;
  const up = v >= 0, Icon = up ? ArrowUp : ArrowDown;
  return <span className="inline-flex items-center gap-0.5 whitespace-nowrap font-medium tabular-nums" style={{ color: `var(${up ? "--good" : "--bad"})` }}><Icon size={13} strokeWidth={3} aria-hidden /><span className="sr-only">{up ? "up" : "down"} </span>{fixed(Math.abs(v), Math.abs(v) < 100 ? 1 : 0)}%</span>;
}

function Line({ points }: { points: number[] | null }) {
  const id = useId();
  if (!points || points.length < 2) return null;
  const low = Math.min(...points), span = Math.max(...points) - low || 1, up = points.at(-1)! >= points[0];
  const tone = `var(${up ? "--good" : "--bad"})`;
  return <svg viewBox="0 0 100 30" preserveAspectRatio="none" className="h-8 w-28 overflow-visible" aria-hidden><Shade id={id} tone={tone} /><polyline className="trace" style={{ "--tone": tone } as CSSProperties} points={points.map((p, i) => `${((i / (points.length - 1)) * 100).toFixed(1)},${(28 - ((p - low) / span) * 26).toFixed(1)}`).join(" ")} fill="none" stroke={`url(#${id}line)`} strokeWidth="2" strokeLinejoin="round" vectorEffect="non-scaling-stroke" /></svg>;
}

const SPANS = [{ label: "Day", ms: 1 }, { label: "Week", ms: 7 }, { label: "Month", ms: 30 }, { label: "3 months", ms: 90 }, { label: "Year", ms: 365 }];
function Graph({ coin, cfg }: { coin: Coin; cfg: Settings }) {
  const [days, setDays] = useState(7), [at, setAt] = useState<number | null>(null);
  const { data, error } = usePolled(() => api.coinDays(coin.id, days), `${coin.id} ${days} ${cfg.currency}`, 180_000);
  const points = data?.data ?? [];
  const drawn = useMemo(() => {
    if (points.length < 2) return null;
    const values = points.map((p) => p[1]), low = Math.min(...values), high = Math.max(...values), span = high - low || 1, from = points[0][0], all = points.at(-1)![0] - from || 1;
    const spot = (p: [number, number]) => [((p[0] - from) / all) * 100, 92 - ((p[1] - low) / span) * 84] as const;
    const line = points.map((p) => spot(p).map((n) => n.toFixed(2)).join(",")).join(" ");
    return { spot, line, low, high, change: (values.at(-1)! / values[0] - 1) * 100 };
  }, [data]);
  const told = at == null ? null : points[at], tone = `var(${(drawn?.change ?? 0) >= 0 ? "--good" : "--bad"})`;
  const move = (e: React.PointerEvent) => {
    const box = e.currentTarget.getBoundingClientRect(), t = points[0][0] + ((e.clientX - box.x) / box.width) * (points.at(-1)![0] - points[0][0]);
    const i = points.findIndex((p) => p[0] >= t);
    setAt(i < 0 ? points.length - 1 : i);
  };
  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
        <p className="text-[13px] text-ink-2">{told ? <><span className="text-[15px] font-semibold text-ink">{price(told[1], cfg)}</span> {new Date(told[0]).toLocaleString(locale(), { day: "numeric", month: "short", year: days > 90 ? "numeric" : undefined, hour: days < 90 ? "2-digit" : undefined, minute: days < 90 ? "2-digit" : undefined })}</> : drawn ? <Change v={drawn.change} /> : ""}</p>
        <Segments label="How far back" options={SPANS} value={days} onChange={(d) => { setAt(null); setDays(d); }} />
      </div>
      <div className="relative h-56 rounded-2xl" style={{ background: "var(--well)" }}>
        {drawn ? (
          <div className="absolute inset-0" onPointerMove={move} onPointerLeave={() => setAt(null)} role="img" aria-label={`Price of ${coin.name}: lowest ${price(drawn.low, cfg)}, highest ${price(drawn.high, cfg)}`}>
            <svg key={`${coin.id} ${days}`} viewBox="0 0 100 100" preserveAspectRatio="none" className="reveal size-full" aria-hidden>
              <Shade id="coin" tone={tone} />
              <polygon points={`0,100 ${drawn.line} 100,100`} fill="url(#coinarea)" /><polyline className="trace" style={{ "--tone": tone } as CSSProperties} points={drawn.line} fill="none" stroke="url(#coinline)" strokeWidth="2.5" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
            </svg>
            {told && <><span className="absolute inset-y-0 w-px" style={{ left: `${drawn.spot(told)[0]}%`, background: "var(--ink-3)" }} aria-hidden /><span className="absolute size-3 rounded-full" style={{ left: `${drawn.spot(told)[0]}%`, top: `${drawn.spot(told)[1]}%`, margin: "-6px 0 0 -6px", background: tone, boxShadow: "0 0 0 2px var(--solid)" }} aria-hidden /></>}
          </div>
        ) : <p className="grid h-full place-items-center px-6 text-center text-ink-2" role="status">{error ?? "Reading the prices…"}</p>}
      </div>
    </div>
  );
}

function Details({ coin, cfg, close }: { coin: Coin; cfg: Settings; close: () => void }) {
  const [amount, setAmount] = useState("1");
  const many = Number(amount.replace(",", "."));
  return (
    <Pane>
      <header className="mb-4 flex flex-wrap items-center gap-4">
        <Logo key={coin.id} coin={coin} />
        <div className="flex-1"><h2 className="text-[19px] font-semibold">{coin.name} <span className="text-[14px] font-normal uppercase text-ink-3">{coin.symbol}</span></h2></div>
        <p className="font-display text-[28px] font-semibold tabular-nums">{price(coin.price, cfg)}</p>
        <button className="map-button press" aria-label="Close" onClick={close}><X size={16} strokeWidth={3} aria-hidden /></button>
      </header>
      <div className="grid gap-6 lg:grid-cols-[1fr_290px]">
        <Graph coin={coin} cfg={cfg} />
        <dl>
          <Fact label="Highest today">{price(coin.high, cfg)}</Fact><Fact label="Lowest today">{price(coin.low, cfg)}</Fact>
          <Fact label="Highest ever">{price(coin.best, cfg)}</Fact>{coin.best_at && <Fact label="That was on">{new Date(coin.best_at).toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" })}</Fact>}
          <Fact label="All together">{short(coin.cap, cfg)}</Fact><Fact label="Traded in a day">{short(coin.volume, cfg)}</Fact>
          <Fact label="Coins that exist">{short(coin.supply)}{coin.most ? ` of ${short(coin.most)}` : ""}</Fact>
          <label className="mt-3 flex items-center gap-2 border-t border-edge pt-3"><input className="field selectable" style={{ width: 90 }} inputMode="decimal" value={amount} aria-label="How many coins" onChange={(e) => setAmount(e.target.value)} /><span className="uppercase text-ink-2">{coin.symbol}</span><span className="ml-auto text-right font-semibold tabular-nums">{Number.isFinite(many) && coin.price != null ? price(many * coin.price, cfg) : "–"}</span></label>
        </dl>
      </div>
    </Pane>
  );
}

type Sort = "rank" | "name" | "price" | "hour" | "day" | "week" | "cap";
const least = -Infinity;
const ORDER: Record<Sort, (a: Coin, b: Coin) => number> = {
  rank: (a, b) => (a.rank ?? 1e9) - (b.rank ?? 1e9), name: (a, b) => a.name.localeCompare(b.name), price: (a, b) => (b.price ?? least) - (a.price ?? least), hour: (a, b) => (b.hour ?? least) - (a.hour ?? least),
  day: (a, b) => (b.day ?? least) - (a.day ?? least), week: (a, b) => (b.week ?? least) - (a.week ?? least), cap: (a, b) => (b.cap ?? 0) - (a.cap ?? 0),
};

export function CryptoPage({ cfg, save }: PageProps) {
  const [page, setPage] = useState(1), [own, setOwn] = useState(0), [typed, setTyped] = useState(""), [find, setFind] = useState(""), [sort, setSort] = useState<Sort>("rank"), [open, setOpen] = useState<Coin | null>(null);
  // Every question counts towards the source's limit, so it waits until the typing stops.
  useEffect(() => { const id = setTimeout(() => setFind(typed.trim()), 500); return () => clearTimeout(id); }, [typed]);
  const stars = cfg.coins, key = find.length > 1 ? `find ${find}` : own ? `own ${stars.join()}` : `page ${page}`;
  const { data: market } = usePolled(api.coinMarket, `market ${cfg.currency}`, 300_000);
  const { data, error } = usePolled(() => (find.length > 1 ? api.findCoins(find) : own ? api.coinsOf(stars) : api.coins(page)).then((a) => ({ ...a, key })), `${key} ${cfg.currency}`, 62_000);
  // The answer to the question before is still there for a moment.
  const here = data?.key === key ? data : null;
  const list = useDeferredValue(useMemo(() => (here?.data ?? []).toSorted(ORDER[sort]), [here, sort]));
  const shown = open && ((here?.data ?? []).find((c) => c.id === open.id) ?? open);
  const all = market?.data.coins ?? 0, last = Math.max(1, Math.ceil(all / PAGE));
  const star = (c: Coin) => save({ coins: stars.includes(c.id) ? stars.filter((s) => s !== c.id) : [...stars, c.id].slice(-100) });
  const plain = !own && find.length < 2;
  return (
    <>
      <div className="grid grid-cols-2 gap-5 lg:grid-cols-4">
        <Stat name="All coins together" icon={Globe} tone="#1c7fd6" value={short(market?.data.cap ?? null, cfg)} note={<Change v={market?.data.change ?? null} />} />
        <Stat name="Traded in a day" icon={Coins} tone="#0f8a5f" value={short(market?.data.volume ?? null, cfg)} />
        <Stat name="Bitcoin's share" icon={Layers} tone="#e07a10" value={market ? `${fixed(market.data.bitcoin ?? 0, 1)}%` : "–"} note={market && `Ethereum ${fixed(market.data.ether ?? 0, 1)}%`} />
        <Stat name="Cryptocurrencies" icon={Star} tone="#8a45c8" value={all ? all.toLocaleString(locale()) : "–"} note={`${stars.length} with your star`} />
      </div>
      <AnimatePresence initial={false}>{shown && <motion.div key="details" initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden"><Details key={shown.id} coin={shown} cfg={cfg} close={() => setOpen(null)} /></motion.div>}</AnimatePresence>
      <Pane title={find.length > 1 ? `Found for “${find}”` : own ? "With your star" : "Every cryptocurrency"} side={<Segments label="Which coins" options={[{ label: "All", ms: 0 }, { label: "Your stars", ms: 1 }]} value={own} onChange={(o) => { setOwn(o); setTyped(""); setFind(""); }} />}>
        <input className="field selectable mb-4 max-w-80" type="search" placeholder="Find a coin by name or symbol" aria-label="Find a coin by name or symbol" value={typed} onChange={(e) => setTyped(e.target.value)} />
        {(here?.problem || (error && !here)) && <p role="alert" className="mb-3">{here?.problem ?? error}. {here && "These are the last prices that were read."}</p>}
        <table className="w-full">
          <thead className="text-left text-[13px] text-ink-3"><tr><th className="w-9" /><SortHead id="rank" className="w-12" {...{ sort, setSort }}>Rank</SortHead><SortHead id="name" {...{ sort, setSort }}>Name</SortHead><SortHead id="price" className="text-right" {...{ sort, setSort }}>Price</SortHead><SortHead id="hour" className="text-right" {...{ sort, setSort }}>1 hour</SortHead><SortHead id="day" className="text-right" {...{ sort, setSort }}>24 hours</SortHead><SortHead id="week" className="text-right" {...{ sort, setSort }}>7 days</SortHead><SortHead id="cap" className="hidden text-right xl:table-cell" {...{ sort, setSort }}>All together</SortHead><th className="pb-2 pl-5 font-normal">Last week</th></tr></thead>
          <tbody>{list.map((c) => (
            <tr key={c.id} className="coin row border-t border-edge" aria-selected={open?.id === c.id}>
              <td><button className="press grid size-8 place-items-center rounded-lg" aria-pressed={stars.includes(c.id)} aria-label={`Star ${c.name}`} onClick={() => void star(c)}><Star size={16} aria-hidden style={stars.includes(c.id) ? { fill: "#ffc23d", color: "#ffc23d" } : { color: "var(--ink-3)" }} /></button></td>
              <td className="tabular-nums text-ink-3">{c.rank ?? "–"}</td>
              <td className="max-w-0" style={{ width: "26%" }}><button className="press near flex w-full items-center gap-3 rounded-lg px-1 py-1.5 text-left" style={{ transformOrigin: "left" } as CSSProperties} onClick={() => setOpen(open?.id === c.id ? null : c)}><Logo coin={c} /><span className="min-w-0"><span className="block truncate font-medium">{c.name}</span><span className="block text-[12px] uppercase leading-tight text-ink-3">{c.symbol}</span></span></button></td>
              <td className="text-right font-medium tabular-nums">{price(c.price, cfg)}</td><td className="text-right"><Change v={c.hour} /></td><td className="text-right"><Change v={c.day} /></td><td className="text-right"><Change v={c.week} /></td><td className="hidden text-right tabular-nums text-ink-2 xl:table-cell">{short(c.cap, cfg)}</td><td className="pl-5"><Line points={c.line} /></td>
            </tr>
          ))}</tbody>
        </table>
        {!list.length && <p className="py-8 text-center text-ink-2" role="status">{!here ? (error ? "" : "Reading the prices…") : own ? "Press the star beside a coin to keep it here." : "No coin has that name."}</p>}
        {plain && <div className="mt-5 flex items-center justify-center gap-3">
          <button className="button press" aria-label="Earlier" disabled={page <= 1} onClick={() => setPage(page - 1)}><ChevronLeft size={17} aria-hidden /></button>
          <span className="tabular-nums text-ink-2">Page {page} of {last}</span>
          <button className="button press" aria-label="Later" disabled={page >= last} onClick={() => setPage(page + 1)}><ChevronRight size={17} aria-hidden /></button>
        </div>}
        <p className="mt-4 max-w-[100ch] text-[13px] text-ink-3">Prices come from CoinGecko, read again every minute while this page is open. CoinGecko sees your IP address and which coins you look at. The currency is the one in Settings. This only shows prices: it can't buy or sell, and it isn't advice.</p>
      </Pane>
    </>
  );
}
