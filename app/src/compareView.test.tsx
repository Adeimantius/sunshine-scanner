import { render } from "preact-render-to-string";
import { describe, expect, it } from "vitest";
import { FORBIDDEN_WORDS, describeVariance, entryAge, formatValue, methodText, nothingToCompare, percentText } from "./compare";
import { ComparisonSection } from "./compareView";
import { PTT, anotherRegistry, entry, mixed, notComparable, onlyPtt, twoAgree } from "./testing/compareFixtures";
import type { SourcesComparison } from "./types";

const COMMUNITY = "Gibsons, BC";

function html(c: SourcesComparison): string {
  return render(<ComparisonSection comparisons={[c]} community={COMMUNITY} />);
}

/** The visible text, with tags removed and whitespace collapsed. */
function text(c: SourcesComparison): string {
  return html(c)
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#39;|&rsquo;/g, "\u2019")
    .replace(/\s+/g, " ")
    .trim();
}

describe("with one source", () => {
  it("says there is nothing to compare and names the only source", () => {
    const t = text(onlyPtt);
    expect(t).toContain("Nothing to compare yet.");
    expect(t).toContain(`Only ${PTT} reports sales volume for ${COMMUNITY}, so there is nothing to compare yet.`);
    expect(t).toContain("both values will appear here side by side, with the difference between them");
  });

  it("shows no table and no difference", () => {
    const h = html(onlyPtt);
    expect(h).not.toContain("<table");
    expect(h).not.toContain("Spread");
    expect(h).not.toContain("Not compared");
  });
});

describe("with two sources that report the same thing", () => {
  const t = text(twoAgree);
  const h = html(twoAgree);

  it("shows each source's own value in its own row", () => {
    expect(h.match(/<tr/g)).toHaveLength(3); // header and two sources
    expect(t).toContain("Another Registry");
    expect(t).toContain(PTT);
    expect(t).toMatch(/Another Registry.*42/);
    expect(t).toMatch(new RegExp(`${PTT.replace(/[()]/g, "\\$&")}.*36`));
  });

  it("lists the sources in the order given, which the server makes alphabetical", () => {
    expect(h.indexOf("Another Registry")).toBeLessThan(h.indexOf(PTT));
  });

  it("states the difference with its unit, both ends and a definition", () => {
    expect(t).toContain("Spread: 6 registered transactions");
    expect(t).toContain(`The highest is 42 (Another Registry) and the lowest is 36 (${PTT}).`);
    expect(t).toContain("That is 16.7% of the lowest value.");
    expect(t).toContain("highest value minus the lowest");
    expect(t).toContain("It is not a corrected or preferred value.");
    expect(t).toContain("Based on 2 sources.");
  });

  it("names the scope, place and period of what is compared", () => {
    expect(t).toContain("Single-family residential (Class 1), any lot size");
    expect(t).toContain("Town of Gibsons, 2025");
  });

  it("shows for each value where it is from, how fresh it is, how it was collected and how far to trust it", () => {
    expect(h).toContain('href="https://example.test/registry"');
    expect(h).toContain('href="https://catalogue.data.gov.bc.ca/');
    expect(t).toContain("Collected 9 days ago. Entered by hand.");
    expect(t).toContain("Collected 2 days ago. Collected by script.");
    expect(t).toContain("Questionable (set by the owner on 2026-12-05)");
    expect(t).toContain("Highly trusted (BC government source)");
    expect(t).toContain("Current");
    expect(t).toContain("Fresh");
  });

  it("uses a real table: column headers, row headers, a name, and labels for the stacked narrow layout", () => {
    expect(h).toMatch(/<th scope="col">Source<\/th>/);
    expect(h).toMatch(/<th scope="col">Value \(registered transactions\)<\/th>/);
    expect(h).toMatch(/<th scope="row" data-label="Source">/);
    expect(h).toContain('data-label="Collected"');
    expect(h).toContain('data-label="Trust"');
    const labelled = /aria-labelledby="([^"]+)"/.exec(h.slice(h.indexOf("<table")));
    expect(labelled).not.toBeNull();
    expect(h).toContain(`id="${labelled![1]}"`);
  });
});

describe("with figures that cannot be compared", () => {
  const t = text(notComparable);
  const h = html(notComparable);

  it("does not compare them, and says no difference is calculated", () => {
    expect(h).not.toContain("<table");
    expect(h).not.toContain("Spread");
    expect(t).toContain("Not compared");
    expect(t).toContain("No difference is calculated for them");
    expect(t).toContain("2 sources report sales volume for Gibsons, BC, but not the same kind of figure");
  });

  it("writes out every reason", () => {
    expect(t).toContain("They count different things");
    expect(t).toContain("They use different units");
    expect(t).toContain("They date each figure differently");
    expect(t).toContain("The same month is not the same set of events.");
  });

  it("names the two sources and what each figure is", () => {
    expect(t).toContain("MLS Board");
    expect(t).toContain("Detached sales");
    expect(t).toContain("Single-family residential transactions");
  });

  it("gives the reasons as a list a screen reader can step through", () => {
    expect(h).toMatch(/<ul class="reasons">/);
    expect(h.match(/<li>They /g)).toHaveLength(3);
    expect(h).toContain('role="group"');
  });
});

describe("with stale and missing values", () => {
  const t = text(mixed);

  it("keeps every source visible, including the one with no value and the stale one", () => {
    expect(t).toContain("Fourth Registry");
    expect(t).toContain("Third Registry");
    expect(t).toContain("Not available");
  });

  it("says why each is left out of the difference", () => {
    expect(t).toContain("Not available, so it is left out of the difference.");
    expect(t).toContain("Stale (collected over 90 days ago), so it is left out of the difference.");
    expect(t).toContain("Stale");
  });

  it("works the difference from the sources that count only", () => {
    expect(t).toContain("Based on 2 sources.");
  });
});

describe("when there is a note instead of a difference", () => {
  it("explains why no difference is shown, in the same place the difference would be", () => {
    const c: SourcesComparison = {
      ...twoAgree,
      groups: [
        {
          ...twoAgree.groups[0]!,
          entries: [entry({ left_out: "Stale (collected over 90 days ago), so it is left out of the difference.", freshness: "stale", age_days: 200 }), anotherRegistry],
          variance: null,
          variance_note: "Fewer than two sources have a current value, so no difference is calculated.",
        },
      ],
    };
    const t = text(c);
    expect(t).toContain("No difference calculated");
    expect(t).toContain("Fewer than two sources have a current value");
    expect(t).not.toContain("Spread");
  });
});

describe("what a comparison must never say", () => {
  for (const [name, c] of [
    ["one source", onlyPtt],
    ["two comparable", twoAgree],
    ["not comparable", notComparable],
    ["mixed", mixed],
  ] as const) {
    it(`never implies a best value or blends values (${name})`, () => {
      const t = text(c).toLowerCase();
      for (const word of FORBIDDEN_WORDS) {
        expect(new RegExp(`\\b${word}\\b`).test(t), `"${word}" appears`).toBe(false);
      }
    });
  }

  it("never states a difference for figures that differ in kind", () => {
    expect(text(notComparable)).not.toMatch(/spread|\bhigher\b|\blower\b|\bdifference of\b/i);
  });

  it("gives every state a written label, so nothing depends on colour", () => {
    const states: [SourcesComparison, string][] = [
      [onlyPtt, "Nothing to compare yet."],
      [twoAgree, "Spread:"],
      [notComparable, "Not compared"],
      [mixed, "Stale"],
    ];
    for (const [c, label] of states) expect(text(c)).toContain(label);
  });

  it("renders nothing when there is nothing at all", () => {
    expect(render(<ComparisonSection comparisons={[]} community={COMMUNITY} />)).toBe("");
  });
});

describe("wording helpers", () => {
  it("formats values and says so when one is missing, never as zero", () => {
    expect(formatValue(null)).toBe("Not available");
    expect(formatValue(0)).toBe("0");
    expect(formatValue(1234.5)).toBe("1,234.5");
    expect(formatValue(36)).toBe("36");
  });

  it("rounds a percentage to one decimal only when it needs it", () => {
    expect(percentText(10)).toBe("10%");
    expect(percentText(16.6666)).toBe("16.7%");
    expect(percentText(0)).toBe("0%");
    expect(percentText(99.96)).toBe("100%");
  });

  it("explains a missing percentage instead of leaving a gap", () => {
    const v = { ...twoAgree.groups[0]!.variance!, percent_of_lowest: null };
    expect(describeVariance(v).percent).toContain("No percentage is shown");
  });

  it("describes age and collection method in words", () => {
    expect(entryAge(entry({ age_days: 0 }))).toBe("Collected today");
    expect(entryAge(entry({ age_days: 1 }))).toBe("Collected 1 day ago");
    expect(entryAge(entry({ age_days: 12 }))).toBe("Collected 12 days ago");
    expect(entryAge(entry({ age_days: null }))).toBe("Not collected yet");
    expect(methodText("manual")).toBe("Entered by hand");
    expect(methodText("imported")).toBe("Imported from a file");
    expect(methodText("automated")).toBe("Collected by script");
  });

  it("tells one source from several that do not match", () => {
    expect(nothingToCompare(onlyPtt, COMMUNITY).lead).toContain("there is nothing to compare yet");
    const several = nothingToCompare(notComparable, COMMUNITY);
    expect(several.lead).toContain("cannot be compared");
    expect(several.detail).toContain("No difference is calculated");
  });
});
