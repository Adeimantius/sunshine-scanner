import { describe, expect, it } from "vitest";
import { errorMessage } from "./api";
import { formatVancouver, parsePort, runStatusLabel, splitLines, triggerLabel } from "./format";

describe("formatVancouver", () => {
  it("shows the scan slot as 8:00 a.m. in winter, since BC no longer changes its clocks", () => {
    // Permanent UTC-7 since 2026-11-01: 15:00 UTC is 8:00 a.m. in December as in July.
    const text = formatVancouver("2026-12-06T15:00:00Z");
    expect(text).toContain("8:00");
    expect(text).toContain("Dec");
    expect(text).toMatch(/Pacific time$/);
  });

  it("shows the same slot at the same local time in summer", () => {
    const text = formatVancouver("2027-07-04T15:00:00Z");
    expect(text).toContain("8:00");
    expect(text).toMatch(/Pacific time$/);
  });

  it("does not print a zone abbreviation that browsers disagree about", () => {
    const text = formatVancouver("2026-12-06T15:00:00Z");
    expect(text).not.toMatch(/\b(PST|PDT)\b/);
  });

  it("handles missing and invalid values", () => {
    expect(formatVancouver(null)).toBe("Never");
    expect(formatVancouver(undefined)).toBe("Never");
    expect(formatVancouver("not a date")).toBe("not a date");
  });
});

describe("run labels", () => {
  it("never relies on colour alone", () => {
    expect(runStatusLabel("completed", false)).toBe("Finished");
    expect(runStatusLabel("completed", true)).toBe("Finished, ran late");
    expect(runStatusLabel("failed", false)).toBe("Failed");
    expect(runStatusLabel("interrupted", false)).toBe("Stopped early");
    expect(runStatusLabel("running", false)).toBe("Running");
  });

  it("explains how a run started", () => {
    expect(triggerLabel("scheduled")).toBe("On schedule");
    expect(triggerLabel("catch-up")).toContain("missed");
    expect(triggerLabel("manual")).toBe("Started by hand");
  });
});

describe("form helpers", () => {
  it("splits lines and drops blanks", () => {
    expect(splitLines(" a.lan \r\n\r\n b.lan\n")).toEqual(["a.lan", "b.lan"]);
    expect(splitLines("")).toEqual([]);
  });

  it("parses whole-number ports only", () => {
    expect(parsePort(" 8787 ")).toBe(8787);
    expect(parsePort("80a")).toBeNaN();
    expect(parsePort("-1")).toBeNaN();
    expect(parsePort("8.5")).toBeNaN();
    expect(parsePort("")).toBeNaN();
  });
});

describe("errorMessage", () => {
  it("prefers the server's own message", () => {
    expect(errorMessage({ error: "Enter a port from 1 to 65535." }, 400)).toBe(
      "Enter a port from 1 to 65535.",
    );
  });

  it("falls back to a readable message", () => {
    expect(errorMessage(null, 500)).toContain("error 500");
    expect(errorMessage({ error: "" }, 502)).toContain("error 502");
  });
});

import { formatBytes, formatCount, freshnessStyle, yesNo } from "./format";

describe("counts and labels", () => {
  it("says so when a count cannot be given, and never shows zero for it", () => {
    expect(formatCount(null)).toBe("Not available");
    expect(formatCount(undefined)).toBe("Not available");
    expect(formatCount(0)).toBe("0");
    expect(formatCount(1234)).toBe("1,234");
  });

  it("styles stale data as a problem and aging data as a wait, never as fine", () => {
    expect(freshnessStyle("fresh")).toBe("is-good");
    expect(freshnessStyle("current")).toBe("is-good");
    expect(freshnessStyle("aging")).toBe("is-wait");
    expect(freshnessStyle("stale")).toBe("is-bad");
  });

  it("writes usage rules and sizes in words", () => {
    expect(yesNo(true)).toBe("Allowed");
    expect(yesNo(false)).toBe("Not allowed");
    expect(formatBytes(512)).toBe("512 bytes");
    expect(formatBytes(700_000)).toBe("684 KB");
  });
});
