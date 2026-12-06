// SYNTHETIC DATA. Every number and every second source in this file is invented, to exercise
// the comparison display before a real second source exists. Nothing here may ever be loaded by
// the app itself: it is imported only by tests and by the design preview.

import type { CompareEntry, CompareGroup, CompareScope, SourcesComparison } from "../types";

export const PTT = "BC Property Transfer Tax (municipal monthly)";

export const scope = (over: Partial<CompareScope> = {}): CompareScope => ({
  measure: "sales_volume",
  unit: "registered transactions",
  price_meaning: "not_a_price",
  scope_code: "single_family_any_lot",
  scope_label: "Single-family residential (Class 1), any lot size",
  period_basis: "registration_month",
  period_label: "2025",
  geography_kind: "community",
  geography_label: "Town of Gibsons",
  ...over,
});

export const entry = (over: Partial<CompareEntry> = {}): CompareEntry => ({
  source_id: "bc-ptt",
  source_name: PTT,
  source_url: "https://catalogue.data.gov.bc.ca/dataset/property-transfer-tax-data-2026",
  trust_label: "Highly trusted (BC government source)",
  collection_method: "automated",
  metric_key: "ptt.res_1fam",
  metric_label: "Single-family residential transactions",
  value: 36,
  collected_at: "2026-12-05T17:00:00Z",
  freshness: "fresh",
  age_days: 2,
  left_out: null,
  ...over,
});

const community = "Gibsons, BC";

/** What the app shows today: one source, four counts of different scope. */
export const onlyPtt: SourcesComparison = {
  measure: "sales_volume",
  measure_name: "Sales volume",
  measure_kind: "Completed sales, counted",
  sources: [PTT],
  has_comparable: false,
  mismatches: [],
  groups: [
    { scope: scope(), entries: [entry()], variance: null, variance_note: null },
    {
      scope: scope({ scope_code: "all_property_types", scope_label: "All property types" }),
      entries: [entry({ metric_key: "ptt.all_classes", metric_label: "All registered transactions", value: 119 })],
      variance: null,
      variance_note: null,
    },
  ],
};

const variance = {
  lowest: { source_name: PTT, value: 36 },
  highest: { source_name: "Another Registry", value: 42 },
  spread: 6,
  percent_of_lowest: 16.666666,
  unit: "registered transactions",
  sources: 2,
  definition:
    "The spread is the highest value minus the lowest, in the same unit as the values. The percentage is that spread as a share of the lowest value. It shows how far apart the sources are. It is not a corrected or preferred value.",
};

export const anotherRegistry = entry({
  source_id: "another-registry",
  source_name: "Another Registry",
  source_url: "https://example.test/registry",
  trust_label: "Questionable (set by the owner on 2026-12-05)",
  collection_method: "manual",
  metric_key: "another.single_family",
  metric_label: "Single-family transfers",
  value: 42,
  age_days: 9,
  freshness: "current",
});

/** Two sources reporting the identical thing. */
export const twoAgree: SourcesComparison = {
  ...onlyPtt,
  sources: ["Another Registry", PTT],
  has_comparable: true,
  groups: [
    {
      scope: scope(),
      entries: [anotherRegistry, entry()],
      variance,
      variance_note: null,
    } satisfies CompareGroup,
  ],
};

/** Two sources that look alike but cannot be compared. */
export const notComparable: SourcesComparison = {
  ...onlyPtt,
  sources: ["MLS Board", PTT],
  has_comparable: false,
  groups: [
    { scope: scope(), entries: [entry()], variance: null, variance_note: null },
    {
      scope: scope({
        scope_code: "detached_any_lot",
        scope_label: "Detached homes, any lot size",
        unit: "sales",
        period_basis: "contract_month",
      }),
      entries: [
        entry({
          source_id: "mls-board",
          source_name: "MLS Board",
          trust_label: "Trusted",
          collection_method: "manual",
          metric_key: "mls.sales",
          metric_label: "Detached sales",
          value: 61,
        }),
      ],
      variance: null,
      variance_note: null,
    },
  ],
  mismatches: [
    {
      first: {
        source_name: "BC Property Transfer Tax (municipal monthly)",
        metric_label: "Single-family residential transactions",
        scope_label: "Single-family residential (Class 1), any lot size",
      },
      second: { source_name: "MLS Board", metric_label: "Detached sales", scope_label: "Detached homes, any lot size" },
      reasons: [
        "They count different things: BC Property Transfer Tax (municipal monthly) reports Single-family residential (Class 1), any lot size; MLS Board reports Detached homes, any lot size.",
        "They use different units: BC Property Transfer Tax (municipal monthly) reports registered transactions; MLS Board reports sales.",
        "They date each figure differently: BC Property Transfer Tax (municipal monthly) by the month a transfer was registered; MLS Board by the month a sale was agreed. The same month is not the same set of events.",
      ],
    },
  ],
};

/** Three sources, one of them stale and one with no value. */
export const mixed: SourcesComparison = {
  ...onlyPtt,
  sources: ["Another Registry", "Third Registry", "Fourth Registry", PTT],
  has_comparable: true,
  groups: [
    {
      scope: scope(),
      entries: [
        anotherRegistry,
        entry({
          source_id: "fourth",
          source_name: "Fourth Registry",
          value: null,
          left_out: "Not available, so it is left out of the difference.",
          trust_label: "Questionable",
          collection_method: "imported",
          age_days: 3,
          freshness: "fresh",
        }),
        entry(),
        entry({
          source_id: "third",
          source_name: "Third Registry",
          value: 90,
          age_days: 200,
          freshness: "stale",
          left_out: "Stale (collected over 90 days ago), so it is left out of the difference.",
          trust_label: "Questionable",
          collection_method: "imported",
        }),
      ].sort((a, b) => a.source_name.localeCompare(b.source_name)),
      variance,
      variance_note: null,
    },
  ],
};

export const community_name = community;
