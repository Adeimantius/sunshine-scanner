import { useEffect, useRef, useState } from "preact/hooks";
import { ApiError, api } from "../api";
import { Async, Message, PageHead } from "../components";
import { parsePort, splitLines } from "../format";
import { useLoad, usePageTitle } from "../hooks";
import { isIpAddress, isPrivateOrLocal } from "../net";
import { THEME_CHOICES, type ThemeChoice, applyTheme, parseTheme, storedTheme, withTheme } from "../theme";
import type { Profile, ServerView } from "../types";
import { AlertSettingsSection } from "./AlertSettings";
import { SourcesSection } from "./SourcesSection";

interface Props {
  profile: Profile;
  profiles: Profile[];
  isLocal: boolean;
  onProfilesChanged: (profiles: Profile[]) => void;
}

export function SettingsPage({ profile, profiles, isLocal, onProfilesChanged }: Props) {
  usePageTitle("Settings");
  return (
    <>
      <PageHead
        title="Settings"
        lede="Profile names, the server's network address and the rules for each data source are changed on the computer that runs Sunshine Scanner."
      />
      {isLocal ? null : (
        <div class="message" role="status">
          <strong>You are on another device.</strong>
          <p>
            Profile names, the server settings and the rules for each data source can be changed only on the computer
            that runs Sunshine Scanner. Open the app window there to change them. The rules and their history can be
            read on the Data page.
          </p>
        </div>
      )}
      <AppearanceSection profile={profile} />
      <AlertSettingsSection profile={profile} />
      <ProfilesSection profiles={profiles} isLocal={isLocal} onProfilesChanged={onProfilesChanged} />
      {isLocal ? <ServerSection /> : null}
      {isLocal ? <SourcesSection profiles={profiles} /> : null}
    </>
  );
}

// ---- appearance --------------------------------------------------------------------------------

function AppearanceSection({ profile }: { profile: Profile }) {
  const [choice, setChoice] = useState<ThemeChoice>(storedTheme());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  // The saved choice is the profile's, so read it rather than trusting this device's memory.
  useEffect(() => {
    let current = true;
    api.preferences(profile.id).then(
      (prefs) => {
        if (current) setChoice(parseTheme(prefs["theme"]));
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [profile.id]);

  async function choose(next: ThemeChoice) {
    const before = choice;
    setChoice(next);
    applyTheme(next); // show the choice at once
    setSaved(false);
    setError(null);
    setBusy(true);
    try {
      // Read the latest preferences first so the theme is saved without overwriting the others.
      const prefs = await api.preferences(profile.id);
      await api.savePreferences(profile.id, withTheme(prefs, next));
      setSaved(true);
    } catch (err) {
      setChoice(before);
      applyTheme(before); // what is shown must be what is saved
      setError(err instanceof ApiError ? err.message : "The choice could not be saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <section class="section" aria-labelledby="appearance-heading">
      <h2 id="appearance-heading">Appearance</h2>
      <p class="hint">
        Light or dark colours for {profile.name}. The choice is saved with this profile and follows it to any device.
        "Match this device" uses this device's own light or dark setting.
      </p>
      <fieldset class="segmented">
        <legend>Colours</legend>
        {THEME_CHOICES.map((t) => (
          <label key={t.value} class={t.value === choice ? "is-on" : ""}>
            <input
              type="radio"
              name="theme"
              value={t.value}
              checked={t.value === choice}
              onChange={() => choose(t.value)}
            />
            <span>{t.label}</span>
          </label>
        ))}
      </fieldset>
      <p class="save-note" role="status">
        {busy ? "Saving" : saved ? `Saved for ${profile.name}.` : ""}
      </p>
      {error ? (
        <Message kind="problem" title="That choice was not saved.">
          <p>{error}</p>
        </Message>
      ) : null}
    </section>
  );
}

// ---- profiles ----------------------------------------------------------------------------------

function ProfilesSection({ profiles, isLocal, onProfilesChanged }: Omit<Props, "profile">) {
  return (
    <section class="section" aria-labelledby="profiles-heading">

      {isLocal ? (
        <div class="stack">
          {profiles.map((p) => (
            <ProfileForm key={p.id} profile={p} onSaved={onProfilesChanged} />
          ))}
        </div>
      ) : (
        <ul class="ledger">
          {profiles.map((p) => (
            <li key={p.id}>
              <h3>{p.name}</h3>
              <p>Profile</p>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ProfileForm({ profile, onSaved }: { profile: Profile; onSaved: (profiles: Profile[]) => void }) {
  const [name, setName] = useState(profile.name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const inputId = `profile-${profile.id}`;

  useEffect(() => {
    setName(profile.name);
  }, [profile.name]);

  async function submit(e: Event) {
    e.preventDefault();
    setSaved(false);
    const trimmed = name.trim();
    if (trimmed.length === 0) {
      setError("Enter a name for the profile.");
      input.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await api.renameProfile(profile.id, trimmed);
      onSaved(result.profiles);
      setSaved(true);
    } catch (err) {
      setError(err instanceof ApiError ? err.message : "The name could not be saved. Try again.");
      input.current?.focus();
    } finally {
      setBusy(false);
    }
  }

  return (
    <form class="form" onSubmit={submit} noValidate>
      <div class="field">
        <label for={inputId}>Name of {profile.id === "p1" ? "the first" : "the second"} profile</label>
        <input
          id={inputId}
          ref={input}
          type="text"
          value={name}
          maxLength={40}
          autoComplete="off"
          aria-invalid={error ? "true" : undefined}
          aria-describedby={error ? `${inputId}-error` : undefined}
          onInput={(e) => {
            setName((e.target as HTMLInputElement).value);
            setSaved(false);
          }}
        />
        {error ? (
          <p class="error" id={`${inputId}-error`} role="alert">
            {error}
          </p>
        ) : null}
      </div>
      <div class="actions">
        <button class="button" type="submit" disabled={busy}>
          {busy ? "Saving" : "Save name"}
        </button>
        {saved ? (
          <span role="status" class="status is-good">
            Saved
          </span>
        ) : null}
      </div>
    </form>
  );
}

// ---- server ------------------------------------------------------------------------------------

function ServerSection() {
  const { result, reload } = useLoad<ServerView>(api.server);
  return (
    <section class="section" aria-labelledby="server-heading">
      <h2 id="server-heading">Server</h2>
      <p class="hint">
        Sunshine Scanner has no login, so the home network is what keeps it private. By default it listens on this
        computer only. Choose this computer's home-network address to let the second profile open it from another
        device.
      </p>
      <Async result={result} onRetry={reload}>
        {(view) => <ServerForm initial={view} />}
      </Async>
    </section>
  );
}

interface FieldErrors {
  address?: string;
  port?: string;
  reports?: string;
}

function ServerForm({ initial }: { initial: ServerView }) {
  const [view, setView] = useState(initial);
  const s = view.settings;
  const [address, setAddress] = useState(s.bind_address);
  const [port, setPort] = useState(String(s.port));
  const [allow, setAllow] = useState(s.allow_non_private);
  const [hosts, setHosts] = useState(s.extra_hosts.join("\n"));
  const [reports, setReports] = useState(s.reports_dir);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [errors, setErrors] = useState<FieldErrors>({});
  const [saved, setSaved] = useState<ServerView | null>(null);

  const addressRef = useRef<HTMLInputElement>(null);
  const portRef = useRef<HTMLInputElement>(null);
  const reportsRef = useRef<HTMLInputElement>(null);

  const needsConfirm = isIpAddress(address) && !isPrivateOrLocal(address);
  const suggestion = view.this_computer_lan_address;

  async function submit(e: Event) {
    e.preventDefault();
    setSaved(null);
    setProblem(null);

    const next: FieldErrors = {};
    if (!isIpAddress(address)) {
      next.address = "Enter an IP address, for example 127.0.0.1 or 192.168.1.20.";
    }
    const portNumber = parsePort(port);
    if (!Number.isInteger(portNumber) || portNumber < 1 || portNumber > 65535) {
      next.port = "Enter a port from 1 to 65535.";
    }
    if (reports.trim() === "") {
      next.reports = "Enter the full path of a folder for saved reports.";
    }
    setErrors(next);
    if (next.address) return void addressRef.current?.focus();
    if (next.port) return void portRef.current?.focus();
    if (next.reports) return void reportsRef.current?.focus();

    setBusy(true);
    try {
      const result = await api.saveServer({
        bind_address: address.trim(),
        port: portNumber,
        allow_non_private: needsConfirm && allow,
        extra_hosts: splitLines(hosts),
        reports_dir: reports.trim(),
      });
      setView(result);
      setSaved(result);
    } catch (err) {
      setProblem(err instanceof ApiError ? err.message : "The settings could not be saved. Try again.");
    } finally {
      setBusy(false);
    }
  }

  const runtime = view.runtime;

  return (
    <>
      <dl class="facts" aria-label="Where the app is running now">
        <dt>This window</dt>
        <dd class="mono">{view.local_url}</dd>
        <dt>Other devices</dt>
        <dd>
          {runtime.lan_addr ? (
            <>
              Listening at <span class="mono">{runtime.lan_addr}</span>
              {view.share_url ? (
                <>
                  . Give the second profile this link: <span class="mono">{view.share_url}</span>
                </>
              ) : null}
            </>
          ) : (
            "Not shared. Only this computer can open the app."
          )}
        </dd>
      </dl>

      {runtime.lan_error ? (
        <div class="spaced">
          <Message kind="problem" title="The saved address could not be used.">
            <p>{runtime.lan_error} The app is running on this computer only.</p>
          </Message>
        </div>
      ) : null}

      {view.restart_required ? (
        <div class="spaced">
          <Message title="Restart to apply the new address.">
            <p>The listening address and port change when Sunshine Scanner restarts.</p>
          </Message>
        </div>
      ) : null}

      <form class="form spaced" onSubmit={submit} noValidate>
        {problem ? (
          <Message kind="problem" title="The settings were not saved.">
            <p>{problem}</p>
          </Message>
        ) : null}

        <div class="field">
          <label for="bind-address">Listening address</label>
          <input
            id="bind-address"
            ref={addressRef}
            type="text"
            inputMode="decimal"
            autoComplete="off"
            spellcheck={false}
            value={address}
            aria-invalid={errors.address ? "true" : undefined}
            aria-describedby={`bind-address-help${errors.address ? " bind-address-error" : ""}`}
            onInput={(e) => setAddress((e.target as HTMLInputElement).value)}
          />
          <p class="help" id="bind-address-help">
            127.0.0.1 means this computer only.
            {suggestion ? ` This computer's home-network address looks like ${suggestion}.` : ""}
          </p>
          {suggestion && address.trim() !== suggestion ? (
            <p>
              <button type="button" class="link-button" onClick={() => setAddress(suggestion)}>
                Use {suggestion}
              </button>
            </p>
          ) : null}
          {errors.address ? (
            <p class="error" id="bind-address-error" role="alert">
              {errors.address}
            </p>
          ) : null}
        </div>

        {needsConfirm ? (
          <div class="field">
            <div class="check">
              <input
                id="allow-non-private"
                type="checkbox"
                checked={allow}
                aria-describedby="allow-non-private-help"
                onChange={(e) => setAllow((e.target as HTMLInputElement).checked)}
              />
              <label for="allow-non-private">I want to listen on this address</label>
              <p class="help" id="allow-non-private-help">
                {address.trim() === "0.0.0.0" || address.trim() === "::"
                  ? "This listens on every network connection of the computer, including any that reach the internet. Anyone who can reach it can read and change everything."
                  : "This is not a private home-network address. Anyone who can reach it can read and change everything."}
              </p>
            </div>
          </div>
        ) : null}

        <div class="field">
          <label for="port">Port</label>
          <input
            id="port"
            ref={portRef}
            type="text"
            inputMode="numeric"
            autoComplete="off"
            value={port}
            aria-invalid={errors.port ? "true" : undefined}
            aria-describedby={errors.port ? "port-error" : undefined}
            onInput={(e) => setPort((e.target as HTMLInputElement).value)}
          />
          {errors.port ? (
            <p class="error" id="port-error" role="alert">
              {errors.port}
            </p>
          ) : null}
        </div>

        <div class="field">
          <label for="extra-hosts">Extra host names (optional)</label>
          <textarea
            id="extra-hosts"
            value={hosts}
            spellcheck={false}
            aria-describedby="extra-hosts-help"
            onInput={(e) => setHosts((e.target as HTMLTextAreaElement).value)}
          />
          <p class="help" id="extra-hosts-help">
            One per line. Only needed if you open the app by a name such as scanner.lan. IP addresses are always
            accepted. Names not listed here are refused.
          </p>
        </div>

        <div class="field">
          <label for="reports-dir">Reports folder</label>
          <input
            id="reports-dir"
            ref={reportsRef}
            type="text"
            autoComplete="off"
            spellcheck={false}
            value={reports}
            aria-invalid={errors.reports ? "true" : undefined}
            aria-describedby={`reports-dir-help${errors.reports ? " reports-dir-error" : ""}`}
            onInput={(e) => setReports((e.target as HTMLInputElement).value)}
          />
          <p class="help" id="reports-dir-help">
            Reports are written here as files. The app never emails them. This change applies straight away.
          </p>
          {errors.reports ? (
            <p class="error" id="reports-dir-error" role="alert">
              {errors.reports}
            </p>
          ) : null}
        </div>

        <div class="actions">
          <button class="button" type="submit" disabled={busy}>
            {busy ? "Saving" : "Save server settings"}
          </button>
        </div>
      </form>

      {saved ? (
        <div class="spaced">
          <Message kind="ok" title="Server settings saved.">
            {saved.warnings.length > 0 ? (
              <ul>
                {saved.warnings.map((w) => (
                  <li key={w}>{w}</li>
                ))}
              </ul>
            ) : null}
            {saved.restart_required ? <p>Restart Sunshine Scanner to use the new address.</p> : null}
          </Message>
        </div>
      ) : null}
    </>
  );
}
