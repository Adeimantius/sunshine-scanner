import { useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { alertSaid, alertSeen, itemHeading } from "../alerts";
import { AppLink, Async, Message, PageHead } from "../components";
import { Icon } from "../icons";
import { useLoad, usePageTitle } from "../hooks";
import { formatWhen, whoEntered } from "../property";
import { propertyPath } from "../router";
import type { AlertEntry, AlertInbox, AlertItem, Profile } from "../types";

// Alerts wait in the profile's queue in the local database until they are read or dismissed.
// Nothing is sent anywhere. A dismissed alert leaves this list and is kept.

interface Props {
  profiles: Profile[];
  navigate: (to: string) => void;
  /** Called after alerts are read or dismissed, so the count beside the link is read again. */
  onChanged: () => void;
}

export function AlertsPage({ profiles, navigate, onChanged }: Props) {
  usePageTitle("Alerts");
  const [showDismissed, setShowDismissed] = useState(false);
  const { result, reload } = useLoad(() => api.alerts(showDismissed), String(showDismissed));

  return (
    <>
      <PageHead title="Alerts" />
      <Async result={result} onRetry={reload}>
        {(inbox) => (
          <AlertList
            key={String(showDismissed)}
            initial={inbox}
            profiles={profiles}
            navigate={navigate}
            showDismissed={showDismissed}
            onShowDismissed={setShowDismissed}
            onChanged={onChanged}
          />
        )}
      </Async>
    </>
  );
}

function AlertList({
  initial,
  profiles,
  navigate,
  showDismissed,
  onShowDismissed,
  onChanged,
}: {
  initial: AlertInbox;
  profiles: Profile[];
  navigate: (to: string) => void;
  showDismissed: boolean;
  onShowDismissed: (on: boolean) => void;
  onChanged: () => void;
}) {
  const [inbox, setInbox] = useState(initial);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function run(action: () => Promise<AlertInbox>) {
    setBusy(true);
    setProblem(null);
    try {
      const next = await action();
      // The dismissed list is shown only on request, so a change there is read again from the server.
      setInbox(showDismissed ? await api.alerts(true) : next);
      onChanged();
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "Failed. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      {problem ? (
        <Message kind="problem">
          <p>{problem}</p>
        </Message>
      ) : null}

      <div class="actions spaced">
        <button
          type="button"
          class="button is-secondary"
          disabled={busy || inbox.unread === 0}
          onClick={() => run(() => api.readAllAlerts())}
        >
          Mark all read
        </button>
        <label class="choice inline-choice">
          <input
            type="checkbox"
            checked={showDismissed}
            onChange={(e) => onShowDismissed((e.target as HTMLInputElement).checked)}
          />
          <span>Dismissed</span>
        </label>
        <span class="byline" role="status">
          {inbox.unread === 0 ? "" : `${inbox.unread} unread`}
        </span>
      </div>

      {inbox.alerts.length === 0 ? (
        <p class="none">None</p>
      ) : (
        <ul class="alert-list">
          {inbox.alerts.map((a) => (
            <AlertRow
              key={a.id}
              alert={a}
              profiles={profiles}
              navigate={navigate}
              busy={busy}
              onRead={() => run(() => api.readAlerts(a.ids))}
              onDismiss={() => run(() => api.dismissAlerts(a.ids))}
            />
          ))}
        </ul>
      )}
    </>
  );
}

/**
 * What one alert says. In a daily summary each entry names its own types, since the heading above
 * names all of them.
 */
function AlertEntryBlock({ entry: e, many, profiles }: { entry: AlertEntry; many: boolean; profiles: Profile[] }) {
  const said = alertSaid(e);
  const seen = alertSeen(e);
  return (
    <div class={many ? "entry is-one-of-many" : "entry"}>
      {many ? (
        <p class="entry-kind">
          {said.heading}
          {e.stale ? <span class="tag is-old">Old</span> : null}
        </p>
      ) : null}
      {said.text ? (
        <p class={`said tone-${said.tone}`}>
          {said.tone === "down" || said.tone === "up" ? <Icon name={said.tone} size={12} /> : null}
          {said.text}
        </p>
      ) : null}
      {said.detail ? <p class="why">{said.detail}</p> : null}
      <p class="who">
        {seen ? `${seen} \u00b7 ` : ""}
        {whoEntered(e.caused_by, "imported", profiles)} {"\u00b7"} {formatWhen(e.created_at)}
      </p>
    </div>
  );
}

export function AlertRow({
  alert: a,
  profiles,
  navigate,
  busy = false,
  onRead,
  onDismiss,
}: {
  alert: AlertItem;
  profiles: Profile[];
  navigate: (to: string) => void;
  busy?: boolean;
  onRead?: () => void;
  onDismiss?: () => void;
}) {
  const { heading, updates } = itemHeading(a);
  const many = a.entries.length > 1;
  const unread = a.read_at === null && a.dismissed_at === null;
  return (
    <li class={unread ? "alert is-unread" : "alert"}>
      <p class="what">
        {unread ? <span class="dot" role="img" aria-label="Unread" /> : null}
        {heading}
        {updates ? <span class="tag">{updates}</span> : null}
        {!many && a.entries[0]?.stale ? <span class="tag is-old">Old</span> : null}
        {a.dismissed_at ? <span class="tag">Dismissed</span> : null}
      </p>
      <p class="where">
        <AppLink to={propertyPath(a.property_id)} navigate={navigate}>
          {a.address}
        </AppLink>
        {" \u00b7 "}
        {a.community_name}
        {a.archived ? <span class="tag">Archived</span> : null}
      </p>
      {a.entries.map((e) => (
        <AlertEntryBlock key={e.id} entry={e} many={many} profiles={profiles} />
      ))}
      {onRead || onDismiss ? (
        <div class="actions">
          {onRead && unread ? (
            <button type="button" class="link-button" disabled={busy} onClick={onRead}>
              Mark read
            </button>
          ) : null}
          {onDismiss && a.dismissed_at === null ? (
            <button type="button" class="link-button" disabled={busy} onClick={onDismiss}>
              Dismiss
            </button>
          ) : null}
        </div>
      ) : null}
    </li>
  );
}
