import { invoke } from "@tauri-apps/api/core";
import { Painter, find, type Design } from "./screen-draw";
import type { ScreenView } from "./api";

/** What a cooler shows. It runs in a window of the app, or in NZXT CAM, which reads the same from an address on this PC. */
const inside = "__TAURI_INTERNALS__" in window;
const ask = (have: number): Promise<ScreenView> => (inside ? invoke("get_screen_view", { have }) : fetch(`/view?have=${have}`).then((r) => r.json()));
const canvas = document.getElementById("screen") as HTMLCanvasElement;
const usb = location.hash === "#usb";
const c = canvas.getContext("2d", { alpha: false, willReadFrequently: usb })!;
const painter = new Painter();
let view: ScreenView | null = null, design: Design | null = null;

async function look() {
  try {
    const next = await ask(view?.version ?? 0);
    if (next.version !== view?.version) design = find(next.design, next.own ? [next.own] : []);
    view = next;
    painter.read(next.values);
  } catch { /* The app is closed. The last picture stays. */ }
}
void look();
setInterval(look, 1000);

/** Two bytes for each dot, one column after the other. */
function columns(w: number, h: number) {
  const from = c.getImageData(0, 0, w, h).data, to = new Uint8Array(w * h * 2);
  for (let x = 0, o = 0; x < w; x++)
    for (let y = 0; y < h; y++) {
      const i = (y * w + x) * 4, v = ((from[i] >> 3) << 11) | ((from[i + 1] >> 2) << 5) | (from[i + 2] >> 3);
      to[o++] = v & 255;
      to[o++] = v >> 8;
    }
  return to;
}

/** One row after the other: two bytes for each dot, or three with blue first. */
function rows(w: number, h: number, bytes: 2 | 3) {
  const from = c.getImageData(0, 0, w, h).data, to = new Uint8Array(w * h * bytes);
  for (let i = 0, o = 0; i < from.length; i += 4) {
    if (bytes === 3) { to[o++] = from[i + 2]; to[o++] = from[i + 1]; to[o++] = from[i]; continue; }
    const v = ((from[i] >> 3) << 11) | ((from[i + 1] >> 2) << 5) | (from[i + 2] >> 3);
    to[o++] = v & 255;
    to[o++] = v >> 8;
  }
  return to;
}

/** Busy pictures get large, so the quality goes down until the screen can take it. */
let quality = 0.86;
function jpeg(most: number) {
  for (;;) {
    const text = canvas.toDataURL("image/jpeg", quality).slice(23);
    if (text.length * 0.75 <= most || quality < 0.2) return Uint8Array.from(atob(text), (x) => x.charCodeAt(0));
    quality -= 0.08;
  }
}

if (usb) {
  // The app asks for each picture, see `feed` in screen.rs.
  Object.assign(window, {
    frame: () => {
      if (!view?.format || !design) return void invoke("screen_frame", new Uint8Array());
      if (canvas.width !== view.width || canvas.height !== view.height) [canvas.width, canvas.height] = [view.width, view.height];
      painter.draw(c, design, performance.now(), view.turn);
      const { width, height, format } = view;
      const picture = format === "rgb565" ? columns(width, height) : format === "rows" ? rows(width, height, 2) : format === "bgr" ? rows(width, height, 3) : jpeg(view.most);
      invoke("screen_frame", picture).catch(() => {});
    },
  });
} else {
  let last = 0;
  const step = (now: number) => {
    requestAnimationFrame(step);
    // Thirty pictures a second are enough for a screen this small.
    if (now - last < 30 || !design) return;
    last = now;
    const w = Math.round(innerWidth * devicePixelRatio), h = Math.round(innerHeight * devicePixelRatio);
    if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
    painter.draw(c, design, now, view!.turn);
  };
  requestAnimationFrame(step);
}
