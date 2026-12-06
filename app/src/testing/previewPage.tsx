// Renders the comparison states the app cannot show yet (it has one source) into static HTML,
// for design review. Used only by branding/preview.mjs. The data is synthetic.

import { render } from "preact-render-to-string";
import { ComparisonSection } from "../compareView";
import { mixed, notComparable, onlyPtt, twoAgree } from "./compareFixtures";

const states = [
  ["One source (what the app shows today)", onlyPtt],
  ["Two sources, the same kind of figure", twoAgree],
  ["Two sources, not the same kind of figure", notComparable],
  ["Several sources, one stale and one with no value", mixed],
] as const;

export function page(): string {
  return states
    .map(
      ([title, c]) =>
        `<div class="preview-state"><p class="preview-title">${title}</p>${render(
          <ComparisonSection comparisons={[c]} community="Gibsons, BC" />,
        )}</div>`,
    )
    .join("\n");
}
