import { paint, type SceneId } from "./scenes";

/** Draws a design for a cooler's screen. The editor, the hidden window behind a USB screen, a second monitor and NZXT CAM all use this. */
export type Metric = "cpu" | "cpu_temp" | "cpu_mhz" | "gpu" | "gpu_temp" | "gpu_mhz" | "fan" | "vram" | "ram" | "watts" | "down" | "up";
export type Values = Partial<Record<Metric, number | null>>;
export type PartKind = "value" | "ring" | "bar" | "graph" | "text" | "clock" | "date";
/** x and y are the middle, on a square of 480. */
export interface ScreenPart { id: string; kind: PartKind; metric: Metric; x: number; y: number; size: number; color: string; label: boolean; text: string }
export interface Design { id: string; name: string; scene: SceneId | "picture" | "plain"; a: string; b: string; /** 0 to 0.9 */ dim: number; picture: string | null; parts: ScreenPart[] }

export const METRICS: Record<Metric, { name: string; short: string; unit: string; most: number }> = {
  cpu_temp: { name: "CPU temperature", short: "CPU", unit: "°", most: 100 }, cpu: { name: "CPU usage", short: "CPU", unit: "%", most: 100 }, cpu_mhz: { name: "CPU speed", short: "CPU", unit: "GHz", most: 6000 },
  gpu_temp: { name: "Graphics card temperature", short: "GPU", unit: "°", most: 100 }, gpu: { name: "Graphics card usage", short: "GPU", unit: "%", most: 100 }, gpu_mhz: { name: "Graphics card speed", short: "GPU", unit: "MHz", most: 3200 },
  fan: { name: "Graphics card fan", short: "FAN", unit: "%", most: 100 }, vram: { name: "Graphics memory", short: "VRAM", unit: "%", most: 100 }, ram: { name: "Memory", short: "RAM", unit: "%", most: 100 },
  watts: { name: "Power of the whole PC", short: "POWER", unit: "W", most: 600 }, down: { name: "Download", short: "DOWN", unit: "", most: 0 }, up: { name: "Upload", short: "UP", unit: "", most: 0 },
};
const FONT = '"Bahnschrift", "Segoe UI Variable Display", "Segoe UI", sans-serif';

/** The number and its unit apart, because the unit is drawn smaller. */
export function reading(metric: Metric, v: number | null | undefined): [string, string] {
  if (v == null) return ["–", ""];
  if (metric === "cpu_mhz") return [(v / 1000).toFixed(1), "GHz"];
  if (metric === "down" || metric === "up") return v < 1024 * 1000 ? [String(Math.round(v / 1024)), "KB/s"] : [(v / 1048576).toFixed(v < 10485760 ? 1 : 0), "MB/s"];
  return [String(Math.round(v)), METRICS[metric].unit];
}

interface Moving { frames: ImageBitmap[]; ends: number[]; total: number }

export class Painter {
  private time = Math.random() * 40;
  private last = 0;
  private values: Values = {};
  private shown: Values = {};
  private past = new Map<Metric, number[]>();
  private source = "";
  private still: HTMLImageElement | null = null;
  private moving: Moving | null = null;

  /** New readings. Numbers glide there, graphs get one more point. */
  read(values: Values) {
    this.values = values;
    for (const m of Object.keys(METRICS) as Metric[]) {
      const v = values[m];
      if (v == null) continue;
      const list = this.past.get(m) ?? [];
      list.push(v);
      if (list.length > 60) list.shift();
      this.past.set(m, list);
    }
  }

  private load(picture: string) {
    this.source = picture;
    this.still = this.moving = null;
    const image = new Image();
    image.onload = () => { if (this.source === picture) this.still = image; };
    image.src = picture;
    if (picture.startsWith("data:image/gif")) void unroll(picture).then((m) => { if (this.source === picture) this.moving = m; }, () => {});
  }

  private background(c: CanvasRenderingContext2D, d: Design, w: number, h: number) {
    c.fillStyle = "#000";
    c.fillRect(0, 0, w, h);
    if (d.scene === "picture") {
      if (d.picture && d.picture !== this.source) this.load(d.picture);
      let image: CanvasImageSource | null = this.still, iw = this.still?.naturalWidth ?? 0, ih = this.still?.naturalHeight ?? 0;
      if (this.moving) {
        const at = (this.time * 1000) % this.moving.total;
        const frame = this.moving.frames[Math.max(0, this.moving.ends.findIndex((e) => e > at))];
        [image, iw, ih] = [frame, frame.width, frame.height];
      }
      if (image && iw && ih) {
        const k = Math.max(w / iw, h / ih);
        c.drawImage(image, (w - iw * k) / 2, (h - ih * k) / 2, iw * k, ih * k);
      }
    } else {
      // Half the dots of a large monitor are plenty for soft light, and spare the graphics card.
      const k = Math.min(1, 720 / Math.max(w, h));
      const sw = Math.round(w * k), sh = Math.round(h * k), made = d.scene === "plain" ? null : paint(d.scene, sw, sh, this.time, d.a, d.b);
      if (made) c.drawImage(made, 0, made.height - sh, sw, sh, 0, 0, w, h);
      else {
        const g = c.createRadialGradient(w * 0.3, h * 0.2, 0, w / 2, h / 2, Math.max(w, h) * 0.75);
        g.addColorStop(0, d.a);
        g.addColorStop(1, d.b);
        c.fillStyle = g;
        c.fillRect(0, 0, w, h);
      }
    }
    if (d.dim) { c.fillStyle = `rgb(0 0 0 / ${d.dim})`; c.fillRect(0, 0, w, h); }
  }

  /** `now` in milliseconds. */
  draw(c: CanvasRenderingContext2D, d: Design, now: number, turn = 0) {
    const { width, height } = c.canvas;
    const gone = Math.min(0.25, Math.max(0, (now - (this.last || now)) / 1000));
    this.last = now;
    const busy = Math.max(this.values.cpu ?? 0, this.values.gpu ?? 0) / 100;
    // The harder the PC works, the faster everything moves.
    this.time += gone * (0.75 + busy * 1.1);
    for (const m of Object.keys(METRICS) as Metric[]) {
      const to = this.values[m], from = this.shown[m];
      this.shown[m] = to == null ? null : from == null ? to : from + (to - from) * Math.min(1, gone * 4);
    }
    c.save();
    const side = turn % 180 !== 0, w = side ? height : width, h = side ? width : height;
    c.translate(width / 2, height / 2);
    c.rotate((turn * Math.PI) / 180);
    c.translate(-w / 2, -h / 2);
    this.background(c, d, w, h);
    const k = Math.min(w, h) / 480;
    c.translate((w - 480 * k) / 2, (h - 480 * k) / 2);
    c.scale(k, k);
    for (const p of d.parts) this.part(c, p);
    c.restore();
  }

  private write(c: CanvasRenderingContext2D, text: string, x: number, y: number, size: number, color: string, weight = 600) {
    c.font = `${weight} ${size}px ${FONT}`;
    c.shadowColor = "rgb(0 0 0 / 0.75)";
    c.shadowBlur = Math.max(6, size * 0.16);
    c.fillStyle = color;
    c.fillText(text, x, y);
    c.shadowBlur = 0;
    return c.measureText(text).width;
  }

  private part(c: CanvasRenderingContext2D, p: ScreenPart) {
    c.save();
    c.translate(p.x, p.y);
    c.textBaseline = "alphabetic";
    c.textAlign = "center";
    const about = METRICS[p.metric], v = this.shown[p.metric], share = Math.min(1, Math.max(0, (v ?? 0) / (about.most || Math.max(1, ...(this.past.get(p.metric) ?? [1])))));
    if (p.kind === "value") {
      const [number, unit] = reading(p.metric, v), small = unit.length > 1 ? p.size * 0.36 : p.size * 0.72;
      c.font = `600 ${p.size}px ${FONT}`;
      const wide = c.measureText(number).width;
      c.font = `400 ${small}px ${FONT}`;
      const more = c.measureText(unit).width;
      // A degree sign hangs outside, so the number itself stays in the middle.
      const left = unit === "°" ? -wide / 2 : -(wide + more + p.size * 0.06) / 2;
      c.textAlign = "left";
      this.write(c, number, left, p.size * 0.36, p.size, p.color);
      this.write(c, unit, left + wide + p.size * 0.04, unit === "°" ? p.size * 0.18 : p.size * 0.36, small, p.color, 400);
      c.textAlign = "center";
      if (p.label) this.write(c, about.short, 0, p.size * 0.36 + Math.max(20, p.size * 0.32), Math.max(15, p.size * 0.22), "rgb(255 255 255 / 0.85)", 400);
    } else if (p.kind === "ring") {
      const from = Math.PI * 0.75, all = Math.PI * 1.5, wide = Math.max(6, p.size * 0.085);
      c.lineWidth = wide;
      c.lineCap = "round";
      c.strokeStyle = "rgb(0 0 0 / 0.45)";
      c.beginPath(); c.arc(0, 0, p.size, from, from + all); c.stroke();
      c.strokeStyle = "rgb(255 255 255 / 0.13)"; c.stroke();
      if (share > 0.004) {
        c.strokeStyle = p.color; c.shadowColor = p.color; c.shadowBlur = wide * 1.4;
        c.beginPath(); c.arc(0, 0, p.size, from, from + all * share); c.stroke();
        c.shadowBlur = 0;
        c.fillStyle = "#fff";
        c.beginPath(); c.arc(Math.cos(from + all * share) * p.size, Math.sin(from + all * share) * p.size, wide * 0.3, 0, 7); c.fill();
      }
      if (p.label) {
        const [number, unit] = reading(p.metric, v);
        this.write(c, number + (unit.length === 1 ? unit : ""), 0, p.size * 0.16, p.size * 0.52, "#fff");
        this.write(c, about.short, 0, p.size * 0.86, Math.max(13, p.size * 0.2), "rgb(255 255 255 / 0.85)", 400);
      }
    } else if (p.kind === "bar") {
      const wide = p.size, high = Math.max(8, p.size * 0.07);
      c.fillStyle = "rgb(0 0 0 / 0.5)"; round(c, -wide / 2, -high / 2, wide, high);
      c.fillStyle = "rgb(255 255 255 / 0.14)"; round(c, -wide / 2, -high / 2, wide, high);
      c.fillStyle = p.color; c.shadowColor = p.color; c.shadowBlur = high;
      if (share > 0.004) round(c, -wide / 2, -high / 2, Math.max(high, wide * share), high);
      c.shadowBlur = 0;
      if (p.label) {
        const size = Math.max(15, p.size * 0.105);
        c.textAlign = "left"; this.write(c, about.short, -wide / 2, -high * 1.1, size, "#fff", 400);
        c.textAlign = "right"; this.write(c, reading(p.metric, v).join(about.unit.length === 1 ? "" : " "), wide / 2, -high * 1.1, size, "#fff");
      }
    } else if (p.kind === "graph") {
      const list = this.past.get(p.metric) ?? [], wide = p.size, high = p.size * 0.36, top = about.most || Math.max(1, ...list) * 1.15;
      if (list.length > 1) {
        const at = (i: number): [number, number] => [wide / 2 - (list.length - 1 - i) * (wide / 59), high / 2 - Math.min(1, list[i] / top) * high];
        c.beginPath();
        list.forEach((_, i) => c.lineTo(...at(i)));
        c.lineWidth = 3; c.lineJoin = "round"; c.strokeStyle = p.color; c.shadowColor = p.color; c.shadowBlur = 10; c.stroke(); c.shadowBlur = 0;
        c.lineTo(wide / 2, high / 2); c.lineTo(at(0)[0], high / 2); c.closePath();
        const g = c.createLinearGradient(0, -high / 2, 0, high / 2);
        g.addColorStop(0, `${p.color}88`); g.addColorStop(1, `${p.color}00`);
        c.fillStyle = g; c.fill();
      }
      if (p.label) this.write(c, `${about.short} ${reading(p.metric, v).join(about.unit.length === 1 ? "" : " ")}`, 0, high / 2 + Math.max(18, p.size * 0.1), Math.max(14, p.size * 0.08), "#fff", 400);
    } else {
      const now = new Date();
      const text = p.kind === "clock" ? now.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) : p.kind === "date" ? now.toLocaleDateString(undefined, { weekday: "short", day: "numeric", month: "short" }) : p.text;
      this.write(c, text, 0, p.size * 0.36, p.size, p.color, p.kind === "date" ? 400 : 600);
    }
    c.restore();
  }
}

function round(c: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
  c.beginPath();
  c.roundRect(x, y, w, h, h / 2);
  c.fill();
}

/** Every picture of a GIF, small enough for a cooler. */
async function unroll(url: string): Promise<Moving | null> {
  if (!("ImageDecoder" in window)) return null;
  const data = Uint8Array.from(atob(url.slice(url.indexOf(",") + 1)), (c) => c.charCodeAt(0));
  const decoder = new ImageDecoder({ data, type: "image/gif" });
  await decoder.tracks.ready;
  const frames: ImageBitmap[] = [], ends: number[] = [];
  let total = 0;
  // shortcut: longer GIFs start again after 240 pictures, raise it if memory allows.
  for (let i = 0; i < Math.min(240, decoder.tracks.selectedTrack?.frameCount ?? 0); i++) {
    const { image } = await decoder.decode({ frameIndex: i });
    total += Math.max(20, (image.duration ?? 100_000) / 1000);
    ends.push(total);
    const k = Math.min(1, 480 / Math.min(image.displayWidth, image.displayHeight));
    frames.push(await createImageBitmap(image, { resizeWidth: Math.max(1, Math.round(image.displayWidth * k)), resizeHeight: Math.max(1, Math.round(image.displayHeight * k)) }));
    image.close();
  }
  decoder.close();
  return frames.length > 1 ? { frames, ends, total } : null;
}

const P = (kind: PartKind, metric: Metric, x: number, y: number, size: number, color: string, label = true, text = ""): ScreenPart => ({ id: `${kind}-${metric}-${x}-${y}`, kind, metric, x, y, size, color, label, text });
const D = (id: string, name: string, scene: Design["scene"], a: string, b: string, dim: number, parts: ScreenPart[]): Design => ({ id, name, scene, a, b, dim, picture: null, parts });

export const READY: Design[] = [
  D("reactor", "Reactor core", "reactor", "#16b8ff", "#7a5cff", 0.1, [P("value", "cpu_temp", 240, 232, 104, "#ffffff"), P("value", "gpu_temp", 240, 366, 34, "#9fe4ff", false)]),
  D("event", "Event horizon", "hole", "#ff7a1a", "#ffc46b", 0.05, [P("value", "cpu_temp", 240, 222, 84, "#ffffff", false), P("text", "cpu", 240, 292, 20, "#ffd9a8", false, "CPU")]),
  D("tesla", "Tesla coil", "plasma", "#b23cff", "#27c3ff", 0.25, [P("value", "cpu", 240, 226, 92, "#ffffff"), P("bar", "ram", 240, 372, 170, "#c07bff")]),
  D("mercury", "Mercury", "liquid", "#2a3550", "#c9d6f2", 0.32, [P("clock", "cpu", 240, 214, 118, "#ffffff", false), P("date", "cpu", 240, 300, 30, "#e6ecfb", false)]),
  D("nebula", "Deep space", "nebula", "#3b2bff", "#ff3d9a", 0.12, [P("ring", "cpu_temp", 150, 236, 82, "#7d8bff"), P("ring", "gpu_temp", 330, 236, 82, "#ff74b8"), P("clock", "cpu", 240, 382, 38, "#ffffff", false)]),
  D("tunnel", "Neon tunnel", "tunnel", "#00e5a8", "#0091ff", 0.3, [P("ring", "gpu", 240, 240, 214, "#25ffc0", false), P("value", "gpu_temp", 240, 226, 110, "#ffffff"), P("value", "watts", 240, 372, 36, "#a9ffe6", false)]),
  D("aurora", "Northern lights", "aurora", "#19ff9c", "#8a4bff", 0.05, [P("clock", "cpu", 240, 176, 96, "#ffffff", false), P("value", "cpu_temp", 158, 322, 54, "#b7ffe0"), P("value", "gpu_temp", 322, 322, 54, "#d9c4ff")]),
  D("sunset", "Neon sunset", "grid", "#ff2f92", "#ff9a3d", 0.08, [P("value", "cpu_temp", 156, 372, 58, "#ffffff"), P("value", "gpu_temp", 324, 372, 58, "#ffffff"), P("clock", "cpu", 240, 92, 48, "#ffe0c2", false)]),
  D("lava", "Lava lamp", "lava", "#ff3a1f", "#ffb21f", 0.18, [P("value", "cpu_temp", 240, 226, 128, "#ffffff")]),
  D("lightspeed", "Light speed", "warp", "#4aa3ff", "#ffffff", 0.2, [P("value", "down", 240, 196, 66, "#ffffff"), P("value", "up", 240, 326, 40, "#a8d1ff")]),
  D("silk", "Silk", "silk", "#ff4d8d", "#5a7dff", 0.15, [P("graph", "cpu", 240, 176, 300, "#ff86b4"), P("graph", "gpu", 240, 320, 300, "#8fa6ff")]),
  D("cockpit", "Cockpit", "plain", "#13203a", "#04060d", 0, [P("ring", "cpu", 240, 240, 218, "#28c8ff", false), P("ring", "gpu", 240, 240, 188, "#ff4fa0", false), P("ring", "ram", 240, 240, 158, "#ffc23d", false), P("value", "cpu_temp", 178, 226, 58, "#7fe0ff"), P("value", "gpu_temp", 302, 226, 58, "#ff9ccb"), P("clock", "cpu", 240, 408, 38, "#ffffff", false)]),
];
export const find = (id: string, own: Design[]) => own.find((d) => d.id === id) ?? READY.find((d) => d.id === id) ?? READY[0];
