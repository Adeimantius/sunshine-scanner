import { render } from "preact-render-to-string";
import { describe, expect, it } from "vitest";
import { PropertyView } from "./pages/PropertyPages";
import type {
  HistoryEvent,
  Listing,
  Observation,
  Profile,
  Property,
  PropertyChange,
  PropertyDetail,
  PropertyNote,
} from "./types";

const profiles: Profile[] = [
  { id: "p1", name: "Alex" },
  { id: "p2", name: "Sam" },
];

const property: Property = {
  id: 1,
  address: "1646 Grandview Road",
  community: "gibsons",
  community_name: "Gibsons, BC",
  postal_code: "V0N 1V5",
  pid: "008-724-806",
  bedrooms: 3,
  bathrooms: 2,
  floor_area_sqft: 1903,
  year_built: 1995,
  lot_size_sqft: 43560,
  lot_frontage_ft: 306,
  lot_depth_ft: 117,
  collection_method: "manual",
  created_at: "2026-12-06T17:00:00Z",
  created_by: "p1",
  updated_at: "2026-12-06T17:00:00Z",
  updated_by: "p1",
  archived_at: null,
  archived_by: null,
};

const note = (over: Partial<PropertyNote>): PropertyNote => ({
  id: 1,
  property_id: 1,
  kind: "source_note",
  body: "Typed from a page I saved.",
  url: null,
  source_name: "Zealty",
  observed_on: "2026-12-06",
  collection_method: "manual",
  created_at: "2026-12-06T17:00:00Z",
  created_by: "p2",
  ...over,
});

const created: PropertyChange = {
  id: 1,
  property_id: 1,
  at: "2026-12-06T17:00:00Z",
  profile_id: "p1",
  action: "created",
  field: "record",
  field_label: "Record",
  old_text: null,
  new_text: "1646 Grandview Road",
  reason: "",
};

const noEvent: HistoryEvent = {
  kind: "unchanged",
  from_status: null,
  from_status_label: null,
  to_status: null,
  to_status_label: null,
  from_price: null,
  to_price: null,
  change_dollars: null,
  change_percent: null,
  earlier: null,
};

const observation = (over: Partial<Observation> = {}): Observation => ({
  id: 1,
  listing_id: 1,
  observed_on: "2026-12-05",
  status: "active",
  status_label: "Active",
  asking_price: 949000,
  source_name: "Zealty",
  source_url: "https://www.zealty.ca/property/x",
  note: null,
  collection_method: "manual",
  created_at: "2026-12-06T17:00:00Z",
  created_by: "p2",
  events: [{ ...noEvent, kind: "first_seen" }],
  compared_with: null,
  ...over,
});

const listing = (over: Partial<Listing> = {}): Listing => {
  const now = observation();
  return {
    id: 1,
    property_id: 1,
    listing_number: "R3164590",
    collection_method: "manual",
    created_at: "2026-12-06T17:00:00Z",
    created_by: "p2",
    mapped_at: "2026-12-06T17:00:00Z",
    mapped_by: "p2",
    observations: [now],
    current: now,
    moves: [],
    ...over,
  };
};

function view(over: Partial<PropertyDetail> = {}): string {
  const detail: PropertyDetail = { property, notes: [], changes: [created], listings: [], ...over };
  return render(<PropertyView initial={detail} profiles={profiles} navigate={() => {}} />);
}

function text(html: string): string {
  return html
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#39;|&rsquo;/g, "\u2019")
    .replace(/\s+/g, " ")
    .replace(/ ([,.])/g, "$1")
    .trim();
}

/** The page between two headings (or from a heading to the next section's start). */
function between(html: string, from: string, to: string): string {
  const start = html.indexOf(from);
  const end = html.indexOf(to, start + from.length);
  expect(start, from).toBeGreaterThan(-1);
  expect(end, to).toBeGreaterThan(start);
  return html.slice(start, end);
}

describe("the page says little", () => {
  it("has no disclaimers, hints or qualifying sentences", () => {
    const html = view({ listings: [listing()], notes: [note({})] });
    const t = text(html);
    for (const phrase of [
      /not confirmed/i,
      /not checked/i,
      /has not/i,
      /lead to confirm/i,
      /not verified/i,
      /chosen by a person/i,
      /as entered by hand/i,
      /not parcel data/i,
      /not necessarily/i,
      /official/i,
      /mistake/i,
      /\bmay\b|\bmight\b|\bprobably\b/i,
    ]) {
      expect(t, String(phrase)).not.toMatch(phrase);
    }
    expect(html).not.toContain('class="hint"');
    expect(html).not.toContain('class="lede"><');
  });

  it("is short: no paragraph on the page runs to a sentence of instructions", () => {
    const html = view({ listings: [listing()], notes: [note({})] });
    const own = [...html.matchAll(/<p class="(?:none|byline|note-meta|who|why|what[^"]*)"[^>]*>([^<]*)</g)].map((m) => m[1] ?? "");
    for (const line of own) expect(line.length, line).toBeLessThan(90);
  });
});

describe("a property's page", () => {
  it("shows each number under one word", () => {
    const t = text(view());
    for (const label of ["Postal", "PID", "Lot", "Frontage", "Depth", "Beds", "Baths", "Floor", "Built"]) {
      expect(t, label).toContain(label);
    }
    expect(t).toContain("008-724-806");
    expect(t).toContain("1,903 ft\u00b2");
    expect(t).toContain("1.00 ac \u00b7 43,560 ft\u00b2");
    expect(t).toContain("306 ft");
    expect(t).not.toMatch(/bedrooms|bathrooms|square feet|sq ft|floor area|year built/i);
  });

  it("shows a missing number as a dash, never as zero or a sentence", () => {
    const t = text(
      view({ property: { ...property, postal_code: null, pid: null, bedrooms: null, lot_size_sqft: null, year_built: null } }),
    );
    expect(t.match(/\u2014/g)?.length).toBeGreaterThanOrEqual(5);
    expect(t).not.toMatch(/not entered|none entered|unknown/i);
  });

  it("names who added it in one word, with when", () => {
    const t = text(view({ notes: [note({})] }));
    expect(t).toContain("Added Alex \u00b7 Dec 6, 2026");
    expect(t).toContain("Sam");
    expect(t).not.toContain("Pacific time");
  });

  it("says File when a record was loaded from a file and no profile was involved", () => {
    const t = text(
      view({
        property: { ...property, created_by: null, updated_by: null, collection_method: "imported" },
        changes: [{ ...created, profile_id: null }],
      }),
    );
    expect(t).toContain("Method File");
    expect(t).toContain("Added File \u00b7");
  });

  it("shows a dash where there are no notes", () => {
    const html = view();
    expect(text(between(html, 'id="sources-heading"', 'id="history-heading"'))).toContain("Notes \u2014");
  });
});

describe("links", () => {
  it("makes a plain web address clickable, safely, and shows where it goes", () => {
    const url = "https://www.zealty.ca/property/bc/gibsons/1646-grandview-road-mls_r3164590";
    const h = view({ notes: [note({ kind: "reference", body: "Zealty listing", url })] });
    expect(h).toContain(`href="${url}"`);
    expect(h).toContain('rel="noreferrer noopener"');
    expect(h).toContain('target="_blank"');
    expect(text(h)).toContain(url);
  });

  it("never makes anything else clickable, whatever was stored", () => {
    for (const bad of ["javascript:alert(1)", "data:text/html,hi", "file:///C:/x", "https://zealty.ca@evil.example/"]) {
      const h = view({ notes: [note({ kind: "reference", body: "A link", url: bad })] });
      expect(h, bad).not.toMatch(/href="(javascript|data|file):/);
      expect(h, bad).not.toContain(`href="${bad}"`);
      expect(text(h), bad).toContain("A link");
    }
  });

  it("does not run markup written in a note", () => {
    const h = view({ notes: [note({ body: "<script>alert(1)</script><img src=x onerror=alert(2)>" })] });
    expect(h).not.toContain("<script>");
    expect(h).not.toContain("<img");
    expect(h).toContain("&lt;script>");
  });
});

describe("the property and its listings are kept apart", () => {
  it("shows the lot and the house as separate things, each with its own sizes", () => {
    const html = view();
    const lot = text(between(html, ">Lot</h3>", ">House</h3>"));
    const house = text(between(html, ">House</h3>", ">Record</h3>"));
    expect(lot).toContain("1.00 ac \u00b7 43,560 ft\u00b2");
    expect(lot).toContain("306 ft");
    expect(lot).toContain("117 ft");
    expect(lot).toContain("008-724-806");
    expect(lot).not.toContain("1,903");
    expect(house).toContain("1,903 ft\u00b2");
    expect(house).toContain("1995");
    expect(house).not.toContain("43,560");
  });

  it("flags a lot whose sides do not add up to its area with a short sum, and changes neither", () => {
    const flagged = view();
    expect(text(flagged)).toContain("306 \u00d7 117 = 35,802 ft\u00b2");
    expect(flagged).toContain('class="flag"');
    expect(text(flagged)).toContain("43,560 ft\u00b2");
    const matching = view({ property: { ...property, lot_size_sqft: 35802 } });
    expect(matching).not.toContain('class="flag"');
  });

  it("keeps a listing's price and status out of the property's own details", () => {
    const html = view({ listings: [listing()] });
    const part = between(html, 'id="details-heading"', 'id="listings-heading"');
    for (const word of ["949,000", "Active", "R3164590", "Zealty"]) expect(part).not.toContain(word);
    expect(text(html)).toContain("$949,000");
  });

  it("shows a listing as a record mapped to this property, with a status pill and its sightings", () => {
    const older = observation({ id: 1, observed_on: "2026-12-01", asking_price: 975000 });
    const newer = observation({
      id: 2,
      observed_on: "2026-12-05",
      asking_price: 949000,
      compared_with: { observation_id: 1, observed_on: "2026-12-01", source_name: "Zealty" },
      events: [
        {
          ...noEvent,
          kind: "price_cut",
          from_price: 975000,
          to_price: 949000,
          change_dollars: -26000,
          change_percent: -2.7,
        },
      ],
    });
    const html = view({ listings: [listing({ observations: [newer, older], current: newer })] });
    const t = text(html);
    expect(t).toContain("R3164590");
    expect(html).toContain('class="pill pill-active"');
    expect(t).toContain("Price $949,000");
    expect(t).toContain("Seen Dec 5, 2026 \u00b7 Zealty");
    expect(t).toContain("Active \u00b7 $975,000");
    expect(t).toContain("$975,000 \u2192 $949,000 (\u22122.7%)");
    expect(t).toContain("Since Dec 1, 2026");
    expect(html).toContain("tone-down");
    expect(t).toContain("Sam \u00b7 Dec 6, 2026");
  });

  it("shows a relisting on the new listing, with the listing it follows and its price move", () => {
    const old = observation({ id: 1, listing_id: 1, observed_on: "2026-09-01", status: "expired", status_label: "Expired" });
    const again = observation({
      id: 2,
      listing_id: 2,
      observed_on: "2026-12-06",
      asking_price: 949000,
      events: [
        {
          ...noEvent,
          kind: "relisted",
          from_price: 1000000,
          to_price: 949000,
          change_dollars: -51000,
          change_percent: -5.1,
          earlier: { listing_id: 1, listing_number: "R1", status: "expired", status_label: "Expired", last_seen_on: "2026-09-01" },
        },
      ],
    });
    const t = text(
      view({
        listings: [
          listing({ id: 2, listing_number: "R2", observations: [again], current: again }),
          listing({ id: 1, listing_number: "R1", observations: [old], current: old }),
        ],
      }),
    );
    expect(t).toContain("Relisted \u00b7 $1,000,000 \u2192 $949,000 (\u22125.1%)");
    expect(t).toContain("After R1 expired Sep 1, 2026");
  });

  it("colours the status by kind, always with the word", () => {
    for (const [status, label] of [
      ["active", "Active"],
      ["pending", "Pending"],
      ["sold", "Sold"],
      ["expired", "Expired"],
      ["cancelled", "Cancelled"],
      ["withdrawn", "Withdrawn"],
    ] as const) {
      const now = observation({ status, status_label: label });
      const html = view({ listings: [listing({ observations: [now], current: now })] });
      expect(html, status).toContain(`class="pill pill-${status}">${label}<`);
      expect(label).toMatch(/^\w+$/);
    }
  });

  it("shows a dash when a property has no listing, and offers to add one", () => {
    const html = view();
    expect(text(between(html, 'id="listings-heading"', 'id="sources-heading"'))).toContain("Listings \u2014");
    expect(html).toContain("Add listing");
  });

  it("shows where a listing was moved from, so a correction is never silent", () => {
    const t = text(
      view({
        listings: [
          listing({
            moves: [
              {
                id: 1,
                at: "2026-12-07T17:00:00Z",
                profile_id: "p1",
                from_property_id: 2,
                from_address: "14 Other Road",
                to_property_id: 1,
                to_address: "1646 Grandview Road",
                reason: "Typed the wrong house.",
              },
            ],
          }),
        ],
      }),
    );
    expect(t).toContain("14 Other Road \u2192 1646 Grandview Road \u00b7 Alex");
    expect(t).toContain("Typed the wrong house.");
  });

  it("makes a listing's page address clickable only when it is a plain web address", () => {
    const safe = view({ listings: [listing()] });
    expect(safe).toContain('href="https://www.zealty.ca/property/x"');
    expect(safe).toContain('rel="noreferrer noopener"');
    for (const bad of ["javascript:alert(1)", "https://zealty.ca@evil.example/", "file:///C:/x"]) {
      const now = observation({ source_url: bad });
      const h = view({ listings: [listing({ observations: [now], current: now })] });
      expect(h, bad).not.toContain(`href="${bad}"`);
      expect(h, bad).not.toMatch(/href="(javascript|file):/);
    }
  });

  it("offers a sighting and a move on a live property's listing, and neither on an archived one", () => {
    const live = view({ listings: [listing()] });
    expect(live).toContain("<summary>Add sighting</summary>");
    expect(live).toContain("<summary>Move</summary>");
    const archived = view({
      property: { ...property, archived_at: "2026-12-07T17:00:00Z", archived_by: "p2" },
      listings: [listing()],
    });
    expect(archived).not.toContain("Add sighting");
    expect(archived).not.toContain("<summary>Move</summary>");
    expect(archived).not.toContain("Add listing");
    expect(text(archived)).toContain("R3164590");
  });
});

describe("archiving", () => {
  const archived = { ...property, archived_at: "2026-12-07T17:00:00Z", archived_by: "p2" };

  it("offers edit, notes and archive on a live record, and no restore", () => {
    const h = view();
    expect(h).toContain(">Edit<");
    expect(h).toContain("<summary>Add note</summary>");
    expect(h).toContain("<summary>Archive</summary>");
    expect(h).not.toContain("Restore");
  });

  it("offers only restore on an archived one, and says who archived it", () => {
    const h = view({ property: archived });
    expect(text(h)).toContain("Archived");
    expect(text(h)).toContain("Sam \u00b7 Dec 7, 2026");
    expect(h).toContain(">Restore<");
    expect(h).not.toContain(">Edit<");
    expect(h).not.toContain("Add note");
    expect(h).not.toContain("<summary>Archive</summary>");
  });

  it("words each history entry in one word and a change", () => {
    const t = text(
      view({
        changes: [
          { ...created, id: 3, action: "archived", field: "record", reason: "Sold to someone else.", profile_id: "p2" },
          { ...created, id: 2, action: "edited", field: "bedrooms", field_label: "Beds", old_text: "3", new_text: "4" },
          created,
        ],
      }),
    );
    expect(t).toContain("Archived Sold to someone else.");
    expect(t).toContain("Beds 3 \u2192 4");
    expect(t).toContain("Created");
  });
});
