import { render } from "preact-render-to-string";
import { describe, expect, it } from "vitest";
import { TrendChart } from "./TrendChart";
import type { TrendInput } from "./trend";

const data: TrendInput = {
  categories: [
    { key: "2023", label: "2023" },
    { key: "2024", label: "2024" },
    { key: "2025", label: "2025" },
    { key: "2026", label: "2026", note: "to date", partial: true },
  ],
  series: [
    { id: "whole", label: "The whole year", role: "primary", values: [61, null, 68, 57] },
    { id: "like", label: "January to October of each year", role: "secondary", values: [50, 52, 59, 57] },
  ],
};

function chart(over: Partial<Parameters<typeof TrendChart>[0]> = {}): string {
  return render(<TrendChart id="t" subject="Single-family homes registered in Gibsons, by year" unit="transfers" data={data} {...over} />);
}

describe("trend chart", () => {
  const h = chart();

  it("keeps the drawing out of the accessibility tree and offers one keyboard control instead", () => {
    expect(h).toMatch(/<svg[^>]*aria-hidden="true"/);
    expect(h).toContain('role="slider"');
    expect(h).toContain('tabindex="0"');
    expect(h).toContain('aria-valuemin="0"');
    expect(h).toContain('aria-valuemax="3"');
  });

  it("starts on the newest period and says what it shows in words", () => {
    expect(h).toContain('aria-valuenow="3"');
    const valuetext = /aria-valuetext="([^"]*)"/.exec(h)![1]!;
    expect(valuetext).toContain("2026, to date");
    expect(valuetext).toContain("The whole year: 57 transfers");
    expect(valuetext).toMatch(/still in progress/i);
  });

  it("starts on the period the page is already showing", () => {
    const picked = chart({ selectedKey: "2025" });
    expect(picked).toContain('aria-valuenow="2"');
    const valuetext = /aria-valuetext="([^"]*)"/.exec(picked)![1]!;
    expect(valuetext).toContain("2025. The whole year: 68 transfers");
    expect(valuetext).toContain("Not compared with 2024");
  });

  it("states every number in a text alternative the control points at", () => {
    expect(h).toContain('aria-describedby="t-summary"');
    const summary = /id="t-summary">([^<]*)</.exec(h)![1]!;
    expect(summary).toContain("2023: 61");
    expect(summary).toContain("2024: not available");
    expect(summary).toContain("2026 (so far): 57");
  });

  it("shows a count that is not available as n/a, never as a zero", () => {
    expect(h).toContain("n/a");
    expect(h).toContain("Not available");
    const summary = /id="t-summary">([^<]*)</.exec(h)![1]!;
    expect(summary).not.toMatch(/2024: 0\b/);
  });

  it("marks a period in progress as dashed and hollow, and says so in the key", () => {
    expect(h).toContain("trend-line is-dashed");
    expect(h).toContain("is-hollow");
    expect(h).toContain("Still in progress");
  });

  it("tells the two series apart by shape and key, not by colour alone", () => {
    expect(h).toContain("The whole year");
    expect(h).toContain("January to October of each year");
    expect(h).toContain("trend-key-mark is-primary");
    expect(h).toContain("trend-key-mark is-secondary");
    expect(h).toMatch(/<circle class="trend-dot is-primary/);
    expect(h).toMatch(/<rect class="trend-dot is-secondary/);
  });

  it("leaves out the notes about progress and gaps when there are none", () => {
    const plain = chart({
      data: {
        categories: [
          { key: "a", label: "A" },
          { key: "b", label: "B" },
        ],
        series: [{ id: "s", label: "S", role: "primary", values: [1, 2] }],
      },
    });
    expect(plain).not.toContain("Still in progress");
    expect(plain).not.toContain("n/a");
    expect(plain).not.toContain("trend-line is-dashed");
  });

  it("renders an empty chart without a control rather than failing", () => {
    const empty = chart({ data: { categories: [], series: [] } });
    expect(empty).not.toContain('role="slider"');
  });
});
