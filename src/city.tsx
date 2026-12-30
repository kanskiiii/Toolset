import { Minus, Orbit, Plus, RotateCcw } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { bytes, type Space } from "./api";
import { calm, lay, rgb, type Cell, type Look } from "./blocks";

/** The city stands on a square of this size around the middle. */
const GROUND = 1000, HALF = GROUND / 2, TALL = 300, SHADOW = 2048, FOV = 0.62;
const SUN = unit([-0.48, 0.74, 0.47]);
type V3 = [number, number, number];
interface Tower { cell: Cell; low: number; high: number }
interface Eye { yaw: number; pitch: number; far: number; x: number; z: number }
const START: Eye = { yaw: 0.72, pitch: 0.66, far: 2080, x: 0, z: 0 };

function unit(v: V3): V3 { const n = Math.hypot(...v); return [v[0] / n, v[1] / n, v[2] / n]; }
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a: V3, b: V3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const times = (a: number[], b: number[]) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((n, k) => n + a[k * 4 + (i % 4)] * b[(i >> 2) * 4 + k], 0));
/** Where the viewer is, and the three directions they see along. */
function stand(e: Eye) {
  const back: V3 = [Math.sin(e.yaw) * Math.cos(e.pitch), Math.sin(e.pitch), Math.cos(e.yaw) * Math.cos(e.pitch)];
  const at: V3 = [e.x + back[0] * e.far, 40 + back[1] * e.far, e.z + back[2] * e.far], right = unit(cross([0, 1, 0], back));
  return { at, back, right, up: cross(back, right) };
}
const view = (at: V3, right: V3, up: V3, back: V3) => [right[0], up[0], back[0], 0, right[1], up[1], back[1], 0, right[2], up[2], back[2], 0, -dot(right, at), -dot(up, at), -dot(back, at), 1];
function camera(e: Eye, aspect: number) {
  const f = 1 / Math.tan(FOV / 2), near = 20, far = 7000, s = stand(e);
  return times([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0], view(s.at, s.right, s.up, s.back));
}
const sunlight = (() => {
  const right = unit(cross([0, 1, 0], SUN)), r = 860;
  return times([1 / r, 0, 0, 0, 0, 1 / r, 0, 0, 0, 0, -1 / 1200, 0, 0, 0, 0, 1], view([0, 0, 0], right, cross(SUN, right), SUN));
})();

const BOX = `#version 300 es
layout(location=0) in vec3 corner; layout(location=1) in vec3 side;
layout(location=2) in vec4 place; layout(location=3) in vec4 rise; layout(location=4) in vec4 paint;
uniform mat4 eye, sun; uniform float grown; uniform int pick;
out vec3 at, tone; flat out vec3 face; out vec4 shade; out vec2 wall; flat out vec4 about;
void main() {
  float p = clamp(grown * 1.8 - rise.z * 0.8, 0.0, 1.0), g = rise.w > 0.5 ? 1.0 - pow(1.0 - p, 3.0) * cos(p * 5.0) : p;
  float top = rise.x + (rise.y - rise.x) * max(g, 0.004);
  vec3 pos = vec3(place.x + corner.x * place.z, mix(rise.x, top, corner.y), place.y + corner.z * place.w);
  at = pos; face = side; tone = paint.rgb;
  wall = vec2(abs(side.x) > 0.5 ? corner.z * place.w : corner.x * place.z, pos.y - rise.x);
  about = vec4(rise.w, paint.a, abs(side.x) > 0.5 ? place.w : place.z, gl_InstanceID == pick ? 1.0 : 0.0);
  shade = sun * vec4(pos + side * 1.5, 1.0);
  gl_Position = eye * vec4(pos, 1.0);
}`;
const PIXEL = `#version 300 es
precision highp float; precision highp sampler2DShadow;
in vec3 at, tone; flat in vec3 face; in vec4 shade; in vec2 wall; flat in vec4 about;
uniform vec3 from, light; uniform sampler2DShadow map;
out vec4 color;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec3 s = shade.xyz / shade.w * 0.5 + 0.5; float lit = 0.0;
  for (int x = -1; x <= 1; x++) for (int y = -1; y <= 1; y++) lit += texture(map, vec3(s.xy + vec2(x, y) / ${SHADOW}.0, s.z - 0.0012));
  lit /= 9.0;
  float sun = max(dot(face, light), 0.0) * lit, sky = 0.5 + 0.5 * face.y;
  vec3 base = pow(tone, vec3(2.2)), c = base * (vec3(1.0, 0.95, 0.86) * sun * 1.15 + mix(vec3(0.17, 0.15, 0.3), vec3(0.36, 0.4, 0.58), sky));
  if (about.x > 0.5) {
    c *= 0.62 + 0.38 * smoothstep(0.0, 26.0, wall.y);
    if (face.y < 0.5) {
      // Windows, as many as fit. They fade out before they get too small to draw.
      vec2 cell = vec2(about.z / max(1.0, floor(about.z / 13.0)), 15.0), n = wall / cell, d = abs(fract(n) - 0.5), w = fwidth(n);
      float pane = (1.0 - smoothstep(0.24, 0.24 + w.x + 0.02, d.x)) * (1.0 - smoothstep(0.27, 0.27 + w.y + 0.02, d.y)) * step(1.0, n.y);
      pane *= 1.0 - smoothstep(0.25, 0.7, max(w.x, w.y));
      float on = step(0.62, hash(floor(n) + floor(at.xz / 40.0) * step(0.5, abs(face.zx))));
      c = mix(c, on > 0.5 ? vec3(1.0, 0.62, 0.2) : base * 0.05, pane * (on > 0.5 ? 0.8 : 0.55) * about.y);
    }
  }
  if (about.y < 0.5) c = mix(vec3(dot(c, vec3(0.3, 0.5, 0.2))) * 0.35, c, 0.12);
  if (about.w > 0.5) c = c * 1.2 + vec3(0.09);
  c = c / (c + 0.9) * 1.5;
  c = max(mix(vec3(dot(c, vec3(0.3, 0.59, 0.11))), c, 1.32), 0.0);
  c = mix(c, vec3(0.008, 0.007, 0.022), smoothstep(1900.0, 4600.0, distance(at, from)));
  color = vec4(pow(c, vec3(1.0 / 2.2)), 1.0);
}`;

function program(g: WebGL2RenderingContext, pixel: string) {
  const p = g.createProgram()!;
  for (const [kind, code] of [[g.VERTEX_SHADER, BOX], [g.FRAGMENT_SHADER, pixel]] as const) { const s = g.createShader(kind)!; g.shaderSource(s, code); g.compileShader(s); g.attachShader(p, s); }
  g.linkProgram(p);
  if (!g.getProgramParameter(p, g.LINK_STATUS) && !g.isContextLost()) throw Error(g.getProgramInfoLog(p) ?? "The 3D view did not start");
  const at = (n: string) => g.getUniformLocation(p, n);
  return { p, eye: at("eye"), sun: at("sun"), grown: at("grown"), pick: at("pick"), from: at("from"), light: at("light"), map: at("map") };
}
/** One box: position and direction of the side for each of its 30 corners. Nobody sees the bottom. */
const cube = new Float32Array([[1, 1], [0, 0], [0, 1], [2, 0], [2, 1]].flatMap(([a, s]) => [[0, 0], [1, 0], [1, 1], [0, 0], [1, 1], [0, 1]].flatMap(([u, v]) => { const c = [0, 0, 0], n = [0, 0, 0]; c[a] = s; c[(a + 1) % 3] = u; c[(a + 2) % 3] = v; n[a] = s * 2 - 1; return [...c, ...n]; })));

function start(canvas: HTMLCanvasElement) {
  const g = canvas.getContext("webgl2", { antialias: true, alpha: true, powerPreference: "low-power" });
  if (!g) return null;
  const main = program(g, PIXEL), dark = program(g, "#version 300 es\nprecision lowp float;void main(){}");
  const shape = g.createVertexArray(), boxes = g.createBuffer();
  g.bindVertexArray(shape);
  g.bindBuffer(g.ARRAY_BUFFER, g.createBuffer()); g.bufferData(g.ARRAY_BUFFER, cube, g.STATIC_DRAW);
  [0, 1].forEach((i) => { g.enableVertexAttribArray(i); g.vertexAttribPointer(i, 3, g.FLOAT, false, 24, i * 12); });
  g.bindBuffer(g.ARRAY_BUFFER, boxes);
  [2, 3, 4].forEach((i) => { g.enableVertexAttribArray(i); g.vertexAttribPointer(i, 4, g.FLOAT, false, 48, (i - 2) * 16); g.vertexAttribDivisor(i, 1); });
  const map = g.createTexture(), under = g.createFramebuffer();
  g.bindTexture(g.TEXTURE_2D, map); g.texStorage2D(g.TEXTURE_2D, 1, g.DEPTH_COMPONENT24, SHADOW, SHADOW);
  for (const [k, v] of [[g.TEXTURE_MIN_FILTER, g.LINEAR], [g.TEXTURE_MAG_FILTER, g.LINEAR], [g.TEXTURE_WRAP_S, g.CLAMP_TO_EDGE], [g.TEXTURE_WRAP_T, g.CLAMP_TO_EDGE], [g.TEXTURE_COMPARE_MODE, g.COMPARE_REF_TO_TEXTURE]]) g.texParameteri(g.TEXTURE_2D, k, v);
  g.bindFramebuffer(g.FRAMEBUFFER, under); g.framebufferTexture2D(g.FRAMEBUFFER, g.DEPTH_ATTACHMENT, g.TEXTURE_2D, map, 0);
  g.drawBuffers([g.NONE]);
  g.enable(g.DEPTH_TEST);
  let total = 0, cast = -1;
  return {
    g,
    fill(all: Tower[], look: Look) {
      const data = new Float32Array((all.length + 1) * 12);
      data.set([-HALF - 14, -HALF - 14, GROUND + 28, GROUND + 28, -16, -0.5, 0, 0, 0.2, 0.21, 0.36, 1]);
      all.forEach(({ cell: { x, y, w, h, b, depth, solid }, low, high }, i) => {
        const [r, gr, bl] = solid ? rgb(look.tint(b)) : [38 + depth * 11, 40 + depth * 11, 62 + depth * 14];
        data.set([x - HALF, y - HALF, w, h, low, high, Math.hypot(x + w / 2 - HALF, y + h / 2 - HALF) / 710, solid ? 1 : 0, r / 255, gr / 255, bl / 255, !solid || !look.on || look.on(b) ? 1 : 0], (i + 1) * 12);
      });
      g.bindBuffer(g.ARRAY_BUFFER, boxes); g.bufferData(g.ARRAY_BUFFER, data, g.DYNAMIC_DRAW);
      total = all.length + 1; cast = -1;
    },
    draw(e: Eye, grown: number, pick: number) {
      g.bindVertexArray(shape);
      // The shadows only change while the city grows.
      if (cast !== grown) {
        cast = grown;
        g.bindFramebuffer(g.FRAMEBUFFER, under); g.viewport(0, 0, SHADOW, SHADOW); g.clear(g.DEPTH_BUFFER_BIT);
        g.useProgram(dark.p); g.uniformMatrix4fv(dark.eye, false, sunlight); g.uniform1f(dark.grown, grown);
        g.drawArraysInstanced(g.TRIANGLES, 0, 30, total);
      }
      g.bindFramebuffer(g.FRAMEBUFFER, null); g.viewport(0, 0, canvas.width, canvas.height); g.clear(g.COLOR_BUFFER_BIT | g.DEPTH_BUFFER_BIT);
      g.useProgram(main.p);
      g.uniformMatrix4fv(main.eye, false, camera(e, canvas.width / canvas.height)); g.uniformMatrix4fv(main.sun, false, sunlight);
      g.uniform1f(main.grown, grown); g.uniform1i(main.pick, pick < 0 ? -1 : pick + 1); g.uniform3fv(main.from, stand(e).at); g.uniform3fv(main.light, SUN); g.uniform1i(main.map, 0);
      g.drawArraysInstanced(g.TRIANGLES, 0, 30, total);
    },
  };
}

/** The first tower that a look through this point of the picture meets. x and y go from -1 to 1. */
function meet(all: Tower[], e: Eye, x: number, y: number, aspect: number) {
  const s = stand(e), t = Math.tan(FOV / 2), way = s.back.map((b, i) => -b + s.right[i] * x * t * aspect + s.up[i] * y * t);
  let best = -1, near = Infinity;
  all.forEach(({ cell: c, low, high }, i) => {
    const min = [c.x - HALF, low, c.y - HALF], max = [min[0] + c.w, high, min[2] + c.h];
    let a = 0, b = near;
    for (let k = 0; k < 3; k++) { const p = (min[k] - s.at[k]) / way[k], q = (max[k] - s.at[k]) / way[k]; a = Math.max(a, Math.min(p, q)); b = Math.min(b, Math.max(p, q)); }
    if (a < b) (near = a), (best = i);
  });
  return best;
}

export interface Hit { cell: Cell; x: number; y: number }

export function City({ space, look, hover, act }: { space: Space; look: Look; hover: (hit: Hit | null) => void; act: (cell: Cell, inwards: boolean) => void }) {
  const box = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null), names = useRef<HTMLDivElement>(null);
  const [spin, setSpin] = useState(false);
  const [problem, setProblem] = useState("");
  const [fresh, setFresh] = useState(0);
  const world = useRef({ gl: null as ReturnType<typeof start>, towers: [] as Tower[], eye: { ...START, yaw: START.yaw - 1.3, far: START.far * 1.5 }, want: { ...START }, born: 0, pick: -1, spin: false, frame: 0, last: 0, drag: null as null | { x: number; y: number; far: number; pan: boolean } });
  const towers = useMemo<Tower[]>(() => {
    const cells = lay(space.root, GROUND, GROUND, true), most = Math.max(1, ...cells.map((c) => (c.solid ? c.b.size : 0)));
    return cells.map((cell) => { const low = cell.depth * 5; return { cell, low, high: low + (cell.solid ? 6 + TALL * (cell.b.what === "small" ? 0.25 : 1) * (cell.b.size / most) ** 0.5 : 5) }; });
  }, [space.root]);
  const labels = useMemo(() => towers.filter((t) => t.cell.depth === 0 && t.cell.b.size > space.root.size * 0.025).sort((a, b) => b.cell.b.size - a.cell.b.size).slice(0, 9)
    .map((t) => ({ cell: t.cell, high: Math.max(...towers.filter((o) => o.cell.top === t.cell.top).map((o) => o.high)) + 14 })), [towers, space.root.size]);

  /** Draws until everything stands still, and then nothing at all until something changes. */
  const wake = () => {
    const w = world.current;
    if (w.frame) return;
    w.last = performance.now();
    const step = (now: number) => {
      const past = Math.min(50, now - w.last), c = canvas.current;
      w.frame = 0; w.last = now;
      if (!w.gl || !c || !c.width) return;
      if (w.spin && !w.drag) w.want.yaw += past * 0.00022;
      let moving = w.spin;
      const pull = calm() ? 1 : 1 - Math.exp(-past / 95);
      for (const k of ["yaw", "pitch", "far", "x", "z"] as const) {
        const off = w.want[k] - w.eye[k];
        if (Math.abs(off) > (k === "yaw" || k === "pitch" ? 0.0004 : 0.2)) (w.eye[k] += off * pull), (moving = true); else w.eye[k] = w.want[k];
      }
      const grown = calm() ? 1 : Math.min(1, (now - w.born) / 1500);
      w.gl.draw(w.eye, grown, w.pick);
      const m = camera(w.eye, c.width / c.height), { clientWidth: wide, clientHeight: tall } = c;
      const taken: number[][] = [];
      labelsNow.current.forEach(({ cell, high }, i) => {
        const el = names.current?.children[i] as HTMLElement | undefined, p = [cell.x + cell.w / 2 - HALF, high * grown, cell.y + cell.h / 2 - HALF, 1];
        const [x, y, , d] = [0, 1, 2, 3].map((r) => p.reduce((n, v, k) => n + m[k * 4 + r] * v, 0));
        if (!el) return;
        // The biggest comes first, and a name that would cover it stays away.
        const px = ((x / d + 1) / 2) * wide, py = ((1 - y / d) / 2) * tall, half = el.offsetWidth / 2 + 3, free = d > 0 && !taken.some(([a, b, c]) => Math.abs(a - px) < c + half && Math.abs(b - py) < 32);
        if (free) taken.push([px, py, half]);
        el.style.transform = `translate(${px}px, ${py}px) translate(-50%, -100%)`;
        el.style.opacity = free ? String(grown) : "0";
      });
      if (moving || grown < 1) w.frame = requestAnimationFrame(step);
    };
    w.frame = requestAnimationFrame(step);
  };
  const labelsNow = useRef(labels);
  labelsNow.current = labels;

  useEffect(() => {
    const w = world.current, c = canvas.current!;
    try { w.gl = start(c); if (!w.gl) setProblem("This PC can't draw 3D here. Blocks shows the same files."); } catch (e) { setProblem(String(e)); }
    const lost = (e: Event) => { e.preventDefault(); w.gl = null; }, back = () => setFresh((n) => n + 1);
    // React listens in a way that can't stop the page from scrolling.
    const wheel = (e: WheelEvent) => { e.preventDefault(); w.want.far = Math.min(3200, Math.max(260, w.want.far * Math.exp(Math.max(-120, Math.min(120, e.deltaY)) * 0.0016))); wake(); };
    const size = new ResizeObserver(() => { const d = Math.min(2, devicePixelRatio || 1); c.width = Math.round(c.clientWidth * d); c.height = Math.round(c.clientHeight * d); wake(); });
    c.addEventListener("webglcontextlost", lost); c.addEventListener("webglcontextrestored", back); box.current!.addEventListener("wheel", wheel, { passive: false }); size.observe(c);
    const stage = box.current!;
    return () => { cancelAnimationFrame(w.frame); w.frame = 0; size.disconnect(); stage.removeEventListener("wheel", wheel); c.removeEventListener("webglcontextlost", lost); c.removeEventListener("webglcontextrestored", back); };
  }, [fresh]);
  const dir = space.root.dir;
  useEffect(() => { const w = world.current; w.born = performance.now(); w.want = { ...START, yaw: w.want.yaw }; }, [dir]);
  useEffect(() => { const w = world.current; w.towers = towers; w.pick = -1; w.gl?.fill(towers, look); hover(null); wake(); }, [towers, look, fresh]);
  useEffect(() => { world.current.spin = spin; wake(); }, [spin]);

  const find = (e: { clientX: number; clientY: number }) => {
    const w = world.current, r = canvas.current!.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
    return { i: meet(w.towers, w.eye, (x / r.width) * 2 - 1, 1 - (y / r.height) * 2, r.width / r.height), x, y };
  };
  const mark = (pick: number) => { if (world.current.pick !== pick) { world.current.pick = pick; wake(); } };
  const move = (e: PointerEvent) => {
    const w = world.current, d = w.drag;
    if (!d) { const { i, x, y } = find(e); mark(i); return hover(i < 0 ? null : { cell: w.towers[i].cell, x, y }); }
    const [dx, dy] = [e.clientX - d.x, e.clientY - d.y];
    [d.x, d.y] = [e.clientX, e.clientY]; d.far += Math.abs(dx) + Math.abs(dy);
    if (d.far < 5) return;
    hover(null); mark(-1);
    if (d.pan) {
      const step = (w.eye.far * 2 * Math.tan(FOV / 2)) / canvas.current!.clientHeight, { yaw } = w.eye, keep = (n: number) => Math.max(-HALF, Math.min(HALF, n));
      w.want.x = keep(w.want.x - (dx * Math.cos(yaw) + dy * Math.sin(yaw)) * step); w.want.z = keep(w.want.z + (dx * Math.sin(yaw) - dy * Math.cos(yaw)) * step);
    } else turn(-dx * 0.0062, dy * 0.0052);
    wake();
  };
  const turn = (yaw: number, pitch: number) => { const w = world.current.want; w.yaw += yaw; w.pitch = Math.max(0.09, Math.min(1.5, w.pitch + pitch)); wake(); };
  const zoom = (by: number) => { const w = world.current.want; w.far = Math.min(3200, Math.max(260, w.far * by)); wake(); };
  const up = (e: PointerEvent) => {
    const d = world.current.drag;
    world.current.drag = null; wake();
    if (!d || d.far >= 5) return;
    const { i } = find(e);
    if (i >= 0) act(world.current.towers[i].cell, e.button === 2);
  };
  const keys: Record<string, () => void> = { ArrowLeft: () => turn(-0.25, 0), ArrowRight: () => turn(0.25, 0), ArrowUp: () => turn(0, 0.15), ArrowDown: () => turn(0, -0.15), "+": () => zoom(0.8), "=": () => zoom(0.8), "-": () => zoom(1.25) };
  return (
    <div ref={box} className="stage city">
      <canvas ref={canvas} tabIndex={0} role="img" aria-label={`${space.root.name} as a city in 3D. Arrow keys turn it, plus and minus zoom. The list shows the same as text.`}
        onKeyDown={(e) => { const k = keys[e.key]; if (k) { e.preventDefault(); k(); } }}
        onPointerDown={(e) => { if (e.button > 2) return; e.currentTarget.setPointerCapture(e.pointerId); world.current.drag = { x: e.clientX, y: e.clientY, far: 0, pan: e.button > 0 || e.shiftKey }; }}
        onPointerMove={move} onPointerUp={up} onPointerCancel={() => (world.current.drag = null)} onPointerLeave={() => { hover(null); mark(-1); }} onContextMenu={(e) => e.preventDefault()} />
      <div ref={names} className="names" aria-hidden>{labels.map(({ cell }) => <span key={`${cell.b.dir}.${cell.b.file}`}><b translate={cell.b.what === "small" ? undefined : "no"}>{cell.b.what === "small" ? "Smaller files" : cell.top.name}</b> {bytes(cell.top.size)}</span>)}</div>
      {problem ? <p role="alert" className="absolute inset-0 grid place-items-center text-white">{problem}</p> : (
        <div className="pilot" role="group" aria-label="Camera">
          <button className="press" aria-pressed={spin} onClick={() => setSpin(!spin)}><Orbit size={16} aria-hidden />Spin</button>
          <button className="press" aria-label="Closer" title="Closer" onClick={() => zoom(0.75)}><Plus size={16} aria-hidden /></button>
          <button className="press" aria-label="Further away" title="Further away" onClick={() => zoom(1.33)}><Minus size={16} aria-hidden /></button>
          <button className="press" aria-label="Back to the start view" title="Back to the start view" onClick={() => { world.current.want = { ...START }; wake(); }}><RotateCcw size={16} aria-hidden /></button>
        </div>
      )}
    </div>
  );
}
