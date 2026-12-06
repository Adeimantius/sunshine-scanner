import { describe, expect, it } from "vitest";
import {
  bars,
  chartSummary,
  describeChange,
  freshnessLines,
  freshnessStrength,
  headlineHidden,
  hiddenMeasures,
  niceScale,
  parseYearParam,
  periodOptions,
  splitMeasures,
  withMeasureHidden,
} from "./dashboard";
import type { AnnualRow, Measure, Totals } from "./types";

const totals = (single: number | null, all = 10): Totals => ({
  single_family: single,
  acreage: 0,
  unknown_type: 1,
  all_classes: all,
});

function row(year: number, single: number | null, through: number | null, partial = false): AnnualRow {
  return {
    year,
    label: partial ? `January to October ${year}` : String(year),
    is_partial: partial,
    coverage: "",
    months_published: 12,
    missing_months: [],
    withheld_values: 0,
    totals: totals(single),
    through: through === null ? null : totals(through),
  };
}

// Newest first, as the server sends them.
const rows = [row(2026, 57, 57, true), row(2025, 68, 59), row(2024, 68, 52)];

describe("freshness strength", () => {
  it("is full through day 7, eases to 70% by day 30, and fades towards day 90", () => {
    expect(freshnessStrength(0)).toBe(1);
    expect(freshnessStrength(7)).toBe(1);
    expect(freshnessStrength(30)).toBeCloseTo(0.7, 5);
    expect(freshnessStrength(90)).toBeCloseTo(0.25, 5);
    expect(freshnessStrength(400)).toBe(0.2);
    expect(freshnessStrength(-5)).toBe(1);
  });

  it("only ever weakens as data ages", () => {
    let previous = 2;
    for (let d = 0; d <= 120; d++) {
      const s = freshnessStrength(d);
      expect(s).toBeLessThanOrEqual(previous + 1e-9);
      previous = s;
    }
  });

  it("draws fewer water lines as data ages", () => {
    expect([freshnessLines("fresh"), freshnessLines("current"), freshnessLines("aging"), freshnessLines("stale")]).toEqual([3, 3, 2, 1]);
  });
});

describe("describeChange", () => {
  it("says more, fewer and the same in plain words", () => {
    expect(describeChange({ amount: 20, percent: 66.7 }, "the same months of 2025").text).toBe(
      "20 more than the same months of 2025 (67% higher).",
    );
    expect(describeChange({ amount: -2, percent: -3.4 }, "the same months of 2025").text).toBe(
      "2 fewer than the same months of 2025 (3% lower).",
    );
    expect(describeChange({ amount: 0, percent: 0 }, "2024").text).toBe("The same as 2024.");
  });

  it("explains why there is no percentage for a small count, and never invents one", () => {
    const d = describeChange({ amount: 5, percent: null }, "2024");
    expect(d.text).toBe("5 more than 2024.");
    expect(d.note).toContain("small");
    expect(describeChange({ amount: 5, percent: 50 }, "2024").note).toBeNull();
  });

  it("refuses to compare when a count is missing", () => {
    const d = describeChange({ amount: null, percent: null }, "2024");
    expect(d.text).toContain("Not compared with 2024");
    expect(d.text).toContain("not available");
  });

  it("does not round a real change down to nothing", () => {
    expect(describeChange({ amount: 1, percent: 0.4 }, "2024").text).toBe("1 more than 2024 (under 1% higher).");
  });
});

describe("niceScale", () => {
  it("picks round steps from zero up to or above the largest value", () => {
    for (const [max, top, ticks] of [
      [129, 150, [0, 50, 100, 150]],
      [100, 100, [0, 25, 50, 75, 100]],
      [57, 60, [0, 20, 40, 60]],
      [7, 8, [0, 2, 4, 6, 8]],
    ] as const) {
      const s = niceScale(max);
      expect(s.top, `${max}`).toBe(top);
      expect(s.ticks, `${max}`).toEqual([...ticks]);
      expect(s.top).toBeGreaterThanOrEqual(max);
    }
  });

  it("copes with all zeros", () => {
    expect(niceScale(0).top).toBeGreaterThan(0);
    expect(niceScale(0).ticks[0]).toBe(0);
  });
});

describe("bars", () => {
  it("runs from the oldest year to the newest", () => {
    expect(bars(rows, "single_family", 100).map((b) => b.year)).toEqual([2024, 2025, 2026]);
  });

  it("draws the like-for-like months as the solid part of a completed year", () => {
    const b = bars(rows, "single_family", 100).find((x) => x.year === 2025)!;
    expect(b.heightPct).toBeCloseTo(68, 5);
    expect(b.solidSharePct).toBeCloseTo((59 / 68) * 100, 5);
    expect(b.inProgress).toBe(false);
  });

  it("draws the year in progress hatched and entirely solid, with nothing invented for the months to come", () => {
    const b = bars(rows, "single_family", 100).find((x) => x.year === 2026)!;
    expect(b.inProgress).toBe(true);
    expect(b.solidSharePct).toBe(100);
    expect(b.heightPct).toBeCloseTo(57, 5);
  });

  it("marks a year with no count as unavailable instead of drawing zero", () => {
    const gap = [row(2025, null, null), row(2024, 68, 52)];
    const b = bars(gap, "single_family", 100).find((x) => x.year === 2025)!;
    expect(b.unavailable).toBe(true);
    expect(b.value).toBeNull();
    expect(b.heightPct).toBeGreaterThan(0);
  });

  it("keeps a real zero as a zero-height bar", () => {
    const b = bars([row(2025, 0, 0)], "single_family", 100)[0]!;
    expect(b.unavailable).toBe(false);
    expect(b.value).toBe(0);
    expect(b.heightPct).toBe(0);
    expect(b.solidSharePct).toBe(100);
  });

  it("works for the other counts too", () => {
    expect(bars(rows, "all_classes", 20)[0]!.heightPct).toBeCloseTo(50, 5);
  });
});

describe("chartSummary", () => {
  it("states every number the chart shows, including the like-for-like months", () => {
    const text = chartSummary({
      community: "Gibsons, BC",
      series: "Single-family homes, any lot size",
      rows,
      key: "single_family",
      throughLabel: "January to October",
    });
    expect(text).toContain("by year, oldest first");
    expect(text).toContain("2024: 68, 2025: 68, 2026: 57");
    expect(text).toContain("2026 is a year to date (january to october)");
    expect(text).toContain("january to october in each year");
    expect(text).toContain("2024: 52, 2025: 59, 2026: 57");
  });

  it("says so when a year has no count", () => {
    const text = chartSummary({
      community: "Gibsons, BC",
      series: "Acreage",
      rows: [row(2025, null, null), row(2024, 68, null)],
      key: "single_family",
      throughLabel: null,
    });
    expect(text).toContain("2025: not available");
    expect(text).not.toContain("like for like");
  });
});

describe("period options", () => {
  it("offers the latest period first and the other years after it", () => {
    const options = periodOptions({ years: [2026, 2025, 2024], latest_year: 2026, selected_year: 2026, requested_year: null }, "January to October 2026");
    expect(options).toEqual([
      { value: "", label: "Latest: January to October 2026" },
      { value: "2025", label: "2025" },
      { value: "2024", label: "2024" },
    ]);
  });

  it("copes with no data", () => {
    expect(periodOptions({ years: [], latest_year: null, selected_year: null, requested_year: null }, null)[0]!.label).toBe("No years with data");
  });

  it("accepts only a plain four-digit year from the address", () => {
    expect(parseYearParam("2025")).toBe(2025);
    for (const bad of [null, "", "25", "20250", "2025a", "-2025", " 2025"]) expect(parseYearParam(bad)).toBeNull();
  });
});

describe("measure choices", () => {
  const measures = ["a", "b", "c"].map((id) => ({ id, name: id }) as Measure);

  it("reads the hidden measures from stored preferences and ignores junk", () => {
    expect(hiddenMeasures({})).toEqual([]);
    expect(hiddenMeasures({ hidden_measures: "a" })).toEqual([]);
    expect(hiddenMeasures({ hidden_measures: ["a", 3, null, "a", "b"] })).toEqual(["a", "b"]);
  });

  it("hides and shows one measure without touching other preferences or the other measures", () => {
    const start = { theme: "x", hidden_measures: ["b"] };
    const hidden = withMeasureHidden(start, "a", true);
    expect(hidden).toEqual({ theme: "x", hidden_measures: ["b", "a"] });
    expect(withMeasureHidden(hidden, "b", false)).toEqual({ theme: "x", hidden_measures: ["a"] });
    expect(withMeasureHidden(hidden, "a", true)).toEqual({ theme: "x", hidden_measures: ["b", "a"] });
    expect(start).toEqual({ theme: "x", hidden_measures: ["b"] });
  });

  it("splits shown from hidden, so a measure added later shows by default", () => {
    const { shown, hiddenOnes } = splitMeasures(measures, ["b", "gone"]);
    expect(shown.map((m) => m.id)).toEqual(["a", "c"]);
    expect(hiddenOnes.map((m) => m.id)).toEqual(["b"]);
  });

  it("allows every measure to be hidden", () => {
    expect(splitMeasures(measures, ["a", "b", "c"]).shown).toEqual([]);
  });
});

describe("stale data", () => {
  it("is kept out of headline figures unless the user includes it", () => {
    expect(headlineHidden("stale", false)).toBe(true);
    expect(headlineHidden("stale", true)).toBe(false);
  });

  it("never hides data that is merely aging", () => {
    for (const grade of ["fresh", "current", "aging", null, undefined]) {
      expect(headlineHidden(grade, false), String(grade)).toBe(false);
    }
  });
});
