import { useState } from "preact/hooks";
import { api } from "../api";
import { AppLink, Async } from "../components";
import { Icon, Stat, StatusPill } from "../icons";
import { useLoad } from "../hooks";
import { newMark } from "../alerts";
import { formatDate, formatDay, formatPrice, summaryParts } from "../property";
import { NEW_PROPERTY_PATH, propertyPath } from "../router";

/**
 * The properties the household has added by hand, shown beside the market context on the landing
 * view. It stands on its own: if the list cannot be loaded the market figures still show, and with
 * no properties it says so. Numbers are shown as icon and value, and a property's latest listing
 * as a status pill with its price.
 */
export function TrackedProperties({ navigate }: { navigate: (to: string) => void }) {
  const [showArchived, setShowArchived] = useState(false);
  // Everything is loaded once and archived records are filtered out here, so the checkbox does not
  // reload the list and lose its focus.
  const { result, reload } = useLoad(() => api.properties(true));

  return (
    <section class="section" aria-labelledby="tracked-heading">
      <h2 id="tracked-heading">Properties</h2>
      <Async result={result} onRetry={reload}>
        {(list) => {
          const shown = list.properties.filter((p) => showArchived || p.archived_at === null);
          return (
            <>
              {shown.length === 0 ? (
                <p class="none">None yet</p>
              ) : (
                <ul class="property-list">
                  {shown.map((p) => {
                    const parts = summaryParts(p);
                    const l = p.current_listing;
                    const mark = newMark(p);
                    return (
                      <li key={p.id}>
                        <p class="name">
                          <AppLink to={propertyPath(p.id)} navigate={navigate}>
                            {p.address}
                          </AppLink>
                          {l ? <StatusPill status={l.status} label={l.status_label} /> : null}
                          {mark ? <span class="tag is-new">{mark}</span> : null}
                          {p.archived_at ? <span class="tag">Archived</span> : null}
                        </p>
                        <p class="meta">
                          {p.community_name}
                          {p.last_viewed_at ? ` \u00b7 Viewed ${formatDate(p.last_viewed_at)}` : ""}
                        </p>
                        {parts.length > 0 || l ? (
                          <p class="stats">
                            {parts.map((s) => (
                              <Stat key={s.label} icon={s.icon} label={s.label}>
                                {s.value}
                              </Stat>
                            ))}
                            {l ? (
                              <>
                                <Stat icon="price" label="Price">
                                  {formatPrice(l.asking_price)}
                                </Stat>
                                <Stat icon="seen" label="Seen">
                                  {formatDay(l.observed_on)}
                                </Stat>
                              </>
                            ) : null}
                          </p>
                        ) : null}
                      </li>
                    );
                  })}
                </ul>
              )}
              <div class="actions spaced">
                <AppLink to={NEW_PROPERTY_PATH} navigate={navigate} class="button">
                  <Icon name="floor" /> Add property
                </AppLink>
                {list.archived_count > 0 || showArchived ? (
                  <label class="choice inline-choice">
                    <input
                      type="checkbox"
                      checked={showArchived}
                      onChange={(e) => setShowArchived((e.target as HTMLInputElement).checked)}
                    />
                    <span>Archived{list.archived_count > 0 ? ` (${list.archived_count})` : ""}</span>
                  </label>
                ) : null}
              </div>
            </>
          );
        }}
      </Async>
    </section>
  );
}
