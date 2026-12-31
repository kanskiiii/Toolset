/** The moving backgrounds of a cooler's screen and of the space themes, drawn by the graphics card. Nothing here is a picture somebody owns. */
export type SceneId = "reactor" | "hole" | "plasma" | "liquid" | "nebula" | "tunnel" | "aurora" | "grid" | "lava" | "warp" | "silk" | "galaxy" | "eclipse" | "planet";
export const SCENES: { id: SceneId; name: string }[] = [
  { id: "reactor", name: "Reactor" }, { id: "hole", name: "Black hole" }, { id: "plasma", name: "Plasma ball" }, { id: "liquid", name: "Liquid metal" }, { id: "nebula", name: "Nebula" }, { id: "tunnel", name: "Neon tunnel" },
  { id: "aurora", name: "Northern lights" }, { id: "grid", name: "Neon sunset" }, { id: "lava", name: "Lava lamp" }, { id: "warp", name: "Light speed" }, { id: "silk", name: "Silk" },
  { id: "galaxy", name: "Galaxy" }, { id: "eclipse", name: "Eclipse" }, { id: "planet", name: "Ringed planet" },
];

const HEAD = `precision highp float;
uniform vec2 r; uniform float t, zoom; uniform vec3 a, b;
float h(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float n(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); return mix(mix(h(i), h(i + vec2(1, 0)), f.x), mix(h(i + vec2(0, 1)), h(i + 1.), f.x), f.y); }
float fbm(vec2 p) { float v = 0., k = .5; for (int i = 0; i < 5; i++) { v += k * n(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p; k *= .5; } return v; }
mat2 rot(float x) { float c = cos(x), s = sin(x); return mat2(c, -s, s, c); }
vec3 stars(vec2 p, float many) { vec2 s = p * 15., i = floor(s), f = fract(s) - .5 - (vec2(h(i + 3.), h(i + 7.)) - .5) * .6; float z = h(i); return vec3(step(1. - many, z) * (.6 + .4 * sin(t * 2. + z * 900.)) * .006 / (dot(f, f) + .006) * smoothstep(.2, .04, length(f))); }
`;
const TAIL = `
void main() { vec3 c = scene((gl_FragCoord.xy * 2. - r) / min(r.x, r.y) * zoom); gl_FragColor = vec4(c / (1. + c * .28), 1.); }`;

const BODY: Record<SceneId, string> = {
  reactor: `vec3 scene(vec2 p) {
    float d = length(p), g = atan(p.y, p.x); vec3 c = a * .05;
    for (int i = 0; i < 5; i++) {
      float k = float(i), R = .36 + k * .125, s = (mod(k, 2.) * 2. - 1.) * (.45 + .2 * k);
      float on = smoothstep(-.1, .12, sin((g + t * s) * (2. + k * 2.)) + .4 * sin(t * .7 + k * 1.7));
      c += mix(a, b, k / 4.) * on * (smoothstep(.02, .009, abs(d - R)) * 1.5 + .007 / (abs(d - R) + .014));
    }
    c += mix(a, vec3(1), .3) * .045 / (d * d * 3.4 + .07) * (.85 + .15 * sin(t * 2.6));
    return c + mix(a, b, .5) * smoothstep(.5, .9, sin(g * 72.)) * smoothstep(.012, .004, abs(d - .955) - .01);
  }`,
  hole: `vec3 scene(vec2 p) {
    float d = length(p); vec2 u = rot(t * .5 + 1.8 / (d + .25)) * p; float f = fbm(u * 4.5);
    float ring = exp(-pow((d - .47) / .09, 2.)) * 1.6 + exp(-pow((d - .64) / .2, 2.)) * .5;
    vec3 hot = mix(b, a, smoothstep(.4, .95, d));
    vec3 c = hot * ring * (.25 + 1.5 * f) + stars(p * 1.3, .07) * smoothstep(.6, .9, d);
    c *= smoothstep(.34, .385, d); c += mix(b, vec3(1), .6) * exp(-pow((d - .392) / .012, 2.)) * .9;
    float band = exp(-pow(p.y / (.03 + .035 * abs(p.x)), 2.)) * smoothstep(1.05, .25, abs(p.x));
    return c + mix(hot, vec3(1), .3) * band * (.45 + fbm(vec2(p.x * 5. - t * 1.4 * sign(p.x), p.y * 26.)));
  }`,
  plasma: `vec3 scene(vec2 p) {
    float d = length(p); vec3 c = vec3(0);
    for (int i = 0; i < 7; i++) {
      float k = float(i); vec2 q = rot(k * .8976 + t * .22 + sin(t * .4 + k) * .5) * p;
      float y = q.y + (n(vec2(q.x * 5. - t * 1.8, k * 7. + t * .8)) - .5) * .7 * q.x + (n(vec2(q.x * 18. - t * 3., k * 3. + t)) - .5) * .11;
      c += mix(mix(a, b, .5 + .5 * sin(k * 2.)), vec3(1), .15) * .0085 / (abs(y) + .006) * smoothstep(0., .12, q.x) * smoothstep(.94, .8, d);
    }
    c += mix(a, vec3(1), .5) * .014 / (d * d + .013);
    return c + b * .45 * pow(d, 5.) * smoothstep(.97, .92, d) + a * .012 / (abs(d - .94) + .018);
  }`,
  liquid: `vec3 scene(vec2 p) {
    vec2 q = p * 1.25;
    for (int i = 1; i < 6; i++) { float k = float(i); q.x += .55 / k * cos(k * 2.1 * q.y + t * .45 + k); q.y += .55 / k * cos(k * 1.7 * q.x + t * .36); }
    float v = .5 + .5 * sin(q.x * 2. + q.y * 2.), s = pow(abs(sin(q.x * 3. + q.y)), 20.);
    return mix(a * .22, b, v * v) * (.3 + v) + (vec3(.55) + mix(a, b, v) * .5) * s;
  }`,
  nebula: `vec3 scene(vec2 p) {
    vec2 q = p * 1.4, w = vec2(fbm(q + t * .05), fbm(q + vec2(5.2, 1.3) - t * .04)); float f = fbm(q + 2.4 * w + t * .03);
    vec3 c = mix(a * .1, a * 1.5, smoothstep(.35, .8, f)); c = mix(c, b * 1.9, smoothstep(.45, .95, w.x * f * 2.2));
    return c * (.3 + f * 1.3) + stars(p, .12) + stars(p * 2.1 + 4., .06) * .6;
  }`,
  tunnel: `vec3 scene(vec2 p) {
    float d = length(p) + .001, z = .5 / d + t * .8; vec2 u = vec2(atan(p.y, p.x) / 3.14159265 * 6., z * 2.), f = abs(fract(u) - .5);
    float e = smoothstep(.41, .5, max(f.x, f.y)), on = step(.74, h(mod(floor(u), vec2(12., 64.))));
    vec3 c = mix(a, b, .5 + .5 * sin(z * .7));
    return c * (e * 1.2 + on * .5 * (.6 + .4 * sin(t * 3. + u.y))) * smoothstep(0., .6, d) * 1.4 + c * .03 / (d + .1);
  }`,
  aurora: `vec3 scene(vec2 p) {
    vec3 c = mix(vec3(.01, .015, .05), a * .07, p.y * .5 + .5) + stars(p, .08) * .8;
    for (int i = 0; i < 5; i++) {
      float k = float(i) * .2, y = .24 * sin(p.x * 1.7 + t * .35 + k * 5.) + .22 * n(vec2(p.x * 2. + t * .2, k * 9. + t * .12)) - .62 + k * .5, d = p.y - y;
      c += mix(a, b, k * 1.15) * exp(-max(d, 0.) * 2.5) * smoothstep(-.07, .03, d) * (.4 + .75 * n(vec2(p.x * 20. + k * 40., t * .9))) * .55;
    }
    return c;
  }`,
  grid: `vec3 scene(vec2 p) {
    float edge = -.12; vec3 c;
    if (p.y < edge) {
      float z = .28 / (edge - p.y), w = .03 + .02 * z; vec2 f = abs(fract(vec2(p.x * z * 2.6, z * 2. + t * .9)) - .5);
      return a * (smoothstep(.5 - w, .5, f.x) + smoothstep(.5 - w, .5, f.y)) * exp(-z * .15) * 1.3 + a * .05 + b * .35 * exp(-(edge - p.y) * 9.);
    }
    vec2 s = p - vec2(0., .24); float d = length(s);
    c = mix(b * .38, vec3(.02, 0., .07), smoothstep(edge, .9, p.y)) + stars(p, .08) * smoothstep(.1, .5, p.y);
    float bars = step(0., sin((s.y - t * .03) * 40.) + s.y * 4.4 + .9);
    c = mix(c, mix(a, b * 1.1 + .22, smoothstep(-.42, .42, s.y)) * 1.2, smoothstep(.435, .425, d) * bars);
    return c + mix(a, b, .5) * .035 / (abs(d - .43) + .09) * .5;
  }`,
  lava: `vec3 scene(vec2 p) {
    float v = 0.;
    for (int i = 0; i < 8; i++) { float k = float(i); vec2 o = p - vec2(sin(t * .3 * (1. + .13 * k) + k * 2.1) * .62, sin(t * .22 * (1. + .2 * k) + k * 4.7) * .85); v += .058 / (dot(o, o) + .004); }
    float m = smoothstep(.95, 1.06, v); vec3 g = mix(a, b, clamp(p.y * .55 + .5 + .2 * sin(p.x * 2.4 + t * .4), 0., 1.));
    return mix((a * .5 + b * .3) * .28 * smoothstep(.2, 1., v), g * (.7 + .5 * smoothstep(1., 7., v)) + g * .5 * smoothstep(1.5, 1., v), m);
  }`,
  warp: `vec3 scene(vec2 p) {
    float g = atan(p.y, p.x) / 6.2831853 + .5, d = length(p); vec3 c = a * .04;
    for (int i = 0; i < 4; i++) {
      float k = float(i), N = 48. + k * 26., s = h(vec2(floor(g * N), k)), z = fract(s * 9. + t * (.2 + .3 * s)), R = z * z * 1.6;
      float l = smoothstep(R - .05 - .4 * z, R, d) * smoothstep(R + .015, R, d) * smoothstep(.4, .05, abs(fract(g * N) - .5)) * step(.3, s);
      c += mix(a, b, s) * l * (.5 + z * 2.4) + l * z * .5;
    }
    return c + mix(a, b, .5) * .022 / (d + .05);
  }`,
  silk: `vec3 scene(vec2 p) {
    vec3 c = mix(a, b, p.y * .5 + .5) * .06;
    for (int i = 0; i < 22; i++) {
      float k = float(i) / 21.; float y = sin(p.x * (1.4 + k * .9) + t * .4 + k * 2.6) * (.18 + .34 * k) * cos(p.x * .7 - t * .16 + k) + (k - .5) * .55;
      c += mix(a, b, k) * .0042 / (abs(p.y - y) + .0045) * (.5 + .5 * sin(p.x * 2. + t * .8 + k * 7.));
    }
    return c;
  }`,
  galaxy: `vec3 scene(vec2 p) {
    vec2 q = rot(-.42) * p; q.y *= 2.1; float d = length(q) + .001, g = atan(q.y, q.x) + log(d) * 2.6 - t * .12;
    vec2 u = rot(t * .12 - log(d) * 2.6) * q; float dust = fbm(u * 5. + 3.), arm = pow(.5 + .5 * cos(g * 2.), 2.2) * smoothstep(1.5, .15, d);
    vec3 c = mix(b, a, smoothstep(.1, .95, d)) * arm * (.18 + 1.7 * dust * dust * 1.6) + mix(a, b, .4) * exp(-d * 2.4) * .28;
    c += mix(b, vec3(1.), .55) * (.05 / (d * d * 5. + .05)) * .95;
    c += stars(u * 2.6, .3) * arm * 1.3;
    return c + stars(p, .12) * .9 + stars(p * 2.3 + 5., .07) * .55 + a * .05 * fbm(p * 1.3 + 9.);
  }`,
  eclipse: `vec3 scene(vec2 p) {
    vec2 o = p - vec2(.12, .1); float d = length(o), g = atan(o.y, o.x), R = .46;
    float ray = fbm(vec2(cos(g), sin(g)) * 2.6 + t * .03) * .8 + fbm(vec2(cos(g), sin(g)) * 9. - t * .05) * .45, e = max(d - R, 0.);
    vec3 c = mix(a, b, smoothstep(0., .8, e)) * exp(-e * (7.5 - ray * 4.6)) * (.25 + ray) * 1.25 + mix(a, vec3(1.), .7) * exp(-e * 46.) * .85;
    c *= smoothstep(R - .008, R + .006, d); vec2 k = o - vec2(cos(.8), sin(.8)) * R; float f = dot(k, k);
    c += mix(a, vec3(1.), .8) * (.0035 / (f + .0022)) * (.85 + .15 * sin(t * .9));
    return c + (stars(p, .1) + stars(p * 2.2 + 3., .06) * .5) * smoothstep(R, R + .3, d);
  }`,
  planet: `vec3 scene(vec2 p) {
    vec2 o = p - vec2(.62, -.18); float R = .5, d = length(o); vec3 c = stars(p, .12) + stars(p * 2.2 + 8., .07) * .55 + (a * .12 + b * .06) * fbm(p * 1.5 + t * .02);
    vec2 q = rot(-.36) * o; float e = length(vec2(q.x, q.y * 3.9)), ring = smoothstep(.68, .72, e) * smoothstep(1.16, 1.1, e) * (.45 + .55 * n(vec2(e * 46., 1.))) * (1. - .8 * smoothstep(.015, .004, abs(e - .93)));
    vec3 rc = mix(b, vec3(1.), .3) * ring * (.35 + .5 * smoothstep(-.9, .7, -q.x));
    if (d < R) {
      float z = sqrt(R * R - d * d); vec3 m = vec3(o, z) / R; float y = dot(m.xy, vec2(-.352, .936)), w = fbm(vec2(y * 3., atan(m.x, m.z) * 1.4 + t * .05) * 2.2);
      vec3 s = mix(a * .7, b, .5 + .5 * sin(y * 15. + w * 4.5)) * (.45 + .75 * w); float sun = max(dot(m, normalize(vec3(-.75, .45, .5))), 0.);
      vec3 body = s * (sun * 1.35 + .02) + a * pow(1. - m.z, 3.) * .75 * (sun + .12);
      return q.y < 0. ? mix(body, rc * 1.2, clamp(ring, 0., 1.) * .85) : body;
    }
    return c + rc * (1. - .75 * smoothstep(R, R - .1, length(o - vec2(.3, -.2)))) + a * .016 / (abs(d - R) + .05) * smoothstep(.6, -.6, o.x);
  }`,
};

let gl: WebGLRenderingContext | null = null;
let canvas: HTMLCanvasElement | null = null;
type Spots = Record<"r" | "t" | "a" | "b" | "zoom", WebGLUniformLocation | null>;
/** Null when a scene can't be drawn on this PC. Without `at` it is still being made. */
const programs = new Map<SceneId, { program: WebGLProgram; at?: Spots } | null>();
let aside: { COMPLETION_STATUS_KHR: number } | null = null;

const part = (hex: string, i: number) => (parseInt(hex.slice(i, i + 2), 16) || 0) / 255;
// Colours are mixed as light, not as numbers on a screen.
const light = (hex: string): [number, number, number] => [part(hex, 1) ** 1.25, part(hex, 3) ** 1.25, part(hex, 5) ** 1.25];

/** Only starts the work. Asking how it went would stop the whole window until it is done, up to a second for eight scenes. */
function build(id: SceneId) {
  const g = gl!, program = g.createProgram()!;
  for (const [kind, text] of [[g.VERTEX_SHADER, "attribute vec2 p; void main() { gl_Position = vec4(p, 0., 1.); }"], [g.FRAGMENT_SHADER, HEAD + BODY[id] + TAIL]] as const) {
    const s = g.createShader(kind)!;
    g.shaderSource(s, text);
    g.compileShader(s);
    g.attachShader(program, s);
  }
  g.bindAttribLocation(program, 0, "p");
  g.linkProgram(program);
  return { program };
}

/** What draws a scene, once the graphics card has made it. */
function made(id: SceneId) {
  const g = gl!;
  if (!programs.has(id)) programs.set(id, build(id));
  const p = programs.get(id);
  if (!p || p.at) return p;
  if (aside && !g.getProgramParameter(p.program, aside.COMPLETION_STATUS_KHR)) return null;
  if (!g.getProgramParameter(p.program, g.LINK_STATUS)) {
    console.error(`Scene ${id}: ${g.getAttachedShaders(p.program)?.map((s) => g.getShaderInfoLog(s)).join(" ")} ${g.getProgramInfoLog(p.program)}`);
    programs.set(id, null);
    return null;
  }
  p.at = Object.fromEntries((["r", "t", "a", "b", "zoom"] as const).map((n) => [n, g.getUniformLocation(p.program, n)])) as Spots;
  return p;
}

/** True while a scene is still being made, so whoever draws it has to come back. */
export const making = (id: string) => { const p = programs.get(id as SceneId); return !!p && !p.at; };

/** One drawing surface for every scene on the page: a browser allows only a few. The surface only grows, and the picture lies at its bottom left. Copy it before the next call. Null while the scene is being made. */
export function paint(id: SceneId, width: number, height: number, time: number, a: string, b: string, zoom = 1): HTMLCanvasElement | null {
  if (!canvas) {
    canvas = document.createElement("canvas");
    canvas.addEventListener("webglcontextlost", () => { canvas = gl = null; programs.clear(); });
    gl = canvas.getContext("webgl", { preserveDrawingBuffer: true, antialias: false, alpha: false });
    if (gl) {
      aside = gl.getExtension("KHR_parallel_shader_compile");
      gl.enable(gl.SCISSOR_TEST);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    }
  }
  if (!gl) return null;
  const p = made(id);
  if (!p?.at) return null;
  if (canvas.width < width) canvas.width = width;
  if (canvas.height < height) canvas.height = height;
  gl.viewport(0, 0, width, height);
  gl.scissor(0, 0, width, height);
  gl.useProgram(p.program);
  gl.uniform2f(p.at.r, width, height);
  // Far along, numbers this large lose the small steps between two pictures.
  gl.uniform1f(p.at.t, time % 3600);
  gl.uniform1f(p.at.zoom, zoom);
  gl.uniform3f(p.at.a, ...light(a));
  gl.uniform3f(p.at.b, ...light(b));
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  return canvas;
}
