import { FreshnessMark } from "./marks";
import { comparableGroups, describeVariance, entryAge, formatValue, methodText, nothingToCompare } from "./compare";
import { freshnessStyle } from "./format";
import type { CompareEntry, CompareGroup, SourcesComparison } from "./types";

/**
 * Figures from different sources, side by side.
 *
 * What this never does: pick a source, merge values, or sort by anything but the source's name.
 * Figures that cannot be compared are not compared, and the reasons are written out. The one
 * difference it states is defined in words next to the number.
 */
export function ComparisonSection({ comparisons, community }: { comparisons: SourcesComparison[]; community: string }) {
  if (comparisons.length === 0) return null;
  return (
    <section class="section" aria-labelledby="compare-heading">
      <h2 id="compare-heading">Comparing sources</h2>
      <p class="hint">
        Each source&rsquo;s figure is shown on its own. Sources are listed alphabetically, and none is picked as the
        right one. A difference is worked out only when the figures are the same kind of thing, for the same place and
        period.
      </p>
      {comparisons.map((c) => (
        <MeasureComparison key={c.measure} c={c} community={community} />
      ))}
    </section>
  );
}

function MeasureComparison({ c, community }: { c: SourcesComparison; community: string }) {
  const groups = comparableGroups(c);
  const why = nothingToCompare(c, community);
  const id = `compare-${c.measure}`;
  return (
    <article class="comparison" aria-labelledby={`${id}-title`}>
      <h3 id={`${id}-title`}>
        {c.measure_name}
        <span class="kind-note">{c.measure_kind}</span>
      </h3>

      {groups.length === 0 ? (
        <div class="compare-none">
          <p>
            <strong>Nothing to compare yet.</strong> {why.lead}
          </p>
          <p class="hint">{why.detail}</p>
        </div>
      ) : (
        groups.map((g, i) => <ComparableGroup key={i} g={g} id={`${id}-${i}`} />)
      )}

      {c.mismatches.length > 0 ? <Mismatches c={c} id={id} /> : null}
    </article>
  );
}

function ComparableGroup({ g, id }: { g: CompareGroup; id: string }) {
  const v = g.variance ? describeVariance(g.variance) : null;
  return (
    <div class="compare-group">
      <h4 id={`${id}-title`}>
        {g.scope.scope_label}
        <span class="scope-line">
          {g.scope.geography_label}, {g.scope.period_label}
        </span>
      </h4>

      <table class="data-table compare-table" aria-labelledby={`${id}-title`}>
        <thead>
          <tr>
            <th scope="col">Source</th>
            <th scope="col">Value ({g.scope.unit})</th>
            <th scope="col">Collected</th>
            <th scope="col">Trust</th>
          </tr>
        </thead>
        <tbody>
          {g.entries.map((e) => (
            <EntryRow key={`${e.source_id}/${e.metric_key}`} e={e} unit={g.scope.unit} />
          ))}
        </tbody>
      </table>

      {v && g.variance ? (
        <div class="variance">
          <p class="variance-head">{v.headline}</p>
          <p>{v.ends}</p>
          <p>{v.percent}</p>
          <p class="variance-def">
            {v.sources} {g.variance.definition}
          </p>
        </div>
      ) : (
        <div class="variance is-none">
          <p class="variance-head">No difference calculated</p>
          <p>{g.variance_note ?? "Fewer than two sources have a current value."}</p>
        </div>
      )}
    </div>
  );
}

function EntryRow({ e, unit }: { e: CompareEntry; unit: string }) {
  // Each cell holds one wrapper, so the stacked narrow layout (label on the left, content on the
  // right) always has exactly two things to place.
  return (
    <tr class={e.left_out ? "is-left-out" : undefined}>
      <th scope="row" data-label="Source">
        <a href={e.source_url} target="_blank" rel="noreferrer noopener">
          {e.source_name}
        </a>
        <span class="coverage">{e.metric_label}</span>
      </th>
      <td data-label={`Value (${unit})`} class={e.value === null ? "na" : undefined}>
        <div class="cell-body">
          {formatValue(e.value)}
          {e.left_out ? <span class="left-out">{e.left_out}</span> : null}
        </div>
      </td>
      <td data-label="Collected" class="cell-left">
        <div class="cell-body">
          {e.freshness ? (
            <span class={`status fresh-${e.freshness}`}>
              <FreshnessMark grade={e.freshness} ageDays={e.age_days ?? 0} />
              <span class={freshnessStyle(e.freshness)}>{gradeLabel(e.freshness)}</span>
            </span>
          ) : null}
          <span class="coverage">
            {entryAge(e)}. {methodText(e.collection_method)}.
          </span>
        </div>
      </td>
      <td data-label="Trust" class="cell-left">
        <div class="cell-body">{e.trust_label}</div>
      </td>
    </tr>
  );
}

function gradeLabel(grade: string): string {
  return grade.charAt(0).toUpperCase() + grade.slice(1);
}

function Mismatches({ c, id }: { c: SourcesComparison; id: string }) {
  return (
    <div class="mismatches" role="group" aria-labelledby={`${id}-mismatch`}>
      <h4 id={`${id}-mismatch`}>Not compared</h4>
      <p>
        These figures look alike but are not the same kind of thing. No difference is calculated for them, because it
        would not mean anything.
      </p>
      <ul>
        {c.mismatches.map((m, i) => (
          <li key={i}>
            <p class="mismatch-pair">
              <strong>{m.first.source_name}</strong> ({m.first.metric_label}) and{" "}
              <strong>{m.second.source_name}</strong> ({m.second.metric_label})
            </p>
            <ul class="reasons">
              {m.reasons.map((r) => (
                <li key={r}>{r}</li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    </div>
  );
}
