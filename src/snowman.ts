/** Draws the snow, the balls and the snowmen of the Snowfall theme. Everything is drawn here, so nothing is a picture somebody owns. */
type G = CanvasRenderingContext2D;
export type Figure = {
  /** Radii from the ground up: one ball, two, or a whole snowman. */
  r: number[];
  /** How far the ball has rolled, in radians. */
  turn?: number;
  lean?: number;
  /** Below 0 it is pressed flat, above 0 stretched. */
  press?: number;
  /** Seconds since it was finished: the face, arms, scarf and hat arrive one after another. */
  age?: number;
  look?: number;
  /** Where it looks, from -1 to 1. */
  gaze?: [number, number];
  /** 1 while it waves, then down to 0. */
  wave?: number;
  shut?: boolean;
  time?: number;
};
const TAU = Math.PI * 2;
/** Scarf and hat: the light side, the colour, the dark side. */
const CLOTHES = [
  { scarf: ["#ff8577", "#e8412f", "#a31f1c"], hat: "top" },
  { scarf: ["#6fe0cf", "#17a594", "#0a665e"], hat: "knit" },
  { scarf: ["#ffd277", "#f0a01e", "#ad6508"], hat: "top" },
  { scarf: ["#b9a2ff", "#7c56ec", "#4a2ba6"], hat: "knit" },
  { scarf: ["#8cc8ff", "#2f86e8", "#1a4f9e"], hat: "knit" },
];
export const LOOKS = CLOTHES.length;

/** Overshoots a little and settles. */
const pop = (age: number, from: number, time: number) => {
  const x = Math.min(1, Math.max(0, (age - from) / time)) - 1;
  return x === -1 ? 0 : 1 + 2.4 * x ** 3 + 1.4 * x ** 2;
};
const circle = (g: G, x: number, y: number, r: number) => { g.beginPath(); g.arc(x, y, Math.max(0, r), 0, TAU); };

function ball(g: G, x: number, y: number, r: number, turn: number) {
  const f = g.createRadialGradient(x - r * 0.34, y - r * 0.42, r * 0.08, x - r * 0.08, y - r * 0.1, r * 1.12);
  f.addColorStop(0, "#ffffff"); f.addColorStop(0.42, "#f6faff"); f.addColorStop(0.74, "#d5e3f8"); f.addColorStop(1, "#8fabd6");
  circle(g, x, y, r); g.fillStyle = f; g.fill();
  g.save(); g.clip();
  // Small dents, so the eye sees it roll.
  g.fillStyle = "rgb(118 150 204 / 0.3)";
  for (let i = 0; i < 7; i++) {
    const a = i * 2.4 + turn, d = r * (0.3 + 0.5 * ((i * 0.37) % 1));
    g.beginPath(); g.ellipse(x + Math.cos(a) * d, y + Math.sin(a) * d, r * 0.1, r * 0.055, a + 1.6, 0, TAU); g.fill();
  }
  // Light from the snow below.
  g.strokeStyle = "rgb(226 240 255 / 0.75)"; g.lineWidth = r * 0.09;
  g.beginPath(); g.arc(x, y, r * 0.95, 0.35, 1.5); g.stroke();
  g.restore();
}

function shade(g: G, x: number, y: number, r: number, from: number) {
  g.save(); circle(g, x, y, r); g.clip();
  const f = g.createRadialGradient(x, from, 0, x, from, r * 0.95);
  f.addColorStop(0, "rgb(52 82 146 / 0.55)"); f.addColorStop(1, "rgb(52 82 146 / 0)");
  g.fillStyle = f; g.fillRect(x - r, y - r, r * 2, r * 2); g.restore();
}

function twig(g: G, x: number, y: number, side: number, length: number, angle: number, thick: number) {
  if (length <= 0.5) return;
  g.save(); g.translate(x, y); g.scale(side, 1); g.rotate(angle); g.lineCap = "round"; g.lineJoin = "round";
  const draw = (color: string, w: number, up: number) => {
    g.strokeStyle = color; g.lineWidth = w;
    g.beginPath(); g.moveTo(-length * 0.1, up); g.quadraticCurveTo(length * 0.5, up - length * 0.1, length, up); g.stroke();
    g.lineWidth = w * 0.72;
    g.beginPath(); g.moveTo(length * 0.66, up - length * 0.05); g.lineTo(length * 0.88, up - length * 0.32); g.moveTo(length * 0.72, up - length * 0.03); g.lineTo(length * 1.02, up + length * 0.22); g.stroke();
  };
  draw("#4c2d18", thick, 0); draw("#9a6a41", thick * 0.42, -thick * 0.2);
  g.restore();
}

function coal(g: G, x: number, y: number, r: number) {
  if (r <= 0.05) return;
  circle(g, x, y, r); g.fillStyle = "#1a2036"; g.fill();
  circle(g, x - r * 0.3, y - r * 0.34, r * 0.32); g.fillStyle = "rgb(255 255 255 / 0.85)"; g.fill();
}

function hat(g: G, kind: string, x: number, y: number, r: number, [light, main, dark]: string[]) {
  g.save(); g.translate(x, y);
  if (kind === "top") {
    const cloth = g.createLinearGradient(-r, 0, r, 0);
    cloth.addColorStop(0, "#2a3150"); cloth.addColorStop(0.32, "#4d5784"); cloth.addColorStop(0.6, "#262c49"); cloth.addColorStop(1, "#12162a");
    const w = r * 0.62, h = r * 1.02;
    g.fillStyle = cloth;
    g.beginPath(); g.moveTo(-w, 0); g.quadraticCurveTo(-w * 0.94, -h * 0.5, -w * 1.08, -h); g.quadraticCurveTo(0, -h * 1.16, w * 1.08, -h); g.quadraticCurveTo(w * 0.94, -h * 0.5, w, 0); g.closePath(); g.fill();
    g.beginPath(); g.ellipse(0, -h, w * 1.08, r * 0.12, 0, 0, TAU); g.fillStyle = "#56608e"; g.fill();
    const band = g.createLinearGradient(-w, 0, w, 0); band.addColorStop(0, main); band.addColorStop(0.35, light); band.addColorStop(1, dark);
    g.beginPath(); g.moveTo(-w * 0.99, -r * 0.05); g.quadraticCurveTo(0, r * 0.12, w * 0.99, -r * 0.05); g.lineTo(w * 0.96, -r * 0.32); g.quadraticCurveTo(0, -r * 0.16, -w * 0.96, -r * 0.32); g.closePath(); g.fillStyle = band; g.fill();
    g.beginPath(); g.ellipse(0, 0, r * 1.08, r * 0.2, 0, 0, TAU); g.fillStyle = "#161b31"; g.fill();
    g.beginPath(); g.ellipse(0, -r * 0.045, r * 1.06, r * 0.165, 0, 0, TAU); g.fillStyle = cloth; g.fill();
    // The part of the crown in front of the brim.
    g.beginPath(); g.moveTo(-w, -r * 0.1); g.quadraticCurveTo(0, r * 0.12, w, -r * 0.1); g.lineTo(w * 0.97, -r * 0.31); g.quadraticCurveTo(0, -r * 0.15, -w * 0.97, -r * 0.31); g.closePath(); g.fillStyle = band; g.fill();
  } else {
    const wool = g.createRadialGradient(-r * 0.35, -r * 0.75, r * 0.1, 0, -r * 0.3, r * 1.25);
    wool.addColorStop(0, light); wool.addColorStop(0.5, main); wool.addColorStop(1, dark);
    g.beginPath(); g.moveTo(-r * 0.95, 0); g.bezierCurveTo(-r * 0.98, -r * 0.95, -r * 0.42, -r * 1.12, 0, -r * 1.12); g.bezierCurveTo(r * 0.42, -r * 1.12, r * 0.98, -r * 0.95, r * 0.95, 0); g.closePath(); g.fillStyle = wool; g.fill();
    g.save(); g.clip(); g.strokeStyle = "rgb(255 255 255 / 0.2)"; g.lineWidth = r * 0.07;
    for (let i = -3; i <= 3; i++) { g.beginPath(); g.moveTo(i * r * 0.3, 0); g.quadraticCurveTo(i * r * 0.27, -r * 0.7, i * r * 0.06, -r * 1.14); g.stroke(); }
    g.restore();
    const rim = g.createLinearGradient(0, -r * 0.26, 0, r * 0.12); rim.addColorStop(0, "#ffffff"); rim.addColorStop(1, "#b9cdeb");
    g.beginPath(); g.roundRect(-r * 1.04, -r * 0.24, r * 2.08, r * 0.38, r * 0.19); g.fillStyle = rim; g.fill();
    const pom = g.createRadialGradient(-r * 0.1, -r * 1.38, 0, 0, -r * 1.28, r * 0.36); pom.addColorStop(0, "#fff"); pom.addColorStop(1, "#bcd0ee");
    g.fillStyle = pom;
    for (let i = 0; i < 9; i++) { circle(g, Math.cos(i * 0.7) * r * 0.17, -r * 1.27 + Math.sin(i * 0.7) * r * 0.17, r * 0.15); g.fill(); }
    circle(g, 0, -r * 1.27, r * 0.22); g.fill();
  }
  g.restore();
}

/** The middle of each ball above the ground. */
export function middles(r: number[]) {
  const at = [r[0] * 0.95];
  for (let i = 1; i < r.length; i++) at.push(at[i - 1] + (r[i - 1] + r[i]) * 0.76);
  return at;
}

/** Stands on 0, 0. */
export function figure(g: G, { r, turn = 0, lean = 0, press = 0, age = -1, look = 0, gaze = [0, 0], wave = 0, shut = false, time = 0 }: Figure) {
  const at = middles(r), whole = age >= 0 && r.length === 3, { scarf, hat: kind } = CLOTHES[look % LOOKS], [light, main, dark] = scarf;
  /** Leaning bends it: the head goes furthest. */
  const xs = at.map((y) => Math.sin(lean) * y * (0.55 + (0.45 * y) / at[at.length - 1]));
  g.save(); g.scale(1 - press * 0.55, 1 + press);
  if (whole) {
    const out = pop(age, 0.3, 0.42), size = r[1] * 1.5 * out, swing = -lean * 1.1;
    twig(g, xs[1] - r[1] * 0.78, -at[1] - r[1] * 0.18, -1, size, -0.42 + swing, r[1] * 0.15);
    twig(g, xs[1] + r[1] * 0.78, -at[1] - r[1] * 0.18, 1, size, -0.42 - swing - wave * (0.55 + 0.38 * Math.sin(time * 13)), r[1] * 0.15);
  }
  r.forEach((n, i) => {
    ball(g, xs[i], -at[i], n, r.length === 1 ? turn : i * 1.3 + 0.4);
    if (i < r.length - 1) shade(g, xs[i], -at[i], n, -at[i] - n * 1.02);
  });
  if (whole) {
    const [b, m, h] = r, [, mx, hx] = xs, my = -at[1], hy = -at[2], [lx, ly] = gaze;
    const button = pop(age, 0.1, 0.25);
    coal(g, mx + m * 0.05, my + m * 0.18, m * 0.115 * button); coal(g, mx + m * 0.05, my + m * 0.62, m * 0.115 * button); coal(g, xs[0] + b * 0.04, -at[0] - b * 0.38, b * 0.1 * button);

    const wrap = pop(age, 0.42, 0.35);
    if (wrap > 0) {
      const ny = hy + h * 0.86, w = h * 0.98 * wrap, sway = -lean * 1.6 + Math.sin(time * 2.1) * 0.05;
      g.save(); g.translate(hx * 0.6 + mx * 0.4, ny);
      g.save(); g.translate(h * 0.42, h * 0.1); g.rotate(sway - 0.12); g.scale(wrap, wrap);
      const tail = g.createLinearGradient(-h * 0.25, 0, h * 0.25, 0); tail.addColorStop(0, light); tail.addColorStop(0.45, main); tail.addColorStop(1, dark);
      g.beginPath(); g.moveTo(-h * 0.2, 0); g.quadraticCurveTo(-h * 0.24, h * 0.55, -h * 0.26, h * 1.08); g.lineTo(h * 0.24, h * 1.12); g.quadraticCurveTo(h * 0.26, h * 0.5, h * 0.2, 0); g.closePath(); g.fillStyle = tail; g.fill();
      g.fillStyle = "rgb(255 255 255 / 0.55)"; g.fillRect(-h * 0.25, h * 0.72, h * 0.49, h * 0.09);
      g.strokeStyle = main; g.lineWidth = h * 0.07; g.lineCap = "round"; for (let i = -2; i <= 2; i++) { g.beginPath(); g.moveTo(i * h * 0.105, h * 1.08); g.lineTo(i * h * 0.115, h * 1.24); g.stroke(); }
      g.restore();
      const band = g.createLinearGradient(-w, 0, w, 0); band.addColorStop(0, main); band.addColorStop(0.3, light); band.addColorStop(0.65, main); band.addColorStop(1, dark);
      g.beginPath(); g.moveTo(-w, -h * 0.2); g.quadraticCurveTo(0, h * 0.2, w, -h * 0.2); g.quadraticCurveTo(w * 1.12, h * 0.04, w * 0.96, h * 0.2); g.quadraticCurveTo(0, h * 0.56, -w * 0.96, h * 0.2); g.quadraticCurveTo(-w * 1.12, h * 0.04, -w, -h * 0.2); g.closePath(); g.fillStyle = band; g.fill();
      g.strokeStyle = "rgb(255 255 255 / 0.28)"; g.lineWidth = h * 0.05; g.beginPath(); g.moveTo(-w * 0.94, -h * 0.02); g.quadraticCurveTo(0, h * 0.37, w * 0.94, -h * 0.02); g.stroke();
      g.beginPath(); g.ellipse(h * 0.42, h * 0.17, h * 0.23, h * 0.2, 0.2, 0, TAU); g.fillStyle = main; g.fill(); g.strokeStyle = dark; g.lineWidth = h * 0.04; g.stroke();
      g.restore();
    }

    // The face turns a little towards what it looks at.
    const fx = hx + lx * h * 0.2, fy = hy + ly * h * 0.1, eye = pop(age, 0.16, 0.25);
    g.fillStyle = "rgb(255 122 132 / 0.34)"; for (const s of [-1, 1]) { g.beginPath(); g.ellipse(fx + s * h * 0.55, fy + h * 0.2, h * 0.17 * eye, h * 0.11 * eye, 0, 0, TAU); g.fill(); }
    for (const s of [-1, 1]) {
      const ex = fx + s * h * 0.33, ey = fy - h * 0.16;
      if (shut) { g.strokeStyle = "#1a2036"; g.lineWidth = h * 0.09; g.lineCap = "round"; g.beginPath(); g.arc(ex, ey - h * 0.02, h * 0.13, 0.35, Math.PI - 0.35); g.stroke(); }
      else coal(g, ex + lx * h * 0.05, ey + ly * h * 0.05, h * 0.145 * eye);
    }
    for (let i = -2; i <= 2; i++) coal(g, fx + i * h * 0.15, fy + h * (0.53 - 0.05 * i * i), h * 0.052 * eye);
    const nose = pop(age, 0.24, 0.35);
    if (nose > 0) {
      const way = lx >= 0 ? 1 : -1, long = h * (0.42 + 0.5 * Math.abs(lx)) * nose, thick = h * 0.17 * nose, tx = fx + way * long, ty = fy + h * (0.2 + ly * 0.12);
      const carrot = g.createLinearGradient(fx, fy, fx, fy + thick * 2); carrot.addColorStop(0, "#ffb45c"); carrot.addColorStop(0.5, "#ff7e1f"); carrot.addColorStop(1, "#c94f08");
      g.beginPath(); g.moveTo(fx - way * h * 0.05, fy + h * 0.12 - thick); g.quadraticCurveTo(tx - way * long * 0.25, ty - thick * 0.7, tx, ty); g.quadraticCurveTo(tx - way * long * 0.3, ty + thick * 0.55, fx - way * h * 0.05, fy + h * 0.12 + thick); g.arc(fx - way * h * 0.03, fy + h * 0.12, thick, way > 0 ? Math.PI / 2 : Math.PI / 2, way > 0 ? -Math.PI / 2 : -Math.PI / 2, way > 0 ? false : true); g.closePath(); g.fillStyle = carrot; g.fill();
      g.strokeStyle = "rgb(150 56 6 / 0.55)"; g.lineWidth = h * 0.03; for (const k of [0.3, 0.55]) { g.beginPath(); g.moveTo(fx + way * long * k, fy + h * 0.14 - thick * (0.62 - k * 0.5)); g.lineTo(fx + way * long * k, fy + h * 0.15 - thick * 0.05); g.stroke(); }
    }
    if (age > 0.5) {
      // It falls onto the head and bounces once.
      const f = Math.min(1, (age - 0.5) / 0.3), after = Math.max(0, age - 0.8), up = (1 - f * f) * h * 3.4 + Math.abs(Math.sin(after * 11)) * h * 0.4 * Math.exp(-after * 7);
      g.save(); g.globalAlpha *= Math.min(1, f * 3); g.translate(hx, hy); g.rotate(lean * 0.6 + 0.09 + (1 - f) * 0.5);
      hat(g, kind, 0, -h * (kind === "top" ? 0.7 : 0.5) - up, h, scarf); g.restore();
    }
  }
  g.restore();
}

/** A flake at the exact size it is shown. Shrinking a large picture on every frame makes small flakes flicker. */
export function shrink(from: HTMLCanvasElement, size: number) {
  let c = from;
  while (c.width > size) {
    const next = document.createElement("canvas"), n = Math.max(size, Math.ceil(c.width / 2)), g = next.getContext("2d")!;
    next.width = next.height = n; g.imageSmoothingQuality = "high"; g.drawImage(c, 0, 0, n, n); c = next;
  }
  return c;
}
/** A soft flake and two crystals, drawn once and then only copied. */
export function flakes(): HTMLCanvasElement[] {
  const make = (size: number, draw: (g: G) => void) => { const c = document.createElement("canvas"); c.width = c.height = size; const g = c.getContext("2d")!; g.translate(size / 2, size / 2); draw(g); return c; };
  const soft = make(48, (g) => { const f = g.createRadialGradient(0, 0, 0, 0, 0, 23); f.addColorStop(0, "#fff"); f.addColorStop(0.34, "rgb(246 250 255 / 0.92)"); f.addColorStop(0.62, "rgb(214 230 255 / 0.3)"); f.addColorStop(1, "rgb(200 222 255 / 0)"); g.fillStyle = f; g.fillRect(-24, -24, 48, 48); });
  const crystal = (barbs: number[][], heart: number) => make(96, (g) => {
    g.strokeStyle = "#f2f8ff"; g.lineCap = "round"; g.shadowColor = "rgb(170 208 255 / 0.9)"; g.shadowBlur = 7;
    for (let i = 0; i < 6; i++) {
      g.save(); g.rotate((i * TAU) / 6); g.lineWidth = 4; g.beginPath(); g.moveTo(0, 0); g.lineTo(0, -38); g.stroke(); g.lineWidth = 3;
      for (const [y, l] of barbs) { g.beginPath(); g.moveTo(-l, -y - l * 0.75); g.lineTo(0, -y); g.lineTo(l, -y - l * 0.75); g.stroke(); }
      g.restore();
    }
    g.lineWidth = 3; g.beginPath(); for (let i = 0; i < 6; i++) g.lineTo(Math.cos((i * TAU) / 6) * heart, Math.sin((i * TAU) / 6) * heart); g.closePath(); g.stroke();
  });
  return [soft, crystal([[17, 9], [27, 7]], 9), crystal([[24, 11]], 13)];
}
