// Wording for comparing sources. Pure, so it is tested without a browser.
//
// The words follow the rules in `core/src/compare.rs`: each source's value stays separate,
// nothing is called best, and one defined difference is stated with its units.

import type { CompareEntry, CompareVariance, SourcesComparison } from "./types";

export function formatValue(value: number | null): string {
  return value === null ? "Not available" : value.toLocaleString("en-CA", { maximumFractionDigits: 2 });
}

export function percentText(percent: number): string {
  const rounded = Math.round(percent * 10) / 10;
  return `${Number.isInteger(rounded) ? rounded : rounded.toFixed(1)}%`;
}

/**
 * The difference between sources as sentences. It always names both ends and the unit, and it says
 * what the difference is not.
 */
export function describeVariance(v: CompareVariance): {
  headline: string;
  ends: string;
  percent: string;
  sources: string;
} {
  const spread = `${formatValue(v.spread)} ${v.unit}`;
  return {
    headline: `Spread: ${spread}`,
    ends: `The highest is ${formatValue(v.highest.value)} (${v.highest.source_name}) and the lowest is ${formatValue(v.lowest.value)} (${v.lowest.source_name}).`,
    percent:
      v.percent_of_lowest === null
        ? "No percentage is shown, because the lowest value is too small for one to mean much."
        : `That is ${percentText(v.percent_of_lowest)} of the lowest value.`,
    sources: `Based on ${v.sources} sources.`,
  };
}

/**
 * Why a measure has no comparison. With one source there is simply nothing to compare. With
 * several that do not match, say so, and point to the reasons listed under "Not compared".
 */
export function nothingToCompare(c: SourcesComparison, community: string): { lead: string; detail: string } {
  const measure = c.measure_name.toLowerCase();
  if (c.sources.length <= 1) {
    return {
      lead: `Only ${c.sources[0] ?? "one source"} reports ${measure} for ${community}, so there is nothing to compare yet.`,
      detail:
        "When another source reports the same figure for the same place and period, both values will appear here side by side, with the difference between them.",
    };
  }
  return {
    lead: `${c.sources.length} sources report ${measure} for ${community}, but not the same kind of figure, so they cannot be compared.`,
    detail: "The reasons are listed below. No difference is calculated.",
  };
}

/** A short note on how fresh an entry is, for a table cell. */
export function entryAge(e: CompareEntry): string {
  if (e.age_days === null) return "Not collected yet";
  if (e.age_days === 0) return "Collected today";
  return e.age_days === 1 ? "Collected 1 day ago" : `Collected ${e.age_days} days ago`;
}

export function methodText(method: string): string {
  switch (method) {
    case "automated":
      return "Collected by script";
    case "manual":
      return "Entered by hand";
    case "imported":
      return "Imported from a file";
    default:
      return method;
  }
}

/** The groups worth showing as a comparison: two or more sources report the same thing. */
export function comparableGroups(c: SourcesComparison) {
  return c.groups.filter((g) => new Set(g.entries.map((e) => e.source_id)).size >= 2);
}

/**
 * Words that would claim one source is the answer, or that values were blended. None may appear in
 * a comparison. ("It is not a corrected or preferred value" is allowed: it denies the claim.)
 */
export const FORBIDDEN_WORDS = [
  "best",
  "winner",
  "recommended",
  "most accurate",
  "official",
  "average",
  "combined",
  "consensus",
];
