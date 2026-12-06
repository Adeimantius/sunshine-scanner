import { describe, expect, it } from "vitest";
import {
  MAX_REASON,
  consequences,
  describeChange,
  draftFrom,
  pendingChanges,
  reasonProblem,
  updateBody,
  whoLabel,
} from "./sourceRules";
import type { Source, SourceChange } from "./types";

const source: Source = {
  id: "bc-ptt",
  name: "BC Property Transfer Tax",
  provider: "BC",
  source_url: "u",
  licence_name: "OGL",
  licence_url: "l",
  attribution: "a",
  access_method: "m",
  cost: "Free",
  trust_class: "highly_trusted",
  trust_basis: "BC government source",
  trust_level: "Highly trusted (BC government source)",
  refresh_cadence: "Monthly",
  caveats: "c",
  status: "approved",
  allow_automated_retrieval: true,
  allow_retention: true,
  allow_display: true,
  allow_export: true,
  updated_at: "t",
};

describe("pending changes", () => {
  it("is empty until something is changed", () => {
    expect(pendingChanges(source, draftFrom(source))).toEqual([]);
  });

  it("lists exactly what changed, with before and after in words", () => {
    const d = { ...draftFrom(source), allow_display: false, trust_class: "questionable" as const };
    expect(pendingChanges(source, d)).toEqual([
      { field: "trust_class", label: "Trust", from: "Highly trusted", to: "Questionable", loosens: false },
      { field: "allow_display", label: "Show it in the app", from: "Allowed", to: "Not allowed", loosens: false },
    ]);
  });

  it("marks only approving and switching a use on as loosening", () => {
    const paused = { ...source, status: "excluded", allow_export: false };
    const d = { ...draftFrom(paused), status: "approved" as const, allow_export: true };
    const p = pendingChanges(paused, d);
    expect(p.map((x) => [x.field, x.loosens])).toEqual([
      ["status", true],
      ["allow_export", true],
    ]);
    const restrict = pendingChanges(source, { ...draftFrom(source), status: "excluded", allow_retention: false });
    expect(restrict.every((x) => !x.loosens)).toBe(true);
  });

  it("treats a status it does not recognise as unverified rather than approved", () => {
    expect(draftFrom({ ...source, status: "mystery" }).status).toBe("unverified");
    expect(draftFrom({ ...source, trust_class: "mystery" }).trust_class).toBe("questionable");
  });
});

describe("consequences", () => {
  it("says nothing when the source is fully allowed", () => {
    expect(consequences(draftFrom(source))).toEqual([]);
  });

  it("explains each rule that is switched off", () => {
    const text = consequences({
      ...draftFrom(source),
      allow_automated_retrieval: false,
      allow_display: false,
      allow_export: false,
    }).join(" ");
    expect(text).toContain("will not contact this source");
    expect(text).toContain("Market page will not show");
    expect(text).toContain("leave this source\u2019s data out");
  });

  it("is honest that stored data stays on the computer", () => {
    expect(consequences({ ...draftFrom(source), allow_retention: false }).join(" ")).toContain(
      "until you remove them by hand",
    );
    const notApproved = consequences({ ...draftFrom(source), status: "excluded" });
    expect(notApproved).toHaveLength(1);
    expect(notApproved[0]).toContain("stay on this computer and are not shown");
  });
});

describe("reason", () => {
  it("must be given and kept short", () => {
    expect(reasonProblem("")).toBe("empty");
    expect(reasonProblem("   ")).toBe("empty");
    expect(reasonProblem("Terms forbid display.")).toBeNull();
    expect(reasonProblem("x".repeat(MAX_REASON))).toBeNull();
    expect(reasonProblem("x".repeat(MAX_REASON + 1))).toBe("too_long");
  });
});

describe("request body", () => {
  it("sends only what changed, with the trimmed reason and the licence confirmation", () => {
    const d = { ...draftFrom(source), allow_display: false };
    expect(updateBody(source, d, "  Terms.  ", false)).toEqual({
      reason: "Terms.",
      reviewed_terms: false,
      allow_display: false,
    });
  });

  it("sends nothing but the reason when nothing changed", () => {
    expect(updateBody(source, draftFrom(source), "x", true)).toEqual({ reason: "x", reviewed_terms: true });
  });
});

describe("history wording", () => {
  const change = (over: Partial<SourceChange>): SourceChange => ({
    id: 1,
    source_id: "bc-ptt",
    at: "2026-12-05T17:00:00+00:00",
    profile_id: "p1",
    field: "allow_display",
    field_label: "Display",
    old_text: "Allowed",
    new_text: "Not allowed",
    reason: "x",
    ...over,
  });

  it("shows before and after, or just the value for a first entry", () => {
    expect(describeChange(change({}))).toBe("Display: Allowed \u2192 Not allowed");
    expect(describeChange(change({ field_label: "Registered", old_text: null, new_text: "Approved" }))).toBe(
      "Registered: Approved",
    );
  });

  it("names who made a change by the profile's current name, or the app", () => {
    const profiles = [{ id: "p1", name: "Alex" }];
    expect(whoLabel("p1", profiles)).toBe("Alex");
    expect(whoLabel(null, profiles)).toBe("the app");
    expect(whoLabel("p9", profiles)).toBe("A profile that no longer exists");
  });
});
