import { type Tone, describeChange, describeObservation, formatDay, kindLabel } from "./property";
import type { AlertEntry, AlertItem, AlertKind, AlertSettings, PropertyDetail, PropertySummary } from "./types";

// Alerts are queued on the server for one profile. A profile is a self-selected name, so who made
// a change is attribution and not identity. Every sighting is what a person or a feed saw on a
// day, so nothing here says a change is confirmed.

/** What one alert says: its types in a few words, then what the sighting showed. */
export interface AlertSaid {
  /** For example "Price cut" or "Status change \u00b7 Price cut". */
  heading: string;
  /** What the sighting showed. Null for a new property, which has no sighting. */
  text: string | null;
  tone: Tone;
  /** Which earlier sighting a change is against, or which listing a relisting follows. */
  detail: string | null;
}

export function alertSaid(e: AlertEntry): AlertSaid {
  const heading = e.kind_labels.join(" \u00b7 ");
  if (e.observation === null) return { heading, text: null, tone: "first", detail: null };
  const said = describeObservation(e.observation);
  return { heading, text: said.text, tone: said.tone, detail: said.detail };
}

/** The day the sighting was seen and where, for example "Seen Dec 5, 2026 \u00b7 Zealty". */
export function alertSeen(e: AlertEntry): string | null {
  const o = e.observation;
  return o === null ? null : `Seen ${formatDay(o.observed_on)} \u00b7 ${o.source_name}`;
}

/**
 * The heading of what the list shows: every type that happened, once each. A daily summary adds
 * how many alerts it holds, so a long day reads as one thing with a size.
 */
export function itemHeading(a: AlertItem): { heading: string; updates: string | null } {
  return {
    heading: a.kind_labels.join(" \u00b7 "),
    updates: a.entries.length > 1 ? `${a.entries.length} updates` : null,
  };
}

/** The words for how often a profile hears. */
export function frequencyLabel(frequency: string): string {
  return frequency === "daily" ? "One summary per property per day" : "Each change";
}

/** One thing recorded by someone else since a profile last opened a property. */
export interface SinceItem {
  key: string;
  /** When it was recorded (not the day a sighting was seen). */
  at: string;
  /** The profile that recorded it. Null for a file or a feed. */
  by: string | null;
  text: string;
  detail: string | null;
}

const NOTE_PREVIEW = 80;

function preview(text: string): string {
  const one = text.replace(/\s+/g, " ").trim();
  return one.length <= NOTE_PREVIEW ? one : `${one.slice(0, NOTE_PREVIEW - 1).trimEnd()}\u2026`;
}

/**
 * What others recorded on a property after `since`: sightings, notes, and changes to its details,
 * newest first. The profile's own entries are left out, and so is the creation of the record. The
 * time compared is when each was recorded, so a sighting typed in late still counts, however old
 * the day it shows.
 */
export function changesSince(detail: PropertyDetail, since: string, me: string): SinceItem[] {
  const items: SinceItem[] = [];

  for (const listing of detail.listings) {
    const number = listing.listing_number ?? "No MLS #";
    for (const o of listing.observations) {
      if (o.created_at <= since || o.created_by === me) continue;
      const said = describeObservation(o);
      items.push({ key: `o${o.id}`, at: o.created_at, by: o.created_by, text: `${number} \u00b7 ${said.text}`, detail: said.detail });
    }
  }
  for (const n of detail.notes) {
    if (n.created_at <= since || n.created_by === me) continue;
    items.push({ key: `n${n.id}`, at: n.created_at, by: n.created_by, text: `${kindLabel(n.kind)} \u00b7 ${preview(n.body)}`, detail: null });
  }
  for (const c of detail.changes) {
    if (c.action === "created" || c.at <= since || c.profile_id === me) continue;
    const said = describeChange(c);
    items.push({ key: `c${c.id}`, at: c.at, by: c.profile_id, text: said.detail ? `${said.what} ${said.detail}` : said.what, detail: null });
  }

  return items.sort((a, b) => (a.at < b.at ? 1 : a.at > b.at ? -1 : 0));
}

/**
 * A short mark for a property in a list: "New" for one this profile has never opened, or how many
 * things others recorded since it last did. Null when nothing is new, or when no profile is known.
 */
export function newMark(p: Pick<PropertySummary, "last_viewed_at" | "unseen">): string | null {
  if (p.last_viewed_at === undefined) return null;
  if (p.last_viewed_at === null) return "New";
  const n = p.unseen ?? 0;
  return n > 0 ? `${n} new` : null;
}

/** Counts for the alerts badge: nothing at all rather than "0". */
export function unreadLabel(unread: number): string | null {
  if (unread <= 0) return null;
  return unread > 99 ? "99+" : String(unread);
}

export function kindsFor(settings: AlertSettings, scope: "all" | "property"): AlertKind[] {
  return settings.kinds.filter((k) => scope === "all" || k.per_property);
}

/** The text a property row shows for how its alerts are set. */
export function modeLabel(mode: string): string {
  return mode === "custom" ? "Choose" : mode === "off" ? "Off" : "My defaults";
}

