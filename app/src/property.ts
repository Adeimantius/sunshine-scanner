import type { IconName } from "./icons";
import type {
  HistoryEvent,
  NewPropertyBody,
  NoteBody,
  NoteKind,
  Observation,
  ObservationBody,
  Profile,
  Property,
  PropertyBody,
  PropertyChange,
} from "./types";

// Property records are typed in by people, and nothing here is checked against a source. That is
// the product's rule for manual data (PRD 6.5), and it is kept in the data (each record and note
// stores how it got here and who entered it) rather than repeated in the interface.
//
// A property is the physical thing: the lot and the house on it, which are different things with
// different sizes. A listing is a sale offered for it, seen on a source on certain days. Dates on
// listings are the days someone looked, not official dates, and prices are asking prices.
//
// Vocabulary: every number has one word and one unit, here and in the server's field labels
// (`field_label` in core/src/properties.rs): Beds, Baths, Floor (ft²), Lot (ac, ft², m²),
// Frontage (ft), Depth (ft), Built (year), Price ($). A missing number is a dash, never zero.

export const SQFT_PER_ACRE = 43560;
const SQFT_PER_SQM = 10.763910416709722;

/** What a missing value shows. */
export const NONE = "\u2014";

export type LotUnit = "acres" | "sqft" | "sqm";

export const LOT_UNITS: { value: LotUnit; label: string }[] = [
  { value: "acres", label: "ac" },
  { value: "sqft", label: "ft\u00b2" },
  { value: "sqm", label: "m\u00b2" },
];

/**
 * The statuses a source can show, one word each (the same list as `STATUSES` in
 * core/src/listings.rs). `pending` means the sale is conditional.
 */
export const STATUS_OPTIONS: { value: string; label: string }[] = [
  { value: "active", label: "Active" },
  { value: "pending", label: "Pending" },
  { value: "sold", label: "Sold" },
  { value: "expired", label: "Expired" },
  { value: "cancelled", label: "Cancelled" },
  { value: "withdrawn", label: "Withdrawn" },
];

export const MAX_ADDRESS = 120;
export const MAX_NOTE = 1000;
export const MAX_LABEL = 120;
export const MAX_SOURCE_NAME = 80;
export const MAX_REASON = 300;
export const MAX_OBSERVATION_NOTE = 300;
export const MAX_LISTING_NUMBER = 20;
export const MAX_ASKING_PRICE = 1_000_000_000;

export function lotToSqft(value: number, unit: LotUnit): number {
  const sqft = unit === "acres" ? value * SQFT_PER_ACRE : unit === "sqm" ? value * SQFT_PER_SQM : value;
  return Math.round(sqft);
}

function group(n: number): string {
  return n.toLocaleString("en-CA", { maximumFractionDigits: 0 });
}

export function formatSqft(sqft: number | null): string {
  return sqft === null ? NONE : `${group(sqft)} ft\u00b2`;
}

export function formatFeet(ft: number | null): string {
  return ft === null ? NONE : `${group(ft)} ft`;
}

export function formatAcres(sqft: number): string {
  return `${(sqft / SQFT_PER_ACRE).toLocaleString("en-CA", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} ac`;
}

/** For example "1.00 ac \u00b7 43,560 ft\u00b2". */
export function formatLot(sqft: number | null): string {
  return sqft === null ? NONE : `${formatAcres(sqft)} \u00b7 ${group(sqft)} ft\u00b2`;
}

/** Whole dollars, for example "$949,000". */
export function formatPrice(dollars: number | null): string {
  return dollars === null ? NONE : `$${group(dollars)}`;
}

export interface Part {
  icon: IconName;
  /** One word. Read aloud, not shown. */
  label: string;
  value: string;
}

/** The numbers worth seeing in a list, each with its icon. Missing ones are left out. */
export function summaryParts(p: Property): Part[] {
  const parts: Part[] = [];
  if (p.bedrooms !== null) parts.push({ icon: "bed", label: "Beds", value: String(p.bedrooms) });
  if (p.bathrooms !== null) parts.push({ icon: "bath", label: "Baths", value: String(p.bathrooms) });
  if (p.floor_area_sqft !== null) parts.push({ icon: "floor", label: "Floor", value: formatSqft(p.floor_area_sqft) });
  if (p.lot_size_sqft !== null) parts.push({ icon: "lot", label: "Lot", value: formatAcres(p.lot_size_sqft) });
  return parts;
}

/**
 * The lot's sides do not always account for its area: lots are often irregular. Nothing is
 * corrected, but a gap over 10% is flagged. Returns "306 \u00d7 117 = 35,802 ft\u00b2" for the page
 * to show beside the lot size, or null when the sides are missing or agree.
 */
export function lotShapeNote(p: Pick<Property, "lot_size_sqft" | "lot_frontage_ft" | "lot_depth_ft">): string | null {
  const { lot_size_sqft: area, lot_frontage_ft: front, lot_depth_ft: depth } = p;
  if (area === null || front === null || depth === null) return null;
  const product = front * depth;
  if (Math.abs(product - area) / area <= 0.1) return null;
  return `${group(front)} \u00d7 ${group(depth)} = ${group(product)} ft\u00b2`;
}

// ---- who and when ----------------------------------------------------------------------------

/**
 * Names a profile for display. A profile id is whichever profile was selected on a device, so it
 * is attribution and not identity. A record loaded from a file has no profile at all.
 */
export function whoEntered(profileId: string | null, method: string, profiles: Profile[]): string {
  if (profileId === null) return method === "imported" ? "File" : "App";
  return profiles.find((p) => p.id === profileId)?.name ?? "Unknown";
}

export function methodLabel(method: string): string {
  return method === "imported" ? "File" : method === "manual" ? "Manual" : method;
}

const when = new Intl.DateTimeFormat("en-CA", {
  timeZone: "America/Vancouver",
  year: "numeric",
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});

/** For example "Dec 6, 2026, 10:26 a.m.". Vancouver time, as everywhere in the app. */
export function formatWhen(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : when.format(date);
}

const dateOnly = new Intl.DateTimeFormat("en-CA", {
  timeZone: "America/Vancouver",
  year: "numeric",
  month: "short",
  day: "numeric",
});

/** For example "Dec 6, 2026", from a moment in time, as the day it is in Vancouver. */
export function formatDate(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : dateOnly.format(date);
}

/** For example "Dec 6, 2026", from a `YYYY-MM-DD` day. Anything else is shown as it was written. */
export function formatDay(day: string): string {
  const parsed = realDay(day);
  if (parsed === null) return day;
  return parsed.toLocaleDateString("en-CA", { year: "numeric", month: "short", day: "numeric" });
}

// ---- links -----------------------------------------------------------------------------------

/**
 * True only for a plain http or https address with no user name in it. A link that fails this is
 * shown as text and never made clickable, whatever the server stored.
 */
export function isWebAddress(text: string): boolean {
  let url: URL;
  try {
    url = new URL(text);
  } catch {
    return false;
  }
  return (url.protocol === "http:" || url.protocol === "https:") && url.username === "" && url.password === "";
}

// ---- reading a form --------------------------------------------------------------------------

export type FieldKey =
  | "address"
  | "community"
  | "postalCode"
  | "pid"
  | "lot"
  | "lotFrontage"
  | "lotDepth"
  | "bedrooms"
  | "bathrooms"
  | "floorArea"
  | "yearBuilt"
  | "note"
  | "observedOn"
  | "sourceName"
  | "sourceUrl"
  | "listingNumber"
  | "listingStatus"
  | "askingPrice"
  | "observationNote"
  | "linkLabel"
  | "linkUrl";

export interface Problem {
  field: FieldKey;
  message: string;
}

export interface Draft {
  address: string;
  community: string;
  postalCode: string;
  pid: string;
  // The lot.
  lotValue: string;
  lotUnit: LotUnit;
  lotFrontage: string;
  lotDepth: string;
  // The house.
  bedrooms: string;
  bathrooms: string;
  floorArea: string;
  yearBuilt: string;
  // Where it came from. These also say where a listing was seen.
  sourceName: string;
  observedOn: string;
  sourceUrl: string;
  note: string;
  // A listing seen for sale (all optional).
  listingNumber: string;
  listingStatus: string;
  askingPrice: string;
}

export function emptyDraft(community = ""): Draft {
  return {
    address: "",
    community,
    postalCode: "",
    pid: "",
    lotValue: "",
    lotUnit: "acres",
    lotFrontage: "",
    lotDepth: "",
    bedrooms: "",
    bathrooms: "",
    floorArea: "",
    yearBuilt: "",
    sourceName: "",
    observedOn: "",
    sourceUrl: "",
    note: "",
    listingNumber: "",
    listingStatus: "",
    askingPrice: "",
  };
}

/** Square feet is used when editing so a record that is saved unchanged is exactly unchanged. */
export function draftFrom(p: Property): Draft {
  const text = (n: number | null) => (n === null ? "" : String(n));
  return {
    ...emptyDraft(p.community),
    address: p.address,
    postalCode: p.postal_code ?? "",
    pid: p.pid ?? "",
    lotValue: text(p.lot_size_sqft),
    lotUnit: "sqft",
    lotFrontage: text(p.lot_frontage_ft),
    lotDepth: text(p.lot_depth_ft),
    bedrooms: text(p.bedrooms),
    bathrooms: text(p.bathrooms),
    floorArea: text(p.floor_area_sqft),
    yearBuilt: text(p.year_built),
  };
}

function cleanNumberText(text: string): string {
  return text.trim().replace(/[,\s]/g, "");
}

/** Blank is allowed and means "not known". Anything else must be a whole number in range. */
function whole(
  text: string,
  label: string,
  low: number,
  high: number,
  show: (n: number) => string = group,
): number | null | string {
  const clean = cleanNumberText(text);
  if (clean === "") return null;
  if (!/^\d+$/.test(clean)) return `${label}: whole number.`;
  const n = Number(clean);
  if (n < low || n > high) return `${label}: ${show(low)} to ${show(high)}.`;
  return n;
}

/** True when `YYYY-MM-DD` names a day that exists (not 2026-02-30). */
function realDay(text: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const day = new Date(y, mo - 1, d);
  return day.getFullYear() === y && day.getMonth() === mo - 1 && day.getDate() === d ? day : null;
}

export function currentYear(now: Date = new Date()): number {
  return now.getFullYear();
}

/** A day typed or picked, checked against the calendar and against today. Null when it is fine. */
function dayProblem(text: string, today: Date): string | null {
  const day = realDay(text);
  if (day === null) return "The day must be a real date.";
  // A day of slack covers a clock in a different time zone, as the server allows.
  const limit = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1);
  return day > limit ? "The day cannot be in the future." : null;
}

/** Reads the details of the property itself: where it is, the lot, and the house. */
export function detailsBody(d: Draft, now: Date = new Date()): { body: PropertyBody } | { problems: Problem[] } {
  const problems: Problem[] = [];
  const add = (field: FieldKey, message: string) => problems.push({ field, message });

  const address = d.address.trim().replace(/\s+/g, " ");
  if (address === "") add("address", "Enter the address.");
  else if (address.length > MAX_ADDRESS) add("address", `Address: ${MAX_ADDRESS} characters or fewer.`);
  if (d.community === "") add("community", "Choose a community.");

  const postal = d.postalCode.replace(/[\s-]/g, "").toUpperCase();
  if (postal !== "" && !/^[A-Z]\d[A-Z]\d[A-Z]\d$/.test(postal)) add("postalCode", "Postal looks like V0N 1V5.");

  const pidText = d.pid.trim();
  const pidDigits = pidText.replace(/\D/g, "");
  if (pidText !== "" && (!/^[\d\s-]+$/.test(pidText) || pidDigits.length !== 9)) add("pid", "PID is nine digits.");

  let lot: number | null = null;
  const lotText = d.lotValue.trim().replace(/,/g, "");
  if (lotText !== "") {
    const value = Number(lotText);
    if (!/^\d+(\.\d+)?$/.test(lotText) || value <= 0) {
      add("lot", "Lot: number above zero.");
    } else {
      lot = lotToSqft(value, d.lotUnit);
      if (lot < 1 || lot > 100_000_000) {
        add("lot", "Lot: out of range.");
        lot = null;
      }
    }
  }
  const frontage = whole(d.lotFrontage, "Frontage", 1, 100_000);
  if (typeof frontage === "string") add("lotFrontage", frontage);
  const depth = whole(d.lotDepth, "Depth", 1, 100_000);
  if (typeof depth === "string") add("lotDepth", depth);

  const bedrooms = whole(d.bedrooms, "Beds", 0, 30);
  if (typeof bedrooms === "string") add("bedrooms", bedrooms);

  let bathrooms: number | null = null;
  const bathText = d.bathrooms.trim();
  if (bathText !== "") {
    const b = Number(bathText);
    if (!/^\d+(\.\d+)?$/.test(bathText) || b > 30 || (b * 2) % 1 !== 0) add("bathrooms", "Baths: 0 to 30, in steps of .5.");
    else bathrooms = b;
  }

  const floorArea = whole(d.floorArea, "Floor", 1, 100_000);
  if (typeof floorArea === "string") add("floorArea", floorArea);

  const latest = currentYear(now) + 1;
  const yearBuilt = whole(d.yearBuilt, "Built", 1800, latest, String);
  if (typeof yearBuilt === "string") add("yearBuilt", yearBuilt);

  if (problems.length > 0) return { problems };
  return {
    body: {
      address,
      community: d.community,
      postal_code: postal === "" ? null : `${postal.slice(0, 3)} ${postal.slice(3)}`,
      pid: pidText === "" ? null : `${pidDigits.slice(0, 3)}-${pidDigits.slice(3, 6)}-${pidDigits.slice(6)}`,
      lot_size_sqft: lot,
      lot_frontage_ft: frontage as number | null,
      lot_depth_ft: depth as number | null,
      bedrooms: bedrooms as number | null,
      bathrooms,
      floor_area_sqft: floorArea as number | null,
      year_built: yearBuilt as number | null,
    },
  };
}

/** Whole dollars from what was typed ("$949,000"). Blank is "none shown". A string is a problem. */
function price(text: string): number | null | string {
  const clean = text.trim().replace(/[$,\s]/g, "");
  if (clean === "") return null;
  const n = Number(clean);
  if (!/^\d+$/.test(clean) || n < 1 || n > MAX_ASKING_PRICE) return "Price: whole dollars above zero.";
  return n;
}

interface ObservationFields {
  status: string;
  askingPrice: string;
  observedOn: string;
  sourceName: string;
  sourceUrl: string;
  note: string;
}

/** Reads what was seen on a listing on a day: the status, the asking price and where it was seen. */
export function observationBody(
  f: ObservationFields,
  today: Date = new Date(),
): { body: ObservationBody } | { problems: Problem[] } {
  const problems: Problem[] = [];
  const add = (field: FieldKey, message: string) => problems.push({ field, message });

  if (f.status === "") add("listingStatus", "Choose a status.");
  else if (!STATUS_OPTIONS.some((s) => s.value === f.status)) add("listingStatus", "Choose a listed status.");
  const askingPrice = price(f.askingPrice);
  if (typeof askingPrice === "string") add("askingPrice", askingPrice);

  const observedOn = f.observedOn.trim();
  if (observedOn === "") add("observedOn", "Enter the day.");
  else {
    const bad = dayProblem(observedOn, today);
    if (bad) add("observedOn", bad);
  }
  const sourceName = f.sourceName.trim().replace(/\s+/g, " ");
  if (sourceName === "") add("sourceName", "Enter the source.");
  else if (sourceName.length > MAX_SOURCE_NAME) add("sourceName", `Source: ${MAX_SOURCE_NAME} characters or fewer.`);
  const url = f.sourceUrl.trim();
  if (url !== "" && !isWebAddress(url)) add("sourceUrl", "Link must start with http:// or https://.");
  const note = f.note.trim().replace(/\s+/g, " ");
  if (note.length > MAX_OBSERVATION_NOTE) add("observationNote", `Note: ${MAX_OBSERVATION_NOTE} characters or fewer.`);

  if (problems.length > 0) return { problems };
  return {
    body: {
      observed_on: observedOn,
      status: f.status,
      asking_price: askingPrice as number | null,
      source_name: sourceName,
      source_url: url === "" ? null : url,
      note: note === "" ? null : note,
    },
  };
}

/** A listing number as the server stores it, or a problem. Blank means the listing has none. */
export function listingNumberOf(text: string): { number: string | null } | { problem: Problem } {
  const n = text.trim().toUpperCase();
  if (n === "") return { number: null };
  if (n.length > MAX_LISTING_NUMBER || !/^[A-Z0-9-]+$/.test(n)) {
    return { problem: { field: "listingNumber", message: `MLS # is letters and digits, up to ${MAX_LISTING_NUMBER}.` } };
  }
  return { number: n };
}

interface NoteFields {
  kind: NoteKind;
  note: string;
  sourceName: string;
  observedOn: string;
  linkLabel: string;
  linkUrl: string;
}

/**
 * Reads the note or link part of a form. For a source note, `note` is the text and the link is
 * optional. For a reference, `linkLabel` and `linkUrl` are both required.
 */
export function noteBody(f: NoteFields, today: Date = new Date()): { body: NoteBody } | { problems: Problem[] } {
  const problems: Problem[] = [];
  const add = (field: FieldKey, message: string) => problems.push({ field, message });
  const note = f.note.trim();
  const sourceName = f.sourceName.trim().replace(/\s+/g, " ");
  const observedOn = f.observedOn.trim();
  const label = f.linkLabel.trim().replace(/\s+/g, " ");
  const url = f.linkUrl.trim();

  if (f.kind === "reference") {
    if (label === "") add("linkLabel", "Name the link.");
    else if (label.length > MAX_LABEL) add("linkLabel", `Label: ${MAX_LABEL} characters or fewer.`);
    if (url === "") add("linkUrl", "Enter the link address.");
    else if (!isWebAddress(url)) add("linkUrl", "Link must start with http:// or https://.");
  } else {
    if (note === "") add("note", "Write the note.");
    else if (note.length > MAX_NOTE) add("note", `Note: ${MAX_NOTE} characters or fewer.`);
    if (url !== "" && !isWebAddress(url)) add("linkUrl", "Link must start with http:// or https://.");
  }
  if (sourceName.length > MAX_SOURCE_NAME) add("sourceName", `Source: ${MAX_SOURCE_NAME} characters or fewer.`);
  if (observedOn !== "") {
    const bad = dayProblem(observedOn, today);
    if (bad) add("observedOn", bad);
  }
  if (problems.length > 0) return { problems };

  return {
    body: {
      kind: f.kind,
      body: f.kind === "reference" ? label : note,
      url: url === "" ? null : url,
      source_name: sourceName === "" ? null : sourceName,
      observed_on: observedOn === "" ? null : observedOn,
    },
  };
}

/**
 * The whole "add a property" form: the property's own details, the note that says where they came
 * from, and, if one was seen, the listing, which is its own record mapped to the property. The
 * source, day and link are shared by the note and the listing's first sighting.
 */
export function newPropertyBody(d: Draft, now: Date = new Date()): { body: NewPropertyBody } | { problems: Problem[] } {
  const details = detailsBody(d, now);
  const problems: Problem[] = "problems" in details ? [...details.problems] : [];
  const notes: NoteBody[] = [];
  const listings: NewPropertyBody["listings"] = [];

  const wroteNote = d.note.trim() !== "";
  const wroteListing = d.listingNumber.trim() !== "" || d.listingStatus !== "" || d.askingPrice.trim() !== "";
  const wroteSource = d.sourceName.trim() !== "" || d.observedOn.trim() !== "" || d.sourceUrl.trim() !== "";

  if (!wroteNote && !wroteListing && wroteSource) {
    problems.push({ field: "note", message: "Add a note or a listing, or clear source, day and link." });
  }
  if (wroteNote) {
    const read = noteBody(
      { kind: "source_note", note: d.note, sourceName: d.sourceName, observedOn: d.observedOn, linkLabel: "", linkUrl: d.sourceUrl },
      now,
    );
    if ("problems" in read) {
      // A bad link is reported once, against the field it was typed in.
      problems.push(...read.problems.map((p) => (p.field === "linkUrl" ? { ...p, field: "sourceUrl" as const } : p)));
    } else {
      notes.push(read.body);
    }
  }
  if (wroteListing) {
    const number = listingNumberOf(d.listingNumber);
    if ("problem" in number) problems.push(number.problem);
    const read = observationBody(
      {
        status: d.listingStatus,
        askingPrice: d.askingPrice,
        observedOn: d.observedOn,
        sourceName: d.sourceName,
        sourceUrl: d.sourceUrl,
        note: "",
      },
      now,
    );
    if ("problems" in read) {
      // The note already reported a bad day, source or link of its own; do not repeat it.
      const seen = new Set(problems.map((p) => `${p.field}:${p.message}`));
      problems.push(...read.problems.filter((p) => !seen.has(`${p.field}:${p.message}`)));
    } else if (!("problem" in number)) {
      listings.push({ listing_number: number.number, observation: read.body });
    }
  }

  if ("problems" in details || problems.length > 0) return { problems };
  return { body: { ...details.body, notes, listings } };
}

// ---- describing history ----------------------------------------------------------------------

/** One history entry: a one-word label and, for a change, "before \u2192 after". */
export function describeChange(c: PropertyChange): { what: string; detail: string | null } {
  switch (c.action) {
    case "created":
      return { what: "Created", detail: null };
    case "archived":
      return { what: "Archived", detail: c.reason === "" ? null : c.reason };
    case "restored":
      return { what: "Restored", detail: null };
    default:
      return { what: c.field_label, detail: `${c.old_text ?? NONE} \u2192 ${c.new_text ?? NONE}` };
  }
}

export type Tone = "first" | "same" | "down" | "up" | "status" | "relist" | "differ";

function firstSighting(o: Observation): string {
  return o.asking_price === null ? o.status_label : `${o.status_label} \u00b7 ${formatPrice(o.asking_price)}`;
}

function percentText(percent: number): string {
  return `${percent < 0 ? "\u2212" : "+"}${Math.abs(percent).toFixed(1)}%`;
}

/**
 * "before \u2192 after" for a price, with the percentage only when both prices are known. A price
 * that is not known on either side is a dash, never zero, and has no percentage. Null when there
 * is no price on either side.
 */
function priceMove(e: HistoryEvent): string | null {
  if (e.from_price === null && e.to_price === null) return null;
  if (e.change_dollars === 0) return `Same price ${formatPrice(e.to_price)}`;
  const pct = e.change_percent === null ? "" : ` (${percentText(e.change_percent)})`;
  return `${formatPrice(e.from_price)} \u2192 ${formatPrice(e.to_price)}${pct}`;
}

function withTail(head: string, tail: string | null): string {
  return tail === null ? head : `${head} \u00b7 ${tail}`;
}

function describeEvent(e: HistoryEvent, o: Observation): { text: string; tone: Tone } {
  switch (e.kind) {
    case "first_seen":
      return { text: firstSighting(o), tone: "first" };
    case "unchanged":
      return { text: "No change", tone: "same" };
    case "price_cut":
      return { text: priceMove(e) ?? NONE, tone: "down" };
    case "price_raised":
      return { text: priceMove(e) ?? NONE, tone: "up" };
    case "price_shown":
    case "price_blank":
      return { text: priceMove(e) ?? NONE, tone: "status" };
    case "status_changed":
      return {
        text: `${e.from_status_label ?? NONE} \u2192 ${e.to_status_label ?? NONE}`,
        tone: "status",
      };
    case "relisted":
      return { text: withTail("Relisted", priceMove(e)), tone: "relist" };
    case "new_listing":
      return { text: withTail("New listing", priceMove(e)), tone: "relist" };
    case "listed_after_sale":
      return { text: "Listed after sale", tone: "relist" };
    case "sources_differ": {
      const parts: string[] = [];
      if (e.from_status !== e.to_status) parts.push(`${e.to_status_label ?? NONE} vs ${e.from_status_label ?? NONE}`);
      if (e.from_price !== e.to_price) parts.push(`${formatPrice(e.to_price)} vs ${formatPrice(e.from_price)}`);
      const other = o.compared_with?.source_name ?? "another source";
      return { text: withTail(`Differs from ${other}`, parts.join(" \u00b7 ") || null), tone: "differ" };
    }
    default:
      // A kind this version does not know is shown as seen, never guessed at.
      return { text: firstSighting(o), tone: "first" };
  }
}

/** The earlier listing a relisting follows, in a few words: "After R1 expired Sep 1, 2026". */
function describeEarlier(e: HistoryEvent): string | null {
  const earlier = e.earlier;
  if (earlier === null) return null;
  const which = earlier.listing_number ?? "the earlier listing";
  const status = earlier.status_label.toLowerCase();
  const day = formatDay(earlier.last_seen_on);
  return e.kind === "new_listing" ? `${which} last seen ${status} ${day}` : `After ${which} ${status} ${day}`;
}

/**
 * What one sighting of a listing shows, read from the events the server worked out for it (see
 * core/src/history.rs). `tone` picks the arrow and colour: a price drop is green and a rise is
 * red, as they are for someone buying. `detail` says which earlier sighting a change is against,
 * or which listing a relisting follows. A change is only known to be between two days someone
 * looked, so it is dated "Since" the earlier day and never more precisely. A sighting the server
 * sent no events for is shown as seen, not as a change.
 */
export function describeObservation(o: Observation): { text: string; tone: Tone; detail: string | null } {
  if (o.events.length === 0) return { text: firstSighting(o), tone: "first", detail: null };

  const described = o.events.map((e) => describeEvent(e, o));
  const tone = described.find((d) => d.tone === "down" || d.tone === "up")?.tone ?? described[0]?.tone ?? "first";
  const text = described.map((d) => d.text).join(" \u00b7 ");

  const listingEvent = o.events.find((e) => e.earlier !== null);
  if (listingEvent) return { text, tone, detail: describeEarlier(listingEvent) };

  const against = o.compared_with;
  const isChange = o.events.some((e) => e.kind !== "first_seen" && e.kind !== "unchanged" && e.kind !== "sources_differ");
  if (against === null || !isChange) return { text, tone, detail: null };
  const sameSource = against.source_name.trim().toLowerCase() === o.source_name.trim().toLowerCase();
  const since = `Since ${formatDay(against.observed_on)}`;
  return { text, tone, detail: sameSource ? since : `${since} \u00b7 ${against.source_name}` };
}

export function kindLabel(kind: string): string {
  return kind === "reference" ? "Link" : "Note";
}
