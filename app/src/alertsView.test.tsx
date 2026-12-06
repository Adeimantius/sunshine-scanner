import { render } from "preact-render-to-string";
import { describe, expect, it } from "vitest";
import { Nav } from "./components";
import { AlertSettingsForm } from "./pages/AlertSettings";
import { AlertRow } from "./pages/AlertsPage";
import { PropertyView } from "./pages/PropertyPages";
import type {
  AlertEntry,
  AlertItem,
  AlertSettings,
  HistoryEvent,
  Observation,
  Profile,
  Property,
  PropertyChange,
  PropertyDetail,
} from "./types";

const profiles: Profile[] = [
  { id: "p1", name: "Alex" },
  { id: "p2", name: "Sam" },
];

function text(html: string): string {
  return html
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#39;|&rsquo;/g, "\u2019")
    .replace(/\s+/g, " ")
    .replace(/ ([,.])/g, "$1")
    .trim();
}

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

const cutSighting: Observation = {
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
  compared_with: { observation_id: 0, observed_on: "2026-12-01", source_name: "Zealty" },
  events: [{ ...noEvent, kind: "price_cut", from_price: 949000, to_price: 925000, change_dollars: -24000, change_percent: -2.5 }],
};

const entry = (over: Partial<AlertEntry> = {}): AlertEntry => ({
  id: 1,
  kinds: ["price_cut"],
  kind_labels: ["Price cut"],
  caused_by: "p1",
  created_at: "2026-12-06T17:00:00Z",
  read_at: null,
  dismissed_at: null,
  observation: cutSighting,
  stale: false,
  ...over,
});

/** An alert item. `e` changes the one entry it holds, which is what a person's alert says. */
const item = (over: Partial<AlertItem> = {}, e: Partial<AlertEntry> = {}): AlertItem => ({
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
  entries: [entry(e)],
  ...over,
});

function row(over: Partial<AlertItem> = {}, handlers = true, e: Partial<AlertEntry> = {}): string {
  return render(
    <ul>
      <AlertRow
        alert={item(over, e)}
        profiles={profiles}
        navigate={() => {}}
        onRead={handlers ? () => {} : undefined}
        onDismiss={handlers ? () => {} : undefined}
      />
    </ul>,
  );
}

describe("an alert", () => {
  it("links to the property and says what changed, when it was seen and who recorded it", () => {
    const html = row();
    const t = text(html);
    expect(html).toContain('href="/properties/7"');
    expect(t).toContain("Price cut");
    expect(t).toContain("12 Test Road");
    expect(t).toContain("Gibsons, BC");
    expect(t).toContain("$949,000 \u2192 $925,000 (\u22122.5%)");
    expect(t).toContain("Since Dec 1, 2026");
    expect(t).toContain("Seen Dec 5, 2026 \u00b7 Zealty \u00b7 Alex \u00b7 Dec 6, 2026");
    expect(html).toContain("tone-down");
  });

  it("marks an unread alert in words as well as a dot, and offers to read and dismiss it", () => {
    const html = row();
    expect(html).toContain('class="alert is-unread"');
    expect(html).toContain('aria-label="Unread"');
    expect(html).toContain(">Mark read<");
    expect(html).toContain(">Dismiss<");
  });

  it("offers no reading of one already read, and no dismissing of one already dismissed", () => {
    const read = row({ read_at: "2026-12-06T18:00:00Z" });
    expect(read).not.toContain("is-unread");
    expect(read).not.toContain("Mark read");
    expect(read).toContain(">Dismiss<");
    const dismissed = row({ read_at: "x", dismissed_at: "2026-12-06T19:00:00Z" });
    expect(dismissed).not.toContain(">Dismiss<");
    expect(text(dismissed)).toContain("Dismissed");
  });

  it("flags an old sighting and an archived property", () => {
    expect(text(row({}, true, { stale: true }))).toContain("Old");
    expect(text(row({ archived: true }))).toContain("Archived");
    expect(text(row())).not.toMatch(/\bOld\b/);
  });

  it("shows a new property with no sighting, and a change from a file as File", () => {
    const t = text(
      row({ kinds: ["new_property"], kind_labels: ["New property"] }, true, { observation: null, caused_by: null }),
    );
    expect(t).toContain("New property");
    expect(t).toContain("File \u00b7 Dec 6, 2026");
    expect(t).not.toContain("Seen");
  });

  it("never makes a link of anything but its own property address", () => {
    const html = row({ address: "<img src=x onerror=alert(1)>" });
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img");
  });

  it("shows no buttons when it is only being read", () => {
    const html = row({}, false);
    expect(html).not.toContain("Mark read");
    expect(html).not.toContain(">Dismiss<");
  });
});

describe("a daily summary", () => {
  const earlier = entry({
    id: 1,
    kinds: ["listing_added"],
    kind_labels: ["Listing added"],
    created_at: "2026-12-06T16:00:00Z",
    observation: { ...cutSighting, id: 9, asking_price: 949000, compared_with: null, events: [{ ...noEvent, kind: "first_seen" }] },
  });
  const newer = entry({ id: 2, stale: true });
  const summary = item(
    {
      id: 2,
      ids: [2, 1],
      kinds: ["listing_added", "price_cut"],
      kind_labels: ["Listing added", "Price cut"],
      entries: [newer, earlier],
    },
    {},
  );

  it("is one item naming every type, how many updates it holds, and what each said", () => {
    const html = render(
      <ul>
        <AlertRow alert={summary} profiles={profiles} navigate={() => {}} />
      </ul>,
    );
    const t = text(html);
    expect(html.match(/<li class="alert/g)?.length).toBe(1);
    expect(t).toContain("Listing added \u00b7 Price cut");
    expect(t).toContain("2 updates");
    expect(t).toContain("12 Test Road");
    // Each entry names its own types and says what it showed, newest first.
    expect(html.match(/class="entry is-one-of-many"/g)?.length).toBe(2);
    expect(t.indexOf("$949,000 \u2192 $925,000")).toBeLessThan(t.indexOf("Active \u00b7 $949,000"));
    expect(html).toContain('class="entry-kind"');
  });

  it("flags the old sighting inside it, not the whole summary", () => {
    const html = render(
      <ul>
        <AlertRow alert={summary} profiles={profiles} navigate={() => {}} />
      </ul>,
    );
    expect(html.match(/is-old/g)?.length).toBe(1);
    const head = html.slice(0, html.indexOf("entry-kind"));
    expect(head).not.toContain("is-old");
  });

  it("has no per-entry headings or update count when it holds one alert", () => {
    const html = row();
    expect(html).not.toContain("entry-kind");
    expect(html).not.toContain("is-one-of-many");
    expect(text(html)).not.toContain("updates");
  });

  it("is unread while any entry is unread", () => {
    const html = render(
      <ul>
        <AlertRow alert={{ ...summary, read_at: null }} profiles={profiles} navigate={() => {}} onRead={() => {}} />
      </ul>,
    );
    expect(html).toContain("is-unread");
    expect(html).toContain(">Mark read<");
  });
});

describe("the alerts link", () => {
  it("shows how many are unread, in the link's name too", () => {
    const html = render(<Nav path="/" navigate={() => {}} unread={3} />);
    expect(html).toContain('class="nav-badge"');
    expect(text(html)).toContain("Alerts, 3 unread");
  });

  it("shows no badge when nothing is unread", () => {
    const html = render(<Nav path="/" navigate={() => {}} unread={0} />);
    expect(html).not.toContain("nav-badge");
    expect(html).not.toContain("unread");
    expect(text(html)).toContain("Alerts");
  });
});

const kinds = [
  { id: "new_property", label: "New property", help: "A property is added.", per_property: false },
  { id: "price_cut", label: "Price cut", help: "The asking price goes down.", per_property: true },
  { id: "status_changed", label: "Status change", help: "A status changes.", per_property: true },
];

function settings(over: Partial<AlertSettings> = {}): AlertSettings {
  return {
    kinds,
    defaults: { new_property: true, price_cut: false, status_changed: true },
    frequency: "each",
    regions: [
      { id: "gibsons", name: "Gibsons, BC", enabled: true },
      { id: "sechelt", name: "Sechelt, BC", enabled: false },
    ],
    properties: [
      {
        property_id: 7,
        address: "12 Test Road",
        community_name: "Gibsons, BC",
        mode: "default",
        effective: { price_cut: false, status_changed: true },
      },
    ],
    ...over,
  };
}

function form(s: AlertSettings): string {
  return render(<AlertSettingsForm initial={s} profile={profiles[1] as Profile} />);
}

describe("a profile's alert settings", () => {
  it("lists every type with what it does, set as the profile has it", () => {
    const html = form(settings());
    const t = text(html);
    for (const k of kinds) {
      expect(t).toContain(k.label);
      expect(t).toContain(k.help);
    }
    // Three types, and the two regions that sit under a new property.
    expect(html.match(/type="checkbox"/g)?.length).toBe(5);
    // New property, status change and Gibsons are on. Price cut and Sechelt are off.
    expect(html.match(/type="checkbox" checked/g)?.length).toBe(3);
  });

  it("offers each change or a daily summary, set as the profile has it", () => {
    const html = form(settings());
    expect(text(html)).toContain("How often");
    expect(text(html)).toContain("Each change");
    expect(text(html)).toContain("One summary per property per day");
    expect(html.match(/name="alert-frequency"/g)?.length).toBe(2);
    expect(html).toMatch(/value="each" checked/);
    expect(html).not.toMatch(/value="daily" checked/);
    const daily = form(settings({ frequency: "daily" }));
    expect(daily).toMatch(/value="daily" checked/);
    expect(daily).not.toMatch(/value="each" checked/);
  });

  it("puts the regions under a new property, each as the profile has it", () => {
    const html = form(settings());
    const start = html.indexOf("alert-regions");
    const regions = html.slice(start, html.indexOf("</fieldset>", start));
    expect(start).toBeGreaterThan(html.indexOf("New property"));
    expect(start).toBeLessThan(html.indexOf("Price cut"));
    expect(text(regions)).toContain("New properties in");
    expect(text(regions)).toContain("Gibsons, BC");
    expect(text(regions)).toContain("Sechelt, BC");
    expect(regions.match(/type="checkbox"/g)?.length).toBe(2);
    expect(regions.match(/type="checkbox" checked/g)?.length).toBe(1);
  });

  it("shows the regions only while new properties alert at all", () => {
    const html = form(settings({ defaults: { new_property: false, price_cut: false, status_changed: true } }));
    expect(html).not.toContain("alert-regions");
    expect(text(html)).not.toContain("New properties in");
    expect(text(html)).toContain("New property");
  });

  it("breaks settings down by tracked property, each with its own mode", () => {
    const html = form(settings());
    expect(text(html)).toContain("12 Test Road Gibsons, BC");
    expect(html).toContain('id="alert-mode-7"');
    expect(text(html)).toContain("My defaults");
    expect(text(html)).toContain("Choose");
    expect(html).toContain('value="off"');
    // Only a property set to choose its own shows its types.
    expect(html.slice(html.indexOf("alert-properties"))).not.toContain("is-nested");
  });

  it("shows a property's own types when it chooses them, without a new property among them", () => {
    const html = form(
      settings({
        properties: [
          {
            property_id: 7,
            address: "12 Test Road",
            community_name: "Gibsons, BC",
            mode: "custom",
            effective: { price_cut: true, status_changed: false },
          },
        ],
      }),
    );
    const properties = html.slice(html.indexOf("alert-properties"));
    const start = properties.indexOf("is-nested");
    expect(start).toBeGreaterThan(-1);
    const nested = properties.slice(start, properties.indexOf("</fieldset>", start));
    expect(text(nested)).toContain("Price cut");
    expect(text(nested)).toContain("Status change");
    expect(text(nested)).not.toContain("New property");
    expect(nested.match(/type="checkbox"/g)?.length).toBe(2);
    expect(nested.match(/type="checkbox" checked/g)?.length).toBe(1);
  });

  it("shows none yet when there are no properties", () => {
    expect(text(form(settings({ properties: [] })))).toContain("None yet");
  });

  it("starts the defaults under one heading and the properties under another", () => {
    const t = text(form(settings()));
    expect(t.indexOf("Tell me when")).toBeGreaterThan(-1);
    expect(t.indexOf("By property")).toBeGreaterThan(t.indexOf("Tell me when"));
  });
});

// ---- since you last looked --------------------------------------------------------------------

const property = {
  id: 7,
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
  created_at: "2026-12-01T17:00:00Z",
  created_by: "p1",
  updated_at: "2026-12-01T17:00:00Z",
  updated_by: "p1",
  archived_at: null,
  archived_by: null,
} as Property;

const created: PropertyChange = {
  id: 1,
  property_id: 7,
  at: "2026-12-01T17:00:00Z",
  profile_id: "p1",
  action: "created",
  field: "record",
  field_label: "Record",
  old_text: null,
  new_text: "12 Test Road",
  reason: "",
};

/** `me` is the profile on this device, or null for none. */
function since(lastViewed: string | null | undefined, over: Partial<PropertyDetail> = {}, me: string | null = "p2"): string {
  const d: PropertyDetail = { property, notes: [], changes: [created], listings: [], last_viewed_at: lastViewed, ...over };
  return render(<PropertyView initial={d} profiles={profiles} me={me ?? undefined} navigate={() => {}} />);
}

function sectionOf(html: string): string {
  const start = html.indexOf('id="since-heading"');
  const end = html.indexOf('id="details-heading"');
  expect(start, "the section is there").toBeGreaterThan(-1);
  return html.slice(start, end);
}

const listingWith = (o: Observation) => ({
  id: 1,
  property_id: 7,
  listing_number: "R1",
  collection_method: "manual",
  created_at: "2026-12-06T17:00:00Z",
  created_by: "p1",
  mapped_at: "2026-12-06T17:00:00Z",
  mapped_by: "p1",
  observations: [o],
  current: o,
  moves: [],
});

describe("what changed since this profile last looked, on a property's page", () => {
  it("says when the profile last looked, and what others recorded since", () => {
    const html = since("2026-12-05T17:00:00Z", { listings: [listingWith(cutSighting)] });
    const t = text(sectionOf(html));
    expect(t).toContain("Since you looked");
    expect(t).toContain("Last viewed Dec 5, 2026");
    expect(t).toContain("R1 \u00b7 $949,000 \u2192 $925,000 (\u22122.5%)");
    expect(t).toContain("Alex \u00b7 Dec 6, 2026");
  });

  it("says first visit for a property the profile has never opened, and does not list everything", () => {
    const html = since(null, { listings: [listingWith(cutSighting)] });
    const t = text(sectionOf(html));
    expect(t).toContain("First visit");
    expect(t).not.toContain("$949,000");
  });

  it("shows a dash when nothing was recorded since", () => {
    const t = text(sectionOf(since("2026-12-07T17:00:00Z", { listings: [listingWith(cutSighting)] })));
    expect(t).toContain("Last viewed Dec 7, 2026");
    expect(t).toContain("\u2014");
    expect(t).not.toContain("$949,000");
  });

  it("leaves out what this profile recorded itself", () => {
    const t = text(sectionOf(since("2026-12-05T17:00:00Z", { listings: [listingWith({ ...cutSighting, created_by: "p2" })] })));
    expect(t).not.toContain("$949,000");
  });

  it("is not shown when no profile is selected or the server sent no date", () => {
    expect(since("2026-12-05T17:00:00Z", {}, null)).not.toContain("since-heading");
    expect(since(undefined)).not.toContain("since-heading");
  });

  it("counts a note and a change to the details that others made", () => {
    const t = text(
      sectionOf(
        since("2026-12-05T17:00:00Z", {
          notes: [
            {
              id: 1,
              property_id: 7,
              kind: "source_note",
              body: "Checked the page again.",
              url: null,
              source_name: null,
              observed_on: null,
              collection_method: "manual",
              created_at: "2026-12-06T17:00:00Z",
              created_by: "p1",
            },
          ],
          changes: [
            { ...created, id: 2, at: "2026-12-06T18:00:00Z", action: "edited", field: "bedrooms", field_label: "Beds", old_text: "3", new_text: "4" },
            created,
          ],
        }),
      ),
    );
    expect(t).toContain("Note \u00b7 Checked the page again.");
    expect(t).toContain("Beds 3 \u2192 4");
    expect(t).not.toContain("Created");
  });
});
