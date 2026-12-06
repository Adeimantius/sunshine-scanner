// Logic behind the source-rules form: what the user has changed, what that will do, and what to
// send. Kept apart from the component so it can be tested without a browser.

import type { Profile, Source, SourceChange } from "./types";

export type Status = "approved" | "unverified" | "excluded";
export type TrustClass = "highly_trusted" | "trusted" | "questionable";
export type UseField = "allow_automated_retrieval" | "allow_retention" | "allow_display" | "allow_export";

export interface Draft {
  status: Status;
  trust_class: TrustClass;
  allow_automated_retrieval: boolean;
  allow_retention: boolean;
  allow_display: boolean;
  allow_export: boolean;
}

export const STATUS_OPTIONS: { value: Status; label: string; help: string }[] = [
  { value: "approved", label: "Approved", help: "The app may use this source within the rules below." },
  { value: "unverified", label: "Unverified", help: "Not yet checked. The app will not use it." },
  { value: "excluded", label: "Excluded", help: "Ruled out. The app will not use it." },
];

export const TRUST_OPTIONS: { value: TrustClass; label: string }[] = [
  { value: "highly_trusted", label: "Highly trusted" },
  { value: "trusted", label: "Trusted" },
  { value: "questionable", label: "Questionable" },
];

export const USES: { field: UseField; label: string; help: string }[] = [
  {
    field: "allow_automated_retrieval",
    label: "Collect it automatically",
    help: "The weekly scan and \u201cCheck for new data\u201d may contact this source.",
  },
  {
    field: "allow_retention",
    label: "Keep a local copy",
    help: "New data may be imported and stored on this computer.",
  },
  { field: "allow_display", label: "Show it in the app", help: "The Market page may show this source\u2019s figures." },
  {
    field: "allow_export",
    label: "Include it in exports and reports",
    help: "Files you share may contain this source\u2019s data.",
  },
];

export const MAX_REASON = 300;

export function draftFrom(source: Source): Draft {
  return {
    status: (["approved", "unverified", "excluded"].includes(source.status) ? source.status : "unverified") as Status,
    trust_class: (["highly_trusted", "trusted", "questionable"].includes(source.trust_class)
      ? source.trust_class
      : "questionable") as TrustClass,
    allow_automated_retrieval: source.allow_automated_retrieval,
    allow_retention: source.allow_retention,
    allow_display: source.allow_display,
    allow_export: source.allow_export,
  };
}

export interface Pending {
  field: keyof Draft;
  label: string;
  from: string;
  to: string;
  /** Approves the source or allows a use that was off: the moment the licence terms matter. */
  loosens: boolean;
}

const allowed = (b: boolean) => (b ? "Allowed" : "Not allowed");
const statusLabel = (s: string) => STATUS_OPTIONS.find((o) => o.value === s)?.label ?? s;
const trustLabel = (t: string) => TRUST_OPTIONS.find((o) => o.value === t)?.label ?? t;

export function pendingChanges(source: Source, draft: Draft): Pending[] {
  const now = draftFrom(source);
  const out: Pending[] = [];
  if (draft.status !== now.status) {
    out.push({
      field: "status",
      label: "Approval",
      from: statusLabel(now.status),
      to: statusLabel(draft.status),
      loosens: draft.status === "approved",
    });
  }
  if (draft.trust_class !== now.trust_class) {
    out.push({
      field: "trust_class",
      label: "Trust",
      from: trustLabel(now.trust_class),
      to: trustLabel(draft.trust_class),
      loosens: false,
    });
  }
  for (const use of USES) {
    if (draft[use.field] !== now[use.field]) {
      out.push({
        field: use.field,
        label: use.label,
        from: allowed(now[use.field]),
        to: allowed(draft[use.field]),
        loosens: draft[use.field],
      });
    }
  }
  return out;
}

/** What the draft will mean for the app, in plain words, whatever the source. */
export function consequences(draft: Draft): string[] {
  const out: string[] = [];
  if (draft.status !== "approved") {
    out.push(
      "The app will not collect, keep or show this source\u2019s data. Values already stored stay on this computer and are not shown.",
    );
    return out;
  }
  if (!draft.allow_automated_retrieval)
    out.push("The weekly scan and \u201cCheck for new data\u201d will not contact this source.");
  if (!draft.allow_retention) {
    out.push(
      "New data will not be imported, and stored values will not be shown. They stay on this computer until you remove them by hand.",
    );
  }
  if (!draft.allow_display) out.push("The Market page will not show this source\u2019s figures.");
  if (!draft.allow_export) out.push("Exports and reports will leave this source\u2019s data out.");
  return out;
}

export type ReasonProblem = "empty" | "too_long" | null;

export function reasonProblem(reason: string): ReasonProblem {
  const t = reason.trim();
  if (t.length === 0) return "empty";
  return [...t].length > MAX_REASON ? "too_long" : null;
}

/** Only the fields that changed are sent, so the server records exactly what the user changed. */
export function updateBody(
  source: Source,
  draft: Draft,
  reason: string,
  reviewedTerms: boolean,
): Record<string, unknown> {
  const body: Record<string, unknown> = { reason: reason.trim(), reviewed_terms: reviewedTerms };
  for (const p of pendingChanges(source, draft)) body[p.field] = draft[p.field];
  return body;
}

/** "Alex" for a known profile. The name is a label, so history says it was a selected profile. */
export function whoLabel(profileId: string | null, profiles: Profile[]): string {
  if (profileId === null) return "the app";
  return profiles.find((p) => p.id === profileId)?.name ?? "A profile that no longer exists";
}

export function describeChange(c: SourceChange): string {
  return c.old_text === null
    ? `${c.field_label}: ${c.new_text}`
    : `${c.field_label}: ${c.old_text} \u2192 ${c.new_text}`;
}
