import { describe, expect, it } from "vitest";
import {
  labelIndexes,
  layoutTrend,
  monotonePath,
  monotoneSegments,
  nearestIndex,
  readCategory,
  readingText,
  trendSummary,
  yearTrend,
  type TrendInput,
} from "./trend";
import type { AnnualRow, Totals } from "./types";

const totals = (single: number | null): Totals => ({
  single_family: single,
  acreage: 1,
  unknown_type: 2,
  all_classes: 3,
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
const rows = [row(2026, 57, 57, true), row(2025, 68, 59), row(2024, null, 52), row(2023, 61, 50)];

const BOX = { width: 600, height: 300, left: 50, right: 20, top: 20, bottom: 40 };

describe("monotone curve", () => {
  const peak = [
    { x: 0, y: 100 },
    { x: 100, y: 20 },
    { x: 200, y: 90 },
    { x: 300, y: 90 },
    { x: 400, y: 10 },
  ];

  it("never leaves the heights of the two points it joins, so it cannot invent a peak", () => {
    const segments = monotoneSegments(peak);
    expect(segments).toHaveLength(peak.length - 1);
    segments.forEach((s, i) => {
      const lo = Math.min(peak[i]!.y, peak[i + 1]!.y);
      const hi = Math.max(peak[i]!.y, peak[i + 1]!.y);
      for (const c of [s.c1, s.c2]) {
        expect(c.y).toBeGreaterThanOrEqual(lo - 1e-9);
        expect(c.y).toBeLessThanOrEqual(hi + 1e-9);
      }
    });
  });

  it("is flat across a flat stretch and passes through every point", () => {
    const [, , flat] = monotoneSegments(peak);
    expect(flat!.c1.y).toBe(90);
    expect(flat!.c2.y).toBe(90);
    const path = monotonePath(peak);
    for (const p of peak) expect(path).toContain(`${p.x},${p.y}`);
  });

  it("draws one point as a bare move and two points as a curve between them", () => {
    expect(monotonePath([])).toBe("");
    expect(monotonePath([{ x: 5, y: 6 }])).toBe("M5,6");
    expect(monotonePath([{ x: 0, y: 0 }, { x: 10, y: 10 }]).startsWith("M0,0C")).toBe(true);
  });
});

describe("layout", () => {
  const whole: TrendInput = {
    categories: [
      { key: "a", label: "A" },
      { key: "b", label: "B" },
      { key: "c", label: "C" },
      { key: "d", label: "D" },
    ],
    series: [{ id: "s", label: "S", role: "primary", values: [10, 20, 40, 30] }],
  };

  it("starts the scale at zero and places larger values higher up", () => {
    const l = layoutTrend(whole, BOX);
    expect(l.scale.ticks[0]).toBe(0);
    expect(l.yTicks[0]!.y).toBe(BOX.height - BOX.bottom);
    const ys = l.series[0]!.points.map((p) => p!.y);
    expect(ys[2]!).toBeLessThan(ys[1]!);
    expect(ys[1]!).toBeLessThan(ys[0]!);
    expect(Math.min(...ys)).toBeGreaterThanOrEqual(BOX.top);
  });

  it("spreads the periods left to right inside the plot", () => {
    const { xs, plot } = layoutTrend(whole, BOX);
    expect(xs).toHaveLength(4);
    expect([...xs].sort((a, b) => a - b)).toEqual(xs);
    expect(xs[0]!).toBeGreaterThan(plot.x0);
    expect(xs[3]!).toBeLessThan(plot.x1);
  });

  it("breaks the line at a count that is not available instead of drawing a zero", () => {
    const gap: TrendInput = {
      categories: Array.from({ length: 5 }, (_, i) => ({ key: String(i), label: String(i) })),
      series: [{ id: "s", label: "S", role: "primary", values: [5, 8, null, 7, 9] }],
    };
    const l = layoutTrend(gap, BOX);
    expect(l.missing).toEqual([2]);
    expect(l.series[0]!.points[2]).toBeNull();
    expect(l.series[0]!.solid).toHaveLength(2);
    expect(l.series[0]!.areas).toHaveLength(2);
    expect(l.series[0]!.dashed).toHaveLength(0);
  });

  it("joins a period in progress with a dashed line and keeps it out of the solid line", () => {
    const l = layoutTrend(
      {
        categories: [
          { key: "1", label: "1" },
          { key: "2", label: "2" },
          { key: "3", label: "3", partial: true },
        ],
        series: [{ id: "s", label: "S", role: "primary", values: [10, 12, 5] }],
      },
      BOX,
    );
    const s = l.series[0]!;
    expect(s.dashed).toHaveLength(1);
    expect(s.solid).toHaveLength(1);
    expect(s.points[2]!.partial).toBe(true);
    const last = s.points[2]!;
    expect(s.solid[0]).not.toContain(`${Math.round(last.x * 100) / 100},${Math.round(last.y * 100) / 100}`);
    expect(s.dashed[0]).toContain(`${Math.round(last.x * 100) / 100},${Math.round(last.y * 100) / 100}`);
  });

  it("fills under the primary series only, and scales both series together", () => {
    const l = layoutTrend(
      {
        categories: [
          { key: "1", label: "1" },
          { key: "2", label: "2" },
        ],
        series: [
          { id: "p", label: "P", role: "primary", values: [10, 20] },
          { id: "q", label: "Q", role: "secondary", values: [100, 200] },
        ],
      },
      BOX,
    );
    expect(l.series[0]!.areas).toHaveLength(1);
    expect(l.series[1]!.areas).toHaveLength(0);
    expect(l.scale.top).toBeGreaterThanOrEqual(200);
    expect(l.series[1]!.points[1]!.y).toBeLessThan(l.series[0]!.points[1]!.y);
  });

  it("copes with one period and with none", () => {
    const one = layoutTrend(
      { categories: [{ key: "a", label: "A" }], series: [{ id: "s", label: "S", role: "primary", values: [3] }] },
      BOX,
    );
    expect(one.xs[0]).toBe((BOX.left + BOX.width - BOX.right) / 2);
    expect(one.series[0]!.solid).toHaveLength(0);
    const none = layoutTrend({ categories: [], series: [] }, BOX);
    expect(none.xs).toEqual([]);
    expect(none.scale.ticks[0]).toBe(0);
  });
});

describe("pointer and labels", () => {
  it("finds the nearest period to a pointer position", () => {
    const xs = [10, 110, 210];
    expect(nearestIndex(xs, -50)).toBe(0);
    expect(nearestIndex(xs, 70)).toBe(1);
    expect(nearestIndex(xs, 400)).toBe(2);
  });

  it("thins the labels to fit but always keeps the newest", () => {
    expect(labelIndexes(5, 500)).toEqual([0, 1, 2, 3, 4]);
    const many = labelIndexes(20, 300);
    expect(many.length).toBeLessThan(20);
    expect(many[many.length - 1]).toBe(19);
  });
});

describe("what the chart says about a period", () => {
  const data = yearTrend(rows, "single_family", "January to October");

  it("says how a whole period compares with the one before", () => {
    const r = readCategory(
      { categories: data.categories, series: [{ ...data.series[0]!, values: [61, 70, 66, 80] }] },
      2,
      "transfers",
    );
    expect(r.change).toEqual({ arrow: "down", text: "4 fewer than 2024." });
    const up = readCategory(
      { categories: data.categories, series: [{ ...data.series[0]!, values: [61, 70, 66, 80] }] },
      1,
      "transfers",
    );
    expect(up.change?.text).toBe("9 more than 2023.");
    expect(up.change?.arrow).toBe("up");
  });

  it("does not compare a period in progress with a whole period", () => {
    const r = readCategory(data, 3, "transfers");
    expect(r.title).toBe("2026, to date");
    expect(r.change?.arrow).toBe("none");
    expect(r.change?.text).toMatch(/still in progress/i);
  });

  it("does not compare across a count that is not available", () => {
    const missing = readCategory(data, 1, "transfers");
    expect(missing.rows[0]!.value).toBe("Not available");
    expect(missing.change?.arrow).toBe("none");
    const after = readCategory(data, 2, "transfers");
    expect(after.change?.text).toContain("not available");
  });

  it("has nothing to compare for the first period", () => {
    expect(readCategory(data, 0, "transfers").change).toBeNull();
  });

  it("writes every series with its unit, and reads out as one sentence", () => {
    const r = readCategory(data, 2, "transfers");
    expect(r.rows.map((x) => x.value)).toEqual(["68 transfers", "59 transfers"]);
    expect(readingText(r)).toContain("The whole year: 68 transfers");
    expect(readingText(r)).toContain("January to October of each year: 59 transfers");
  });

  it("gives a text alternative that carries every number, with gaps said in words", () => {
    const text = trendSummary(data, "Single-family homes in Gibsons, by year", "transfers");
    expect(text).toContain("oldest first");
    expect(text).toContain("2023: 61");
    expect(text).toContain("2024: not available");
    expect(text).toContain("2025: 68");
    expect(text).toContain("2026 (so far): 57");
    expect(text).toContain("January to October of each year: 2023: 50, 2024: 52");
  });
});

describe("year adapter", () => {
  it("reads oldest first and flags the year in progress", () => {
    const t = yearTrend(rows, "single_family", null);
    expect(t.categories.map((c) => c.label)).toEqual(["2023", "2024", "2025", "2026"]);
    expect(t.categories[3]).toMatchObject({ partial: true, note: "to date" });
    expect(t.categories[0]!.partial).toBe(false);
  });

  it("keeps a missing count as null rather than zero", () => {
    expect(yearTrend(rows, "single_family", null).series[0]!.values).toEqual([61, null, 68, 57]);
  });

  it("adds the like-for-like line only when there is one", () => {
    expect(yearTrend(rows, "single_family", null).series).toHaveLength(1);
    const withThrough = yearTrend(rows, "single_family", "January to October");
    expect(withThrough.series.map((s) => s.role)).toEqual(["primary", "secondary"]);
    expect(withThrough.series[1]!.values).toEqual([50, 52, 59, 57]);
    expect(withThrough.series[1]!.label).toBe("January to October of each year");
    const none = yearTrend([row(2025, 68, null), row(2024, 60, null)], "single_family", "January to October");
    expect(none.series).toHaveLength(1);
  });

  it("charts the count it is asked for", () => {
    expect(yearTrend(rows, "all_classes", null).series[0]!.values).toEqual([3, 3, 3, 3]);
  });
});
