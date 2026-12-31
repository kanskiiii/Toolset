import { Building2, ChevronRight, Copy, File, Folder, FolderOpen, FolderTree, HardDrive, LayoutGrid, List as ListIcon, RotateCw, ShieldCheck, Square, Trophy, type LucideIcon } from "lucide-react";
import { Fragment, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type PointerEvent, type ReactNode } from "react";
import { api, bytes, type Block, type Ending, type Space } from "./api";
import { KINDS, PLAIN, calm, count, ending, files, lay, rgb, share, type Cell, type Look, type Rect } from "./blocks";
import { City, type Hit } from "./city";
import type { PageProps } from "./pages";
import { Pane, Ring } from "./ui";
import { fixed, t } from "./lang";

type ViewId = "blocks" | "city" | "tree" | "list" | "biggest";
const VIEWS: { id: ViewId; name: string; icon: LucideIcon }[] = [{ id: "blocks", name: "Block map", icon: LayoutGrid }, { id: "city", name: "3D city", icon: Building2 }, { id: "tree", name: "Tree", icon: FolderTree }, { id: "list", name: "List", icon: ListIcon }, { id: "biggest", name: "Biggest files", icon: Trophy }];

const mix = (hex: string, to: number, by: number) => `rgb(${rgb(hex).map((c) => Math.round(c * (1 - by) + to * by)).join(" ")})`;
const made = new Map<string, { light: string; base: string; dark: string }>();
const shade = (c: string) => made.get(c) ?? made.set(c, { light: mix(c, 255, 0.22), base: c, dark: mix(c, 0, 0.2) }).get(c)!;
const FONT = "'Segoe UI Variable Text', 'Segoe UI', sans-serif", DARK = "#0a0c16";

function fit(g: CanvasRenderingContext2D, text: string, room: number) {
  if (g.measureText(text).width <= room) return text;
  let n = Math.floor((text.length * room) / g.measureText(text).width);
  while (n > 0 && g.measureText(`${text.slice(0, n)}…`).width > room) n--;
  return n > 3 ? `${text.slice(0, n)}…` : "";
}

function drawBlocks(g: CanvasRenderingContext2D, cells: Cell[], look: Look) {
  g.textBaseline = "middle";
  for (const { b, x, y, w, h, head, depth, name, solid } of cells) {
    if (!solid) {
      g.globalAlpha = 1;
      g.fillStyle = `rgb(${24 + depth * 10} ${27 + depth * 10} ${44 + depth * 13})`;
      g.beginPath(); g.roundRect(x + 0.5, y + 0.5, w - 1, h - 1, Math.min(7, w / 8, h / 8)); g.fill();
      if (head) {
        g.font = `400 12.5px ${FONT}`;
        const size = t(bytes(b.size)), side = w > 160 ? g.measureText(size).width + 10 : 0;
        if (side) { g.fillStyle = "#c9cfe6"; g.fillText(size, x + w - side + 1, y + head / 2 + 1); }
        g.font = `600 13px ${FONT}`; g.fillStyle = "#fff"; g.fillText(fit(g, name, w - 16 - side), x + 8, y + head / 2 + 1);
      }
      continue;
    }
    const s = shade(look.tint(b)), gap = Math.min(1, w / 8, h / 8), [l, top, wide, high] = [x + gap, y + gap, w - gap * 2, h - gap * 2];
    g.globalAlpha = !look.on || look.on(b) ? 1 : 0.13;
    if (w < 9 || h < 9) { g.fillStyle = s.base; g.fillRect(l, top, wide, high); continue; }
    const shine = g.createLinearGradient(0, top, 0, top + high);
    shine.addColorStop(0, s.light); shine.addColorStop(Math.min(0.5, 26 / high), s.base); shine.addColorStop(1, s.dark);
    g.fillStyle = shine;
    g.beginPath(); g.roundRect(l, top, wide, high, Math.min(6, w / 5, h / 5)); g.fill();
    if (w > 62 && h > 26) {
      const line = w > 190 && h > 84 ? 17 : 13, two = h > line * 3;
      g.fillStyle = DARK;
      g.font = `650 ${line}px ${FONT}`; const title = fit(g, b.what === "small" ? t(name) : name, w - 16); g.fillText(title, x + 8, two ? y + 7 + line / 2 + 1 : y + h / 2 + 0.5);
      if (two && title) { g.font = `450 ${line - 1}px ${FONT}`; g.fillText(fit(g, t(bytes(b.size)), w - 16), x + 8, y + 7 + line * 1.85); }
    }
  }
  g.globalAlpha = 1;
}

const smooth = (p: number) => (p < 0.5 ? 4 * p ** 3 : 1 - (2 - 2 * p) ** 3 / 2);

function Tip({ hit, space, room }: { hit: Hit; space: Space; room: [number, number] }) {
  const { b, trail } = hit.cell;
  return (
    <div className="tip" style={{ left: Math.max(6, Math.min(hit.x + 16, room[0] - 350)), ...(hit.y > room[1] - 170 ? { bottom: room[1] - hit.y + 12 } : { top: hit.y + 18 }) }}>
      <b translate={b.what === "small" ? undefined : "no"} className="block wrap-anywhere text-[15px]">{b.name}</b>
      {trail && <span className="block wrap-anywhere text-ink-2">In {trail.replace(/ › $/, "")}</span>}
      <span className="block tabular-nums"><b>{bytes(b.size)}</b>, {share(b.size, space.root.size)} of this view{b.what !== "file" && `, ${files(b.files)}`}</span>
      {b.length > b.size * 1.05 + 1e6 && <span className="block text-ink-2">{bytes(b.length)} long, but it takes less space here</span>}
      <span className="flex items-center gap-2"><i className="dot" style={{ background: KINDS[b.kind][1] }} aria-hidden />{b.what === "folder" ? `Mostly ${KINDS[b.kind][0].toLowerCase()}` : KINDS[b.kind][0]}</span>
      <Care b={b} />
      <span className="block text-ink-2">{b.what === "file" ? "Click to copy the path" : b.dir === space.root.dir ? "Too small to draw one by one" : "Click to go inside"}</span>
    </div>
  );
}

interface StageProps { space: Space; look: Look; enter: (dir: number) => void; copy: (b: Block) => void }
const go = ({ space, enter, copy }: StageProps, { b, top }: Cell, inwards: boolean) => {
  if (inwards) top.what === "folder" && enter(top.dir);
  else if (b.what === "file") copy(b);
  else if (b.dir !== space.root.dir) enter(b.dir);
};

function CityStage(p: StageProps) {
  const [tip, setTip] = useState<Hit | null>(null), box = useRef<HTMLDivElement>(null);
  return <div ref={box} className="relative"><City space={p.space} look={p.look} hover={setTip} act={(cell, inwards) => go(p, cell, inwards)} />{tip && <Tip hit={tip} space={p.space} room={[box.current!.clientWidth, box.current!.clientHeight]} />}</div>;
}

function Stage(props: StageProps & { low?: boolean }) {
  const { space, look, low } = props;
  const box = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null), over = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<[number, number]>([0, 0]);
  const [tip, setTip] = useState<Hit | null>(null);
  const scene = useRef<{ dir: number; path: number[]; cells: Cell[]; image: HTMLCanvasElement; w: number } | null>(null);

  useEffect(() => {
    const watch = new ResizeObserver(([e]) => setSize([Math.round(e.contentRect.width), Math.round(e.contentRect.height)]));
    watch.observe(box.current!);
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    const [w, h] = size, g = canvas.current?.getContext("2d");
    if (!g || !w || !h) return;
    const dpr = devicePixelRatio || 1, cells = lay(space.root, w, h, false);
    const image = document.createElement("canvas");
    [image.width, image.height] = [w * dpr, h * dpr];
    const s = image.getContext("2d")!;
    s.scale(dpr, dpr); drawBlocks(s, cells, look);
    const before = scene.current, dir = space.root.dir, path = space.path.map(([id]) => id), c = canvas.current!;
    if (c.width !== w * dpr || c.height !== h * dpr) [c.width, c.height] = [w * dpr, h * dpr];
    const show = (paint: () => void) => { g.setTransform(dpr, 0, 0, dpr, 0, 0); g.globalAlpha = 1; g.clearRect(0, 0, w, h); paint(); };
    const still = () => show(() => g.drawImage(image, 0, 0, w, h));
    scene.current = { dir, path, cells, image, w };
    setTip(null);

    const moved = before && before.dir !== dir;
    if ((before && !moved) || calm()) return still();
    // Fly from the block that was opened, or back out of the folder that was left.
    let deep = image, wide = image, spot: Rect | undefined, out = false;
    if (moved && before.w === w) {
      out = before.path.includes(dir) && !path.includes(before.dir);
      const inner = out ? before.path : path;
      spot = (out ? cells : before.cells).filter((c) => c.b.what === "folder" && inner.includes(c.b.dir)).at(-1);
      [deep, wide] = out ? [before.image, image] : [image, before.image];
    }
    let frame = 0;
    const from = performance.now(), length = spot ? 560 : 900;
    const step = (now: number) => {
      const t = Math.min(1, (now - from) / length);
      show(() => {
        if (!spot) {
          // The blocks pop up from the middle outwards.
          for (const { x, y, w: cw, h: ch, solid, depth, head } of cells) {
            const p = Math.min(1, Math.max(0, t * 2.1 - Math.hypot(x + cw / 2 - w / 2, y + ch / 2 - h / 2) / Math.hypot(w, h) * 1.7 - (solid ? 0.25 : 0)));
            if (p <= 0) continue;
            if (!solid) { g.globalAlpha = p; g.fillStyle = `rgb(${24 + depth * 10} ${27 + depth * 10} ${44 + depth * 13})`; g.fillRect(x, y, cw, ch); if (head) g.drawImage(image, x * dpr, y * dpr, cw * dpr, head * dpr, x, y, cw, head); continue; }
            const k = 1 + 2.2 * (p - 1) ** 3 + 1.2 * (p - 1) ** 2, [sw, sh] = [cw * k, ch * k];
            g.globalAlpha = Math.min(1, p * 2);
            g.drawImage(image, x * dpr, y * dpr, cw * dpr, ch * dpr, x + (cw - sw) / 2, y + (ch - sh) / 2, sw, sh);
          }
          return;
        }
        const p = out ? 1 - smooth(t) : smooth(t);
        const eye = { x: spot.x * p, y: spot.y * p, w: w + (spot.w - w) * p, h: h + (spot.h - h) * p }, [sx, sy] = [w / eye.w, h / eye.h];
        g.drawImage(wide, -eye.x * sx, -eye.y * sy, w * sx, h * sy);
        g.globalAlpha = Math.min(1, Math.max(0, (p - 0.2) / 0.5));
        g.drawImage(deep, (spot.x - eye.x) * sx, (spot.y - eye.y) * sy, spot.w * sx, spot.h * sy);
      });
      if (t < 1) frame = requestAnimationFrame(step); else still();
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [space, size, look]);

  const find = (e: { clientX: number; clientY: number }): Hit | null => {
    const r = box.current!.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    const cell = scene.current?.cells.findLast((c) => x >= c.x && x < c.x + c.w && y >= c.y && y < c.y + c.h);
    return cell ? { cell, x, y } : null;
  };
  const point = (e: PointerEvent) => {
    const hit = find(e), o = over.current!;
    // The frame glides from block to block.
    if (hit) Object.assign(o.style, { transform: `translate(${hit.cell.x}px, ${hit.cell.y}px)`, width: `${hit.cell.w}px`, height: `${hit.cell.h}px`, "--tone": look.tint(hit.cell.b) });
    o.style.setProperty("--tone", hit ? look.tint(hit.cell.b) : "#fff");
    o.style.opacity = hit ? "1" : "0";
    setTip(hit);
  };
  const act = (e: { clientX: number; clientY: number }, inwards: boolean) => { const hit = find(e); if (hit) go(props, hit.cell, inwards); };
  return (
    <div ref={box} className={low ? "stage low" : "stage"} role="img" aria-label={`${space.root.name} drawn by size. The list shows the same as text.`} onPointerMove={point} onPointerLeave={() => { setTip(null); over.current!.style.opacity = "0"; }} onClick={(e) => act(e, false)} onContextMenu={(e) => { e.preventDefault(); act(e, true); }}>
      <canvas ref={canvas} /><div ref={over} className="frame" />
      {tip && <Tip hit={tip} space={space} room={size} />}
    </div>
  );
}

const Care = ({ b }: { b: Block }) => b.care === "none" ? null : <span className="care"><ShieldCheck size={15} aria-hidden />{b.care === "windows" ? "Part of Windows. Leave this alone." : "Belongs to a program. Uninstall it instead."}</span>;
const about = (b: Block) => b.place ?? (b.what === "file" ? KINDS[b.kind][0] : `${files(b.files)}${b.what === "folder" && b.kind < KINDS.length - 1 ? `, mostly ${KINDS[b.kind][0].toLowerCase()}` : ""}`);
const byKind = (b: Block) => KINDS[b.kind][1];
interface Does { copy: (b: Block) => void; show: (b: Block) => void }
const Tools = ({ b, copy, show }: Does & { b: Block }) => b.what === "small" ? null : <>
  <button className="tool press" aria-label={`Copy the path of ${b.name}`} title="Copy the path" onClick={() => copy(b)}><Copy size={15} aria-hidden /></button>
  {b.care === "windows" ? <span className="tool" title="Part of Windows. Leave this alone."><ShieldCheck size={15} aria-hidden /></span> : <button className="tool press" aria-label={`Show ${b.name} in Explorer`} title="Show in Explorer" onClick={() => show(b)}><FolderOpen size={15} aria-hidden /></button>}
</>;

function Rows({ blocks, whole, enter, copy, show }: Does & { blocks: Block[] | null; whole: number; enter: (dir: number) => void }) {
  if (!blocks) return <p className="text-ink-2">Reading…</p>;
  if (!blocks.length) return <p className="text-ink-2">Nothing in here.</p>;
  const most = Math.max(1, ...blocks.map((b) => b.size));
  return (
    <ul className="space-rows">
      {blocks.map((b, i) => (
        <li key={`${b.what}${b.dir}.${b.file}`} style={{ "--tone": byKind(b), "--part": b.size / most, "--n": Math.min(i, 14) } as CSSProperties}>
          <button className="line" disabled={b.what === "small"} title={b.what === "file" ? "Copy the path" : undefined} onClick={() => (b.what === "file" ? copy(b) : enter(b.dir))}>
            <span className="min-w-0 flex-1"><span translate={b.what === "small" ? undefined : "no"} className="block truncate text-[15px] font-semibold">{b.name}</span><span className="block truncate text-[13px] text-ink-2">{about(b)}</span><Care b={b} /></span>
            <span className="portion" aria-hidden><i /></span>
            <span className="w-[86px] whitespace-nowrap text-right tabular-nums"><b className="block text-[15px] font-semibold">{bytes(b.size)}</b><span className="text-[13px] text-ink-2">{share(b.size, whole)}</span></span>
            <ChevronRight size={17} className={b.what === "folder" ? "" : "invisible"} aria-hidden />
          </button>
          <Tools b={b} copy={copy} show={show} />
        </li>
      ))}
    </ul>
  );
}

/** Colours for the endings that take the most. The rest stay grey. */
const INKS = [...KINDS.slice(0, -1).map(([, c]) => c), "#f2f4ff", "#8fb0ff", "#e0a27a"];
const ORDER = [4, 5, 3, 1, 0, 2, 8, 6, 7, 9, 10, 11].map((i) => INKS[i]);

const STEP = 16;
/** The room the longest name in the tree needs, so that deep folders keep their names. Beyond this the tree would be mostly empty. */
function roomFor(rows: [Block, number][]) {
  const g = document.createElement("canvas").getContext("2d")!;
  g.font = `500 14px ${getComputedStyle(document.body).fontFamily}`;
  return Math.min(640, Math.ceil(Math.max(0, ...rows.map(([b, depth]) => 66 + depth * STEP + (b.care === "none" ? 0 : 21) + g.measureText(b.what === "small" ? t(b.name) : b.name).width))));
}

/** The layout people know from WinDirStat: a tree, the kinds of file beside it, and the blocks below. */
function Tree({ space, enter, copy, show }: Does & { space: Space; enter: (dir: number) => void }) {
  const root = space.root, [open, setOpen] = useState<Map<number, Block[] | null>>(new Map());
  const [ends, setEnds] = useState<Ending[]>([]), [only, setOnly] = useState<string | null>(null);
  const ids = useRef<Set<number>>(new Set());
  const read = useCallback((id: number) => { ids.current.add(id); return api.spaceList(id, false).then((r) => ids.current.has(id) && setOpen((o) => new Map(o).set(id, r ?? [])), () => {}); }, []);
  useEffect(() => { ids.current = new Set(); setOpen(new Map()); setOnly(null); }, [root.dir]);
  useEffect(() => {
    let alive = true;
    [root.dir, ...ids.current].forEach(read);
    api.spaceEndings(root.dir).then((e) => alive && setEnds(e ?? []), () => {});
    return () => void (alive = false);
  }, [root.dir, space.scanned, read]);
  const toggle = (id: number) => {
    if (!open.has(id)) return void read(id);
    ids.current.delete(id);
    setOpen((o) => { const n = new Map(o); n.delete(id); return n; });
  };
  const inks = useMemo(() => new Map(ends.slice(0, ORDER.length).map((e, i) => [e.ending, ORDER[i]])), [ends]);
  const look = useMemo<Look>(() => {
    // A folder too small to draw open wears the colour of the biggest thing in it.
    const main = (b: Block): string | null => (b.what === "file" ? ending(b.name) : b.inside[0] ? main(b.inside[0]) : null);
    return { tint: (b) => inks.get(main(b) ?? "?") ?? PLAIN, on: only == null ? null : (b) => main(b) === only };
  }, [inks, only]);
  const top = open.get(root.dir) ?? root.inside;
  const name = useMemo(() => {
    const seen = (list: Block[], depth: number): [Block, number][] => list.flatMap((b) => [[b, depth], ...(b.what === "folder" ? seen(open.get(b.dir) ?? [], depth + 1) : [])]);
    return roomFor(seen(top, 0));
  }, [top, open]);
  const row = (b: Block, whole: number, depth: number): ReactNode => {
    const more = b.what === "folder" && open.has(b.dir), mine = b.what === "folder" ? "#ffcf5c" : look.tint(b);
    return (
      <Fragment key={`${b.what}${b.dir}.${b.file}`}>
        <li className="branch" style={{ "--tone": mine, "--part": whole ? b.size / whole : 0 } as CSSProperties}>
          <button className="twig" style={{ paddingLeft: 8 + depth * STEP }} disabled={b.what === "small"} aria-expanded={b.what === "folder" ? more : undefined} title={b.what === "file" && b.name.length < 70 ? "Copy the path" : b.name} onClick={() => (b.what === "folder" ? toggle(b.dir) : copy(b))}>
            <ChevronRight size={15} className={b.what === "folder" ? "" : "invisible"} aria-hidden />
            {b.what === "folder" ? <Folder size={16} fill="currentColor" className="ink" aria-hidden /> : <File size={16} className="ink" aria-hidden />}
            <span translate={b.what === "small" ? undefined : "no"} className="truncate">{b.name}</span>{b.care !== "none" && <ShieldCheck size={14} className="careful" role="img" aria-label={b.care === "windows" ? "Part of Windows. Leave this alone." : "Belongs to a program. Uninstall it instead."} />}
          </button>
          <span className="portion" aria-hidden><i /></span>
          <span>{share(b.size, whole)}</span><b>{bytes(b.size)}</b><span className="extra length">{bytes(b.length)}</span><span className="extra">{b.what === "file" ? "" : count(b.files)}</span>
          <span className="flex"><Tools b={b} copy={copy} show={show} /></span>
        </li>
        {more && open.get(b.dir)?.map((c) => row(c, b.size, depth + 1))}
      </Fragment>
    );
  };
  return (
    <div className="grid gap-3">
      <div className="twin">
        <div className="sheet" data-tight={name > 270} style={{ "--name": `${name}px` } as CSSProperties}>
          <div className="branch top"><span className="pl-8">Name</span><span>Share of the folder</span><span aria-hidden /><span>On the drive</span><span className="extra length">Real length</span><span className="extra">Files</span><span aria-hidden /></div>
          <ul>{top.map((b) => row(b, root.size, 0))}</ul>
        </div>
        <div className="sheet">
          <div className="ends top"><span>Ending</span><span>What it is</span><span className="text-right">Size</span></div>
          <ul>{ends.map((e) => (
            <li key={e.ending}><button className="ends" aria-pressed={only === e.ending} title={`${files(e.files)}. Click to light them up below.`} style={{ "--tone": inks.get(e.ending) ?? PLAIN, "--part": e.size / Math.max(1, ends[0].size) } as CSSProperties} onClick={() => setOnly(only === e.ending ? null : e.ending)}>
              <span className="flex min-w-0 items-center gap-2"><i className="dot" style={{ background: "var(--tone)" }} aria-hidden /><b className="truncate">{e.ending ? `.${e.ending}` : "none"}</b></span><span className="truncate text-ink-2">{e.about || "No ending"}</span><b className="text-right">{bytes(e.size)}</b>
            </button></li>
          ))}</ul>
        </div>
      </div>
      <Stage space={space} look={look} enter={enter} copy={copy} low />
    </div>
  );
}

export function SpacePage({ s, cfg }: PageProps) {
  const [space, setSpace] = useState<Space | null>(null);
  const [asked, setAsked] = useState(false);
  const [view, setView] = useState<ViewId>("blocks");
  const [only, setOnly] = useState<number | null>(null);
  const [rows, setRows] = useState<Block[] | null>(null);
  const [said, setSaid] = useState<{ text: string; bad?: boolean; n: number } | null>(null);
  const dir = useRef(0), latest = useRef(0);
  const city = view === "city", flat = view === "list" || view === "biggest";

  const load = useCallback(async () => {
    const n = ++latest.current;
    const next = await api.space(dir.current, city ? 1800 : 3500).catch(() => null);
    // An older answer must not cover a newer one.
    if (n === latest.current) { setSpace(next); setAsked(true); }
  }, [city]);
  const running = space != null && !space.done;
  useEffect(() => void load(), [load]);
  useEffect(() => {
    if (!running) return;
    const t = setInterval(() => document.hidden || load(), 1000);
    return () => clearInterval(t);
  }, [running, load]);
  const root = space?.root.dir, seen = space?.scanned;
  useEffect(() => {
    if (!flat || root == null) return;
    let alive = true;
    api.spaceList(root, view === "biggest").then((r) => alive && setRows(r), () => alive && setRows([]));
    return () => void (alive = false);
  }, [flat, view, root, seen]);
  useEffect(() => { if (!said) return; const t = setTimeout(() => setSaid(null), 2600); return () => clearTimeout(t); }, [said]);

  const say = (text: string, bad = false) => setSaid({ text, bad, n: Date.now() });
  const enter = (id: number) => { dir.current = id; setRows(null); load(); };
  const scan = async (drive: string) => {
    dir.current = 0; setOnly(null); setRows(null);
    try { await api.startSpace(drive); await load(); } catch (e) { say(String(e), true); }
  };
  const copy = async (b: { dir: number; file: number | null }) => {
    try { const path = await api.spacePath(b.dir, b.file); await navigator.clipboard.writeText(path); say(`Copied: ${path}`); } catch (e) { say(`Not copied: ${e}`, true); }
  };
  const show = (b: Block) => api.showSpace(b.dir, b.file).catch((e) => say(String(e), true));
  const pick = (v: ViewId) => { if ((v === "biggest") !== (view === "biggest")) setRows(null); setView(v); };

  const look = useMemo<Look>(() => ({ tint: byKind, on: only == null ? null : (b) => b.kind === only }), [only]);
  const hidden = space?.done && !space.stopped ? space.used - space.scanned : 0;
  return (
    <>
      <Pane title={space ? "Another drive" : undefined}>
        {!space && asked && <div className="mb-5"><h2 className="font-display text-[26px] font-semibold leading-tight">What is filling your drives?</h2><p className="mt-1 max-w-[62ch] text-ink-2">Pick a drive. The app reads names and sizes only, keeps them on this PC until you close it, and has no way to delete or change a file.</p></div>}
        <div className="drives">
          {s.volumes.map((v) => {
            const full = v.total ? ((v.total - v.free) / v.total) * 100 : 0;
            return (
              <button key={v.mount} className="drive press" aria-pressed={space?.drive === v.mount} onClick={() => scan(v.mount)}>
                <Ring value={full} tone={full >= cfg.warn_disk_pct ? "bad" : full >= 75 ? "low" : full >= 50 ? "fair" : "good"} label={`${v.mount} space used`} />
                <span className="min-w-0 text-left"><span className="block truncate text-[16px] font-semibold">{v.mount} <span className="font-normal text-ink-2">{v.label}</span></span><span className="block text-[13px] tabular-nums text-ink-2">{bytes(v.total - v.free)} used, {bytes(v.free)} free</span><span className="mt-1 flex items-center gap-1.5 text-[13px] font-medium">{space?.drive === v.mount ? <RotateCw size={14} aria-hidden /> : <HardDrive size={14} aria-hidden />}{space?.drive === v.mount ? "Scan again" : `Scan ${v.mount}`}</span></span>
              </button>
            );
          })}
        </div>
      </Pane>

      {space && (
        <section className="pane p-5">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
            <nav aria-label="Folder" className="crumbs">
              {space.path.map(([id, name], i) => <span key={id}>{i > 0 && <ChevronRight size={14} aria-hidden />}{i === space.path.length - 1 ? <b translate="no" aria-current="page">{name}</b> : <button translate="no" className="press" onClick={() => enter(id)}>{name}</button>}</span>)}
              <button className="tool press" aria-label="Copy the path of this folder" title="Copy the path of this folder" onClick={() => copy({ dir: space.root.dir, file: null })}><Copy size={15} aria-hidden /></button>
            </nav>
            <div role="group" aria-label="View" className="views">{VIEWS.map((v) => <button key={v.id} className="press" aria-pressed={v.id === view} onClick={() => pick(v.id)}><v.icon size={15} aria-hidden />{v.name}</button>)}</div>
          </div>
          <div className="mb-3 flex flex-wrap items-baseline gap-x-4 gap-y-1">
            <span className="font-display text-[28px] font-semibold leading-none tabular-nums">{bytes(space.root.size)}</span>
            <span className="tabular-nums text-ink-2">in {files(space.root.files)}</span>
            {running ? <span className="ml-auto flex min-w-0 items-center gap-3"><span className="max-w-[44ch] truncate text-[13px] text-ink-2">{space.now}</span><button className="button press flex items-center gap-2" onClick={() => api.stopSpace().then(load)}><Square size={13} aria-hidden />Stop</button></span>
              : <span className="ml-auto text-[13px] text-ink-2">{space.stopped ? "You stopped the scan, so this is only a part of the drive." : `Read ${count(space.files)} files in ${space.secs < 10 ? fixed(space.secs, 1) : Math.round(space.secs)} s`}</span>}
          </div>
          {running && <div className="scanning" role="progressbar" aria-label="Scan" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.min(99, Math.round((space.scanned / Math.max(1, space.used)) * 100))}><i style={{ width: `${Math.min(99, (space.scanned / Math.max(1, space.used)) * 100)}%` }} /></div>}
          <div key={view} className="swap">
            {flat ? <Rows blocks={rows} whole={space.root.size} enter={enter} copy={copy} show={show} />
              : view === "tree" ? <Tree space={space} enter={enter} copy={copy} show={show} />
              : city ? <CityStage space={space} look={look} enter={enter} copy={copy} /> : <Stage space={space} look={look} enter={enter} copy={copy} />}
          </div>
          {view !== "tree" && <div className="kinds" role="group" aria-label="Show only one kind">
            {KINDS.map(([name, color], k) => space.kinds[k] > 0 && (flat ? <span key={name} className="kind"><i style={{ background: color }} aria-hidden />{name}<b>{bytes(space.kinds[k])}</b></span> : <button key={name} className="kind press" aria-pressed={only === k} onClick={() => setOnly(only === k ? null : k)}><i style={{ background: color }} aria-hidden />{name}<b>{bytes(space.kinds[k])}</b></button>))}
          </div>}
          {!flat && <p className="mt-3 text-[13.5px] text-ink-2">{city ? "Drag to turn, scroll to zoom, drag with the right button to move. The bigger the file, the taller the tower. Click one to copy its path or open the folder." : view === "tree" ? "Click a folder to unfold it and a file to copy its path. Click an ending to light up its files below." : "Click a file to copy its path. Click a folder to go inside, or right-click anything to step one folder deeper."}</p>}
          {(hidden > space.used * 0.02 || space.closed > 0 || space.twice > 1e9) && space.done && <p className="mt-2 text-[13px] text-ink-2">{hidden > space.used * 0.02 && `Windows counts ${bytes(hidden)} more as used than the files here add up to. That is ${space.closed > 0 ? "what's in the folders that couldn't be read, " : ""}restore points and Windows' own tables. `}{space.closed > 0 && `${count(space.closed)} ${space.closed === 1 ? "folder" : "folders"} couldn't be read. `}{space.twice > 1e9 && `${bytes(space.twice)} of files have a second name in another folder, and they are counted once.`}</p>}
        </section>
      )}
      <div role="status" aria-live="polite">{said && <p key={said.n} className="said" data-bad={said.bad}>{!said.bad && <Copy size={15} aria-hidden />}<span className="truncate">{said.text}</span></p>}</div>
    </>
  );
}
