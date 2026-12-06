import { useRef, useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { Async, Message } from "../components";
import { formatVancouver } from "../format";
import { useLoad } from "../hooks";
import {
  MAX_REASON,
  STATUS_OPTIONS,
  TRUST_OPTIONS,
  USES,
  consequences,
  describeChange,
  draftFrom,
  pendingChanges,
  reasonProblem,
  updateBody,
  whoLabel,
  type Draft,
} from "../sourceRules";
import type { Profile, Source, SourceChange } from "../types";

/**
 * Where the owner decides what each data source may be used for. The rules are enforced
 * everywhere the app collects, keeps, shows or exports a source's data, and every change is kept
 * in the source's history with who made it, when, and why. Changing them is possible only on the
 * computer that runs the app.
 */
export function SourcesSection({ profiles }: { profiles: Profile[] }) {
  const { result, reload } = useLoad(api.sources);
  return (
    <section class="section" aria-labelledby="sources-heading">
      <h2 id="sources-heading">Data sources</h2>
      <p class="hint">
        What the app may do with each source. These rules decide what is collected, kept, shown and shared, so a change
        needs a reason and is kept in the source&rsquo;s history.
      </p>
      <Async result={result} onRetry={reload}>
        {(data) => (
          <div class="stack sources-stack">
            {data.sources.map((s) => (
              <SourceForm key={s.source.id} initial={s.source} history={s.changes} profiles={profiles} />
            ))}
          </div>
        )}
      </Async>
    </section>
  );
}

function SourceForm({ initial, history, profiles }: { initial: Source; history: SourceChange[]; profiles: Profile[] }) {
  const [source, setSource] = useState(initial);
  const [changes, setChanges] = useState(history);
  const [draft, setDraft] = useState<Draft>(draftFrom(initial));
  const [reason, setReason] = useState("");
  const [reviewed, setReviewed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [saved, setSaved] = useState<SourceChange[] | null>(null);
  const reasonRef = useRef<HTMLTextAreaElement>(null);
  const termsRef = useRef<HTMLInputElement>(null);

  const pending = pendingChanges(source, draft);
  const loosens = pending.some((p) => p.loosens);
  const effects = pending.length > 0 ? consequences(draft) : [];
  const id = `source-${source.id}`;

  function change<K extends keyof Draft>(key: K, value: Draft[K]) {
    setDraft((d) => ({ ...d, [key]: value }));
    setSaved(null);
    setProblem(null);
  }

  async function submit(e: Event) {
    e.preventDefault();
    setSaved(null);
    if (pending.length === 0) return;
    const bad = reasonProblem(reason);
    if (bad === "empty") {
      setProblem("Say why you are making this change. The reason is kept in the source\u2019s history.");
      reasonRef.current?.focus();
      return;
    }
    if (bad === "too_long") {
      setProblem(`Use ${MAX_REASON} characters or fewer for the reason.`);
      reasonRef.current?.focus();
      return;
    }
    if (loosens && !reviewed) {
      setProblem(
        "Confirm that you have read this source\u2019s licence terms before approving it or allowing more uses.",
      );
      termsRef.current?.focus();
      return;
    }
    setBusy(true);
    setProblem(null);
    try {
      const done = await api.updateSource(source.id, updateBody(source, draft, reason, reviewed));
      setSource(done.source);
      setChanges(done.changes);
      setDraft(draftFrom(done.source));
      setSaved(done.recorded);
      setReason("");
      setReviewed(false);
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "The change could not be saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <form class="source-form" onSubmit={submit} noValidate aria-labelledby={`${id}-name`}>
      <header>
        <h3 id={`${id}-name`}>{source.name}</h3>
        <p class="hint">
          {source.provider}.{" "}
          <a href={source.licence_url} target="_blank" rel="noreferrer noopener">
            {source.licence_name}
          </a>
          . Cost: {source.cost}.
        </p>
      </header>

      <fieldset class="rules">
        <legend>Approval</legend>
        {STATUS_OPTIONS.map((o) => (
          <label key={o.value} class="choice">
            <input
              type="radio"
              name={`${id}-status`}
              value={o.value}
              checked={draft.status === o.value}
              onChange={() => change("status", o.value)}
            />
            <span>
              <strong>{o.label}.</strong> {o.help}
            </span>
          </label>
        ))}
      </fieldset>

      <fieldset class="rules">
        <legend>What the app may do</legend>
        {USES.map((u) => (
          <label key={u.field} class="choice">
            <input
              type="checkbox"
              checked={draft[u.field]}
              onChange={(e) => change(u.field, (e.target as HTMLInputElement).checked)}
            />
            <span>
              <strong>{u.label}.</strong> {u.help}
            </span>
          </label>
        ))}
      </fieldset>

      <div class="field">
        <label for={`${id}-trust`}>Trust</label>
        <select
          id={`${id}-trust`}
          value={draft.trust_class}
          aria-describedby={`${id}-trust-help`}
          onChange={(e) => change("trust_class", (e.target as HTMLSelectElement).value as Draft["trust_class"])}
        >
          {TRUST_OPTIONS.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
        <p class="help" id={`${id}-trust-help`}>
          Now: {source.trust_level}. Trust is how far to rely on the data. It never chooses between two values and never
          gives permission to collect.
        </p>
      </div>

      {pending.length > 0 ? (
        <div class="pending" role="status" aria-live="polite">
          <h4>You are about to change</h4>
          <ul>
            {pending.map((p) => (
              <li key={p.field}>
                <strong>{p.label}:</strong> {p.from} to {p.to}
              </li>
            ))}
          </ul>
          {effects.length > 0 ? (
            <>
              <h4>What this means</h4>
              <ul>
                {effects.map((t) => (
                  <li key={t}>{t}</li>
                ))}
              </ul>
            </>
          ) : null}
        </div>
      ) : null}

      <div class="field">
        <label for={`${id}-reason`}>Why are you changing this?</label>
        <textarea
          id={`${id}-reason`}
          ref={reasonRef}
          value={reason}
          maxLength={MAX_REASON}
          aria-describedby={`${id}-reason-help`}
          aria-invalid={problem && reasonProblem(reason) !== null ? "true" : undefined}
          onInput={(e) => {
            setReason((e.target as HTMLTextAreaElement).value);
            setProblem(null);
          }}
        />
        <p class="help" id={`${id}-reason-help`}>
          For example, &ldquo;Confirmed with the publisher on 5 December that display is allowed.&rdquo; Kept with the
          date and the selected profile.
        </p>
      </div>

      {loosens ? (
        <label class="choice terms">
          <input
            ref={termsRef}
            type="checkbox"
            checked={reviewed}
            onChange={(e) => {
              setReviewed((e.target as HTMLInputElement).checked);
              setProblem(null);
            }}
          />
          <span>I have read this source&rsquo;s licence terms and they allow this.</span>
        </label>
      ) : null}

      {problem ? (
        <Message kind="problem" title="The change was not saved.">
          <p>{problem}</p>
        </Message>
      ) : null}
      {saved ? (
        <Message kind="ok" title={`Saved. ${saved.length} change${saved.length === 1 ? "" : "s"} recorded.`}>
          <ul>
            {saved.map((c) => (
              <li key={c.id}>{describeChange(c)}</li>
            ))}
          </ul>
        </Message>
      ) : null}

      <div class="actions">
        <button type="submit" class="button" disabled={busy || pending.length === 0}>
          {busy ? "Saving" : "Save changes to this source"}
        </button>
        {pending.length > 0 ? (
          <button
            type="button"
            class="button is-secondary"
            onClick={() => {
              setDraft(draftFrom(source));
              setReason("");
              setReviewed(false);
              setProblem(null);
            }}
          >
            Discard changes
          </button>
        ) : null}
      </div>

      <SourceHistory changes={changes} profiles={profiles} />
    </form>
  );
}

/** The record of every change to a source, newest first. Shown on Settings and on the Data page. */
export function SourceHistory({ changes, profiles }: { changes: SourceChange[]; profiles: Profile[] }) {
  return (
    <details class="history">
      <summary>History of changes ({changes.length})</summary>
      <ol>
        {changes.map((c) => (
          <li key={c.id}>
            <p class="what">{describeChange(c)}</p>
            <p class="who">
              {formatVancouver(c.at)}, by {whoLabel(c.profile_id, profiles)}
              {c.profile_id ? " (a selected profile, not verified)" : ""}
            </p>
            <p class="why">{c.reason}</p>
          </li>
        ))}
      </ol>
    </details>
  );
}
