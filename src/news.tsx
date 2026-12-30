import { ExternalLink, Newspaper, RefreshCw } from "lucide-react";
import { useDeferredValue, useEffect, useMemo, useState, type CSSProperties } from "react";
import { api, usePolled, type Story } from "./api";
import { locale } from "./lang";
import { Pane } from "./ui";

/** Each site keeps its colour everywhere on the page. */
const TONES: Record<string, string> = {
  "TechCrunch": "#0f9d58", "The Verge": "#7a3cff", "Ars Technica": "#ff5a1f", "The Decoder": "#1c7fd6", "MIT Technology Review": "#d6455d",
  "OpenAI": "#10a37f", "Google": "#4285f4", "Google DeepMind": "#0a8fb0", "Hugging Face": "#d9950c", "Hacker News": "#e06f1a",
};
const tone = (site: string) => ({ "--tone": TONES[site] ?? "var(--accent)" }) as CSSProperties;

/** "5 min. ago" for today, the time of day for older ones. */
function ago(at: number, now: number) {
  const min = Math.round((now - at) / 60_000), say = new Intl.RelativeTimeFormat(locale(), { numeric: "auto", style: "short" });
  return min < 60 ? say.format(-Math.max(0, min), "minute") : min < 60 * 24 ? say.format(-Math.round(min / 60), "hour") : new Date(at).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
}
function day(at: number) {
  const begin = (t: number) => new Date(t).setHours(0, 0, 0, 0), days = Math.round((begin(Date.now()) - begin(at)) / 86_400_000);
  return days <= 1 ? new Intl.RelativeTimeFormat(locale(), { numeric: "auto" }).format(-Math.max(0, days), "day") : new Date(at).toLocaleDateString(locale(), { weekday: "long", day: "numeric", month: "long" });
}

export function NewsPage() {
  const { data, error } = usePolled(api.news, "news", 60_000);
  const [site, setSite] = useState<string | null>(null), [typed, setTyped] = useState(""), [problem, setProblem] = useState<string | null>(null), [many, setMany] = useState(40);
  // What came since the last visit is marked, and stays marked until the page is left.
  const [seen] = useState(() => Number(localStorage.getItem("news")) || 0);
  useEffect(() => { if (data?.at) localStorage.setItem("news", String(data.at)); }, [data?.at]);
  const wanted = useDeferredValue(typed).trim().toLowerCase(), now = Date.now();
  const all = data?.stories ?? [];
  const sites = useMemo(() => [...new Set(all.map((s) => s.site))].sort(), [data]);
  const found = all.filter((s) => (!site || s.site === site) && (!wanted || `${s.title} ${s.about}`.toLowerCase().includes(wanted)));
  const open = (s: Story) => void api.openStory(s.link).then(() => setProblem(null), (e) => setProblem(String(e)));
  if (!data) return <Pane><p className="py-10 text-center text-ink-2" role={error ? "alert" : "status"}>{error ?? "Asking ten news sites…"}</p></Pane>;
  const fresh = seen ? all.filter((s) => s.at > seen).length : 0;
  // A summary makes a better start than a bare headline.
  const lead = found.slice(0, 6).find((s) => s.about) ?? found[0], rest = found.filter((s) => s !== lead).slice(0, many);
  const groups = Object.entries(Object.groupBy(rest, (s) => day(s.at)));
  return (
    <>
      {all.length > 5 && <div className="wire" aria-hidden><div style={{ animationDuration: "90s" }}>{[0, 1].map((n) => <span key={n}>{all.slice(0, 12).map((s) => <span key={s.link} style={tone(s.site)} translate="no"><i />{s.title}</span>)}</span>)}</div></div>}
      {lead && (
        <button className="pane lead-story press" style={tone(lead.site)} onClick={() => open(lead)}>
          <span className="flex flex-wrap items-center gap-3 text-[13px]"><b className="site" translate="no">{lead.site}</b><span className="text-ink-2" translate="no">{ago(lead.at, now)}</span>{seen > 0 && lead.at > seen && <span className="fresh">New</span>}</span>
          <span className="block max-w-[34ch] text-balance font-display text-[34px] font-semibold leading-[1.12]" translate="no">{lead.title}</span>
          {lead.about && <span className="block max-w-[72ch] text-[15px] text-ink-2" translate="no">{lead.about}</span>}
          <span className="flex items-center gap-2 font-medium"><ExternalLink size={15} aria-hidden />Read it in the browser</span>
        </button>
      )}
      <Pane title="Latest" side={<span className="flex items-center gap-2 text-[13px] text-ink-2"><RefreshCw size={13} aria-hidden />Read at {new Date(data.at).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" })}{fresh > 0 && `, ${fresh} new since your last visit`}</span>}>
        <div className="mb-5 flex flex-wrap items-center gap-2">
          <button className="bubble press near" aria-pressed={!site} onClick={() => setSite(null)}><Newspaper size={15} aria-hidden />All</button>
          {sites.map((name) => <button key={name} className="bubble press near" aria-pressed={site === name} onClick={() => setSite(site === name ? null : name)} translate="no"><span className="size-2.5 rounded-full" style={{ background: TONES[name] }} aria-hidden />{name}</button>)}
          <input className="field selectable ml-auto" style={{ maxWidth: 240 }} type="search" placeholder="Find in the news" aria-label="Find in the news" value={typed} onChange={(e) => setTyped(e.target.value)} />
        </div>
        {problem && <p role="alert" className="mb-3">{problem}</p>}
        {!found.length && <p className="py-6 text-center text-ink-2">No story fits.</p>}
        {groups.map(([name, list]) => (
          <section key={name} className="mb-6 last:mb-0">
            <h3 className="mb-2 text-[13px] text-ink-2 first-letter:uppercase" translate="no">{name}</h3>
            <ul className="stories">{list!.map((s) => (
              <li key={s.link} style={tone(s.site)}><button className="press" onClick={() => open(s)}>
                <span className="w-20 shrink-0 pt-0.5 text-right text-[12px] tabular-nums text-ink-2" translate="no">{ago(s.at, now)}</span><i aria-hidden />
                <span className="min-w-0 flex-1"><span className="block text-[15px] font-medium leading-snug" translate="no">{s.title}{seen > 0 && s.at > seen && <span className="fresh ml-2">New</span>}</span>{s.about && <span className="mt-0.5 line-clamp-2 block text-[13px] text-ink-2" translate="no">{s.about}</span>}</span>
                <span className="site shrink-0 text-[12px]" translate="no">{s.site}</span>
              </button></li>
            ))}</ul>
          </section>
        ))}
        {found.length > many + 1 && <button className="button press" onClick={() => setMany(many + 60)}>Show more</button>}
        <p className="mt-5 text-[13px] text-ink-3">While this page is open, the app asks the ten sites for their newest headlines every five minutes. They see your IP address, as with any website, and nothing else.{data.silent.length > 0 && ` Not answering right now: ${data.silent.join(", ")}.`}</p>
      </Pane>
    </>
  );
}
