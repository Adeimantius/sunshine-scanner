import { useRef, useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { YearChart } from "../chart";
import { ComparisonSection } from "../compareView";
import { Async, Message, PageHead } from "../components";
import { TrendChart } from "../TrendChart";
import { yearTrend } from "../trend";
import {
  describeChange,
  formatNumber,
  headlineHidden,
  hiddenMeasures,
  parseYearParam,
  periodOptions,
  splitMeasures,
  withMeasureHidden,
} from "../dashboard";
import { formatVancouver } from "../format";
import { useLoad, usePageTitle } from "../hooks";
import { FamilyMark, FreshnessMark } from "../marks";
import { isPlainClick } from "../router";
import type { Dashboard, Measure, Profile, SalesVolume, Totals } from "../types";
import { TrackedProperties } from "./TrackedProperties";

const DEFAULT_COMMUNITY = "gibsons";

/** The four counts PTT gives. Each says "any lot size": none isolates the product's target. */
const SERIES: { key: keyof Totals; label: string; short: string }[] = [
  { key: "single_family", label: "Single-family homes, any lot size", short: "Single-family" },
  { key: "acreage", label: "Acreage, any lot size", short: "Acreage" },
  { key: "unknown_type", label: "Unknown type, may include new builds", short: "Unknown type" },
  { key: "all_classes", label: "All property types", short: "All types" },
];

function initialCommunity(): string {
  return new URLSearchParams(window.location.search).get("community") ?? DEFAULT_COMMUNITY;
}

function initialYear(): number | null {
  return parseYearParam(new URLSearchParams(window.location.search).get("year"));
}

function addressFor(community: string, year: number | null): string {
  const q = new URLSearchParams();
  if (community !== DEFAULT_COMMUNITY) q.set("community", community);
  if (year !== null) q.set("year", String(year));
  const text = q.toString();
  return text === "" ? "/" : `/?${text}`;
}

export function MarketPage({ profile, navigate }: { profile: Profile; navigate: (to: string) => void }) {
  usePageTitle("Market");
  const [community, setCommunity] = useState(initialCommunity);
  const [year, setYear] = useState<number | null>(initialYear);
  const dashboard = useLoad<Dashboard>(() => api.dashboard(community, year), `${community}/${year}`);
  const prefs = useLoad<Record<string, unknown>>(() => api.preferences(profile.id), profile.id);

  function choose(nextCommunity: string, nextYear: number | null) {
    setCommunity(nextCommunity);
    setYear(nextYear);
    // Keep the choice in the address so a reload or a shared link shows the same view.
    window.history.replaceState(null, "", addressFor(nextCommunity, nextYear));
  }

  return (
    <Async result={dashboard.result} onRetry={dashboard.reload}>
      {(d) => (
        <Async result={prefs.result} onRetry={prefs.reload}>
          {(saved) => (
            <Loaded
              d={d}
              profile={profile}
              savedPrefs={saved}
              community={community}
              year={year}
              onChoose={choose}
              navigate={navigate}
            />
          )}
        </Async>
      )}
    </Async>
  );
}

// ---------------------------------------------------------------------------------------------

function Loaded({
  d,
  profile,
  savedPrefs,
  community,
  year,
  onChoose,
  navigate,
}: {
  d: Dashboard;
  profile: Profile;
  savedPrefs: Record<string, unknown>;
  community: string;
  year: number | null;
  onChoose: (community: string, year: number | null) => void;
  navigate: (to: string) => void;
}) {
  const sv = d.sales_volume;
  const { prefs, saving, saveError, savedNote, setHidden, showAll } = useOverviewPrefs(profile, savedPrefs);
  const hidden = hiddenMeasures(prefs);
  const { shown, hiddenOnes } = splitMeasures(d.measures, hidden);
  // Measures with data lead. Those still waiting for a source follow, so they stay visible
  // without competing with the figures that exist.
  const withData = shown.filter((m) => m.status !== "unavailable");
  const waiting = shown.filter((m) => m.status === "unavailable");
  const [includeStale, setIncludeStale] = useState(false);
  const anyData = d.measures.some((m) => m.status !== "unavailable");
  const failed = sv?.refresh.last_attempt_status === "failed";

  return (
    <>
      <PageHead
        title={d.community.name}
        tag={d.community.is_default ? "Default community" : undefined}
        lede="What the approved sources say about this community. Anything without data behind it says so, and nothing is estimated."
      />

      <Controls d={d} community={community} year={year} onChoose={onChoose} />

      {failed && sv ? <RefreshFailure sv={sv} /> : null}

      {!anyData ? (
        <div class="empty">
          <p>
            <strong>
              No market data is available for {d.community.name}
              {d.periods.requested_year !== null && d.periods.years.length > 0 ? ` in ${d.periods.requested_year}` : ""}
              .
            </strong>{" "}
            Each measure below says why. The{" "}
            <a
              href="/data"
              onClick={(e) => {
                if (!isPlainClick(e)) return;
                e.preventDefault();
                navigate("/data");
              }}
            >
              Data page
            </a>{" "}
            shows the sources and when they were last checked.
          </p>
        </div>
      ) : null}

      <section class="section" aria-labelledby="overview-heading">
        <div class="overview-head">
          <h2 id="overview-heading">Your overview</h2>
          <p class="hint">
            The measures {profile.name} has chosen to see. Choices are saved for {profile.name} on every device.
          </p>
        </div>
        <p class="save-note" role="status">
          {saving ? "Saving" : (savedNote ?? "")}
        </p>
        {saveError ? (
          <Message kind="problem" title="That choice was not saved.">
            <p>{saveError}</p>
          </Message>
        ) : null}

        {shown.length === 0 ? (
          <div class="empty">
            <p>
              <strong>Your overview is empty.</strong> You have hidden all {d.measures.length} measures. Choose some to
              show again below, or{" "}
              <button type="button" class="link-button" onClick={showAll}>
                show all {d.measures.length}
              </button>
              .
            </p>
          </div>
        ) : (
          <>
            {withData.length > 0 ? (
              <ul class="overview">
                {withData.map((m) => (
                  <Reading
                    key={m.id}
                    measure={m}
                    sv={m.id === "sales_volume" ? sv : null}
                    community={d.community.name}
                    includeStale={includeStale}
                    onIncludeStale={() => setIncludeStale(true)}
                    onHide={() => setHidden(m.id, true)}
                  />
                ))}
              </ul>
            ) : null}
            {waiting.length > 0 ? (
              <div class="waiting">
                <h3>Waiting for a source ({waiting.length})</h3>
                <ul>
                  {waiting.map((m) => (
                    <li key={m.id} class="waiting-row">
                      <div class="waiting-name">
                        <strong>{m.name}</strong>
                        <span class="kind">
                          <FamilyMark family={m.family} />
                          {m.kind_label}
                        </span>
                      </div>
                      <p class="waiting-why">
                        <strong>Not available yet.</strong> {m.reason}
                      </p>
                      <HideButton name={m.name} onClick={() => setHidden(m.id, true)} />
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </>
        )}

        {hiddenOnes.length > 0 ? (
          <div class="hidden-measures">
            <h3>Not in your overview ({hiddenOnes.length})</h3>
            <ul>
              {hiddenOnes.map((m) => (
                <li key={m.id}>
                  <span class="hidden-name">
                    <FamilyMark family={m.family} /> {m.name}
                  </span>
                  <span class="hidden-state">{m.status === "unavailable" ? "Unavailable" : "Has data"}</span>
                  <HideButton name={m.name} label="Show" onClick={() => setHidden(m.id, false)} />
                </li>
              ))}
            </ul>
          </div>
        ) : null}
      </section>

      <TrackedProperties navigate={navigate} />

      <ComparisonSection comparisons={d.comparisons} community={d.community.name} />

      {sv ? <YearSection d={d} sv={sv} year={d.periods.selected_year} /> : null}

      {d.notes.length > 0 ? (
        <section class="section" aria-labelledby="notes-heading">
          <h2 id="notes-heading">Good to know</h2>
          <ul class="notes">
            {d.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </section>
      ) : null}

      {d.attributions.length > 0 ? (
        <footer class="attribution">
          {d.attributions.map((a) => (
            <p key={a.source}>
              <strong>{a.source}.</strong> {a.text}{" "}
              <a href={a.url} target="_blank" rel="noreferrer noopener">
                Licence terms
              </a>
            </p>
          ))}
        </footer>
      ) : null}
    </>
  );
}

/** Short visible text, with the full action named for assistive technology. */
function HideButton({ name, onClick, label = "Hide" }: { name: string; onClick: () => void; label?: string }) {
  return (
    <button type="button" class="link-button" onClick={onClick}>
      {label}
      <span class="visually-hidden">
        {" "}
        {name} {label === "Hide" ? "from" : "in"} overview
      </span>
    </button>
  );
}

// ---- controls ---------------------------------------------------------------------------------

function Controls({
  d,
  community,
  year,
  onChoose,
}: {
  d: Dashboard;
  community: string;
  year: number | null;
  onChoose: (community: string, year: number | null) => void;
}) {
  const label = d.sales_volume?.reading.is_latest
    ? d.sales_volume.reading.label
    : (d.sales_volume?.rows[0]?.label ?? null);
  const options = periodOptions(d.periods, label);
  const requested = d.periods.requested_year;
  const unknown = requested !== null && !d.periods.years.includes(requested);
  const noYears = d.periods.years.length === 0;

  return (
    <div class="controls">
      <div class="field">
        <label for="community">Community</label>
        <select
          id="community"
          value={community}
          onChange={(e) => onChoose((e.target as HTMLSelectElement).value, year)}
        >
          {d.communities.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
              {c.has_series ? "" : " (no data series)"}
            </option>
          ))}
        </select>
      </div>
      <div class="field">
        <label for="period">Period</label>
        <select
          id="period"
          value={requested === null ? "" : String(requested)}
          disabled={noYears}
          aria-describedby="period-help"
          onChange={(e) => {
            const v = (e.target as HTMLSelectElement).value;
            onChoose(community, v === "" ? null : Number(v));
          }}
        >
          {unknown ? <option value={String(requested)}>{requested} (no data)</option> : null}
          {options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      </div>
      <p class="help controls-help" id="period-help">
        {d.community.note} Years run January to December. The current year is year to date.
      </p>
    </div>
  );
}

function RefreshFailure({ sv }: { sv: SalesVolume }) {
  const r = sv.refresh;
  return (
    <Message kind="problem" title="The last check for new data failed.">
      <p>
        {r.last_attempt_message} It was tried {r.last_attempt_at ? formatVancouver(r.last_attempt_at) : "recently"}.
      </p>
      <p>
        The figures below are from the last good collection
        {r.last_success_collected_at ? ` (${formatVancouver(r.last_success_collected_at)})` : ""}
        {sv.freshness ? `, which was ${sv.freshness.age_text}` : ""}.
      </p>
    </Message>
  );
}

// ---- overview ---------------------------------------------------------------------------------

function Reading({
  measure,
  sv,
  community,
  includeStale,
  onIncludeStale,
  onHide,
}: {
  measure: Measure;
  sv: SalesVolume | null;
  community: string;
  includeStale: boolean;
  onIncludeStale: () => void;
  onHide: () => void;
}) {
  if (!sv) return null;
  return (
    <li class={`reading is-data family-${measure.family}`}>
      <header class="reading-head">
        <h3>{measure.name}</h3>
        <p class="kind">
          <FamilyMark family={measure.family} />
          {measure.kind_label}
        </p>
      </header>
      <Figure sv={sv} community={community} includeStale={includeStale} onIncludeStale={onIncludeStale} />
      <div class="reading-hide">
        <HideButton name={measure.name} onClick={onHide} />
      </div>
    </li>
  );
}

function Figure({
  sv,
  community,
  includeStale,
  onIncludeStale,
}: {
  sv: SalesVolume;
  community: string;
  includeStale: boolean;
  onIncludeStale: () => void;
}) {
  const { reading, freshness, geography } = sv;
  const stale = headlineHidden(freshness?.class, includeStale);
  const change = reading.comparison
    ? describeChange(reading.comparison.changes.single_family, reading.comparison.label)
    : null;
  const others = SERIES.filter((s) => s.key !== "single_family");

  return (
    <div class="reading-body">
      <div class="reading-main">
        {stale ? (
          <div class="stale-hold">
            <p>
              <strong>This figure is stale.</strong> It was collected {freshness?.age_text}, more than 90 days ago, so
              it is kept out of your headline figures.
            </p>
            <button type="button" class="button is-secondary" onClick={onIncludeStale}>
              Include stale figures
            </button>
          </div>
        ) : (
          <>
            <p class="reading-figure">
              <span class="num">{formatNumber(reading.totals.single_family)}</span>
              <span class="unit">single-family homes, any lot size</span>
            </p>
            <p class="reading-period">
              Registered {reading.is_partial ? "in" : "during"} {reading.label}
              {reading.is_partial ? ", so far" : ""}
            </p>
            {change ? (
              <p class="reading-change">
                {change.text}
                {change.note ? <span class="reading-note"> {change.note}</span> : null}
              </p>
            ) : (
              <p class="reading-change">No earlier year in the data to compare with.</p>
            )}
            <dl class="reading-also">
              {others.map((s) => (
                <div key={s.key}>
                  <dt>{s.short}</dt>
                  <dd>{formatNumber(reading.totals[s.key])}</dd>
                </div>
              ))}
            </dl>
          </>
        )}

        <p class="reading-flag">
          A stand-in. This counts transfers registered at the Land Title Office, not MLS&reg; sales.
        </p>
      </div>

      <dl class="provenance">
        <dt>Source</dt>
        <dd>
          <a href={sv.source.url} target="_blank" rel="noreferrer noopener">
            {sv.source.name}
          </a>
          . {sv.source.trust_level}.
        </dd>
        <dt>Applies to</dt>
        <dd>
          {geography.kind === "regional" ? (
            <>
              <strong>Regional, not {community}.</strong> {geography.label}
            </>
          ) : (
            <>{geography.label} only</>
          )}
        </dd>
        <dt>Period</dt>
        <dd>
          {reading.label}, by month of registration. Latest month published: {sv.latest_period_label}.
        </dd>
        <dt>Collected</dt>
        <dd>
          {freshness ? (
            <span class={`status fresh-${freshness.class}`}>
              <FreshnessMark grade={freshness.class} ageDays={freshness.age_days} />
              {freshness.label}, checked {freshness.age_text}
            </span>
          ) : (
            "Not collected yet"
          )}
          <span class="how"> by script from open data</span>
        </dd>
      </dl>
    </div>
  );
}

// ---- the year chart and its table -------------------------------------------------------------

function YearSection({ d, sv, year }: { d: Dashboard; sv: SalesVolume; year: number | null }) {
  const [seriesKey, setSeriesKey] = useState<keyof Totals>("single_family");
  const [view, setView] = useState<"trend" | "bars">("trend");
  const series = SERIES.find((s) => s.key === seriesKey) ?? SERIES[0]!;

  return (
    <section class="section" aria-labelledby="years-heading">
      <h2 id="years-heading">Registered transfers, year by year</h2>
      <p class="hint">{sv.meaning}</p>
      {sv.freshness ? (
        <p class={`status fresh-${sv.freshness.class} year-fresh`}>
          <FreshnessMark grade={sv.freshness.class} ageDays={sv.freshness.age_days} />
          {sv.freshness.label}: collected {sv.freshness.age_text}. Latest month published: {sv.latest_period_label}.
        </p>
      ) : null}

      <fieldset class="segmented">
        <legend>Count to chart</legend>
        {SERIES.map((s) => (
          <label key={s.key} class={s.key === seriesKey ? "is-on" : ""}>
            <input
              type="radio"
              name="series"
              value={s.key}
              checked={s.key === seriesKey}
              onChange={() => setSeriesKey(s.key)}
            />
            <span>{s.short}</span>
          </label>
        ))}
      </fieldset>

      <fieldset class="segmented">
        <legend>Show as</legend>
        {(
          [
            { value: "trend", label: "Trend" },
            { value: "bars", label: "Bars" },
          ] as const
        ).map((o) => (
          <label key={o.value} class={o.value === view ? "is-on" : ""}>
            <input
              type="radio"
              name="chart-view"
              value={o.value}
              checked={o.value === view}
              onChange={() => setView(o.value)}
            />
            <span>{o.label}</span>
          </label>
        ))}
      </fieldset>

      {view === "trend" ? (
        <TrendChart
          key={seriesKey}
          id={`years-${seriesKey}`}
          subject={`${series.label} registered in ${d.community.name}, by year`}
          unit="transfers"
          xNoun="year"
          data={yearTrend(sv.rows, seriesKey, sv.through_label)}
          selectedKey={year === null ? null : String(year)}
        />
      ) : (
        <YearChart
          rows={sv.rows}
          seriesKey={seriesKey}
          seriesLabel={series.label}
          community={d.community.name}
          throughLabel={sv.through_label}
          selectedYear={year}
        />
      )}

      <h3 class="table-title">The numbers</h3>
      <table class="data-table">
        <caption class="visually-hidden">Registered property transfers by calendar year</caption>
        <thead>
          <tr>
            <th scope="col">Year</th>
            {SERIES.map((s) => (
              <th scope="col" key={s.key}>
                {s.label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {sv.rows.map((row) => (
            <tr
              key={row.year}
              class={row.year === year ? "is-selected" : undefined}
              aria-current={row.year === year ? "true" : undefined}
            >
              <th scope="row" data-label="Year">
                {row.year}
                {row.is_partial ? <span class="tag">Partial</span> : null}
                <span class="coverage">{row.coverage}</span>
              </th>
              {SERIES.map((s) => (
                <td key={s.key} data-label={s.label} class={row.totals[s.key] === null ? "na" : undefined}>
                  {formatNumber(row.totals[s.key])}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      <p class="hint spaced">
        A total is shown only when every month it covers was published and reported. A missing month or a value the
        publisher withheld leaves the total as &ldquo;Not available&rdquo; rather than adding it as zero.
      </p>

      <h3 class="table-title">What each count means</h3>
      <ul class="notes">
        {sv.metrics.map((m) => (
          <li key={m.key}>
            <strong>{m.label}.</strong> {m.scope}. {m.caveat}
          </li>
        ))}
      </ul>
    </section>
  );
}

// ---- saving a profile's overview choices ----------------------------------------------------

function useOverviewPrefs(profile: Profile, loaded: Record<string, unknown>) {
  const [prefs, setPrefs] = useState<Record<string, unknown>>(loaded);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [savedNote, setSavedNote] = useState<string | null>(null);
  const latest = useRef(loaded);
  latest.current = prefs;

  async function save(next: Record<string, unknown>, note: string) {
    const before = latest.current;
    setPrefs(next); // show the choice at once
    latest.current = next;
    setSaving(true);
    setSaveError(null);
    setSavedNote(null);
    try {
      await api.savePreferences(profile.id, next);
      setSavedNote(note);
    } catch (err) {
      setPrefs(before); // put it back: what is shown must be what is saved
      latest.current = before;
      setSaveError(err instanceof ApiError ? err.message : "The choice could not be saved. Try again.");
    } finally {
      setSaving(false);
    }
  }

  return {
    prefs,
    saving,
    saveError,
    savedNote,
    setHidden: (id: string, hidden: boolean) =>
      save(withMeasureHidden(latest.current, id, hidden), `Saved for ${profile.name}.`),
    showAll: () => save({ ...latest.current, hidden_measures: [] }, `Saved for ${profile.name}.`),
  };
}
