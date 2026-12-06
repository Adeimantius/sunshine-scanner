// Pure logic behind the Market page: wording, the chart's scale and bars, and the per-profile
// choice of which measures appear in the overview. Kept apart from the components so it can be
// tested without a browser.

import type { AnnualRow, Change, Measure, Periods, Totals } from "./types";

// ---- freshness ------------------------------------------------------------------------------

/**
 * How strongly to draw the freshness mark (PRD 6.8): full strength through day 7, easing to 70%
 * by day 30, declining to 25% by day 90, and a faint mark beyond that. The grade is always
 * written beside the mark, so this is reinforcement and never the only signal.
 */
export function freshnessStrength(ageDays: number): number {
  const days = Math.max(0, ageDays);
  if (days <= 7) return 1;
  if (days <= 30) return 1 - ((days - 7) / 23) * 0.3;
  if (days <= 90) return 0.7 - ((days - 30) / 60) * 0.45;
  return 0.2;
}

/** How many of the mark's three water lines are drawn. */
export function freshnessLines(grade: string): 1 | 2 | 3 {
  switch (grade) {
    case "fresh":
    case "current":
      return 3;
    case "aging":
      return 2;
    default:
      return 1;
  }
}

/**
 * Stale data (collected over 90 days ago) is kept and shown with its flag, but it is left out of
 * headline figures unless the user chooses to include it (PRD 6.8).
 */
export function headlineHidden(grade: string | null | undefined, includeStale: boolean): boolean {
  return grade === "stale" && !includeStale;
}

// ---- wording ------------------------------------------------------------------------------------

function percentWords(percent: number): string {
  const rounded = Math.round(Math.abs(percent));
  return rounded === 0 ? "under 1%" : `${rounded}%`;
}

/**
 * One plain sentence for a change, and a note when no percentage is given. `against` names what
 * it is compared with, for example "the same months of 2025".
 */
export function describeChange(change: Change, against: string): { text: string; note: string | null } {
  const { amount, percent } = change;
  if (amount === null) {
    return { text: `Not compared with ${against}, because one of the counts is not available.`, note: null };
  }
  if (amount === 0) return { text: `The same as ${against}.`, note: null };
  const size = Math.abs(amount).toLocaleString("en-CA");
  const direction = amount > 0 ? "more" : "fewer";
  const pct = percent === null ? "" : ` (${percentWords(percent)} ${amount > 0 ? "higher" : "lower"})`;
  return {
    text: `${size} ${direction} than ${against}${pct}.`,
    note: percent === null ? "No percentage is shown because the count is small." : null,
  };
}

export function formatNumber(value: number | null): string {
  return value === null ? "Not available" : value.toLocaleString("en-CA");
}

// ---- chart ----------------------------------------------------------------------------------------

/** A tidy axis: ticks from zero in round steps, with a top at or above the largest value. */
export function niceScale(max: number, intervals = 4): { top: number; ticks: number[] } {
  if (!(max > 0)) return { top: intervals, ticks: Array.from({ length: intervals + 1 }, (_, i) => i) };
  const raw = max / intervals;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  const step = ([1, 2, 2.5, 5, 10].map((m) => m * magnitude).find((s) => s >= raw) ?? 10 * magnitude);
  const count = Math.ceil(max / step - 1e-9);
  const top = step * count;
  const ticks: number[] = [];
  for (let i = 0; i <= count; i++) ticks.push(Math.round(i * step * 100) / 100);
  return { top, ticks };
}

export interface Bar {
  year: number;
  label: string;
  /** The count for the year, or null when it cannot be given. */
  value: number | null;
  /** The same months as the newest year covers. */
  through: number | null;
  /** Height of the whole bar as a percent of the plot. */
  heightPct: number;
  /** How much of the bar, from the bottom, is the like-for-like months. */
  solidSharePct: number;
  /** A year still in progress: drawn hatched. */
  inProgress: boolean;
  unavailable: boolean;
}

/** Height of the stub drawn for a year with no count, so the gap is visible and labelled. */
export const UNAVAILABLE_STUB_PCT = 12;

/** Bars from the oldest year to the newest, for one count. */
export function bars(rows: AnnualRow[], key: keyof Totals, top: number): Bar[] {
  return [...rows].reverse().map((row) => {
    const value = row.totals[key];
    const through = row.through ? row.through[key] : null;
    if (value === null) {
      return {
        year: row.year,
        label: row.label,
        value: null,
        through,
        heightPct: UNAVAILABLE_STUB_PCT,
        solidSharePct: 0,
        inProgress: false,
        unavailable: true,
      };
    }
    const share = through !== null && value > 0 && !row.is_partial ? Math.min(100, (through / value) * 100) : 100;
    return {
      year: row.year,
      label: row.label,
      value,
      through,
      heightPct: top > 0 ? (value / top) * 100 : 0,
      solidSharePct: share,
      inProgress: row.is_partial,
      unavailable: false,
    };
  });
}

/**
 * The text alternative for the chart. It carries every number the chart shows, including the
 * like-for-like months, so a reader who cannot see the chart loses nothing.
 */
export function chartSummary(args: {
  community: string;
  series: string;
  rows: AnnualRow[];
  key: keyof Totals;
  throughLabel: string | null;
}): string {
  const { community, series, rows, key, throughLabel } = args;
  const oldestFirst = [...rows].reverse();
  const each = (pick: (r: AnnualRow) => number | null) =>
    oldestFirst.map((r) => `${r.year}: ${pick(r) === null ? "not available" : formatNumber(pick(r))}`).join(", ");
  const newest = rows[0];
  let text = `${series} registered in ${community}, by year, oldest first. ${each((r) => r.totals[key])}.`;
  if (newest?.is_partial) {
    text += ` ${newest.year} is a year to date (${newest.label.replace(` ${newest.year}`, "").toLowerCase()}).`;
  }
  if (throughLabel) {
    text += ` Looking only at ${throughLabel.toLowerCase()} in each year, so the years compare like for like. ${each((r) => (r.through ? r.through[key] : null))}.`;
  }
  return text;
}

// ---- period -----------------------------------------------------------------------------------------

export interface PeriodOption {
  /** Empty for the newest year, which is the default. */
  value: string;
  label: string;
}

export function periodOptions(periods: Periods, latestLabel: string | null): PeriodOption[] {
  if (periods.years.length === 0) return [{ value: "", label: "No years with data" }];
  const [latest, ...rest] = periods.years;
  return [
    { value: "", label: `Latest: ${latestLabel ?? String(latest)}` },
    ...rest.map((y) => ({ value: String(y), label: String(y) })),
  ];
}

/** A year typed into the address that is not a plain four-digit year is ignored, not guessed at. */
export function parseYearParam(text: string | null): number | null {
  return text !== null && /^\d{4}$/.test(text) ? Number(text) : null;
}

// ---- which measures a profile shows ---------------------------------------------------------------

/**
 * Preferences store the measures a profile has *hidden*, so a measure added later shows up by
 * default. Anything unrecognised in the stored value is ignored.
 */
export function hiddenMeasures(prefs: Record<string, unknown>): string[] {
  const raw = prefs["hidden_measures"];
  if (!Array.isArray(raw)) return [];
  return [...new Set(raw.filter((v): v is string => typeof v === "string"))];
}

export function withMeasureHidden(prefs: Record<string, unknown>, id: string, hidden: boolean): Record<string, unknown> {
  const current = hiddenMeasures(prefs).filter((m) => m !== id);
  return { ...prefs, hidden_measures: hidden ? [...current, id] : current };
}

export function splitMeasures(measures: Measure[], hidden: string[]): { shown: Measure[]; hiddenOnes: Measure[] } {
  return {
    shown: measures.filter((m) => !hidden.includes(m.id)),
    hiddenOnes: measures.filter((m) => hidden.includes(m.id)),
  };
}
