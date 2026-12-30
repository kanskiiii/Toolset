/** React's own, except that every text on the page goes through `t`. An element with translate="no" shows its text as it is. */
import * as react from "react/jsx-runtime";
import { spoken, t } from "./lang";

export const Fragment = react.Fragment;
const SPOKEN = ["title", "aria-label", "placeholder", "alt", "aria-valuetext"];
const isText = (c: unknown) => typeof c === "string" || typeof c === "number";
const isNothing = (c: unknown) => c == null || typeof c === "boolean" || c === "";

/** `Read {n} files` arrives in three pieces and only makes sense as one. The places of the others stay, so React keeps its elements. */
function join(children: unknown[]) {
  const out = [...children];
  for (let i = 0; i < out.length; i++) {
    if (!isText(out[i]) || out[i] === "") continue;
    let end = i, text = "";
    for (; end < out.length && (isText(out[end]) || isNothing(out[end])); end++) if (isText(out[end])) text += out[end];
    out.fill(null, i, end);
    out[i] = t(text);
    i = end;
  }
  return out;
}

type Props = Record<string, unknown>;
function said(type: unknown, props: Props): Props {
  if (spoken() === "en" || !props || props.translate === "no") return props;
  const { children } = props;
  let next = props;
  if (typeof children === "string") next = { ...props, children: t(children) };
  else if (Array.isArray(children) && children.some((c) => typeof c === "string")) next = { ...props, children: join(children) };
  if (typeof type !== "function") {
    for (const name of SPOKEN) if (typeof next[name] === "string") next = { ...next, [name]: t(next[name] as string) };
  }
  return next;
}

type Make = (type: never, props: unknown, key?: string) => unknown;
export const jsx = (type: unknown, props: Props, key?: string) => (react.jsx as Make)(type as never, said(type, props), key);
export const jsxs = (type: unknown, props: Props, key?: string) => (react.jsxs as Make)(type as never, said(type, props), key);
/** While developing. The extra arguments only improve React's warnings. */
export const jsxDEV = (type: unknown, props: Props, key?: string, many?: boolean) => (many ? jsxs : jsx)(type, props, key);
