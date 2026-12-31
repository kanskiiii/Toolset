import { Table2, ChartLine } from "lucide-react";
import { memo, useId, useMemo, useState, type CSSProperties } from "react";
import { Area, CartesianGrid, ComposedChart, Line, ReferenceDot, ReferenceLine, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { MIN, type History, type Point } from "./api";
import { locale, t } from "./lang";
import { Shade } from "./ui";

export interface Series { key: Exclude<keyof Point, "t">; name: string; color: string; wash?: boolean }

const clock = (t: number, rangeMs: number) =>
  new Date(t).toLocaleString(locale(), rangeMs > 1440 * MIN ? { day: "numeric", month: "short", hour: "2-digit" } : { hour: "2-digit", minute: "2-digit", ...(rangeMs <= 5 * MIN && { second: "2-digit" }) });

type ChartProps = {
  history: History | null; rangeMs: number; end?: number; series: Series[]; format: (v: number | null) => string;
  height?: number; max?: number; limit?: { value: number; name: string };
};

function Lines({ history, rangeMs, end, series, format, height = 240, max, limit }: ChartProps) {
  const [table, setTable] = useState(false), id = useId();
  // A stretch with no recording is left open instead of being joined by a line. From before a restart there is only
  // one reading every ten seconds.
  const data = useMemo(() => {
    const out: (Point | { t: number })[] = [];
    history?.points.forEach((p, i, all) => {
      if (i && p.t - all[i - 1].t > Math.max(history.bucket_ms * 2.5, 25_000)) out.push({ t: all[i - 1].t + 1 });
      out.push(p);
    });
    return out;
  }, [history]);

  if (!history) return <div style={{ height }} />;
  const has = history.points.some((p) => series.some((s) => p[s.key] != null));
  if (!has)
    return (
      <div className="grid place-items-center text-center text-ink-2" style={{ height }}>
        <p>Nothing recorded in this period yet.<br />Readings are saved while Ultimate Toolset is open.</p>
      </div>
    );

  const now = end ?? Date.now();
  // With little recorded yet the line would sit in a corner, so the chart starts where the recording does.
  const from = Math.max(now - rangeMs, Math.min(history.points[0].t, now - rangeMs / 30));
  const shown = now - from;
  const top = Math.max(...history.points.flatMap((p) => series.map((s) => p[s.key] ?? 0)));
  // Only where the recording still goes on.
  const newest = end == null && now - history.points.at(-1)!.t < Math.max(history.bucket_ms * 2.5, 25_000) ? history.points.at(-1)! : null;
  const hue = (s: Series) => <span className="hue shrink-0" style={{ "--tone": s.color } as CSSProperties} aria-hidden />;
  return (
    <div>
      <div className="mb-2 flex items-center justify-between">
        <ul className="flex flex-wrap gap-x-5 text-[13px] text-ink-2">
          {series.length > 1 && series.map((s) => (
            <li key={s.key} className="flex items-center gap-2">{hue(s)}{s.name}</li>
          ))}
        </ul>
        <button className="screen-only press rounded-lg p-1.5 text-ink-3 hover:text-ink" onClick={() => setTable(!table)} aria-label={table ? "Show as chart" : "Show as table"} title={table ? "Show as chart" : "Show as table"}>
          {table ? <ChartLine size={16} /> : <Table2 size={16} />}
        </button>
      </div>
      {table ? (
        <div className="selectable overflow-y-auto" style={{ height }}>
          <table className="w-full text-right tabular-nums">
            <thead className="sticky top-0" style={{ background: "var(--solid)" }}>
              <tr><th className="py-1 text-left font-medium">Time</th>{series.map((s) => <th key={s.key} className="font-medium">{s.name}</th>)}</tr>
            </thead>
            <tbody>
              {history.points.toReversed().map((p) => (
                <tr key={p.t} className="border-t border-edge"><td className="py-1 text-left">{clock(p.t, rangeMs)}</td>{series.map((s) => <td key={s.key}>{format(p[s.key])}</td>)}</tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div key={rangeMs} className="reveal"><ResponsiveContainer width="100%" height={height}>
          <ComposedChart data={data} margin={{ top: 10, right: 12, bottom: 0, left: 0 }} accessibilityLayer>
            {series.map((s) => <Shade key={s.key} id={id + s.key} tone={s.color} />)}
            <CartesianGrid vertical={false} stroke="var(--edge)" strokeDasharray="2 6" strokeLinecap="round" />
            <XAxis dataKey="t" type="number" domain={[from, now]} allowDataOverflow tickFormatter={(t) => clock(t, shown)} tick={{ fill: "var(--ink-3)", fontSize: 12 }} axisLine={false} tickLine={false} tickCount={6} minTickGap={50} />
            <YAxis width={62} domain={[0, max ?? "auto"]} tickFormatter={(v) => t(format(v))} tick={{ fill: "var(--ink-3)", fontSize: 12 }} axisLine={false} tickLine={false} tickCount={5} />
            <Tooltip
              isAnimationActive={false}
              cursor={{ stroke: "var(--ink-3)", strokeDasharray: "3 4" }}
              content={({ active, payload, label }) =>
                active && payload?.length ? (
                  <div className="rounded-2xl px-4 py-2.5 text-[13px]" style={{ background: "var(--solid)", boxShadow: "0 0 0 1px var(--edge), var(--drop)" }}>
                    <p className="mb-1 text-ink-3">{clock(Number(label), rangeMs)}</p>
                    {series.map((s) => (
                      <p key={s.key} className="flex items-center gap-2">{hue(s)}<span className="text-ink-2">{s.name}</span><span className="ml-auto pl-3 font-semibold tabular-nums">{format((payload[0].payload as Point)[s.key] ?? null)}</span></p>
                    ))}
                  </div>
                ) : null
              }
            />
            {limit && top > limit.value * 0.6 && (
              <ReferenceLine y={limit.value} stroke="var(--ink-2)" strokeWidth={1.5} strokeDasharray="6 4" label={{ value: t(`${limit.name} ${format(limit.value)}`), position: "insideTopRight", fill: "var(--ink-2)", fontSize: 12 }} />
            )}
            {series.map((s) => {
              const look = { dataKey: s.key, name: s.name, className: "trace", style: { "--tone": s.color } as CSSProperties, type: "monotone" as const, stroke: `url(#${id}${s.key}line)`, strokeWidth: 2.5, strokeLinecap: "round" as const, dot: false, activeDot: { r: 5, fill: s.color, stroke: "#fff", strokeWidth: 2 }, isAnimationActive: false };
              return s.wash ? <Area key={s.key} {...look} fill={`url(#${id}${s.key}area)`} fillOpacity={1} /> : <Line key={s.key} {...look} />;
            })}
            {newest && series.map((s) => newest[s.key] != null && <ReferenceDot key={s.key} x={newest.t} y={newest[s.key]!} ifOverflow="visible" shape={({ cx, cy }: { cx?: number; cy?: number }) => <g className="newest" style={{ "--tone": s.color } as CSSProperties}><circle cx={cx} cy={cy} r="9" /><circle cx={cx} cy={cy} r="4" /></g>} />)}
          </ComposedChart>
        </ResponsiveContainer></div>
      )}
    </div>
  );
}

/** The numbers around it change every second, its history less often. What it shows of that history stays the same. */
export const Chart = memo(Lines, (a, b) =>
  a.history === b.history && a.rangeMs === b.rangeMs && a.end === b.end && a.height === b.height && a.max === b.max && a.limit?.value === b.limit?.value && a.series.length === b.series.length);
