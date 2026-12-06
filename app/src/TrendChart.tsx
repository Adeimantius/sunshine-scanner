import type { RefObject } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import {
  type LaidSeries,
  type TrendBox,
  type TrendInput,
  labelIndexes,
  layoutTrend,
  nearestIndex,
  readCategory,
  readingText,
  trendSummary,
} from "./trend";

/**
 * A line chart of change over time.
 *
 * The line draws itself in, the points pop up one after another and the newest one pulses (all of
 * which stop for anyone who has asked their system for less motion). Moving a pointer across the
 * chart, or using the arrow keys once it has focus, moves a marker from period to period and shows
 * what each series was then and how it compares with the period before.
 *
 * The drawing is for the eyes only. Its text alternative states every number it shows, the arrow
 * keys read the same text aloud, and callers keep a table of the same figures beside it. A count
 * that is not available is a gap and an "n/a", never a zero. A period in progress is dashed and
 * hollow, and is never presented as a change from a whole period.
 *
 * Pass a `key` that changes when the data does, so the chart draws itself in again.
 */
export function TrendChart({
  id,
  subject,
  unit,
  data,
  selectedKey = null,
  xNoun = "period",
}: {
  /** Unique on the page; used for the gradient and the text alternative. */
  id: string;
  /** What is charted, in words: "Single-family homes registered in Gibsons, by year". */
  subject: string;
  /** What is counted, written after each number: "transfers". */
  unit: string;
  data: TrendInput;
  /** The period the page is already showing; the chart starts with it picked. */
  selectedKey?: string | null;
  /** Names a position in the chart for screen readers: "year", "month". */
  xNoun?: string;
}) {
  const wrap = useRef<HTMLDivElement>(null);
  const width = useWidth(wrap, 640);
  const [hover, setHover] = useState<number | null>(null);

  const count = data.categories.length;
  const narrow = width < 420;
  const box: TrendBox = {
    width,
    height: Math.round(Math.min(330, Math.max(230, width * 0.5))),
    left: narrow ? 44 : 56,
    right: narrow ? 14 : 24,
    top: 28,
    bottom: 44,
  };
  const layout = layoutTrend(data, box);
  const { plot } = layout;

  const selected = selectedKey === null ? -1 : data.categories.findIndex((c) => c.key === selectedKey);
  const resting = selected >= 0 ? selected : count - 1;
  const active = count === 0 ? -1 : hover ?? resting;
  const reading = active >= 0 ? readCategory(data, active, unit) : null;

  const anyPartial = data.categories.some((c) => c.partial);
  const anyMissing = layout.missing.length > 0;
  const summary = trendSummary(data, subject, unit);
  const shown = new Set(labelIndexes(count, plot.x1 - plot.x0));
  const gradient = `${id}-fill`;

  function move(next: number) {
    setHover(Math.min(count - 1, Math.max(0, next)));
  }

  function onKeyDown(e: KeyboardEvent) {
    if (active < 0) return;
    const keys: Record<string, number> = {
      ArrowLeft: active - 1,
      ArrowDown: active - 1,
      ArrowRight: active + 1,
      ArrowUp: active + 1,
      Home: 0,
      End: count - 1,
    };
    const next = keys[e.key];
    if (next === undefined) return;
    e.preventDefault();
    move(next);
  }

  function onPointer(e: PointerEvent) {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setHover(nearestIndex(layout.xs, e.clientX - rect.left));
  }


  const secondary = layout.series.filter((s) => s.role === "secondary");
  const primary = layout.series.filter((s) => s.role === "primary");

  return (
    <figure class="trend">
      <div class="trend-plot" ref={wrap} style={{ height: `${box.height}px` }}>
        <svg width={width} height={box.height} viewBox={`0 0 ${width} ${box.height}`} aria-hidden="true" focusable="false">
          <defs>
            <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" class="trend-stop-top" />
              <stop offset="100%" class="trend-stop-bottom" />
            </linearGradient>
          </defs>

          {layout.yTicks.map((t, i) => (
            <g key={t.value}>
              <line class={i === 0 ? "trend-zero" : "trend-tick"} x1={plot.x0} x2={plot.x1} y1={t.y} y2={t.y} />
              <text class="trend-axis" x={plot.x0 - 8} y={t.y} text-anchor="end" dominant-baseline="central">
                {t.value.toLocaleString("en-CA")}
              </text>
            </g>
          ))}

          {active >= 0 ? (
            <g class="trend-focus">
              <rect
                class="trend-band"
                x={layout.xs[active]! - bandHalf(layout.xs)}
                y={plot.y0}
                width={bandHalf(layout.xs) * 2}
                height={plot.y1 - plot.y0}
              />
              <line class="trend-guide" x1={layout.xs[active]} x2={layout.xs[active]} y1={plot.y0} y2={plot.y1} />
            </g>
          ) : null}

          {primary.flatMap((s) => s.areas).map((d, i) => (
            <path key={`a${i}`} class="trend-area" d={d} fill={`url(#${gradient})`} />
          ))}

          {secondary.map((s) => (
            <SeriesLines key={s.id} s={s} />
          ))}
          {primary.map((s) => (
            <SeriesLines key={s.id} s={s} />
          ))}

          {layout.series.map((s) => (
            <g key={`m-${s.id}`}>
              {s.points.map((p, i) =>
                p === null ? null : (
                  <Marker
                    key={i}
                    x={p.x}
                    y={p.y}
                    shape={s.role === "primary" ? "circle" : "diamond"}
                    role={s.role}
                    hollow={p.partial}
                    active={i === active}
                    delay={350 + i * 80}
                  />
                ),
              )}
            </g>
          ))}

          {primary.map((s) => {
            const last = [...s.points].reverse().find((p) => p !== null && !p.partial) ?? null;
            return last ? <circle key="pulse" class="trend-pulse" cx={last.x} cy={last.y} r="6" /> : null;
          })}

          {layout.missing.map((i) => (
            <g key={`na${i}`} class="trend-na">
              <line x1={layout.xs[i]} x2={layout.xs[i]} y1={plot.y1} y2={plot.y1 - 30} />
              <text x={layout.xs[i]} y={plot.y1 - 38} text-anchor="middle">
                n/a
              </text>
            </g>
          ))}

          {data.categories.map((c, i) =>
            shown.has(i) ? (
              <text
                key={c.key}
                class={i === active ? "trend-x is-active" : "trend-x"}
                x={layout.xs[i]}
                y={plot.y1 + 20}
                text-anchor="middle"
              >
                {c.label}
                {c.note ? (
                  <tspan class="trend-x-note" x={layout.xs[i]} dy="1.2em">
                    {c.note}
                  </tspan>
                ) : null}
              </text>
            ) : null,
          )}
        </svg>

        {active >= 0 ? (
          <div
            class="trend-hit"
            role="slider"
            tabIndex={0}
            aria-label={`${subject}. Move between ${xNoun}s with the arrow keys.`}
            aria-orientation="horizontal"
            aria-valuemin={0}
            aria-valuemax={count - 1}
            aria-valuenow={active}
            aria-valuetext={reading ? readingText(reading) : undefined}
            aria-describedby={`${id}-summary`}
            onKeyDown={onKeyDown}
            onPointerMove={onPointer}
            onPointerDown={onPointer}
            onPointerLeave={() => setHover(null)}
            onBlur={() => setHover(null)}
          />
        ) : null}

      </div>

      {reading ? (
        <div class="trend-readout" aria-hidden="true">
          <p class="trend-readout-title">{reading.title}</p>
          <ul>
            {reading.rows.map((r) => (
              <li key={r.id}>
                <svg class={`trend-readout-key is-${r.role}`} width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">
                  <line x1="0" x2="16" y1="6" y2="6" />
                  {r.role === "primary" ? <circle cx="8" cy="6" r="3.5" /> : <rect x="4.5" y="2.5" width="7" height="7" transform="rotate(45 8 6)" />}
                </svg>
                <span>
                  <span class="trend-readout-label">{r.label}</span>
                  <strong>{r.value}</strong>
                </span>
              </li>
            ))}
          </ul>
          {reading.change ? (
            <p class="trend-readout-change">
              <span class="trend-arrow" aria-hidden="true">
                {reading.change.arrow === "up" ? "\u25B2" : reading.change.arrow === "down" ? "\u25BC" : reading.change.arrow === "same" ? "=" : "\u2022"}
              </span>{" "}
              {reading.change.text}
            </p>
          ) : null}
        </div>
      ) : null}

      <figcaption class="trend-key">
        {data.series.map((s) => (
          <span class="key-item" key={s.id}>
            <svg class={`trend-key-mark is-${s.role}`} width="30" height="14" viewBox="0 0 30 14" aria-hidden="true">
              <line x1="0" x2="30" y1="7" y2="7" />
              {s.role === "primary" ? <circle cx="15" cy="7" r="4" /> : <rect x="11" y="3" width="8" height="8" transform="rotate(45 15 7)" />}
            </svg>
            {s.label}
          </span>
        ))}
        {anyPartial ? (
          <span class="key-item">
            <svg class="trend-key-mark is-partial" width="30" height="14" viewBox="0 0 30 14" aria-hidden="true">
              <line x1="0" x2="30" y1="7" y2="7" />
              <circle cx="22" cy="7" r="4" />
            </svg>
            Still in progress
          </span>
        ) : null}
        {anyMissing ? (
          <span class="key-item">
            <span class="trend-key-na" aria-hidden="true">
              n/a
            </span>
            Not available
          </span>
        ) : null}
      </figcaption>
      <p class="visually-hidden" id={`${id}-summary`}>
        {summary}
      </p>
    </figure>
  );
}

function bandHalf(xs: number[]): number {
  return xs.length > 1 ? (xs[1]! - xs[0]!) / 2 : 40;
}

function SeriesLines({ s }: { s: LaidSeries }) {
  return (
    <g class={`trend-series is-${s.role}`}>
      {s.solid.map((d, i) => (
        <path key={`s${i}`} class="trend-line" d={d} pathLength={1} />
      ))}
      {s.dashed.map((d, i) => (
        <path key={`d${i}`} class="trend-line is-dashed" d={d} />
      ))}
    </g>
  );
}

function Marker({
  x,
  y,
  shape,
  role,
  hollow,
  active,
  delay,
}: {
  x: number;
  y: number;
  shape: "circle" | "diamond";
  role: "primary" | "secondary";
  hollow: boolean;
  active: boolean;
  delay: number;
}) {
  const size = active ? 7.5 : 5;
  const cls = `trend-dot is-${role}${hollow ? " is-hollow" : ""}${active ? " is-active" : ""}`;
  return (
    <g transform={`translate(${Math.round(x * 100) / 100} ${Math.round(y * 100) / 100})`}>
      {shape === "circle" ? (
        <circle class={cls} r={size} style={{ animationDelay: `${delay}ms` }} />
      ) : (
        <g transform="rotate(45)">
          <rect
            class={cls}
            x={-size * 0.8}
            y={-size * 0.8}
            width={size * 1.6}
            height={size * 1.6}
            style={{ animationDelay: `${delay}ms` }}
          />
        </g>
      )}
    </g>
  );
}

function useWidth(ref: RefObject<HTMLElement | null>, fallback: number): number {
  const [width, setWidth] = useState(fallback);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const measure = () => setWidth(Math.max(240, Math.round(el.getBoundingClientRect().width)));
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}
