// Checks the colour pairs the interface actually uses against WCAG 2.2: 4.5:1 for text and 3:1
// for the parts of a graphic that carry meaning. The colours are read from the stylesheet, so a
// change to the palette that breaks contrast fails here.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf-8");

function colour(name: string): string {
  const match = new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`).exec(css);
  if (!match) throw new Error(`--${name} is not defined in styles.css`);
  return match[1]!;
}

function channel(value: number): number {
  const v = value / 255;
  return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  const n = Number.parseInt(hex.slice(1), 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

const c = {
  basalt: colour("basalt"),
  water: colour("water"),
  kelp: colour("kelp"),
  glass: colour("glass"),
  fog: colour("fog"),
  white: colour("white"),
  soft: colour("ink-soft"),
  problem: colour("problem"),
  problemBg: colour("problem-bg"),
};

describe("text contrast (4.5:1)", () => {
  const pairs: [string, string, string][] = [
    ["body text on the page", c.basalt, c.fog],
    ["secondary text on the page", c.soft, c.fog],
    ["secondary text on white", c.soft, c.white],
    ["links on the page", c.water, c.fog],
    ["fresh and current grades", c.kelp, c.fog],
    ["stale grade and errors on the page", c.problem, c.fog],
    ["errors on the error background", c.problem, c.problemBg],
    ["text in the navigation rail", c.fog, c.basalt],
    ["secondary text in the rail", c.glass, c.basalt],
    ["text on the highlighted table row", c.basalt, c.glass],
    ["secondary text on the highlighted table row", c.soft, c.glass],
    ["selected control", c.fog, c.basalt],
    ["buttons", c.fog, c.basalt],
  ];
  for (const [what, fg, bg] of pairs) {
    it(what, () => expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5));
  }
});

describe("graphics contrast (3:1)", () => {
  const pairs: [string, string, string][] = [
    ["dark part of a bar against the page", c.basalt, c.fog],
    ["bar outline against the page", c.water, c.fog],
    ["dashed outline for not available", c.soft, c.fog],
    ["gridlines are decoration, but the zero line is basalt", c.basalt, c.fog],
    ["hatching against the page", c.water, c.fog],
    ["the pale part of a bar is told apart by its outline", c.water, c.glass],
  ];
  for (const [what, fg, bg] of pairs) {
    it(what, () => expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(3));
  }

  it("the pale part of a bar alone would NOT be enough, which is why it is outlined", () => {
    expect(contrast(c.glass, c.fog)).toBeLessThan(3);
  });
});
