import { describe, expect, it } from "vitest";
import {
  type Draft,
  NONE,
  SQFT_PER_ACRE,
  describeChange,
  describeObservation,
  detailsBody,
  draftFrom,
  emptyDraft,
  formatLot,
  formatPrice,
  formatWhen,
  isWebAddress,
  listingNumberOf,
  lotShapeNote,
  lotToSqft,
  methodLabel,
  newPropertyBody,
  noteBody,
  observationBody,
  summaryParts,
  whoEntered,
} from "./property";
import { NEW_PROPERTY_PATH, propertyPath, propertyRouteFor } from "./router";
import type { Observation, Profile, Property, PropertyChange } from "./types";

const NOW = new Date(2026, 11, 6, 9, 0, 0);

const profiles: Profile[] = [
  { id: "p1", name: "Alex" },
  { id: "p2", name: "Sam" },
];

function draft(over: Partial<Draft> = {}): Draft {
  return { ...emptyDraft("gibsons"), address: "12 Test Road", ...over };
}

function property(over: Partial<Property> = {}): Property {
  return {
    id: 1,
    address: "12 Test Road",
    community: "gibsons",
    community_name: "Gibsons, BC",
    postal_code: null,
    pid: null,
    bedrooms: null,
    bathrooms: null,
    floor_area_sqft: null,
    year_built: null,
    lot_size_sqft: null,
    lot_frontage_ft: null,
    lot_depth_ft: null,
    collection_method: "manual",
    created_at: "2026-12-06T17:00:00Z",
    created_by: "p1",
    updated_at: "2026-12-06T17:00:00Z",
    updated_by: "p1",
    archived_at: null,
    archived_by: null,
    ...over,
  };
}

function seen(over: Partial<Observation> = {}): Observation {
  return {
    id: 1,
    listing_id: 1,
    observed_on: "2026-12-05",
    status: "active",
    status_label: "Active",
    asking_price: 949000,
    source_name: "Zealty",
    source_url: null,
    note: null,
    collection_method: "manual",
    created_at: "2026-12-06T17:00:00Z",
    created_by: "p1",
    ...over,
  };
}

function problemsOf(result: { problems: { field: string; message: string }[] } | object): Record<string, string> {
  if (!("problems" in result)) throw new Error("expected problems");
  return Object.fromEntries(result.problems.map((p) => [p.field, p.message]));
}

describe("reading the property's own details", () => {
  it("needs only an address and a community", () => {
    const r = detailsBody(draft(), NOW);
    expect(r).toEqual({
      body: {
        address: "12 Test Road",
        community: "gibsons",
        postal_code: null,
        pid: null,
        lot_size_sqft: null,
        lot_frontage_ft: null,
        lot_depth_ft: null,
        bedrooms: null,
        bathrooms: null,
        floor_area_sqft: null,
        year_built: null,
      },
    });
  });

  it("asks for the address and community when they are missing", () => {
    const p = problemsOf(detailsBody(draft({ address: "   ", community: "" }), NOW));
    expect(p["address"]).toBe("Enter the address.");
    expect(p["community"]).toBe("Choose a community.");
  });

  it("keeps the lot and the house apart, each with its own sizes", () => {
    const r = detailsBody(
      draft({
        address: "  1646   Grandview  Road ",
        postalCode: "v0n-1v5",
        pid: "008 724 806",
        lotValue: "1",
        lotUnit: "acres",
        lotFrontage: "306",
        lotDepth: "117",
        bedrooms: "3",
        bathrooms: "2.5",
        floorArea: "1,903",
        yearBuilt: "1995",
      }),
      NOW,
    );
    expect(r).toEqual({
      body: {
        address: "1646 Grandview Road",
        community: "gibsons",
        postal_code: "V0N 1V5",
        pid: "008-724-806",
        lot_size_sqft: SQFT_PER_ACRE,
        lot_frontage_ft: 306,
        lot_depth_ft: 117,
        bedrooms: 3,
        bathrooms: 2.5,
        floor_area_sqft: 1903,
        year_built: 1995,
      },
    });
  });

  it("explains each detail that is wrong in a few words, all at once", () => {
    const p = problemsOf(
      detailsBody(
        draft({
          postalCode: "12345",
          pid: "123",
          lotValue: "-4",
          lotFrontage: "wide",
          lotDepth: "0",
          bedrooms: "three",
          bathrooms: "2.3",
          floorArea: "0",
          yearBuilt: "1700",
        }),
        NOW,
      ),
    );
    expect(Object.keys(p).sort()).toEqual([
      "bathrooms",
      "bedrooms",
      "floorArea",
      "lot",
      "lotDepth",
      "lotFrontage",
      "pid",
      "postalCode",
      "yearBuilt",
    ]);
    expect(p["postalCode"]).toBe("Postal looks like V0N 1V5.");
    expect(p["pid"]).toBe("PID is nine digits.");
    expect(p["bathrooms"]).toBe("Baths: 0 to 30, in steps of .5.");
    expect(p["bedrooms"]).toBe("Beds: whole number.");
    expect(p["lotFrontage"]).toBe("Frontage: whole number.");
    expect(p["yearBuilt"]).toBe("Built: 1800 to 2027.");
    for (const message of Object.values(p)) expect(message.length).toBeLessThan(40);
  });

  it("does not make the lot's sides agree with its area", () => {
    // 306 x 117 is not 43,560 sq ft, and that is allowed: lots are often irregular.
    const r = detailsBody(draft({ lotValue: "43560", lotUnit: "sqft", lotFrontage: "306", lotDepth: "117" }), NOW);
    expect(r).toMatchObject({ body: { lot_size_sqft: 43560, lot_frontage_ft: 306, lot_depth_ft: 117 } });
  });

  it("keeps an unknown detail unknown rather than zero", () => {
    const r = detailsBody(draft({ bedrooms: "0" }), NOW);
    expect(r).toMatchObject({ body: { bedrooms: 0, bathrooms: null, floor_area_sqft: null, lot_depth_ft: null } });
  });

  it("refuses a pid with letters", () => {
    expect(problemsOf(detailsBody(draft({ pid: "00A-724-806" }), NOW))["pid"]).toBe("PID is nine digits.");
  });
});

describe("numbers", () => {
  it("converts the lot to square feet", () => {
    expect(lotToSqft(1, "acres")).toBe(43560);
    expect(lotToSqft(0.25, "acres")).toBe(10890);
    expect(lotToSqft(5000, "sqft")).toBe(5000);
    expect(lotToSqft(1000, "sqm")).toBe(10764);
  });

  it("shows each with one unit, and a missing one as a dash, never zero", () => {
    expect(formatLot(43560)).toBe("1.00 ac \u00b7 43,560 ft\u00b2");
    expect(formatLot(11238)).toBe("0.26 ac \u00b7 11,238 ft\u00b2");
    expect(formatLot(null)).toBe(NONE);
    expect(formatPrice(949000)).toBe("$949,000");
    expect(formatPrice(null)).toBe(NONE);
    expect(NONE).toBe("\u2014");
  });

  it("is edited in square feet so a record saved unchanged is exactly unchanged", () => {
    const p = property({ lot_size_sqft: 43560, lot_frontage_ft: 306, lot_depth_ft: 117, bathrooms: 2, bedrooms: 3 });
    const d = draftFrom(p);
    expect(d.lotValue).toBe("43560");
    expect(d.lotUnit).toBe("sqft");
    expect(detailsBody(d, NOW)).toMatchObject({
      body: { lot_size_sqft: 43560, lot_frontage_ft: 306, lot_depth_ft: 117, bathrooms: 2, bedrooms: 3 },
    });
  });

  it("flags a lot whose sides do not account for its area, as a short sum, and only then", () => {
    expect(lotShapeNote(property({ lot_size_sqft: 43560, lot_frontage_ft: 306, lot_depth_ft: 117 }))).toBe(
      "306 \u00d7 117 = 35,802 ft\u00b2",
    );
    expect(lotShapeNote(property({ lot_size_sqft: 35802, lot_frontage_ft: 306, lot_depth_ft: 117 }))).toBeNull();
    expect(lotShapeNote(property({ lot_size_sqft: 36000, lot_frontage_ft: 306, lot_depth_ft: 117 }))).toBeNull();
    expect(lotShapeNote(property({ lot_size_sqft: 43560, lot_frontage_ft: 306 }))).toBeNull();
    expect(lotShapeNote(property())).toBeNull();
  });

  it("summarises a property as icons and values, each with one word, leaving out what is missing", () => {
    expect(summaryParts(property())).toEqual([]);
    expect(summaryParts(property({ bedrooms: 3, bathrooms: 2, floor_area_sqft: 1903, lot_size_sqft: 43560 }))).toEqual([
      { icon: "bed", label: "Beds", value: "3" },
      { icon: "bath", label: "Baths", value: "2" },
      { icon: "floor", label: "Floor", value: "1,903 ft\u00b2" },
      { icon: "lot", label: "Lot", value: "1.00 ac" },
    ]);
    expect(summaryParts(property({ bedrooms: 0 }))).toEqual([{ icon: "bed", label: "Beds", value: "0" }]);
    for (const part of summaryParts(property({ bedrooms: 1, bathrooms: 1, floor_area_sqft: 1, lot_size_sqft: 1 }))) {
      expect(part.label).toMatch(/^\w+$/);
    }
  });

  it("writes the time without a zone name or a weekday", () => {
    expect(formatWhen("2026-12-06T18:26:00Z")).toMatch(/^Dec 6, 2026, 11:26/);
    expect(formatWhen("2026-12-06T18:26:00Z")).not.toMatch(/Pacific|Sun/);
    expect(formatWhen("not a time")).toBe("not a time");
  });
});

describe("web addresses", () => {
  it("accepts plain http and https addresses", () => {
    expect(isWebAddress("https://www.zealty.ca/property/bc/gibsons/1646-grandview-road-mls_r3164590")).toBe(true);
    expect(isWebAddress("http://example.com")).toBe(true);
  });

  it("refuses anything that could run code, open a file, or disguise where it goes", () => {
    for (const bad of [
      "",
      "javascript:alert(1)",
      "data:text/html,hi",
      "file:///C:/x",
      "ftp://example.com",
      "example.com",
      "https://zealty.ca@evil.example/",
      "https://user:pw@example.com/",
    ]) {
      expect(isWebAddress(bad), bad).toBe(false);
    }
  });
});

describe("notes and links", () => {
  const base = { kind: "source_note" as const, note: "", sourceName: "", observedOn: "", linkLabel: "", linkUrl: "" };

  it("reads a source note with where it came from and when", () => {
    const r = noteBody({ ...base, note: "  Typed from the page. ", sourceName: " Zealty ", observedOn: "2026-12-06" }, NOW);
    expect(r).toEqual({
      body: { kind: "source_note", body: "Typed from the page.", url: null, source_name: "Zealty", observed_on: "2026-12-06" },
    });
  });

  it("needs words for a note and a label and an address for a link", () => {
    expect(problemsOf(noteBody({ ...base }, NOW))["note"]).toBe("Write the note.");
    const r = problemsOf(noteBody({ ...base, kind: "reference" }, NOW));
    expect(r["linkLabel"]).toBe("Name the link.");
    expect(r["linkUrl"]).toBe("Enter the link address.");
    expect(
      problemsOf(noteBody({ ...base, kind: "reference", linkLabel: "Listing", linkUrl: "javascript:1" }, NOW))["linkUrl"],
    ).toMatch(/http/);
  });

  it("checks the day", () => {
    expect(problemsOf(noteBody({ ...base, note: "x", observedOn: "2026-02-30" }, NOW))["observedOn"]).toMatch(/real date/);
    expect(problemsOf(noteBody({ ...base, note: "x", observedOn: "12/06/2026" }, NOW))["observedOn"]).toMatch(/real date/);
    expect(problemsOf(noteBody({ ...base, note: "x", observedOn: "2999-01-01" }, NOW))["observedOn"]).toMatch(/future/);
    expect(noteBody({ ...base, note: "x", observedOn: "2026-12-06" }, NOW)).toHaveProperty("body");
  });

  it("names a note or link kind in one word", () => {
    expect(methodLabel("manual")).toBe("Manual");
    expect(methodLabel("imported")).toBe("File");
  });
});

describe("what was seen on a listing", () => {
  const ok = {
    status: "active",
    askingPrice: "$949,000",
    observedOn: "2026-12-06",
    sourceName: " Zealty ",
    sourceUrl: "https://www.zealty.ca/property/x",
    note: "",
  };

  it("reads the status, the whole-dollar price, the day and where it was seen", () => {
    expect(observationBody(ok, NOW)).toEqual({
      body: {
        observed_on: "2026-12-06",
        status: "active",
        asking_price: 949000,
        source_name: "Zealty",
        source_url: "https://www.zealty.ca/property/x",
        note: null,
      },
    });
  });

  it("lets the price and link be left out, and never turns a missing price into zero", () => {
    const r = observationBody({ ...ok, status: "withdrawn", askingPrice: "", sourceUrl: "" }, NOW);
    expect(r).toMatchObject({ body: { status: "withdrawn", asking_price: null, source_url: null } });
  });

  it("asks for what is missing and explains what is wrong in a few words", () => {
    const p = problemsOf(observationBody({ ...ok, status: "", observedOn: "", sourceName: "" }, NOW));
    expect(p).toEqual({
      listingStatus: "Choose a status.",
      observedOn: "Enter the day.",
      sourceName: "Enter the source.",
    });
    expect(problemsOf(observationBody({ ...ok, status: "for sale" }, NOW))["listingStatus"]).toBe("Choose a listed status.");
    for (const price of ["cheap", "0", "949000.50"]) {
      expect(problemsOf(observationBody({ ...ok, askingPrice: price }, NOW))["askingPrice"], price).toBe(
        "Price: whole dollars above zero.",
      );
    }
    expect(problemsOf(observationBody({ ...ok, observedOn: "2999-01-01" }, NOW))["observedOn"]).toBe(
      "The day cannot be in the future.",
    );
    expect(problemsOf(observationBody({ ...ok, sourceUrl: "javascript:alert(1)" }, NOW))["sourceUrl"]).toMatch(/http/);
  });

  it("reads a listing number the way the server stores it", () => {
    expect(listingNumberOf(" r3164590 ")).toEqual({ number: "R3164590" });
    expect(listingNumberOf("")).toEqual({ number: null });
    expect(listingNumberOf("R 1!")).toHaveProperty("problem.field", "listingNumber");
    expect(listingNumberOf("R".repeat(21))).toHaveProperty("problem");
  });

  it("words each sighting against the one before it, with a tone for the arrow and colour", () => {
    const first = seen({ id: 1, observed_on: "2026-12-01", asking_price: 949000 });
    const lower = seen({ id: 2, observed_on: "2026-12-05", asking_price: 925000 });
    const same = seen({ id: 3, observed_on: "2026-12-06", asking_price: 925000 });
    const pending = seen({ id: 4, status: "pending", status_label: "Pending", asking_price: 925000 });
    const both = seen({ id: 5, status: "withdrawn", status_label: "Withdrawn", asking_price: null });

    expect(describeObservation(first, null)).toEqual({ text: "Active \u00b7 $949,000", tone: "first" });
    expect(describeObservation(lower, first)).toEqual({ text: "$949,000 \u2192 $925,000 (\u22122.5%)", tone: "down" });
    expect(describeObservation(same, lower)).toEqual({ text: "No change", tone: "same" });
    expect(describeObservation(pending, same)).toEqual({ text: "Active \u2192 Pending", tone: "status" });
    expect(describeObservation(both, pending)).toEqual({
      text: "Pending \u2192 Withdrawn \u00b7 $925,000 \u2192 \u2014",
      tone: "status",
    });
    expect(describeObservation(seen({ asking_price: 975000 }), lower)).toEqual({
      text: "$925,000 \u2192 $975,000 (+5.4%)",
      tone: "up",
    });
    expect(describeObservation(seen({ asking_price: null }), null).text).toBe("Active");
  });
});

describe("adding a property with where it came from and what was seen for sale", () => {
  const listed = {
    sourceName: "Zealty",
    observedOn: "2026-12-06",
    sourceUrl: "https://example.com/l",
    listingNumber: "r1",
    listingStatus: "active",
    askingPrice: "949000",
  };

  it("sends no notes and no listings when none were written", () => {
    expect(newPropertyBody(draft(), NOW)).toMatchObject({ body: { notes: [], listings: [] } });
  });

  it("sends a note, and a listing that is separate from the property's details", () => {
    const r = newPropertyBody(draft({ note: "From a saved page.", ...listed }), NOW);
    expect(r).toMatchObject({
      body: {
        address: "12 Test Road",
        notes: [{ kind: "source_note", body: "From a saved page.", source_name: "Zealty", observed_on: "2026-12-06" }],
        listings: [
          {
            listing_number: "R1",
            observation: { status: "active", asking_price: 949000, source_name: "Zealty", observed_on: "2026-12-06" },
          },
        ],
      },
    });
    // Nothing about the listing leaks into the property's own details.
    const body = "body" in r ? (r.body as unknown as Record<string, unknown>) : {};
    for (const key of ["asking_price", "status", "listing_number", "price"]) expect(body).not.toHaveProperty(key);
  });

  it("can send a listing without a note, or a note without a listing", () => {
    expect(newPropertyBody(draft(listed), NOW)).toMatchObject({ body: { notes: [], listings: [{ listing_number: "R1" }] } });
    expect(newPropertyBody(draft({ note: "x", sourceName: "Zealty" }), NOW)).toMatchObject({
      body: { notes: [{ source_name: "Zealty" }], listings: [] },
    });
  });

  it("does not take a source, day or link without a note or a listing to attach them to", () => {
    expect(problemsOf(newPropertyBody(draft({ sourceName: "Zealty" }), NOW))["note"]).toBe(
      "Add a note or a listing, or clear source, day and link.",
    );
  });

  it("needs a status, a day and a source for a listing, and says which is missing", () => {
    const p = problemsOf(newPropertyBody(draft({ listingNumber: "R1" }), NOW));
    expect(Object.keys(p).sort()).toEqual(["listingStatus", "observedOn", "sourceName"]);
  });

  it("reports detail and listing problems together without repeating one", () => {
    const p = problemsOf(
      newPropertyBody(
        draft({ address: "", note: "x", ...listed, listingNumber: "R 1!", observedOn: "2999-01-01", sourceUrl: "nope" }),
        NOW,
      ),
    );
    expect(Object.keys(p).sort()).toEqual(["address", "listingNumber", "observedOn", "sourceUrl"]);
  });
});

describe("who and what changed", () => {
  it("names who entered it in one word, as attribution and not identity", () => {
    expect(whoEntered("p1", "manual", profiles)).toBe("Alex");
    expect(whoEntered("p9", "manual", profiles)).toBe("Unknown");
    expect(whoEntered(null, "imported", profiles)).toBe("File");
    expect(whoEntered(null, "manual", profiles)).toBe("App");
  });

  it("words each kind of history entry with the same one-word labels as everywhere else", () => {
    const change = (over: Partial<PropertyChange>): PropertyChange => ({
      id: 1,
      property_id: 1,
      at: "t",
      profile_id: "p1",
      action: "edited",
      field: "bedrooms",
      field_label: "Beds",
      old_text: "3",
      new_text: "4",
      reason: "",
      ...over,
    });
    expect(describeChange(change({ action: "created", field: "record" }))).toEqual({ what: "Created", detail: null });
    expect(describeChange(change({}))).toEqual({ what: "Beds", detail: "3 \u2192 4" });
    expect(describeChange(change({ old_text: null }))).toEqual({ what: "Beds", detail: "\u2014 \u2192 4" });
    expect(describeChange(change({ new_text: null }))).toEqual({ what: "Beds", detail: "3 \u2192 \u2014" });
    expect(describeChange(change({ action: "archived", reason: "Sold." }))).toEqual({ what: "Archived", detail: "Sold." });
    expect(describeChange(change({ action: "archived", reason: "" }))).toEqual({ what: "Archived", detail: null });
    expect(describeChange(change({ action: "restored" }))).toEqual({ what: "Restored", detail: null });
  });
});

describe("property routes", () => {
  it("recognises the three property pages", () => {
    expect(propertyRouteFor(NEW_PROPERTY_PATH)).toEqual({ kind: "new" });
    expect(propertyRouteFor("/properties/7")).toEqual({ kind: "view", id: 7 });
    expect(propertyRouteFor("/properties/7/")).toEqual({ kind: "view", id: 7 });
    expect(propertyRouteFor("/properties/7/edit")).toEqual({ kind: "edit", id: 7 });
  });

  it("builds the same addresses it reads", () => {
    expect(propertyRouteFor(propertyPath(12))).toEqual({ kind: "view", id: 12 });
    expect(propertyRouteFor(propertyPath(12, true))).toEqual({ kind: "edit", id: 12 });
  });

  it("does not treat other addresses as property pages", () => {
    for (const path of [
      "/properties",
      "/properties/0",
      "/properties/abc",
      "/properties/7/delete",
      "/properties/-1",
      "/properties/7/edit/x",
      "/properties/1234567890",
    ]) {
      expect(propertyRouteFor(path), path).toBeNull();
    }
  });
});
