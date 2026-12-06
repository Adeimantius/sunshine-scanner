import { useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { frequencyLabel, kindsFor, modeLabel } from "../alerts";
import { Async, Message } from "../components";
import { useLoad } from "../hooks";
import type { AlertFrequency, AlertMode, AlertPropertySetting, AlertSettings, Profile } from "../types";

/**
 * What one profile wants to be alerted about: defaults for every type, and for each tracked
 * property its own treatment. The choices are saved on the server against the profile, so they
 * follow it to any device and never change the other profile's. Nothing is sent: alerts wait in
 * the profile's queue until it reads them.
 */
export function AlertSettingsSection({ profile }: { profile: Profile }) {
  const { result, reload } = useLoad(api.alertSettings, profile.id);
  return (
    <section class="section" aria-labelledby="alerts-heading">
      <h2 id="alerts-heading">Alerts</h2>
      <p class="hint">
        What {profile.name} hears about. Alerts wait in the alerts list until they are read. Nothing is emailed.
        Changes made by {profile.name} are never alerted to {profile.name}.
      </p>
      <Async result={result} onRetry={reload}>
        {(settings) => <AlertSettingsForm key={profile.id} initial={settings} profile={profile} />}
      </Async>
    </section>
  );
}

const FREQUENCIES: AlertFrequency[] = ["each", "daily"];

const MODES: { value: AlertMode; label: string }[] = [
  { value: "default", label: modeLabel("default") },
  { value: "custom", label: modeLabel("custom") },
  { value: "off", label: modeLabel("off") },
];

export function AlertSettingsForm({ initial, profile }: { initial: AlertSettings; profile: Profile }) {
  const [settings, setSettings] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  /** Saves a change and shows what the server now holds, so what is shown is what is saved. */
  async function save(action: () => Promise<AlertSettings>) {
    setBusy(true);
    setSaved(false);
    setProblem(null);
    try {
      setSettings(await action());
      setSaved(true);
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "The choice could not be saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <fieldset class="segmented">
        <legend>How often</legend>
        {FREQUENCIES.map((f) => (
          <label key={f} class={f === settings.frequency ? "is-on" : ""}>
            <input
              type="radio"
              name="alert-frequency"
              value={f}
              checked={f === settings.frequency}
              disabled={busy}
              onChange={() => save(() => api.saveAlertFrequency(f))}
            />
            <span>{frequencyLabel(f)}</span>
          </label>
        ))}
      </fieldset>

      <fieldset class="alert-kinds">
        <legend>Tell me when</legend>
        {settings.kinds.map((k) => (
          <div key={k.id}>
            <label class="choice">
              <input
                type="checkbox"
                checked={settings.defaults[k.id] ?? true}
                disabled={busy}
                onChange={(e) => save(() => api.saveAlertDefaults({ [k.id]: (e.target as HTMLInputElement).checked }))}
              />
              <span>
                <strong>{k.label}</strong>
                <span class="help">{k.help}</span>
              </span>
            </label>
            {/* Where a new property has to be. It matters only while new properties alert at all. */}
            {k.id === "new_property" && (settings.defaults[k.id] ?? true) ? (
              <fieldset class="alert-kinds is-nested alert-regions">
                <legend>New properties in</legend>
                {settings.regions.map((g) => (
                  <label key={g.id} class="choice">
                    <input
                      type="checkbox"
                      checked={g.enabled}
                      disabled={busy}
                      onChange={(e) =>
                        save(() => api.saveAlertRegions({ [g.id]: (e.target as HTMLInputElement).checked }))
                      }
                    />
                    <span>{g.name}</span>
                  </label>
                ))}
              </fieldset>
            ) : null}
          </div>
        ))}
      </fieldset>

      <h3 class="subhead">By property</h3>
      {settings.properties.length === 0 ? (
        <p class="none">None yet</p>
      ) : (
        <ul class="alert-properties">
          {settings.properties.map((p) => (
            <PropertyRow key={p.property_id} setting={p} settings={settings} busy={busy} save={save} />
          ))}
        </ul>
      )}

      <p class="save-note" role="status">
        {busy ? "Saving" : saved ? `Saved for ${profile.name}.` : ""}
      </p>
      {problem ? (
        <Message kind="problem" title="That choice was not saved.">
          <p>{problem}</p>
        </Message>
      ) : null}
    </>
  );
}

function PropertyRow({
  setting: p,
  settings,
  busy,
  save,
}: {
  setting: AlertPropertySetting;
  settings: AlertSettings;
  busy: boolean;
  save: (action: () => Promise<AlertSettings>) => Promise<void>;
}) {
  const perProperty = kindsFor(settings, "property");
  const selectId = `alert-mode-${p.property_id}`;

  /**
   * Switching to "Choose" starts from what the profile gets now, so nothing changes until it is
   * edited. From "Off" that would be nothing at all, so it starts from the defaults instead.
   */
  function choose(mode: AlertMode) {
    const start = Object.fromEntries(
      perProperty.map((k) => [k.id, (p.mode === "off" ? settings.defaults[k.id] : p.effective[k.id]) ?? true]),
    );
    return save(() => api.saveAlertProperty(p.property_id, mode, mode === "custom" ? start : undefined));
  }

  return (
    <li class="alert-property">
      <div class="alert-property-head">
        <label for={selectId}>
          <strong>{p.address}</strong> <span class="meta">{p.community_name}</span>
        </label>
        <select
          id={selectId}
          value={p.mode}
          disabled={busy}
          onChange={(e) => choose((e.target as HTMLSelectElement).value as AlertMode)}
        >
          {MODES.map((m) => (
            <option key={m.value} value={m.value}>
              {m.label}
            </option>
          ))}
        </select>
      </div>
      {p.mode === "custom" ? (
        <fieldset class="alert-kinds is-nested">
          <legend class="visually-hidden">Tell me about {p.address} when</legend>
          {perProperty.map((k) => (
            <label key={k.id} class="choice">
              <input
                type="checkbox"
                checked={p.effective[k.id] ?? true}
                disabled={busy}
                onChange={(e) =>
                  save(() =>
                    api.saveAlertProperty(p.property_id, "custom", {
                      ...p.effective,
                      [k.id]: (e.target as HTMLInputElement).checked,
                    }),
                  )
                }
              />
              <span>{k.label}</span>
            </label>
          ))}
        </fieldset>
      ) : null}
    </li>
  );
}
