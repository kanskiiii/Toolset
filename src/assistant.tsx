import { Cpu, KeyRound, Send, Square } from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { api, usePolled, type Answer, type Brain } from "./api";
import { locale } from "./lang";
import { ChatGpt, Claude } from "./logos";
import type { PageProps } from "./pages";
import { Pane, Segments, useConfirm } from "./ui";

const BRAINS: { id: Brain; name: string; maker: string; model: string }[] = [
  { id: "local", name: "On this PC", maker: "", model: "" },
  { id: "claude", name: "Claude", maker: "Anthropic", model: "claude" },
  { id: "chatgpt", name: "ChatGPT", maker: "OpenAI", model: "gpt" },
];
/** The model the app suggests, and what each paid one is good for. The ids are the ones in assistant.rs. */
const SUGGESTED = "qwen3.5:4b";
const MODELS = {
  claude: [["claude-opus-5-6", "Opus 5.6, the smartest"], ["claude-sonnet-5-6", "Sonnet 5.6, half the price"], ["claude-haiku-5-5", "Haiku 5.5, the cheapest"]],
  chatgpt: [["gpt-6.3-astra", "GPT-6.3 Astra, the smartest"], ["gpt-6.2-sol", "GPT-6.2 Sol, a quarter of the price"], ["gpt-6-luna", "GPT-6 Luna, the cheapest"]],
} as const;
const STARTERS = ["Why is my PC slow?", "Why is my PC hot?", "Is anything wrong with my PC?", "What uses the most memory?", "What should I upgrade first?", "How do I free up drive space?"];

interface Said { mine: boolean; text: string; answer?: Answer; error?: string }

// The talk lives here and not on the page, so it is still there after a look at another page. It is never saved.
let talk: { said: Said[]; busy: boolean } = { said: [], busy: false };
let turn = 0;
const watchers = new Set<() => void>();
const tell = (next: Partial<typeof talk>) => { talk = { ...talk, ...next }; watchers.forEach((w) => w()); };
const watch = (w: () => void) => { watchers.add(w); return () => void watchers.delete(w); };
const last = (change: Partial<Said>) => tell({ said: talk.said.map((s, i) => (i === talk.said.length - 1 ? { ...s, ...change } : s)) });

async function send(text: string) {
  const mine = ++turn;
  // A failed answer and its question are not part of what the model hears next.
  const before = talk.said.filter((s, i, all) => !(s.error && !s.text) && !(s.mine && all[i + 1]?.error && !all[i + 1].text)).map(({ mine, text }) => ({ mine, text }));
  tell({ said: [...talk.said, { mine: true, text }, { mine: false, text: "" }], busy: true });
  try {
    const answer = await api.ask([...before, { mine: true, text }], (more) => mine === turn && last({ text: talk.said.at(-1)!.text + more }));
    if (mine === turn) last({ answer });
  } catch (e) {
    if (mine === turn) last({ error: String(e) });
  }
  if (mine === turn) tell({ busy: false });
}

function stop() {
  turn++;
  void api.stopAnswer();
  last({ error: "Stopped" });
  tell({ busy: false });
}

const dollars = (n: number) => new Intl.NumberFormat(locale(), { style: "currency", currency: "USD", currencyDisplay: "narrowSymbol", maximumSignificantDigits: 2 }).format(n);
const bold = (line: string) => line.split(/\*\*(.+?)\*\*/).map((part, i) => (i % 2 ? <b key={i}>{part}</b> : part));

/** Paragraphs, lists and bold words. Everything else in an answer stays plain text, links too. */
function Words({ text }: { text: string }) {
  const blocks: { list: boolean; lines: string[] }[] = [];
  for (const line of text.split("\n").map((l) => l.trim().replace(/^#+ /, "")).filter((l) => l && !/^[-*•]$/.test(l))) {
    const item = /^([-*•]|\d+[.)]) /.test(line), at = blocks.at(-1);
    if (item && at?.list) at.lines.push(line);
    else blocks.push({ list: item, lines: [line] });
  }
  return blocks.map((b, i): ReactNode => (b.list
    ? <ul key={i} className="space-y-1">{b.lines.map((l, k) => { const [, mark, rest] = l.match(/^(\S+) (.*)$/)!; return <li key={k} className="flex gap-2.5"><span className="shrink-0 text-ink-3 tabular-nums" aria-hidden>{/\d/.test(mark) ? mark : "•"}</span><span>{bold(rest)}</span></li>; })}</ul>
    : <p key={i}>{bold(b.lines[0])}</p>));
}

export function AssistantPage({ cfg, save }: PageProps) {
  const { said, busy } = useSyncExternalStore(watch, () => talk);
  const [tries, setTries] = useState(0), [fast, setFast] = useState(true), [text, setText] = useState(""), [note, setNote] = useState<string | null>(null);
  const [key, setKey] = useState(""), [saving, setSaving] = useState(false), [load, setLoad] = useState<{ done: number; total: number } | null>(null), [seen, setSeen] = useState<string | null>(null);
  const { data } = usePolled(api.assistant, tries, fast ? 3000 : 20_000);
  const [ask, dialog] = useConfirm();
  const end = useRef<HTMLDivElement>(null), field = useRef<HTMLTextAreaElement>(null);

  const mine = cfg.ask, brain = BRAINS.find((b) => b.id === mine.with)!, local = brain.id === "local";
  const has = data?.models?.some((m) => m.name === mine.local);
  const ready = !!data && (brain.id === "local" ? !!has : data[brain.id]);
  useEffect(() => setFast(!ready), [ready]);
  // The health check takes seconds, so it is done by the time someone has typed a question.
  useEffect(() => { if (ready) void api.readings().catch(() => {}); }, [ready]);
  // In braces: newer browsers give a promise back, and React would take it for a clean-up.
  useEffect(() => { end.current?.scrollIntoView({ block: "nearest" }); }, [said]);
  const again = () => setTries((n) => n + 1);
  const choose = (change: Partial<typeof mine>) => { setNote(null); void save({ ask: { ...mine, ...change } }).then(setNote); };

  const go = (question = text) => {
    if (!question.trim() || busy || !ready) return;
    setText("");
    void send(question.trim());
    field.current?.focus();
  };
  const setup = () => ask({
    title: "Get Ollama?",
    body: <><p>Ollama is a free, open program that runs AI models on your own PC. Windows' package manager downloads it from its authors and checks it. It needs about 4 GB of space, and the model after it 4 GB more.</p><p className="mt-2">Ollama stays by the clock and starts with Windows, which you can turn off in Windows' settings. You can remove it there too.</p></>,
    action: "Get Ollama",
    run: async () => { await api.setupOllama(); again(); },
  });
  const act = (what: Promise<unknown>) => { setNote(null); setSaving(true); void what.then(() => { setKey(""); again(); }, (e) => setNote(String(e))).finally(() => setSaving(false)); };
  const get = () => {
    setNote(null);
    setLoad({ done: 0, total: 0 });
    void api.loadModel((done, total) => setLoad({ done, total })).then(() => { choose({ local: SUGGESTED }); again(); }, (e) => setNote(String(e))).finally(() => setLoad(null));
  };

  const options = local ? (data?.models ?? []).map((m) => [m.name, m.name] as const) : MODELS[brain.id as "claude" | "chatgpt"];
  const problem = note && <p role="alert" className="mt-3 font-medium">{note}</p>;
  const gb = (b: number) => (b / 1e9).toLocaleString(locale(), { maximumFractionDigits: 1 });

  return (
    <>
      <Pane title="Ask about this PC" side={<Segments label="Who answers" options={BRAINS.map((b, i) => ({ label: b.name, ms: i }))} value={BRAINS.indexOf(brain)} onChange={(i) => !busy && choose({ with: BRAINS[i].id })} />}>
        {data && !ready && (
          <div className="mb-5 rounded-2xl p-4" style={{ background: "var(--well)" }}>
            {local ? (
              !data.installed ? <div className="flex flex-wrap items-center justify-between gap-4"><div><p className="font-medium">Free, private and without an account</p><p className="max-w-[70ch] text-[13px] text-ink-2">The AI runs on your own PC, so your questions never leave it. It needs the free program Ollama and about 8 GB of space.</p></div><button className="button main press" onClick={setup}>Get Ollama</button></div>
              : !data.models ? <div className="flex flex-wrap items-center justify-between gap-4"><p className="font-medium">Ollama isn't running</p><button className="button main press" disabled={saving} onClick={() => act(api.startOllama())}>Start Ollama</button></div>
              : <div className="flex flex-wrap items-center justify-between gap-4">
                  <div className="min-w-0 flex-1">
                    <p className="font-medium">{load ? "Loading the model" : "One more step: the model"}</p>
                    <p className="max-w-[70ch] text-[13px] text-ink-2">{load ? (load.total ? `${gb(load.done)} of ${gb(load.total)} GB` : "Asking Ollama…") : "Qwen 3.5 from Alibaba is free and speaks many languages. It is a download of 4 GB."}</p>
                    {load && <div className="meter mt-3" style={{ "--tone": "var(--down)", "--at": `${load.total ? (load.done / load.total) * 100 : 0}%` } as CSSProperties} data-busy aria-hidden><i /></div>}
                  </div>
                  {load ? <button className="button press" onClick={() => void api.stopModel()}>Stop</button> : <div className="flex items-center gap-3">{options.length > 0 && <select className="field" aria-label="Model" value="" onChange={(e) => choose({ local: e.target.value })}><option value="" disabled>Use one you have</option>{options.map(([id]) => <option key={id} value={id} translate="no">{id}</option>)}</select>}<button className="button main press whitespace-nowrap" onClick={get}>Download the model</button></div>}
                </div>
            ) : (
              <form onSubmit={(e) => { e.preventDefault(); act(api.setKey(brain.id, key)); }}>
                <p className="font-medium">{`Add your key from ${brain.maker}`}</p>
                <p className="max-w-[85ch] text-[13px] text-ink-2">{`Your questions and the readings below then go to ${brain.maker}, and each answer costs you a little. The app shows how much. A subscription doesn't cover this.`}</p>
                <div className="mt-3 flex flex-wrap gap-3">
                  <input className="field min-w-60 flex-1" type="password" autoComplete="off" spellCheck={false} aria-label="Key" placeholder="sk-…" value={key} onChange={(e) => setKey(e.target.value)} />
                  <button className="button main press" disabled={saving || !key.trim()}>{saving ? "Checking…" : "Save the key"}</button>
                  <button type="button" className="button press flex items-center gap-2" onClick={() => void api.openKeyPage(brain.id).catch((e) => setNote(String(e)))}><KeyRound size={16} aria-hidden />Get a key</button>
                </div>
              </form>
            )}
            {problem}
          </div>
        )}

        {said.length === 0 ? (
          <div className="grid grid-cols-2 gap-3 xl:grid-cols-3">
            {STARTERS.map((q) => <button key={q} className="button press py-3 text-left" disabled={!ready} onClick={(e) => go(e.currentTarget.textContent!)}>{q}</button>)}
          </div>
        ) : (
          <div className="selectable space-y-4" role="log" aria-label="Conversation" aria-busy={busy}>
            {said.map((s, i) => (s.mine
              ? <p key={i} className="asked ml-auto w-fit max-w-[70ch] whitespace-pre-wrap rounded-2xl rounded-br-md px-4 py-2.5" translate="no">{s.text}</p>
              : <div key={i} className="max-w-[80ch]">
                  {s.text ? <div className="space-y-2.5 leading-relaxed" translate="no"><Words text={s.text} /></div> : !s.error && <p role="status" className="thinking text-ink-2">Reading your PC…</p>}
                  {s.error && <p role="alert" className="mt-1 text-[13px] font-medium">{s.error}</p>}
                  {s.answer?.cut && <p className="mt-2 text-[13px] text-ink-2">The answer was too long and ends here.</p>}
                  {s.answer && <p className="mt-2 text-[12px] text-ink-3"><span translate="no">{s.answer.model}</span>{s.answer.cost == null ? "" : <span>{`, about ${dollars(s.answer.cost)}`}</span>}</p>}
                </div>))}
            <div ref={end} />
          </div>
        )}

        <form className="mt-5 flex items-end gap-3" onSubmit={(e) => { e.preventDefault(); go(); }}>
          <textarea ref={field} className="field flex-1 resize-none" rows={Math.min(5, text.split("\n").length)} maxLength={2000} aria-label="Your question" placeholder="Ask anything about this PC" value={text} disabled={!ready} onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); go(); } }} />
          {busy ? <button type="button" className="button press flex items-center gap-2" onClick={stop}><Square size={15} aria-hidden />Stop</button> : <button className="button main press flex items-center gap-2" disabled={!ready || !text.trim()}><Send size={15} aria-hidden />Ask</button>}
        </form>
        <div className="mt-3 flex flex-wrap items-center justify-between gap-3 text-[13px] text-ink-2">
          <p className="flex items-center gap-2">{local ? <Cpu size={16} aria-hidden /> : brain.id === "claude" ? <Claude size={18} /> : <ChatGpt size={18} />}<span><span>{local ? "Answers on this PC. Nothing is sent anywhere." : `Your question and the readings go to ${brain.maker}.`}</span>{" "}<span>AI can be wrong, so check before you change something important.</span></span></p>
          {said.length > 0 && <button className="button press" disabled={busy} onClick={() => tell({ said: [] })}>Start over</button>}
        </div>
        {ready && problem}
      </Pane>

      {ready && (
        <Pane title="Who answers">
          <div className="flex flex-wrap items-center gap-3">
            <select className="field max-w-90" aria-label="Model" value={mine[brain.id]} disabled={busy} onChange={(e) => choose({ [brain.id]: e.target.value })}>{options.map(([id, name]) => <option key={id} value={id}>{name}</option>)}</select>
            {!local && <button className="button press" disabled={saving || busy} onClick={() => act(api.setKey(brain.id, ""))}>Remove the key</button>}
            <p className="max-w-[80ch] text-[13px] text-ink-2">{local ? "It uses your graphics card while it answers and lets go of it two minutes later. Ask before a game, not during one." : "The key is in Windows' own store for passwords, on this PC only."}</p>
          </div>
        </Pane>
      )}

      <Pane title="What the assistant sees" side={<button className="button press" onClick={() => (seen == null ? void api.readings().then(setSeen, (e) => setSeen(String(e))) : setSeen(null))}>{seen == null ? "Show it" : "Hide it"}</button>}>
        <p className="max-w-[95ch] text-ink-2">Readings of your hardware, the programs that use the most, the health check and how often Windows had which error. No files, websites, addresses, passwords or your name. It can't change anything on this PC. The conversation is gone when you close the app.</p>
        {seen != null && <pre className="selectable mt-4 max-h-96 overflow-auto whitespace-pre-wrap rounded-xl p-4 text-[12px]" style={{ background: "var(--well)" }} translate="no">{seen}</pre>}
      </Pane>
      {dialog}
    </>
  );
}
