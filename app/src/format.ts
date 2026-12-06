/** Vancouver is the product's reference time zone (the weekly scan follows it). */
export const VANCOUVER = "America/Vancouver";

// No zone abbreviation is shown. British Columbia adopted permanent daylight time on
// 2026-11-01 and renamed its zone "Pacific time"; browsers and operating systems disagree about
// whether to print PST, PDT or PT for it, so the label is written out instead.
const dateTime = new Intl.DateTimeFormat("en-CA", {
  timeZone: VANCOUVER,
  weekday: "short",
  year: "numeric",
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});

/** For example "Sun, Dec 6, 2026, 8:00 a.m. Pacific time". Returns the input when it is not a date. */
export function formatVancouver(iso: string | null | undefined): string {
  if (!iso) return "Never";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return `${dateTime.format(date)} Pacific time`;
}

export type RunStatus = "running" | "completed" | "failed" | "interrupted" | string;

/** Plain-language status. Colour is never the only signal. */
export function runStatusLabel(status: RunStatus, late: boolean): string {
  const base =
    status === "completed"
      ? "Finished"
      : status === "failed"
        ? "Failed"
        : status === "interrupted"
          ? "Stopped early"
          : status === "running"
            ? "Running"
            : status;
  return late ? `${base}, ran late` : base;
}

export function triggerLabel(trigger: string): string {
  switch (trigger) {
    case "scheduled":
      return "On schedule";
    case "catch-up":
      return "Caught up after a missed slot";
    case "manual":
      return "Started by hand";
    default:
      return trigger;
  }
}

/** Splits a textarea into trimmed, non-empty lines. */
export function splitLines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

/** Parses a port field. Returns NaN for anything that is not a whole number. */
export function parsePort(text: string): number {
  const trimmed = text.trim();
  return /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
}

/** A count with thousands separators, or a plain statement that it cannot be given. */
export function formatCount(value: number | null | undefined): string {
  return value === null || value === undefined ? "Not available" : value.toLocaleString("en-CA");
}

/** The status style for a freshness grade. The grade is always written out beside the style. */
export function freshnessStyle(grade: string): string {
  switch (grade) {
    case "fresh":
    case "current":
      return "is-good";
    case "aging":
      return "is-wait";
    default:
      return "is-bad";
  }
}

export function yesNo(value: boolean): string {
  return value ? "Allowed" : "Not allowed";
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} bytes`;
  return `${(bytes / 1024).toLocaleString("en-CA", { maximumFractionDigits: 0 })} KB`;
}
