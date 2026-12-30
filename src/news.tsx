import { Bot, Bug, DatabaseZap, ExternalLink, Fish, KeyRound, Newspaper, RefreshCw, type LucideIcon } from "lucide-react";
import { useDeferredValue, useEffect, useMemo, useState, type CSSProperties } from "react";
import { api, usePolled, type Leak } from "./api";
import { locale } from "./lang";
import { Pane } from "./ui";

/** Each site keeps its colour everywhere on the page. */
const TONES: Record<string, string> = {
  "TechCrunch": "#0f9d58", "The Verge": "#7a3cff", "Ars Technica": "#ff5a1f", "The Decoder": "#1c7fd6", "MIT Technology Review": "#d6455d",
  "OpenAI": "#10a37f", "Google": "#4285f4", "Google DeepMind": "#0a8fb0", "Hugging Face": "#d9950c", "Hacker News": "#e06f1a",
  "BleepingComputer": "#1c7fd6", "The Hacker News": "#4a5af0", "Krebs on Security": "#a87408", "SecurityWeek": "#0f8a5f", "Dark Reading": "#8a4ad6", "The Record": "#d63a5c",
  "DataBreaches": "#c2572f", "The Register": "#d42a2a", "Help Net Security": "#0a9a86", "CyberScoop": "#0a8fb0",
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

/** An AI story counts as an attack only when it also speaks of one. */
const AI = /\b(AI|LLMs?|GPT|ChatGPT|OpenAI|Anthropic|Claude|Gemini|Copilot|[Dd]eepfakes?|[Cc]hatbots?|[Aa]gentic)\b/;
const ATTACK = /attack|hack|breach|exploit|stole|steal|theft|malicious|malware|intru|hijack|scam|phish|fraud|deepfake|jailbreak|prompt injection|threat actor/i;
/** What a story is about, by the words in it. One can be about several. */
const KINDS: { name: string; icon: LucideIcon; tone: string; fits: (text: string) => boolean }[] = [
  { name: "Leaks", icon: DatabaseZap, tone: "#d6455d", fits: (t) => /\b(breach(es|ed)?|leak(s|ed)?|hacked|stolen|data theft|exposed|exfiltrat\w+)\b/i.test(t) },
  { name: "Ransomware", icon: KeyRound, tone: "#d9780c", fits: (t) => /ransom|extort/i.test(t) },
  { name: "AI attacks", icon: Bot, tone: "#7a5cf0", fits: (t) => AI.test(t) && ATTACK.test(t) },
  { name: "Holes to patch", icon: Bug, tone: "#0a9a86", fits: (t) => /CVE-\d|zero-day|0-day|vulnerabilit|flaws?\b|exploit|patch/i.test(t) },
  { name: "Scams and malware", icon: Fish, tone: "#1c7fd6", fits: (t) => /phish|scam|malware|trojan|stealer|spyware|botnet|backdoor|fraud/i.test(t) },
];

function Leaks({ leaks, open }: { leaks: Leak[]; open: (link: string) => void }) {
  return (
    <Pane title="Newest confirmed leaks" side={<button className="button press flex items-center gap-2" onClick={() => open("https://haveibeenpwned.com/")}><ExternalLink size={15} aria-hidden />Check my email address</button>}>
      <ul className="grid gap-3 md:grid-cols-2 lg:grid-cols-3">
        {leaks.slice(0, 6).map((l) => {
          const bad = l.what.filter((w) => /password|credit card|bank|payment|driver|passport|government|social security/i.test(w));
          return (
            <li key={l.link} className="flex" style={{ "--tone": bad.length ? "#d6455d" : "#7a5cf0" } as CSSProperties}><button className="leak press" onClick={() => open(l.link)}>
              <span className="font-display text-[17px] font-semibold leading-tight" translate="no">{l.name}</span>
              <span><b className="text-[24px] font-semibold tabular-nums" translate="no">{new Intl.NumberFormat(locale(), { notation: "compact", maximumFractionDigits: 1 }).format(l.accounts)}</b> <span className="text-[13px] text-ink-2">accounts</span></span>
              <span className="flex flex-wrap gap-1.5">{[...bad, ...l.what.filter((w) => !bad.includes(w))].slice(0, 4).map((w) => <small key={w} data-bad={bad.includes(w) || undefined}>{w}</small>)}{l.what.length > 4 && <small>{`${l.what.length - 4} more`}</small>}</span>
              <span className="mt-auto text-[12px] text-ink-3">Happened on <span translate="no">{new Date(`${l.happened}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "long", year: "numeric" })}</span></span>
            </button></li>
          );
        })}
      </ul>
      <p className="mt-4 text-[13px] text-ink-3">From Have I Been Pwned, which checks each leak before it is listed. If a site you use is here, change its password, also everywhere else you used the same one. You type your address on their site, never in this app.</p>
    </Pane>
  );
}

export const NewsPage = () => <Board />;
export const AttacksPage = () => <Board attacks />;

function Board({ attacks = false }: { attacks?: boolean }) {
  // Short breaths while the sites are still answering.
  const [busy, setBusy] = useState(true), [kind, setKind] = useState<string | null>(null);
  const { data, error } = usePolled(() => api.news(attacks), attacks ? "attacks" : "news", busy ? 600 : 60_000), remember = attacks ? "attacks" : "news";
  useEffect(() => { if (data) setBusy(data.busy); }, [data]);
  const [site, setSite] = useState<string | null>(null), [typed, setTyped] = useState(""), [problem, setProblem] = useState<string | null>(null), [many, setMany] = useState(40);
  // What came since the last visit is marked, and stays marked until the page is left.
  const [seen] = useState(() => Number(localStorage.getItem(remember)) || 0);
  useEffect(() => { if (data?.at) localStorage.setItem(remember, String(data.at)); }, [data?.at]);
  const wanted = useDeferredValue(typed).trim().toLowerCase(), now = Date.now();
  const all = data?.stories ?? [];
  const sites = useMemo(() => [...new Set(all.map((s) => s.site))].sort(), [data]);
  const about = KINDS.find((k) => k.name === kind)?.fits;
  const found = all.filter((s) => (!about || about(`${s.title} ${s.about}`)) && (!site || s.site === site) && (!wanted || `${s.title} ${s.about}`.toLowerCase().includes(wanted)));
  const open = (link: string) => void api.openStory(link).then(() => setProblem(null), (e) => setProblem(String(e)));
  if (!data && !error) return null;
  if (!data?.stories.length && !data?.leaks.length) return <Pane><p className="py-10 text-center text-ink-2" role={error ? "alert" : "status"}>{error ?? (data?.busy ? "Asking the news sites…" : "None of the news sites answered. Is this PC online?")}</p></Pane>;
  const fresh = seen ? all.filter((s) => s.at > seen).length : 0;
  // A summary makes a better start than a bare headline.
  const lead = found.slice(0, 6).find((s) => s.about) ?? found[0], rest = found.filter((s) => s !== lead).slice(0, many);
  const groups = Object.entries(Object.groupBy(rest, (s) => day(s.at)));
  return (
    <>
      {all.length > 5 && <div className="wire" aria-hidden><div style={{ animationDuration: "90s" }}>{[0, 1].map((n) => <span key={n}>{all.slice(0, 12).map((s) => <span key={s.link} style={tone(s.site)} translate="no"><i />{s.title}</span>)}</span>)}</div></div>}
      {lead && (
        <button className="pane lead-story press" style={tone(lead.site)} onClick={() => open(lead.link)}>
          <span className="flex flex-wrap items-center gap-3 text-[13px]"><b className="site" translate="no">{lead.site}</b><span className="text-ink-2" translate="no">{ago(lead.at, now)}</span>{seen > 0 && lead.at > seen && <span className="fresh">New</span>}</span>
          <span className="block max-w-[34ch] text-balance font-display text-[34px] font-semibold leading-[1.12]" translate="no">{lead.title}</span>
          {lead.about && <span className="block max-w-[72ch] text-[15px] text-ink-2" translate="no">{lead.about}</span>}
          <span className="flex items-center gap-2 font-medium"><ExternalLink size={15} aria-hidden />Read it in the browser</span>
        </button>
      )}
      {data.leaks.length > 0 && <Leaks leaks={data.leaks} open={open} />}
      <Pane title="Latest" side={<span className="flex items-center gap-2 text-[13px] text-ink-2"><RefreshCw size={13} aria-hidden className={busy ? "animate-spin motion-reduce:animate-none" : undefined} />Read at {new Date(data.at).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" })}{fresh > 0 && `, ${fresh} new since your last visit`}</span>}>
        {attacks && <div className="mb-3 flex flex-wrap items-center gap-2" role="group" aria-label="What about">
          {KINDS.map(({ name, icon: Icon, tone, fits }) => <button key={name} className="bubble press near" aria-pressed={kind === name} onClick={() => setKind(kind === name ? null : name)}><Icon size={15} style={{ color: `color-mix(in oklab, ${tone} 70%, var(--ink))` }} aria-hidden />{name}<span className="tabular-nums text-ink-3" translate="no">{all.filter((s) => fits(`${s.title} ${s.about}`)).length}</span></button>)}
        </div>}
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
              <li key={s.link} style={tone(s.site)}><button className="press" onClick={() => open(s.link)}>
                <span className="w-20 shrink-0 pt-0.5 text-right text-[12px] tabular-nums text-ink-2" translate="no">{ago(s.at, now)}</span><i aria-hidden />
                <span className="min-w-0 flex-1"><span className="block text-[15px] font-medium leading-snug" translate="no">{s.title}{seen > 0 && s.at > seen && <span className="fresh ml-2">New</span>}</span>{s.about && <span className="mt-0.5 line-clamp-2 block text-[13px] text-ink-2" translate="no">{s.about}</span>}</span>
                <span className="site shrink-0 text-[12px]" translate="no">{s.site}</span>
              </button></li>
            ))}</ul>
          </section>
        ))}
        {found.length > many + 1 && <button className="button press" onClick={() => setMany(many + 60)}>Show more</button>}
        <p className="mt-5 text-[13px] text-ink-3">The app asks the sites for their newest headlines after it starts and every hour, and every five minutes while this page is open. They see your IP address, as with any website, and nothing else.{data.silent.length > 0 && ` Not answering right now: ${data.silent.join(", ")}.`}</p>
      </Pane>
    </>
  );
}
