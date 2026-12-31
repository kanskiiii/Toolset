import { Eraser, Snowflake } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { LOOKS, figure, flakes, middles, shrink } from "./snowman";

/** The game in the Snowfall theme: balls that roll, grow and stack into snowmen, with the cards and dials as the ground. */
type Body = {
  x: number; y: number; vx: number; vy: number;
  /** The radii it should have, and those it has while it still grows. */
  r: number[]; now: number[];
  turn: number; lean: number; leanV: number; press: number; pressV: number;
  /** What it stands on: an element, the floor, or nothing. */
  on: Element | "floor" | null; left: number;
  look: number; age: number; wave: number; gaze: [number, number]; blink: number;
  /** Hidden until the page has a place for it. */
  shown: boolean;
  /** Seconds without ground after the page changed. */
  lost: number;
  /** The hop to its new place: where from, onto what, and how far along. */
  hop: { x: number; y: number; el: Element | "floor"; off: number; at: number } | null;
};
type Edge = { el: Element; l: number; r: number; top: number; dial: boolean };
type Bit = { x: number; y: number; vx: number; vy: number; r: number; life: number };

const FULL = 3, MOST = 20, BIGGEST = 15, FALL = 1500;
const bodies: Body[] = [];
const bits: Bit[] = [];
let looks = 0;
const make = (r: number[], look = looks++ % LOOKS): Body => ({ x: 0, y: -200, vx: 0, vy: 0, r, now: [...r], turn: Math.random() * 6, lean: 0, leanV: 0, press: 0, pressV: 0, on: null, left: 0, look, age: r.length === FULL ? 9 : -1, wave: 0, gaze: [0.3, 0], blink: 2 + Math.random() * 4, shown: false, lost: 0, hop: null });
const keep = () => { try { localStorage.setItem("snow", JSON.stringify(bodies.map((b) => [b.look, ...b.r.map((n) => +n.toFixed(1))]))); } catch { /* It only means the snow starts anew next time. */ } };
function recall() {
  try {
    const old: unknown = JSON.parse(localStorage.getItem("snow") ?? "null");
    if (Array.isArray(old)) return old.slice(0, MOST).filter((b): b is number[] => Array.isArray(b) && b.length > 1 && b.length <= FULL + 1 && b.every((n) => Number.isFinite(n) && n >= 0 && n <= BIGGEST)).map(([look, ...r]) => make(r.map((n) => Math.max(4, n)), Math.floor(look) % LOOKS));
  } catch { /* Not readable, so a new start. */ }
  return [make([10]), make([8]), make([6.5])];
}
const height = (b: Body) => middles(b.now).at(-1)! + b.now.at(-1)!;

export const addBall = () => {
  if (bodies.length >= MOST) return;
  const main = document.querySelector("main")?.getBoundingClientRect();
  if (!main) return;
  const b = make([6.5]);
  b.x = main.left + main.width * (0.35 + Math.random() * 0.3); b.y = -10; b.shown = true; b.vx = (Math.random() - 0.5) * 120;
  bodies.push(b); keep();
};
export const clearSnow = () => { for (const b of bodies) burst(b, 10); bodies.length = 0; keep(); };
function burst(b: Body, many: number) {
  for (let i = 0; i < many; i++) { const a = Math.random() * 6.3, v = 40 + Math.random() * 150; bits.push({ x: b.x + Math.cos(a) * 6, y: b.y - Math.random() * height(b), vx: Math.cos(a) * v, vy: Math.sin(a) * v - 80, r: 0.8 + Math.random() * 1.9, life: 0.5 + Math.random() * 0.5 }); }
}

const useSnowing = () => {
  const root = document.documentElement, [on, setOn] = useState(root.dataset.theme === "snow");
  useEffect(() => {
    const look = () => setOn(root.dataset.theme === "snow"), watch = new MutationObserver(look);
    watch.observe(root, { attributeFilter: ["data-theme"] }); look();
    return () => watch.disconnect();
  }, []);
  return on;
};

export function SnowTools() {
  if (!useSnowing()) return null;
  return (
    <div className="flex shrink-0 gap-2">
      <button className="button press flex items-center gap-2" title="Drag a ball along an edge and it grows. Stack three for a snowman." onClick={addBall}><Snowflake size={15} aria-hidden />New snowball</button>
      <button className="button press" title="Clear the snow away" aria-label="Clear the snow away" onClick={clearSnow}><Eraser size={15} aria-hidden /></button>
    </div>
  );
}

export function Snow() {
  const on = useSnowing(), back = useRef<HTMLCanvasElement>(null), front = useRef<HTMLCanvasElement>(null);
  useEffect(() => (on ? play(back.current!, front.current!) : undefined), [on]);
  return on ? <><canvas ref={back} className="sky" aria-hidden /><canvas ref={front} className="snow-front" aria-hidden /></> : null;
}

function play(back: HTMLCanvasElement, front: HTMLCanvasElement) {
  if (!bodies.length) bodies.push(...recall());
  const b2 = back.getContext("2d")!, f2 = front.getContext("2d")!, kinds = flakes(), calm = matchMedia("(prefers-reduced-motion: reduce)"), root = document.documentElement;
  let W = 0, H = 0, D = 1, lively = true, frame = 0, last = 0, time = 0, found = 0, still = false, edges: Edge[] = [], els: Element[] = [], main = { left: 0, right: 0, top: 0 };
  let snow: { x: number; y: number; z: number; s: number; a: number; spin: number; kind: number; vx: number; vy: number; art: HTMLCanvasElement }[] = [];
  const mouse = { x: -999, y: -999, vx: 0, vy: 0, moved: 0 };
  let held: { b: Body; dx: number; dy: number; far: number; fromX: number; fromY: number } | null = null, target: Body | null = null, swallow = false;

  const cut = new Map<string, HTMLCanvasElement>(), art = (kind: number, size: number) => { const k = `${kind} ${size}`; let c = cut.get(k); if (!c) cut.set(k, (c = shrink(kinds[kind], size))); return c; };
  const fit = () => {
    if (W === front.clientWidth && H === front.clientHeight && D === Math.min(2, devicePixelRatio || 1)) return;
    W = front.clientWidth; H = front.clientHeight; D = Math.min(2, devicePixelRatio || 1);
    for (const c of [back, front]) { c.width = Math.round(W * D); c.height = Math.round(H * D); }
    const many = Math.round(Math.min(130, (W * H) / 11500));
    // Far flakes are small, slow and faint. Only the nearest few are crystals.
    snow = Array.from({ length: many }, (_, i) => { const z = (i / many) ** 1.6, kind = z > 0.7 ? 1 + (i % 2) : 0, s = kind ? 11 + z * 5 : 3.5 + z * 6; return { x: Math.random() * W, y: Math.random() * H, z, s, a: Math.random() * 6.3, spin: (Math.random() - 0.5) * 0.7, kind, vx: 0, vy: 0, art: art(kind, Math.round(s * D)) }; });
    // Setting the size empties both, and an empty frame would be seen as a flash.
    fall(0); show();
  };
  const look = () => {
    const m = document.querySelector("main"), box = m?.getBoundingClientRect();
    main = box ? { left: box.left, right: box.right, top: box.top } : { left: 0, right: W, top: 0 };
    els = m ? [...m.querySelectorAll(".temp, .pane")].filter((e) => !e.closest(".theme-preview, dialog")) : [];
  };
  const measure = () => {
    edges = [];
    for (const el of els) {
      if (!el.isConnected) continue;
      const q = el.getBoundingClientRect(), dial = el.classList.contains("temp");
      if (q.width < 60) continue;
      edges.push(dial ? { el, l: q.left + q.width / 2 - 20, r: q.left + q.width / 2 + 20, top: q.top + 7, dial } : { el, l: q.left + 12, r: q.right - 12, top: q.top + 5, dial });
    }
  };
  const edgeOf = (el: Element) => edges.find((e) => e.el === el);
  const usable = (e: Edge) => e.top > main.top + 40 && e.top < H - 4;

  const goal = (h: NonNullable<Body["hop"]>): [number, number] => { const e = h.el === "floor" ? null : edgeOf(h.el); return e ? [Math.min(e.r, e.l + h.off), e.top] : [main.left + h.off, H - 5]; };
  /** Nothing to read or press may lie where it would stand. */
  const free = (x: number, top: number, tall: number) => {
    for (let y = top - 9; y > top - tall; y -= 11) {
      const e = document.elementFromPoint(x, y);
      if (!e || e.closest("aside")) return false;
      if (e.closest("header")) continue;
      if (!e.matches(".pane") && e.closest("button, a, input, select, label, p, h1, h2, h3, li, ul, table, svg, canvas, figcaption, [role=tab], [role=img]")) return false;
    }
    return !bodies.some((b) => { const [bx, by] = b.hop ? goal(b.hop) : [b.x, b.y]; return (b.hop || b.on) && Math.abs(bx - x) < 44 && Math.abs(by - top) < 60; });
  };
  /** Looks for a good place: snowmen on the dials first, then along the empty top edge, then at the ends of cards. */
  const settle = (b: Body) => {
    const tall = height(b) + (b.r.length === FULL ? b.now[2] : 0), open = edges.filter(usable).sort((p, q) => p.top - q.top);
    if (!open.length && b.lost < 1.5) return false;
    const stand = (e: Edge | null, x: number) => {
      const fresh = !b.shown;
      b.hop = { x: fresh ? x : b.x, y: fresh ? -40 : b.y, el: e?.el ?? "floor", off: x - (e?.l ?? main.left), at: 0 };
      b.vx = b.vy = 0; b.on = null; b.shown = true; b.lost = 0;
      return true;
    };
    // The new page often has a card in the same spot. Then it simply stays.
    const same = open.find((e) => !e.dial && b.x > e.l && b.x < e.r && Math.abs(e.top - b.y) < 16);
    if (same && b.shown) { b.on = same.el; b.left = same.l; b.lost = 0; return true; }
    if (b.r.length === FULL) for (const e of open) if (e.dial && free((e.l + e.r) / 2, e.top, Math.min(tall, 30))) return stand(e, (e.l + e.r) / 2);
    const cards = open.filter((e) => !e.dial), first = cards[0]?.top ?? 0;
    if (first < main.top + 80) for (const k of [0.46, 0.53, 0.39, 0.6, 0.33, 0.66]) {
      const x = main.left + (main.right - main.left) * k, e = cards.find((c) => c.top < first + 4 && c.l < x && c.r > x);
      if (e && free(x, e.top, tall)) return stand(e, x);
    }
    for (const back of [26, 66, 106]) for (const e of cards) if (e.r - e.l > 150 && free(e.r - back, e.top, tall * 0.8)) return stand(e, e.r - back);
    return stand(null, main.right - 60 - Math.random() * 200);
  };

  const middle = (b: Body, i: number): [number, number] => { const y = middles(b.now)[i]; return [b.x + Math.sin(b.lean) * y, b.y - y]; };
  const hit = (x: number, y: number): [Body, number] | null => {
    for (const b of [...bodies].reverse()) for (let i = b.r.length - 1; i >= 0; i--) { const [cx, cy] = middle(b, i); if (b.shown && Math.hypot(x - cx, y - cy) < b.now[i] + (b.r.length === 1 ? 6 : 3)) return [b, i]; }
    return null;
  };
  /** Where a single ball or a pair would come to rest on another one. */
  const under = (b: Body, reach: number) => bodies.find((o) => {
    if (o === b || o.r.length + b.r.length > FULL || !o.shown) return false;
    const top = o.y - height(o), wide = Math.max(o.now.at(-1)!, b.now[0]);
    return Math.abs(b.x - o.x) < wide * 1.15 && b.y > top - reach && b.y < top + o.now.at(-1)! * 1.5;
  });
  const join = (b: Body, o: Body) => {
    const all = [...o.now, ...b.now].sort((p, q) => q - p);
    bodies.splice(bodies.indexOf(b), 1);
    o.now = all; o.r = [...all]; o.pressV -= 3.4; o.leanV += (b.x - o.x) * 0.12;
    if (all.length === FULL) {
      const big = Math.min(BIGGEST, Math.max(10.4, all[0]));
      o.r = [big, big * 0.77, big * 0.6]; o.age = 0; o.wave = 2.2; o.look = b.look; burst(o, 16);
    } else burst(o, 5);
    keep();
  };

  const land = (b: Body, at: Element | "floor", top: number) => {
    b.y = top;
    if (b.vy > 1350 && b.r.length > 1) {
      // Thrown from high up it falls apart, and the balls can be used again.
      const parts = b.now.map((n, i) => { const p = make([Math.max(6, n)]); [p.x, p.y] = [b.x + (i - 1) * 12, top - 4 - i * 10]; p.vx = b.vx * 0.4 + (i - 1) * 130; p.vy = -170 - i * 60; p.shown = true; return p; });
      burst(b, 18); bodies.splice(bodies.indexOf(b), 1, ...parts); keep();
      return;
    }
    b.pressV -= Math.min(5, b.vy * 0.0085);
    if (b.vy > 150) { for (let i = 0; i < Math.min(6, b.vy / 110); i++) bits.push({ x: b.x + (Math.random() - 0.5) * b.now[0] * 2, y: top - 1, vx: (Math.random() - 0.5) * 130, vy: -30 - Math.random() * 70, r: 0.7 + Math.random() * 1.1, life: 0.4 }); b.vy *= b.r.length === 1 ? -0.34 : -0.2; b.on = null; } else { b.vy = 0; b.on = at; b.left = at === "floor" ? 0 : edgeOf(at)?.l ?? 0; }
  };
  const roll = (b: Body, by: number) => {
    b.turn += by / b.now[0];
    if (b.r.length > 1) return;
    b.r[0] = Math.min(BIGGEST, b.r[0] + Math.abs(by) * 0.011);
    if (Math.abs(by) > 1.2 && Math.random() < 0.35) bits.push({ x: b.x - Math.sign(by) * b.now[0] * 0.7, y: b.y - 1, vx: -by * 9, vy: -25 - Math.random() * 55, r: 0.7 + Math.random(), life: 0.35 });
  };

  const step = (dt: number) => {
    for (const b of [...bodies]) {
      const before = b.vx;
      if (b.lost || !b.shown) continue;
      if (held?.b === b) {
        const k = 1 - Math.exp(-26 * dt), wantX = Math.min(main.right - b.now[0], Math.max(main.left + b.now[0], mouse.x - held.dx));
        let wantY = mouse.y - held.dy;
        // Close to an edge it rests on it, so it can be rolled along.
        const rest = edges.find((e) => usable(e) && b.x > e.l - 4 && b.x < e.r + 4 && wantY > e.top - 7 && wantY < e.top + 24);
        if (rest) wantY = rest.top;
        if (wantY > H - 5) wantY = H - 5;
        const nx = b.x + (wantX - b.x) * k, ny = b.y + (wantY - b.y) * k;
        if ((rest || wantY >= H - 5) && Math.abs(ny - wantY) < 4) roll(b, nx - b.x);
        b.vx += ((nx - b.x) / dt - b.vx) * Math.min(1, dt * 30); b.vy += ((ny - b.y) / dt - b.vy) * Math.min(1, dt * 30);
        b.x = nx; b.y = ny; b.on = null;
      } else if (b.hop) {
        const h = b.hop, [gx, gy] = goal(h), far = Math.hypot(gx - h.x, gy - h.y), was = b.x;
        h.at = Math.min(1, h.at + dt / (0.38 + far / 2600));
        const k = h.at * h.at * (3 - 2 * h.at);
        b.x = h.x + (gx - h.x) * k; b.y = h.y + (gy - h.y) * k - Math.sin(Math.PI * h.at) * Math.min(70, 16 + far * 0.12) * (h.y < 0 ? 0 : 1);
        if (b.r.length === 1) b.turn += (b.x - was) / b.now[0];
        if (h.at >= 1) { b.hop = null; b.on = h.el; b.left = h.el === "floor" ? 0 : edgeOf(h.el)?.l ?? 0; b.y = gy; b.pressV -= 2.2; }
      } else if (b.on) {
        b.vx *= Math.exp(-(b.r.length === 1 ? 1.5 : 9) * dt);
        if (Math.abs(b.vx) < 3) b.vx = 0;
        if (b.vx) { b.x += b.vx * dt; roll(b, b.vx * dt); }
        const e = b.on === "floor" ? null : edgeOf(b.on);
        if (e && (b.x < e.l || b.x > e.r)) b.on = null;
      } else {
        b.vy += FALL * dt;
        const from = b.y; b.x += b.vx * dt; b.y += b.vy * dt;
        if (b.vy > 0) {
          const o = b.r.length < FULL ? under(b, 2) : undefined;
          if (o) { join(b, o); continue; }
          const e = edges.filter((e) => usable(e) && b.x >= e.l && b.x <= e.r && from <= e.top + 1 && b.y >= e.top).sort((p, q) => p.top - q.top)[0];
          if (e) land(b, e.el, e.top); else if (b.y >= H - 5) land(b, "floor", H - 5);
        }
      }
      if (b.x < main.left + b.now[0]) { b.x = main.left + b.now[0]; b.vx = Math.abs(b.vx) * 0.5; }
      if (b.x > main.right - b.now[0]) { b.x = main.right - b.now[0]; b.vx = -Math.abs(b.vx) * 0.5; }
      const push = Math.max(-5200, Math.min(5200, (b.vx - before) / dt));
      b.leanV += (-150 * b.lean - 11 * b.leanV - push * 0.011) * dt; b.lean = Math.max(-0.6, Math.min(0.6, b.lean + b.leanV * dt));
      b.pressV += (-420 * b.press - 17 * b.pressV) * dt; b.press = Math.max(-0.32, Math.min(0.25, b.press + b.pressV * dt));
      const grow = 1 - Math.exp(-9 * dt); b.now = b.now.map((n, i) => n + (b.r[i] - n) * grow);
    }
    // Neighbours on the same edge push each other aside.
    for (let i = 0; i < bodies.length; i++) for (let j = i + 1; j < bodies.length; j++) {
      const p = bodies[i], q = bodies[j];
      if (!p.on || p.on !== q.on) continue;
      const gap = (p.now[0] + q.now[0]) * 0.98 - Math.abs(p.x - q.x);
      if (gap <= 0.4) continue;
      const way = p.x < q.x ? 1 : -1, v = (p.vx - q.vx) * 0.5;
      p.x -= way * gap * 0.12; q.x += way * gap * 0.12;
      if (v * way > 0) { p.vx -= v * 0.9; q.vx += v * 0.9; }
    }
    for (const p of bits) { p.vy += 620 * dt; p.x += p.vx * dt; p.y += p.vy * dt; p.life -= dt; }
    for (let i = bits.length - 1; i >= 0; i--) if (bits[i].life <= 0) bits.splice(i, 1);
  };

  const fall = (dt: number) => {
    b2.setTransform(D, 0, 0, D, 0, 0); b2.clearRect(0, 0, W, H);
    const wind = Math.sin(time * 0.17) * 13 + Math.sin(time * 0.43 + 2) * 6;
    for (const p of snow) {
      const speed = 16 + p.z * 40, dx = p.x - mouse.x, dy = p.y - mouse.y, d = Math.hypot(dx, dy);
      // The hand stirs the air around it.
      if (d < 130) { const k = (1 - d / 130) ** 2 * dt * 5 * (0.4 + p.z); p.vx += mouse.vx * k; p.vy += mouse.vy * k; }
      p.vx *= Math.exp(-1.7 * dt); p.vy *= Math.exp(-1.7 * dt);
      p.x += (wind * (0.4 + p.z) + Math.sin(time * (0.5 + p.z * 0.5) + p.a * 9) * (5 + p.z * 9) + p.vx) * dt; p.y += (speed + p.vy) * dt; p.a += p.spin * dt;
      if (p.y > H + 12) { p.y = -12; p.x = Math.random() * W; } else if (p.y < -30) p.y = H + 8;
      if (p.x > W + 12) p.x = -12; else if (p.x < -12) p.x = W + 12;
      const size = p.art.width / D;
      b2.globalAlpha = p.kind ? 0.8 : 0.45 + p.z * 0.5;
      if (p.kind) { b2.save(); b2.translate(p.x, p.y); b2.rotate(p.a); b2.drawImage(p.art, -size / 2, -size / 2, size, size); b2.restore(); } else b2.drawImage(p.art, p.x - size / 2, p.y - size / 2, size, size);
    }
    b2.globalAlpha = 1;
  };

  const show = () => {
    f2.setTransform(D, 0, 0, D, 0, 0); f2.clearRect(0, 0, W, H);
    for (const b of bodies) {
      if (!b.shown || b.y < -80 || b.y > H + 80) continue;
      f2.save(); f2.translate(b.x, b.y);
      if (b.on || held?.b === b) { f2.fillStyle = "rgb(3 8 24 / 0.4)"; f2.beginPath(); f2.ellipse(0, 0, b.now[0] * 0.9, b.now[0] * 0.17, 0, 0, 7); f2.fill(); }
      if (target === b) { const top = middles(b.now).at(-1)!, r = b.now.at(-1)!; f2.strokeStyle = "rgb(140 205 255 / 0.95)"; f2.lineWidth = 2; f2.shadowColor = "#7cc4ff"; f2.shadowBlur = 12; f2.beginPath(); f2.arc(Math.sin(b.lean) * top, -top, r + 4 + Math.sin(time * 7), 0, 7); f2.stroke(); f2.shadowBlur = 0; }
      figure(f2, { r: b.now, turn: b.turn, lean: b.lean, press: b.press, age: b.age, look: b.look, gaze: b.gaze, wave: Math.min(1, Math.max(0, b.wave)), shut: b.blink < 0.13, time });
      f2.restore();
    }
    f2.fillStyle = "#eef6ff";
    for (const p of bits) { f2.globalAlpha = Math.min(1, p.life * 3); f2.beginPath(); f2.arc(p.x, p.y, p.r, 0, 7); f2.fill(); }
    f2.globalAlpha = 1;
  };

  const tick = (now: number) => {
    frame = requestAnimationFrame(tick);
    // Behind another window everything waits.
    if (last && !document.hasFocus() && !held) { last = now; return; }
    // While nothing is moved the snow needs only every second frame of a fast screen, which saves power.
    if (last && !lively && now - last < 12) return;
    const dt = last ? Math.min(0.034, (now - last) / 1000) : 0.016;
    last = now; time += dt;
    if (now - found > 280) { found = now; look(); }
    measure();
    let busy = bits.length > 0 || !!held || !still;
    for (const b of bodies) {
      if (b.on && b.on !== "floor") {
        const e = edgeOf(b.on);
        // The page changed under it, so it hops to a good place on the new one.
        if (!e) { b.on = null; b.vx = 0; b.lost = 0.001; found = 0; } else { if (Math.abs(b.y - e.top) > 0.1 || Math.abs(e.l - b.left) > 0.1) busy = true; b.y = e.top; b.x += e.l - b.left; b.left = e.l; }
      }
      if (b.hop && b.hop.el !== "floor" && !b.hop.el.isConnected) { b.hop = null; b.lost = 0.001; found = 0; }
      if (b.lost && held?.b !== b) b.lost += dt;
      if ((!b.shown || b.lost) && held?.b !== b && settle(b)) busy = true;
      if (b.age >= 0 && b.age < 9) { b.age += dt; busy ||= b.age < 2; }
      if (b.wave > 0) { b.wave -= dt; busy = true; }
      if (b.r.length === FULL) {
        const was = b.blink < 0.13; b.blink -= dt; if (b.blink < 0) b.blink = 2.5 + Math.random() * 5; if (was !== b.blink < 0.13) busy = true;
        const dx = mouse.x - b.x, dy = mouse.y - (b.y - 34), d = Math.hypot(dx, dy) + 60, want: [number, number] = mouse.x < -900 ? [0.4, 0] : [dx / d, dy / d], k = 1 - Math.exp(-7 * dt);
        if (Math.abs(want[0] - b.gaze[0]) + Math.abs(want[1] - b.gaze[1]) > 0.012) busy = true;
        b.gaze = [b.gaze[0] + (want[0] - b.gaze[0]) * k, b.gaze[1] + (want[1] - b.gaze[1]) * k];
      }
      if (!b.on || b.vx || Math.abs(b.lean) > 0.002 || Math.abs(b.leanV) > 0.01 || Math.abs(b.press) > 0.002 || Math.abs(b.pressV) > 0.01 || Math.abs(b.r[0] - b.now[0]) > 0.02) busy = true;
    }
    // Small steps keep fast throws from passing through an edge.
    const parts = Math.max(1, Math.ceil(dt / 0.0085)); if (busy) for (let i = 0; i < parts; i++) step(dt / parts);
    target = held && held.b.r.length < FULL ? under(held.b, 16) ?? null : null;
    if (!calm.matches || !still) fall(calm.matches ? 0 : dt);
    if (busy) show();
    lively = busy; still = true;
    const fade = Math.exp(-9 * dt); mouse.vx *= fade; mouse.vy *= fade;
  };

  const down = (e: PointerEvent) => {
    swallow = false;
    if (e.button || (e.target as Element).closest?.("dialog, aside, header button")) return;
    const found = hit(e.clientX, e.clientY);
    if (!found) return;
    e.preventDefault(); e.stopPropagation(); swallow = true;
    let [b, i] = found;
    // The upper ball of an unfinished pair can be taken off again.
    if (b.r.length === 2 && i === 1) { const top = make([b.r[1]]); [top.x, top.y] = [b.x, b.y - middles(b.now)[1] + b.now[1]]; top.shown = true; b.r = [b.r[0]]; b.now = [b.now[0]]; b = top; } else bodies.splice(bodies.indexOf(b), 1);
    bodies.push(b);
    mouse.x = e.clientX; mouse.y = e.clientY;
    held = { b, dx: e.clientX - b.x, dy: e.clientY - b.y, far: 0, fromX: e.clientX, fromY: e.clientY };
    b.vx = b.vy = 0; b.hop = null; b.lost = 0; b.pressV += 1.6; root.dataset.snow = "held";
  };
  const move = (e: PointerEvent) => {
    const now = performance.now(), dt = Math.max(0.004, Math.min(0.1, (now - mouse.moved) / 1000));
    if (mouse.x > -900) { mouse.vx += ((e.clientX - mouse.x) / dt - mouse.vx) * 0.35; mouse.vy += ((e.clientY - mouse.y) / dt - mouse.vy) * 0.35; }
    mouse.x = e.clientX; mouse.y = e.clientY; mouse.moved = now;
    if (held) { held.far = Math.max(held.far, Math.hypot(e.clientX - held.fromX, e.clientY - held.fromY)); return; }
    const over = !(e.target as Element).closest?.("dialog, aside, header button") && hit(e.clientX, e.clientY);
    if (over) root.dataset.snow = "over"; else delete root.dataset.snow;
  };
  const up = () => {
    if (!held) return;
    // The click that ends a drag comes right after this. Any later one is meant for a button.
    setTimeout(() => (swallow = false), 60);
    const { b, far } = held; held = null; delete root.dataset.snow;
    const speed = Math.hypot(b.vx, b.vy), most = 1500; if (speed > most) { b.vx *= most / speed; b.vy *= most / speed; }
    if (far < 4) { b.vx = 0; b.vy = b.r.length === FULL ? -300 : -190; if (b.r.length === FULL) b.wave = 1.6; } else { const o = b.r.length < FULL && under(b, 16); if (o) join(b, o); }
    target = null; keep();
  };
  const click = (e: MouseEvent) => { if (swallow) { swallow = false; e.preventDefault(); e.stopPropagation(); } };
  const gone = () => { mouse.x = mouse.y = -999; };
  const size = new ResizeObserver(fit); size.observe(front); fit();
  addEventListener("pointerdown", down, true); addEventListener("pointermove", move, { passive: true }); addEventListener("pointerup", up); addEventListener("pointercancel", up); addEventListener("blur", up); addEventListener("click", click, true); root.addEventListener("pointerleave", gone);
  for (const b of bodies) { b.shown = false; b.on = null; b.hop = null; b.lost = 0; }
  frame = requestAnimationFrame(tick);
  return () => {
    cancelAnimationFrame(frame); size.disconnect(); delete root.dataset.snow;
    removeEventListener("pointerdown", down, true); removeEventListener("pointermove", move); removeEventListener("pointerup", up); removeEventListener("pointercancel", up); removeEventListener("blur", up); removeEventListener("click", click, true); root.removeEventListener("pointerleave", gone);
  };
}

/** The small picture of the theme in the settings. */
export function SnowPreview() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = canvas.current!, g = c.getContext("2d")!, w = 940, h = 92, kinds = flakes();
    c.width = w * 2; c.height = h * 2; g.scale(2, 2); g.fillStyle = "#04060e"; g.fillRect(0, 0, w, h);
    for (let i = 0; i < 90; i++) { const x = ((Math.sin(i * 12.9) * 43758.5) % 1 + 1) % 1 * w, y = ((Math.sin(i * 78.2) * 12543.1) % 1 + 1) % 1 * (h - 14), big = i % 9 === 0; g.globalAlpha = big ? 0.6 : 0.3 + (i % 5) * 0.13; const s = big ? 13 : 3 + (i % 4); g.drawImage(shrink(kinds[big ? 1 + (i % 2) : 0], s * 2), x, y, s, s); }
    g.globalAlpha = 1;
    const ground = g.createLinearGradient(0, h - 16, 0, h); ground.addColorStop(0, "#f4f9ff"); ground.addColorStop(1, "#9db7dd");
    g.beginPath(); g.moveTo(0, h); for (let x = 0; x <= w; x += 10) g.lineTo(x, h - 9 - Math.sin(x * 0.013) * 3 - Math.sin(x * 0.037 + 2) * 1.6); g.lineTo(w, h); g.fillStyle = ground; g.fill();
    ([[640, 9], [700, 16], [770, 12], [862, 20]] as const).forEach(([x, r], i) => { g.save(); g.translate(x, h - 7); figure(g, { r: [r], turn: i }); g.restore(); });
  }, []);
  return <canvas ref={canvas} className="sky object-cover object-right" aria-hidden />;
}
