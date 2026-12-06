export interface Profile {
  id: string;
  name: string;
}

export interface Session {
  app: string;
  profiles: Profile[];
  /** True when this browser is on the computer that runs the app. */
  is_local: boolean;
}

/** Asking-side, benchmark and sold-side figures are drawn differently so they never look alike. */
export type MeasureFamily = "benchmark" | "asking" | "sold";

export interface Measure {
  id: string;
  name: string;
  family: MeasureFamily;
  kind_label: string;
  /** `proxy` means data exists but measures something broader or different than the measure. */
  status: "unavailable" | "proxy" | "available";
  reason: string;
}

export interface CommunityRef {
  id: string;
  name: string;
  has_series: boolean;
}

/** A count, or null when it cannot be given (a gap, or a value the publisher withheld). */
export interface Totals {
  single_family: number | null;
  acreage: number | null;
  unknown_type: number | null;
  all_classes: number | null;
}

export interface AnnualRow {
  year: number;
  /** `2025`, or `January to October 2026` for a year to date. */
  label: string;
  is_partial: boolean;
  coverage: string;
  months_published: number;
  missing_months: number[];
  withheld_values: number;
  totals: Totals;
  /** January to the newest month, for every year, so years can be compared like for like. */
  through: Totals | null;
}

export interface Change {
  amount: number | null;
  /** Absent for small counts, where a percentage would mislead. */
  percent: number | null;
}

export interface Changes {
  single_family: Change;
  acreage: Change;
  unknown_type: Change;
  all_classes: Change;
}

export interface Reading {
  year: number;
  label: string;
  is_partial: boolean;
  is_latest: boolean;
  totals: Totals;
  comparison: { label: string; prior: Totals; changes: Changes } | null;
}

export interface RefreshInfo {
  last_attempt_at: string | null;
  last_attempt_status: "completed" | "failed" | null;
  last_attempt_message: string | null;
  last_success_collected_at: string | null;
}

export interface Comparison {
  current_label: string;
  prior_label: string;
  current: Totals;
  prior: Totals;
}

export type FreshnessClass = "fresh" | "current" | "aging" | "stale";

export interface FreshnessInfo {
  label: string;
  class: FreshnessClass;
  age_days: number;
  age_text: string;
  collected_at: string;
}

export interface MetricInfo {
  key: string;
  label: string;
  scope: string;
  caveat: string;
}

export interface SalesVolume {
  source: {
    name: string;
    url: string;
    licence_name: string;
    licence_url: string;
    trust_level: string;
    collection_method: string;
  };
  /** Where the numbers apply. A `regional` series must be labelled so under a community. */
  geography: { kind: "community" | "regional"; label: string };
  metrics: MetricInfo[];
  reading: Reading;
  rows: AnnualRow[];
  comparison: Comparison | null;
  through_label: string | null;
  refresh: RefreshInfo;
  latest_period: string;
  latest_period_label: string;
  freshness: FreshnessInfo | null;
  meaning: string;
}

export interface Periods {
  /** Years the data covers, newest first. */
  years: number[];
  latest_year: number | null;
  selected_year: number | null;
  requested_year: number | null;
}

export interface Dashboard {
  community: { id: string; name: string; is_default: boolean; note: string };
  communities: CommunityRef[];
  periods: Periods;
  measures: Measure[];
  sales_volume: SalesVolume | null;
  comparisons: SourcesComparison[];
  attributions: { source: string; text: string; url: string }[];
  notes: string[];
}

export interface Source {
  id: string;
  name: string;
  provider: string;
  source_url: string;
  licence_name: string;
  licence_url: string;
  attribution: string;
  access_method: string;
  cost: string;
  trust_class: "highly_trusted" | "trusted" | "questionable" | string;
  trust_basis: string;
  /** The class and its basis, as shown beside values. */
  trust_level: string;
  refresh_cadence: string;
  caveats: string;
  status: "approved" | "unverified" | "excluded" | string;
  allow_automated_retrieval: boolean;
  allow_retention: boolean;
  allow_display: boolean;
  allow_export: boolean;
  updated_at: string;
}

/** One entry in a source's history. Names are resolved from the profile id when shown. */
export interface SourceChange {
  id: number;
  source_id: string;
  at: string;
  profile_id: string | null;
  field: string;
  field_label: string;
  old_text: string | null;
  new_text: string;
  reason: string;
}

export interface SourceStatus {
  changes: SourceChange[];
  source: Source;
  freshness: FreshnessInfo | null;
  latest_period: string | null;
  latest_period_label: string | null;
  last_check: string | null;
}

export interface ImportFile {
  source_file: string;
  resource_url: string;
  resource_modified: string;
  retrieved_at: string;
  bytes: number;
  sha256: string;
  rows_in_file: number;
  rows_used: number;
}

export interface ImportRecord {
  id: number;
  source_id: string;
  origin: string;
  started_at: string;
  status: "completed" | "failed" | string;
  data_retrieved_at: string | null;
  latest_period: string | null;
  rows_read: number;
  values_new: number;
  values_revised: number;
  values_unchanged: number;
  values_withheld: number;
  message: string;
  details: string;
  files: ImportFile[];
}

export interface ScanRun {
  id: number;
  scheduled_for: string | null;
  trigger: "scheduled" | "catch-up" | "manual" | string;
  started_at: string;
  finished_at: string | null;
  status: "running" | "completed" | "failed" | "interrupted" | string;
  late: boolean;
  message: string;
}

export interface DataStatus {
  schedule: { description: string; time_zone: string; next_run: string };
  last_run: ScanRun | null;
  recent_runs: ScanRun[];
  sources: SourceStatus[];
  imports: ImportRecord[];
}

export interface ServerSettings {
  bind_address: string;
  port: number;
  allow_non_private: boolean;
  extra_hosts: string[];
  reports_dir: string;
}

export interface RuntimeInfo {
  local_addr: string;
  lan_addr: string | null;
  lan_error: string | null;
  started_with: string | null;
}

export interface ServerView {
  settings: ServerSettings;
  runtime: RuntimeInfo;
  restart_required: boolean;
  share_url: string | null;
  this_computer_lan_address: string | null;
  local_url: string;
  warnings: string[];
}

// ---- property records (ticket #11) -----------------------------------------------------------

/** The details of a property, as sent to the server. A detail left blank is `null`. */
export interface PropertyBody {
  address: string;
  community: string;
  postal_code: string | null;
  pid: string | null;
  bedrooms: number | null;
  bathrooms: number | null;
  floor_area_sqft: number | null;
  year_built: number | null;
  /** The lot's area as entered by hand. The lot is a different thing from the house. */
  lot_size_sqft: number | null;
  lot_frontage_ft: number | null;
  lot_depth_ft: number | null;
}

export type NoteKind = "source_note" | "reference";

export interface NoteBody {
  kind: NoteKind;
  /** The note, or for a reference the label that says what the link is. */
  body: string;
  url: string | null;
  source_name: string | null;
  observed_on: string | null;
}

export type ListingStatus = "active" | "pending" | "sold" | "expired" | "cancelled" | "withdrawn";

/** What was seen on a listing on a day. */
export interface ObservationBody {
  observed_on: string;
  status: ListingStatus | string;
  asking_price: number | null;
  source_name: string;
  source_url: string | null;
  note: string | null;
}

/** A listing is added with the first thing seen about it. */
export interface NewListingBody {
  listing_number: string | null;
  observation: ObservationBody;
}

export interface NewPropertyBody extends PropertyBody {
  notes: NoteBody[];
  listings: NewListingBody[];
}

export interface Property extends PropertyBody {
  id: number;
  community_name: string;
  /** `manual` (typed in the app) or `imported` (loaded from a saved file). */
  collection_method: "manual" | "imported" | string;
  created_at: string;
  /** The self-selected profile, not a verified identity. Null when loaded from a file. */
  created_by: string | null;
  updated_at: string;
  updated_by: string | null;
  archived_at: string | null;
  archived_by: string | null;
}

export interface PropertyNote {
  id: number;
  property_id: number;
  kind: NoteKind | string;
  body: string;
  url: string | null;
  source_name: string | null;
  observed_on: string | null;
  collection_method: string;
  created_at: string;
  created_by: string | null;
}

export interface PropertyChange {
  id: number;
  property_id: number;
  at: string;
  profile_id: string | null;
  action: "created" | "edited" | "archived" | "restored" | string;
  field: string;
  field_label: string;
  old_text: string | null;
  new_text: string | null;
  reason: string;
}

export interface Observation {
  id: number;
  listing_id: number;
  observed_on: string;
  status: ListingStatus | string;
  status_label: string;
  asking_price: number | null;
  source_name: string;
  source_url: string | null;
  note: string | null;
  collection_method: string;
  created_at: string;
  created_by: string | null;
}

export interface ListingMove {
  id: number;
  at: string;
  profile_id: string | null;
  from_property_id: number;
  from_address: string;
  to_property_id: number;
  to_address: string;
  reason: string;
}

/** A listing: an event that happens to a property, mapped to it. Not a detail of the property. */
export interface Listing {
  id: number;
  property_id: number;
  listing_number: string | null;
  collection_method: string;
  created_at: string;
  created_by: string | null;
  mapped_at: string;
  mapped_by: string | null;
  /** Newest first. */
  observations: Observation[];
  /** The newest observation: what the listing last looked like. */
  current: Observation | null;
  /** Newest first. */
  moves: ListingMove[];
}

export interface CurrentListing {
  listing_id: number;
  listing_number: string | null;
  status: ListingStatus | string;
  status_label: string;
  asking_price: number | null;
  observed_on: string;
  source_name: string;
}

export interface PropertyDetail {
  property: Property;
  notes: PropertyNote[];
  changes: PropertyChange[];
  /** The listings mapped to this property, the one seen most recently first. */
  listings: Listing[];
}

/** A property in a list, with what its most recently seen listing last looked like. */
export interface PropertySummary extends Property {
  current_listing: CurrentListing | null;
}

export interface PropertyList {
  properties: PropertySummary[];
  communities: { id: string; name: string }[];
  archived_count: number;
}

// ---- comparing sources (ticket #07) ----------------------------------------------------------

export interface CompareScope {
  measure: string;
  unit: string;
  price_meaning: "asking" | "benchmark" | "sold" | "not_a_price" | string;
  scope_code: string;
  scope_label: string;
  period_basis: string;
  period_label: string;
  geography_kind: "community" | "regional" | string;
  geography_label: string;
}

export interface CompareEntry {
  source_id: string;
  source_name: string;
  source_url: string;
  trust_label: string;
  collection_method: string;
  metric_key: string;
  metric_label: string;
  value: number | null;
  collected_at: string | null;
  freshness: FreshnessClass | null;
  age_days: number | null;
  /** Why this entry is not in the difference, when it is not. */
  left_out: string | null;
}

export interface CompareVariance {
  lowest: { source_name: string; value: number };
  highest: { source_name: string; value: number };
  spread: number;
  percent_of_lowest: number | null;
  unit: string;
  sources: number;
  definition: string;
}

export interface CompareGroup {
  scope: CompareScope;
  entries: CompareEntry[];
  variance: CompareVariance | null;
  variance_note: string | null;
}

export interface CompareSide {
  source_name: string;
  metric_label: string;
  scope_label: string;
}

export interface CompareMismatch {
  first: CompareSide;
  second: CompareSide;
  reasons: string[];
}

export interface SourcesComparison {
  measure: string;
  measure_name: string;
  measure_kind: string;
  groups: CompareGroup[];
  mismatches: CompareMismatch[];
  sources: string[];
  has_comparable: boolean;
}
