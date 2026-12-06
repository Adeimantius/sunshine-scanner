import { useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { AppLink, Async, Message, PageHead } from "../components";
import { formatBytes, formatVancouver, freshnessStyle, runStatusLabel, triggerLabel, yesNo } from "../format";
import { useLoad, usePageTitle } from "../hooks";
import { NEW_PROPERTY_PATH } from "../router";
import type { DataStatus, ImportRecord, Profile, ScanRun, SourceStatus } from "../types";
import { SourceHistory } from "./SourcesSection";

function statusClass(run: ScanRun): string {
  if (run.status === "completed") return run.late ? "is-wait" : "is-good";
  if (run.status === "failed" || run.status === "interrupted") return "is-bad";
  return "is-wait";
}

function RunDetails({ run }: { run: ScanRun }) {
  return (
    <dl>
      <dt>Started</dt>
      <dd>{formatVancouver(run.started_at)}</dd>
      <dt>Finished</dt>
      <dd>{run.finished_at ? formatVancouver(run.finished_at) : "Not finished"}</dd>
      {run.scheduled_for ? (
        <>
          <dt>Due</dt>
          <dd>{formatVancouver(run.scheduled_for)}</dd>
        </>
      ) : null}
      <dt>How</dt>
      <dd>{triggerLabel(run.trigger)}</dd>
      <dt>Result</dt>
      <dd>{run.message || "No details were recorded."}</dd>
    </dl>
  );
}

export function DataPage({ profiles, navigate }: { profiles: Profile[]; navigate: (to: string) => void }) {
  usePageTitle("Data");
  const { result, reload } = useLoad<DataStatus>(api.data);

  return (
    <>
      <PageHead
        title="Data"
        lede="A weekly scan collects data from approved sources. The scan only collects and logs. It never writes or sends reports."
      />
      <Async result={result} onRetry={reload}>
        {(data) => (
          <>
            <CheckNow onDone={reload} />

            <section class="section" aria-labelledby="manual-heading">
              <h2 id="manual-heading">Manual entry</h2>
              <div class="actions">
                <AppLink to={NEW_PROPERTY_PATH} navigate={navigate} class="button">
                  Add property
                </AppLink>
              </div>
            </section>

            <section class="section" aria-labelledby="schedule-heading">
              <h2 id="schedule-heading">Weekly scan</h2>
              <dl class="facts">
                <dt>Schedule</dt>
                <dd>{data.schedule.description}</dd>
                <dt>Next scan</dt>
                <dd>{formatVancouver(data.schedule.next_run)}</dd>
                <dt>Last scan</dt>
                <dd>
                  {data.last_run ? (
                    <>
                      <span class={`status ${statusClass(data.last_run)}`}>
                        {runStatusLabel(data.last_run.status, data.last_run.late)}
                      </span>
                      <br />
                      {formatVancouver(data.last_run.started_at)}
                    </>
                  ) : (
                    "No scan has run yet"
                  )}
                </dd>
              </dl>
              <p class="hint spaced">
                If this computer is off or asleep at the scheduled time, the scan runs when it is back and the log says
                it ran late.
              </p>
            </section>

            <section class="section" aria-labelledby="sources-heading">
              <h2 id="sources-heading">Data sources</h2>
              <p class="hint">
                Only approved sources are used, and only in the ways their rules allow. Every change to a source's
                approval or rules is kept in the audit log.
              </p>
              <ul class="ledger">
                {data.sources.map((s) => (
                  <li key={s.source.id}>
                    <SourceCard s={s} profiles={profiles} />
                  </li>
                ))}
              </ul>
            </section>

            <section class="section" aria-labelledby="imports-heading">
              <h2 id="imports-heading">Import history</h2>
              <p class="hint">
                Each check of a source is listed here, including checks that found nothing new and checks that failed.
                Earlier values are never overwritten: a revised value is added and the old one stays as history.
              </p>
              {data.imports.length === 0 ? (
                <div class="empty">
                  <p>
                    <strong>Nothing has been imported yet.</strong> Choose &ldquo;Check for new data now&rdquo; above,
                    or wait for the weekly scan.
                  </p>
                </div>
              ) : (
                <ul class="ledger">
                  {data.imports.map((imp) => (
                    <li key={imp.id}>
                      <ImportEntry imp={imp} />
                    </li>
                  ))}
                </ul>
              )}
            </section>

            <section class="section" aria-labelledby="runs-heading">
              <h2 id="runs-heading">Scan log</h2>
              {data.recent_runs.length === 0 ? (
                <div class="empty">
                  <p>
                    <strong>Nothing has been logged yet.</strong> The first scan is due{" "}
                    {formatVancouver(data.schedule.next_run)}. Results and any failures will appear here.
                  </p>
                </div>
              ) : (
                <ul class="ledger">
                  {data.recent_runs.map((run) => (
                    <li key={run.id}>
                      <h3>
                        <span class={`status ${statusClass(run)}`}>{runStatusLabel(run.status, run.late)}</span>
                      </h3>
                      <RunDetails run={run} />
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </>
        )}
      </Async>
    </>
  );
}

function CheckNow({ onDone }: { onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<{ ok: boolean; text: string } | null>(null);

  async function run() {
    setBusy(true);
    setOutcome(null);
    try {
      const { run } = await api.checkNow();
      setOutcome({
        ok: run.status === "completed",
        text: run.message || "The check finished.",
      });
      onDone();
    } catch (err) {
      setOutcome({ ok: false, text: err instanceof ApiError ? err.message : "The check could not start. Try again." });
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="stack">
      <div class="actions">
        <button type="button" class="button" disabled={busy} onClick={run}>
          {busy ? "Checking" : "Check for new data now"}
        </button>
        <span class="hint">Does the same work as the weekly scan. Only files that changed are downloaded.</span>
      </div>
      {outcome ? (
        <Message
          kind={outcome.ok ? "ok" : "problem"}
          title={outcome.ok ? "Check finished." : "The check did not finish."}
        >
          <p>{outcome.text}</p>
        </Message>
      ) : null}
    </div>
  );
}

function SourceCard({ s, profiles }: { s: SourceStatus; profiles: Profile[] }) {
  const src = s.source;
  return (
    <>
      <h3>{src.name}</h3>
      <div>
        <dl class="facts compact">
          <dt>Status</dt>
          <dd>
            <span class={`status ${src.status === "approved" ? "is-good" : "is-bad"}`}>
              {src.status === "approved" ? "Approved" : src.status === "excluded" ? "Excluded" : "Unverified"}
            </span>
          </dd>
          <dt>Collected</dt>
          <dd>
            {s.freshness ? (
              <>
                <span class={`status ${freshnessStyle(s.freshness.class)}`}>{s.freshness.label}</span> Checked{" "}
                {s.freshness.age_text}
              </>
            ) : (
              "Not collected yet"
            )}
          </dd>
          <dt>Latest data</dt>
          <dd>{s.latest_period_label ?? "None yet"}</dd>
          <dt>Provider</dt>
          <dd>{src.provider}</dd>
          <dt>Licence</dt>
          <dd>
            <a href={src.licence_url} target="_blank" rel="noreferrer noopener">
              {src.licence_name}
            </a>
          </dd>
          <dt>Cost</dt>
          <dd>{src.cost}</dd>
          <dt>Trust</dt>
          <dd>{src.trust_level}</dd>
          <dt>Updates</dt>
          <dd>{src.refresh_cadence}</dd>
        </dl>
        <details>
          <summary>Usage rules and caveats</summary>
          <dl class="facts compact">
            <dt>Automated retrieval</dt>
            <dd>{yesNo(src.allow_automated_retrieval)}</dd>
            <dt>Keeping a local copy</dt>
            <dd>{yesNo(src.allow_retention)}</dd>
            <dt>Display</dt>
            <dd>{yesNo(src.allow_display)}</dd>
            <dt>Export</dt>
            <dd>{yesNo(src.allow_export)}</dd>
            <dt>How it is collected</dt>
            <dd>{src.access_method}</dd>
            <dt>Attribution</dt>
            <dd>{src.attribution}</dd>
            <dt>Caveats</dt>
            <dd>{src.caveats}</dd>
          </dl>
        </details>
        <SourceHistory changes={s.changes} profiles={profiles} />
      </div>
    </>
  );
}

function ImportEntry({ imp }: { imp: ImportRecord }) {
  const failed = imp.status === "failed";
  return (
    <>
      <h3>
        <span class={`status ${failed ? "is-bad" : "is-good"}`}>{failed ? "Failed" : "Completed"}</span>
        <span class="when">{formatVancouver(imp.started_at)}</span>
      </h3>
      <div>
        <p>{imp.message}</p>
        {failed ? (
          <p>Nothing from this check was stored. Earlier data is unchanged.</p>
        ) : (
          <dl class="facts compact">
            <dt>New values</dt>
            <dd>{imp.values_new}</dd>
            <dt>Revised</dt>
            <dd>{imp.values_revised}</dd>
            <dt>Unchanged</dt>
            <dd>{imp.values_unchanged}</dd>
            <dt>Withheld</dt>
            <dd>{imp.values_withheld}</dd>
            <dt>Latest data</dt>
            <dd>{imp.latest_period ?? "None"}</dd>
          </dl>
        )}
        {imp.files.length > 0 || imp.details ? (
          <details>
            <summary>Files and details</summary>
            {imp.files.length > 0 ? (
              <ul class="notes">
                {imp.files.map((f) => (
                  <li key={f.sha256}>
                    <a href={f.resource_url} target="_blank" rel="noreferrer noopener">
                      {f.source_file}
                    </a>
                    : {formatBytes(f.bytes)}, published {formatVancouver(f.resource_modified)}, collected{" "}
                    {formatVancouver(f.retrieved_at)}. SHA-256 <span class="mono">{f.sha256.slice(0, 16)}&hellip;</span>
                  </li>
                ))}
              </ul>
            ) : null}
            {imp.details ? <pre class="details">{imp.details}</pre> : null}
          </details>
        ) : null}
      </div>
    </>
  );
}
