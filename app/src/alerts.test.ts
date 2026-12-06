import { describe, expect, it } from "vitest";
import {
  alertSaid,
  alertSeen,
  changesSince,
  frequencyLabel,
  itemHeading,
  kindsFor,
  modeLabel,
  newMark,
  unreadLabel,
} from "./alerts";
import type {
  AlertEntry,
  AlertItem,
  AlertSettings,
  HistoryEvent,
  Listing,
  Observation,
  PropertyChange,
  PropertyDetail,
  PropertyNote,
} from "./types";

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

function seen(over: Partial<Observation> = {}): Observation {
  return {
    id: 1,
    listing_id: 1,
    observed_on: "2026-12-05",
    status: "active",
    status_label: "Active",
    asking_price: 925000,
    source_name: "Zealty",
    source_url: null,
    note: null,
    collection_method: "manual",
    created_at: "2026-12-06T17:00:00Z",
    created_by: "p1",
    events: [{ ...noEvent, kind: "first_seen" }],
    compared_with: null,
    ...over,
  };
}

const cut: Partial<Observation> = {
  compared_with: { observation_id: 1, observed_on: "2026-12-01", source_name: "Zealty" },
  events: [{ ...noEvent, kind: "price_cut", from_price: 949000, to_price: 925000, change_dollars: -24000, change_percent: -2.5 }],
};

function entry(over: Partial<AlertEntry> = {}): AlertEntry {
  return {
    id: 1,
    kinds: ["price_cut"],
    kind_labels: ["Price cut"],
    caused_by: "p1",
    created_at: "2026-12-06T17:00:00Z",
    read_at: null,
    dismissed_at: null,
    observation: seen(cut),
    stale: false,
    ...over,
  };
}

function alert(over: Partial<AlertItem> = {}): AlertItem {
  return {
    id: 1,
    ids: [1],
    property_id: 7,
    address: "12 Test Road",
    community_name: "Gibsons, BC",
    archived: false,
    day: "2026-12-06",
    kinds: ["price_cut"],
    kind_labels: ["Price cut"],
    created_at: "2026-12-06T17:00:00Z",
    read_at: null,
    dismissed_at: null,
    entries: [entry()],
    ...over,
  };
}

describe("what an alert says", () => {
  it("says a new property has no sighting to describe", () => {
    const e = entry({ kinds: ["new_property"], kind_labels: ["New property"], observation: null });
    expect(alertSaid(e)).toEqual({ heading: "New property", text: null, tone: "first", detail: null });
    expect(alertSeen(e)).toBeNull();
  });

  it("names the type, then what the sighting showed, and which earlier sighting it is against", () => {
    const said = alertSaid(entry());
    expect(said).toEqual({
      heading: "Price cut",
      text: "$949,000 \u2192 $925,000 (\u22122.5%)",
      tone: "down",
      detail: "Since Dec 1, 2026",
    });
    expect(alertSeen(entry())).toBe("Seen Dec 5, 2026 \u00b7 Zealty");
  });

  it("names every type a single sighting triggered", () => {
    const o = seen({
      compared_with: cut.compared_with ?? null,
      events: [
        { ...noEvent, kind: "status_changed", from_status_label: "Active", to_status_label: "Pending" },
        ...(cut.events ?? []),
      ],
    });
    const said = alertSaid(entry({ kinds: ["status_changed", "price_cut"], kind_labels: ["Status change", "Price cut"], observation: o }));
    expect(said.heading).toBe("Status change \u00b7 Price cut");
    expect(said.text).toBe("Active \u2192 Pending \u00b7 $949,000 \u2192 $925,000 (\u22122.5%)");
    expect(said.tone).toBe("down");
  });

  it("reads a listing added from its first sighting", () => {
    const said = alertSaid(entry({ kinds: ["listing_added"], kind_labels: ["Listing added"], observation: seen() }));
    expect(said).toMatchObject({ heading: "Listing added", text: "Active \u00b7 $925,000", tone: "first" });
  });

  it("never says a change is confirmed", () => {
    const said = alertSaid(entry());
    expect(JSON.stringify(said)).not.toMatch(/confirm|verified|official/i);
  });
});

describe("the heading of what the list shows", () => {
  it("is the alert's own types when there is one entry", () => {
    expect(itemHeading(alert())).toEqual({ heading: "Price cut", updates: null });
  });

  it("names every type of a daily summary once and says how many alerts it holds", () => {
    const summary = alert({
      kinds: ["new_property", "listing_added", "price_cut"],
      kind_labels: ["New property", "Listing added", "Price cut"],
      entries: [entry({ id: 3 }), entry({ id: 2 }), entry({ id: 1 })],
      ids: [3, 2, 1],
    });
    expect(itemHeading(summary)).toEqual({
      heading: "New property \u00b7 Listing added \u00b7 Price cut",
      updates: "3 updates",
    });
  });

  it("words how often a profile hears", () => {
    expect(frequencyLabel("each")).toBe("Each change");
    expect(frequencyLabel("daily")).toBe("One summary per property per day");
  });
});

const listing = (observations: Observation[], number: string | null = "R1"): Listing => ({
  id: 1,
  property_id: 7,
  listing_number: number,
  collection_method: "manual",
  created_at: "2026-12-01T17:00:00Z",
  created_by: "p1",
  mapped_at: "2026-12-01T17:00:00Z",
  mapped_by: "p1",
  observations,
  current: observations[0] ?? null,
  moves: [],
});

const note = (over: Partial<PropertyNote>): PropertyNote => ({
  id: 1,
  property_id: 7,
  kind: "source_note",
  body: "Looked at the page.",
  url: null,
  source_name: null,
  observed_on: null,
  collection_method: "manual",
  created_at: "2026-12-06T18:00:00Z",
  created_by: "p1",
  ...over,
});

const change = (over: Partial<PropertyChange>): PropertyChange => ({
  id: 1,
  property_id: 7,
  at: "2026-12-06T19:00:00Z",
  profile_id: "p1",
  action: "edited",
  field: "bedrooms",
  field_label: "Beds",
  old_text: "3",
  new_text: "4",
  reason: "",
  ...over,
});

function detail(parts: Partial<Pick<PropertyDetail, "listings" | "notes" | "changes">>): PropertyDetail {
  return { property: {} as PropertyDetail["property"], listings: [], notes: [], changes: [], ...parts };
}

const SINCE = "2026-12-06T12:00:00Z";

describe("what changed since a profile last looked", () => {
  it("lists what others recorded after the look, newest first, with what each says", () => {
    const d = detail({
      listings: [listing([seen({ id: 2, created_at: "2026-12-06T17:00:00Z", ...cut })])],
      notes: [note({ id: 3, created_at: "2026-12-06T18:00:00Z" })],
      changes: [change({ id: 4, at: "2026-12-06T19:00:00Z" })],
    });
    const items = changesSince(d, SINCE, "p2");
    expect(items.map((i) => i.key)).toEqual(["c4", "n3", "o2"]);
    expect(items[0]?.text).toBe("Beds 3 \u2192 4");
    expect(items[1]?.text).toBe("Note \u00b7 Looked at the page.");
    expect(items[2]?.text).toBe("R1 \u00b7 $949,000 \u2192 $925,000 (\u22122.5%)");
    expect(items[2]?.detail).toBe("Since Dec 1, 2026");
  });

  it("leaves out the profile's own entries and anything recorded before the look", () => {
    const d = detail({
      listings: [
        listing([
          seen({ id: 1, created_at: "2026-12-06T11:59:59Z" }),
          seen({ id: 2, created_at: "2026-12-06T17:00:00Z", created_by: "p2" }),
        ]),
      ],
      notes: [note({ created_by: "p2" })],
      changes: [change({ profile_id: "p2" })],
    });
    expect(changesSince(d, SINCE, "p2")).toEqual([]);
  });

  it("counts a sighting typed in late, because it is when it was recorded that matters", () => {
    const d = detail({
      listings: [listing([seen({ id: 2, observed_on: "2026-11-01", created_at: "2026-12-06T17:00:00Z" })])],
    });
    expect(changesSince(d, SINCE, "p2").map((i) => i.key)).toEqual(["o2"]);
  });

  it("leaves out the creation of the record, which is not a change to it", () => {
    const d = detail({ changes: [change({ action: "created", field: "record" })] });
    expect(changesSince(d, SINCE, "p2")).toEqual([]);
  });

  it("counts what came from a file or a feed, which has no profile", () => {
    const d = detail({
      listings: [listing([seen({ id: 5, created_by: null, created_at: "2026-12-06T17:00:00Z" })])],
      notes: [note({ id: 6, created_by: null })],
    });
    const items = changesSince(d, SINCE, "p2");
    expect(items.map((i) => i.by)).toEqual([null, null]);
  });

  it("shortens a long note to a line", () => {
    const d = detail({ notes: [note({ body: `${"word ".repeat(60)}end` })] });
    const text = changesSince(d, SINCE, "p2")[0]?.text ?? "";
    expect(text.length).toBeLessThan(95);
    expect(text.endsWith("\u2026")).toBe(true);
  });

  it("names a listing with no MLS number as such", () => {
    const d = detail({ listings: [listing([seen({ id: 2, created_at: "2026-12-06T17:00:00Z" })], null)] });
    expect(changesSince(d, SINCE, "p2")[0]?.text).toMatch(/^No MLS # \u00b7 /);
  });
});

describe("the mark beside a property in a list", () => {
  it("says New for a property this profile has never opened", () => {
    expect(newMark({ last_viewed_at: null, unseen: 4 })).toBe("New");
  });
  it("counts what others recorded since the last look", () => {
    expect(newMark({ last_viewed_at: "2026-12-06T12:00:00Z", unseen: 3 })).toBe("3 new");
  });
  it("says nothing when nothing is new, or when no profile is known", () => {
    expect(newMark({ last_viewed_at: "2026-12-06T12:00:00Z", unseen: 0 })).toBeNull();
    expect(newMark({ last_viewed_at: "2026-12-06T12:00:00Z" })).toBeNull();
    expect(newMark({})).toBeNull();
  });
});

describe("small labels", () => {
  it("shows no badge for zero and caps a long count", () => {
    expect(unreadLabel(0)).toBeNull();
    expect(unreadLabel(-1)).toBeNull();
    expect(unreadLabel(3)).toBe("3");
    expect(unreadLabel(250)).toBe("99+");
  });

  it("words how a property's alerts are set", () => {
    expect(modeLabel("default")).toBe("My defaults");
    expect(modeLabel("custom")).toBe("Choose");
    expect(modeLabel("off")).toBe("Off");
  });

  it("offers a new property only in the defaults, since a property that is not added has no settings", () => {
    const settings: AlertSettings = {
      kinds: [
        { id: "new_property", label: "New property", help: "", per_property: false },
        { id: "price_cut", label: "Price cut", help: "", per_property: true },
      ],
      defaults: {},
      frequency: "each",
      regions: [],
      properties: [],
    };
    expect(kindsFor(settings, "all").map((k) => k.id)).toEqual(["new_property", "price_cut"]);
    expect(kindsFor(settings, "property").map((k) => k.id)).toEqual(["price_cut"]);
  });
});
