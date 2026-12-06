import { bars, chartSummary, formatNumber, niceScale } from "./dashboard";
import type { AnnualRow, Totals } from "./types";

/**
 * Registered transfers by year, drawn like a tide table.
 *
 * Every bar has a dark part for the months the newest year covers (January to October, say) and
 * a pale part for the rest of the year, so reading across the dark parts compares the years like
 * for like. A year still in progress is hatched. A year with no count is a dashed stub saying
 * "n/a", never a zero. Values sit on the bars the way soundings sit on a nautical chart.
 *
 * The drawing is for the eyes only. Its text alternative states every number it shows, and the
 * table below it carries the same figures.
 */
export function YearChart({
  rows,
  seriesKey,
  seriesLabel,
  community,
  throughLabel,
  selectedYear,
}: {
  rows: AnnualRow[];
  seriesKey: keyof Totals;
  seriesLabel: string;
  community: string;
  throughLabel: string | null;
  selectedYear: number | null;
}) {
  const largest = Math.max(0, ...rows.map((r) => r.totals[seriesKey] ?? 0));
  const scale = niceScale(largest);
  const columns = bars(rows, seriesKey, scale.top);
  const summary = chartSummary({ community, series: seriesLabel, rows, key: seriesKey, throughLabel });
  const anyInProgress = columns.some((c) => c.inProgress);
  const anyUnavailable = columns.some((c) => c.unavailable);
  const hasThrough = throughLabel !== null && columns.some((c) => !c.inProgress && c.through !== null);

  return (
    <figure class="tide">
      <div
        class="tide-plot"
        role="img"
        aria-label={`Chart: ${seriesLabel} registered in ${community}, by year`}
        aria-describedby={`tide-summary-${seriesKey}`}
      >
        <div class="tide-grid" aria-hidden="true">
          {scale.ticks.map((tick) => (
            <div key={tick} class="tide-tick" style={{ bottom: `${(tick / scale.top) * 100}%` }}>
              <span>{tick.toLocaleString("en-CA")}</span>
            </div>
          ))}
        </div>
        <ol class="tide-bars" aria-hidden="true">
          {columns.map((c) => {
            const state = c.unavailable ? "is-missing" : c.inProgress ? "is-progress" : "is-whole";
            return (
              <li key={c.year} class={`tide-col ${c.year === selectedYear ? "is-selected" : ""}`}>
                <span class="tide-value" style={{ bottom: `calc(${c.heightPct}% + 0.3rem)` }}>
                  {c.unavailable ? "n/a" : formatNumber(c.value)}
                </span>
                <div class={`tide-bar ${state}`} style={{ height: `${c.heightPct}%` }}>
                  {c.unavailable ? null : <span class="tide-solid" style={{ height: `${c.solidSharePct}%` }} />}
                </div>
              </li>
            );
          })}
        </ol>
      </div>
      <div class="tide-years" aria-hidden="true">
        {columns.map((c) => (
          <span key={c.year} class={c.year === selectedYear ? "is-selected" : ""}>
            {c.year}
            {c.inProgress ? <small>to date</small> : null}
          </span>
        ))}
      </div>
      <figcaption class="tide-key">
        <span class="key-item">
          <span class="swatch swatch-solid" aria-hidden="true" />
          {hasThrough ? `${throughLabel} of each year` : "The whole year"}
        </span>
        {hasThrough ? (
          <span class="key-item">
            <span class="swatch swatch-rest" aria-hidden="true" />
            The rest of the year
          </span>
        ) : null}
        {anyInProgress ? (
          <span class="key-item">
            <span class="swatch swatch-progress" aria-hidden="true" />
            Year in progress
          </span>
        ) : null}
        {anyUnavailable ? (
          <span class="key-item">
            <span class="swatch swatch-missing" aria-hidden="true" />
            Not available
          </span>
        ) : null}
      </figcaption>
      <p class="visually-hidden" id={`tide-summary-${seriesKey}`}>
        {summary}
      </p>
    </figure>
  );
}
