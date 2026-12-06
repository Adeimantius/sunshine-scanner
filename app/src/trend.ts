// Pure logic behind the trend chart: where each point goes, how the line is drawn through them,
// and the words that describe them. Kept apart from the component so it can be tested without a
// browser.
//
// The rules the drawing keeps, so a chart can be fun to look at without being misleading:
//   - The scale starts at zero.
//   - A count that is not available is a gap in the line and a labelled marker, never a zero.
//   - A period still in progress is joined to the rest by a dashed line and drawn hollow, and is
//     never described as a change from a whole period.
//   - The curve between points never overshoots them, so it cannot suggest a peak that is not in
//     the data.

import { formatNumber, niceScale } from "./dashboard";
import type { AnnualRow, Totals } from "./types";

export interface TrendCategory {
  key: string;
  label: string;
  /** Small text under the label, for example "to date". */
  note?: string;
  /** A period still in progress: its values are not comparable with a whole period. */
  partial?: boolean;
}

export interface TrendSeries {
  id: string;
  label: string;
  /** The primary series is the one that gets the filled area and the tooltip's comparison. */
  role: "primary" | "secondary";
  /** One value per category, oldest first. Null when the value cannot be given. */
  values: (number | null)[];
}

export interface TrendInput {
  categories: TrendCategory[];
  series: TrendSeries[];
}

export interface TrendBox {
  width: number;
  height: number;
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export interface Pt {
  x: number;
  y: number;
}

export interface TrendPoint extends Pt {
  index: number;
  value: number;
  partial: boolean;
}

export interface LaidSeries {
  id: string;
  label: string;
  role: "primary" | "secondary";
  /** One entry per category; null where the value is not available. */
  points: (TrendPoint | null)[];
  /** Paths for stretches of whole periods. */
  solid: string[];
  /** Paths joining a period in progress to its neighbour. */
  dashed: string[];
  /** The filled area under each solid stretch (primary series only). */
  areas: string[];
}

export interface TrendLayout {
  box: TrendBox;
  plot: { x0: number; x1: number; y0: number; y1: number };
  scale: { top: number; ticks: number[] };
  xs: number[];
  yTicks: { value: number; y: number }[];
  series: LaidSeries[];
  /** Categories where the primary series has no value. */
  missing: number[];
}

const r2 = (n: number) => Math.round(n * 100) / 100;
const fmt = (p: Pt) => `${r2(p.x)},${r2(p.y)}`;

/** Sideways room kept clear at each end, so the first and last markers are not cut off. */
export const X_INSET = 18;

// ---- the curve --------------------------------------------------------------------------------

export interface CurveSegment {
  c1: Pt;
  c2: Pt;
  to: Pt;
}

/**
 * A smooth curve through the points that never overshoots them (monotone cubic interpolation,
 * Fritsch and Carlson). Between two points the curve stays between their heights. The x values
 * must increase.
 */
export function monotoneSegments(pts: Pt[]): CurveSegment[] {
  const n = pts.length;
  if (n < 2) return [];
  const dx: number[] = [];
  const slope: number[] = [];
  for (let i = 0; i < n - 1; i++) {
    dx.push(pts[i + 1]!.x - pts[i]!.x);
    slope.push((pts[i + 1]!.y - pts[i]!.y) / dx[i]!);
  }
  const t: number[] = new Array<number>(n).fill(0);
  t[0] = slope[0]!;
  t[n - 1] = slope[n - 2]!;
  for (let i = 1; i < n - 1; i++) {
    t[i] = slope[i - 1]! * slope[i]! <= 0 ? 0 : (slope[i - 1]! + slope[i]!) / 2;
  }
  for (let i = 0; i < n - 1; i++) {
    const m = slope[i]!;
    if (m === 0) {
      t[i] = 0;
      t[i + 1] = 0;
      continue;
    }
    const a = t[i]! / m;
    const b = t[i + 1]! / m;
    const s = a * a + b * b;
    if (s > 9) {
      const tau = 3 / Math.sqrt(s);
      t[i] = tau * a * m;
      t[i + 1] = tau * b * m;
    }
  }
  return pts.slice(0, -1).map((p, i) => {
    const q = pts[i + 1]!;
    const h = dx[i]! / 3;
    return {
      c1: { x: p.x + h, y: p.y + t[i]! * h },
      c2: { x: q.x - h, y: q.y - t[i + 1]! * h },
      to: q,
    };
  });
}

export function monotonePath(pts: Pt[]): string {
  if (pts.length === 0) return "";
  const head = `M${fmt(pts[0]!)}`;
  if (pts.length === 1) return head;
  return head + monotoneSegments(pts).map((s) => `C${fmt(s.c1)} ${fmt(s.c2)} ${fmt(s.to)}`).join("");
}

// ---- layout -----------------------------------------------------------------------------------

export function layoutTrend(input: TrendInput, box: TrendBox): TrendLayout {
  const { categories, series } = input;
  const plot = { x0: box.left, x1: box.width - box.right, y0: box.top, y1: box.height - box.bottom };
  const largest = Math.max(0, ...series.flatMap((s) => s.values.map((v) => v ?? 0)));
  const scale = niceScale(largest);
  const n = categories.length;

  const inner = plot.x1 - plot.x0 - 2 * X_INSET;
  const xs = categories.map((_, i) => (n === 1 ? (plot.x0 + plot.x1) / 2 : plot.x0 + X_INSET + (inner * i) / (n - 1)));
  const yFor = (value: number) => plot.y1 - (value / scale.top) * (plot.y1 - plot.y0);

  const laid: LaidSeries[] = series.map((s) => {
    const points: (TrendPoint | null)[] = categories.map((c, i) => {
      const value = s.values[i] ?? null;
      return value === null ? null : { index: i, x: xs[i]!, y: yFor(value), value, partial: c.partial === true };
    });

    // Runs of consecutive whole periods are drawn as a smooth line.
    const runs: TrendPoint[][] = [];
    let run: TrendPoint[] = [];
    const close = () => {
      if (run.length > 0) runs.push(run);
      run = [];
    };
    points.forEach((p) => {
      if (p === null || p.partial) close();
      else run.push(p);
    });
    close();

    // A period in progress is joined to its neighbours by a straight dashed line.
    const dashed: string[] = [];
    for (let i = 0; i < points.length - 1; i++) {
      const a = points[i];
      const b = points[i + 1];
      if (a && b && (a.partial || b.partial)) dashed.push(`M${fmt(a)}L${fmt(b)}`);
    }

    const solid = runs.filter((r) => r.length > 1).map(monotonePath);
    const areas =
      s.role === "primary"
        ? runs
            .filter((r) => r.length > 1)
            .map((r) => `${monotonePath(r)}L${r2(r[r.length - 1]!.x)},${r2(plot.y1)}L${r2(r[0]!.x)},${r2(plot.y1)}Z`)
        : [];
    return { id: s.id, label: s.label, role: s.role, points, solid, dashed, areas };
  });

  const primary = laid.find((s) => s.role === "primary");
  return {
    box,
    plot,
    scale,
    xs,
    yTicks: scale.ticks.map((value) => ({ value, y: yFor(value) })),
    series: laid,
    missing: primary ? primary.points.flatMap((p, i) => (p === null ? [i] : [])) : [],
  };
}

/** The category whose x is nearest to `x` (a pointer position within the plot). */
export function nearestIndex(xs: number[], x: number): number {
  let best = 0;
  for (let i = 1; i < xs.length; i++) {
    if (Math.abs(xs[i]! - x) < Math.abs(xs[best]! - x)) best = i;
  }
  return best;
}

/** Which x labels to draw, thinned so they never run into each other. */
export function labelIndexes(count: number, plotWidth: number, minGap = 56): number[] {
  const room = Math.max(1, Math.floor(plotWidth / minGap));
  const step = Math.max(1, Math.ceil(count / room));
  const picked: number[] = [];
  // Counting back from the newest, so the latest label is always there.
  for (let i = count - 1; i >= 0; i -= step) picked.unshift(i);
  return picked;
}

// ---- words ------------------------------------------------------------------------------------

export interface TrendReading {
  title: string;
  rows: { id: string; label: string; role: "primary" | "secondary"; value: string }[];
  /** How the primary value compares with the period before, or why it does not. */
  change: { arrow: "up" | "down" | "same" | "none"; text: string } | null;
}

/** What the tooltip (and the screen reader) says about one category. */
export function readCategory(input: TrendInput, index: number, unit: string): TrendReading {
  const { categories, series } = input;
  const cat = categories[index]!;
  const title = cat.note ? `${cat.label}, ${cat.note}` : cat.label;
  const rows = series.map((s) => {
    const v = s.values[index] ?? null;
    return {
      id: s.id,
      label: s.label,
      role: s.role,
      value: v === null ? "Not available" : `${formatNumber(v)} ${unit}`.trim(),
    };
  });

  const primary = series.find((s) => s.role === "primary");
  if (!primary || index === 0) return { title, rows, change: null };

  const prev = categories[index - 1]!;
  const now = primary.values[index] ?? null;
  const before = primary.values[index - 1] ?? null;
  if (cat.partial) {
    return {
      title,
      rows,
      change: { arrow: "none", text: "Still in progress, so it is not compared with a whole period." },
    };
  }
  if (prev.partial || now === null || before === null) {
    return { title, rows, change: { arrow: "none", text: `Not compared with ${prev.label}, because a count is not available.` } };
  }
  const amount = now - before;
  if (amount === 0) return { title, rows, change: { arrow: "same", text: `The same as ${prev.label}.` } };
  return {
    title,
    rows,
    change: {
      arrow: amount > 0 ? "up" : "down",
      text: `${Math.abs(amount).toLocaleString("en-CA")} ${amount > 0 ? "more" : "fewer"} than ${prev.label}.`,
    },
  };
}

/** The sentence a screen reader gets for the chart's position control. */
export function readingText(r: TrendReading): string {
  const values = r.rows.map((x) => `${x.label}: ${x.value}`).join(". ");
  return `${r.title}. ${values}.${r.change ? ` ${r.change.text}` : ""}`;
}

/** The text alternative for the whole chart: every number it shows, oldest first. */
export function trendSummary(input: TrendInput, subject: string, unit: string): string {
  const { categories, series } = input;
  const parts = series.map((s) => {
    const each = categories
      .map((c, i) => {
        const v = s.values[i] ?? null;
        return `${c.label}${c.partial ? " (so far)" : ""}: ${v === null ? "not available" : formatNumber(v)}`;
      })
      .join(", ");
    return `${s.label}: ${each}.`;
  });
  const u = unit ? ` (${unit})` : "";
  return `${subject}${u}, oldest first. ${parts.join(" ")}`;
}

// ---- adapter: the year-by-year transfer counts --------------------------------------------------

/**
 * The yearly counts as a trend. The server sends years newest first; a trend reads left to right,
 * oldest first. When there is a like-for-like figure (January to the newest month of every year)
 * it is a second line, so the years can be compared fairly.
 */
export function yearTrend(rows: AnnualRow[], key: keyof Totals, throughLabel: string | null): TrendInput {
  const oldestFirst = [...rows].reverse();
  const categories: TrendCategory[] = oldestFirst.map((r) => ({
    key: String(r.year),
    label: String(r.year),
    note: r.is_partial ? "to date" : undefined,
    partial: r.is_partial,
  }));
  const series: TrendSeries[] = [
    { id: "whole", label: "The whole year", role: "primary", values: oldestFirst.map((r) => r.totals[key]) },
  ];
  const hasThrough = throughLabel !== null && oldestFirst.some((r) => !r.is_partial && r.through !== null);
  if (hasThrough) {
    series.push({
      id: "like",
      label: `${throughLabel} of each year`,
      role: "secondary",
      values: oldestFirst.map((r) => (r.through ? r.through[key] : null)),
    });
  }
  return { categories, series };
}
