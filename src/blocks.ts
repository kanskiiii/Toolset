import type { Block } from "./api";
import { fixed, locale } from "./lang";

/** In the order the program counts them. Bright, because the names on them are nearly black. */
export const KINDS: [string, string][] = [["Videos", "#ff6fa8"], ["Pictures", "#ffb938"], ["Music", "#4fdc8c"], ["Game files", "#a98bff"], ["Programs and system", "#5aa9ff"], ["Archives and disks", "#ff8450"], ["Documents", "#3fd2dc"], ["Code and building", "#c3dd4a"], ["App data", "#e29bf5"], ["Everything else", "#a7afc4"]];
export const PLAIN = KINDS.at(-1)![1];
export const count = (n: number) => n.toLocaleString(locale());
export const files = (n: number) => `${count(n)} ${n === 1 ? "file" : "files"}`;
export const share = (part: number, whole: number) => { const p = whole ? (part / whole) * 100 : 0; return p > 0 && p < 0.1 ? "under 0.1%" : `${fixed(p, p < 10 ? 1 : 0)}%`; };
/** The same rule as in the program, so the colours match its list of endings. */
export const ending = (name: string) => { const at = name.lastIndexOf("."), e = name.slice(at + 1); return at > 0 && /^\w{1,10}$/.test(e) ? e.toLowerCase() : ""; };

/** What to paint a block with, and which blocks stand out. Null means all of them. */
export interface Look { tint: (b: Block) => string; on: ((b: Block) => boolean) | null }

export interface Rect { x: number; y: number; w: number; h: number }
export interface Cell extends Rect { b: Block; depth: number; /** Room for the folder's name. */ head: number; /** The folder of the current view it is in. */ top: Block; trail: string; name: string; /** Drawn as one block, also if it is a folder. */ solid: boolean }

/** Squarified treemap: rows are filled while the blocks in them get closer to squares. */
export function split(list: Block[], { x, y, w, h }: Rect, put: (b: Block, r: Rect) => void) {
  list = list.filter((b) => b.size > 0);
  let i = 0, rest = list.reduce((n, b) => n + b.size, 0);
  while (i < list.length && w > 0.5 && h > 0.5) {
    const short = Math.min(w, h), scale = (w * h) / rest;
    let j = i, sum = 0, worst = Infinity;
    while (j < list.length) {
      const next = sum + list[j].size, thick = (next * scale) / short;
      const ratio = Math.max((thick * thick) / (list[j].size * scale), (list[i].size * scale) / (thick * thick));
      if (ratio > worst) break;
      worst = ratio; sum = next; j++;
    }
    const thick = (sum * scale) / short;
    for (let at = 0; i < j; i++) {
      const long = (list[i].size * scale) / thick;
      put(list[i], w >= h ? { x, y: y + at, w: thick, h: long } : { x: x + at, y, w: long, h: thick });
      at += long;
    }
    if (w >= h) (x += thick), (w -= thick); else (y += thick), (h -= thick);
    rest -= sum;
  }
}

const HEAD = 22;
export function lay(root: Block, w: number, h: number, city: boolean): Cell[] {
  const cells: Cell[] = [], least = city ? 9 : 30;
  const go = (list: Block[], r: Rect, depth: number, top: Block | null, trail: string) => split(list, r, (first, c) => {
    let b = first, name = b.name, way = trail;
    // A folder that holds little more than one other folder needs no frame of its own.
    for (let only = b.inside[0]; only?.what === "folder" && only.inside.length && only.size > b.size * 0.99; only = b.inside[0]) { way += `${b.name} › `; b = only; name += ` › ${b.name}`; }
    const solid = !b.inside.length || c.w < least || c.h < least;
    const head = !city && !solid && c.w > 84 && c.h > 58 ? HEAD : 0;
    cells.push({ ...c, b, depth, head, top: top ?? first, trail: way, name, solid });
    if (solid) return;
    const gap = city ? Math.min(7, c.w / 9, c.h / 9) : Math.min(3, c.w / 10, c.h / 10);
    go(b.inside, { x: c.x + gap, y: c.y + (head || gap), w: c.w - gap * 2, h: c.h - gap - (head || gap) }, depth + 1, top ?? first, `${way}${b.name} › `);
  });
  go(root.inside, { x: 0, y: 0, w, h }, 0, null, "");
  return cells;
}

export const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
export const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
