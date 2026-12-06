// Checks the colour pairs the interface actually uses against WCAG 2.2: 4.5:1 for text and 3:1
// for the parts of a graphic that carry meaning. The colours are read from the stylesheet, so a
// change to either palette (light or dark) that breaks contrast fails here.

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf-8");

/** The declarations inside the first rule whose selector starts with `selector`. */
function block(selector: string): string {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) throw new Error(`${selector} is not defined in styles.css`);
  return css.slice(start, css.indexOf("\n}", start));
}

function colourIn(rule: string, theme: string, name: string): string {
  const match = new RegExp(`--${name}:\\s*(#[0-9a-fA-F]{6})`).exec(rule);
  if (!match) throw new Error(`--${name} is not defined for the ${theme} theme in styles.css`);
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

const light = block(":root");
const dark = block('html[data-theme="dark"]');

for (const [theme, rule] of [
  ["light", light],
  ["dark", dark],
] as const) {
  const col = (name: string) => colourIn(rule, theme, name);
  const c = {
    basalt: col("basalt"),
    water: col("water"),
    kelp: col("kelp"),
    glass: col("glass"),
    fog: col("fog"),
    white: col("white"),
    soft: col("ink-soft"),
    problem: col("problem"),
    problemBg: col("problem-bg"),
    railBg: col("rail-bg"),
    railInk: col("rail-ink"),
    railSoft: col("rail-soft"),
  };

  describe(`${theme} theme: text contrast (4.5:1)`, () => {
    const pairs: [string, string, string][] = [
      ["body text on the page", c.basalt, c.fog],
      ["secondary text on the page", c.soft, c.fog],
      ["secondary text on white", c.soft, c.white],
      ["body text on white", c.basalt, c.white],
      ["links on the page", c.water, c.fog],
      ["links on white", c.water, c.white],
      ["fresh and current grades", c.kelp, c.fog],
      ["stale grade and errors on the page", c.problem, c.fog],
      ["errors on the error background", c.problem, c.problemBg],
      ["text in the navigation rail", c.railInk, c.railBg],
      ["secondary text in the rail", c.railSoft, c.railBg],
      ["text on the highlighted table row", c.basalt, c.glass],
      ["secondary text on the highlighted table row", c.soft, c.glass],
      ["links on the highlighted table row", c.water, c.glass],
      ["selected control", c.fog, c.basalt],
      ["buttons", c.fog, c.basalt],
      ["hovered buttons", c.fog, c.water],
    ];
    for (const [what, fg, bg] of pairs) {
      it(what, () => expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5));
    }
  });

  describe(`${theme} theme: graphics contrast (3:1)`, () => {
    const pairs: [string, string, string][] = [
      ["dark part of a bar against the page", c.basalt, c.fog],
      ["bar outline against the page", c.water, c.fog],
      ["dashed outline for not available", c.soft, c.fog],
      ["gridlines are decoration, but the zero line is basalt", c.basalt, c.fog],
      ["hatching against the page", c.water, c.fog],
      ["the pale part of a bar is told apart by its outline", c.water, c.glass],
      ["focus outline against the page", c.water, c.fog],
      ["focus outline against the rail", c.railSoft, c.railBg],
    ];
    for (const [what, fg, bg] of pairs) {
      it(what, () => expect(contrast(fg, bg), `${fg} on ${bg}`).toBeGreaterThanOrEqual(3));
    }

    it("the pale part of a bar alone would NOT be enough, which is why it is outlined", () => {
      expect(contrast(c.glass, c.fog)).toBeLessThan(3);
    });
  });
}
