import { useEffect, useState } from "preact/hooks";
import { ApiError, api, setActiveProfile } from "./api";
import { Async, Message, PageHead, ProfilePicker, Shell } from "./components";
import { useLoad } from "./hooks";
import { forgetProfile, rememberProfile, rememberedProfile } from "./profile";
import { isPlainClick, propertyRouteFor, routeFor, useLocationPath } from "./router";
import { applyTheme, parseTheme } from "./theme";
import type { Profile, Session } from "./types";
import { AlertsPage } from "./pages/AlertsPage";
import { DataPage } from "./pages/DataPage";
import { MarketPage } from "./pages/MarketPage";
import { PropertyPage } from "./pages/PropertyPages";
import { SettingsPage } from "./pages/SettingsPage";

export function App() {
  const { result, reload } = useLoad<Session>(api.session);
  return (
    <Async result={result} onRetry={reload}>
      {(session) => <Signed session={session} />}
    </Async>
  );
}

function Signed({ session }: { session: Session }) {
  const [profiles, setProfiles] = useState<Profile[]>(session.profiles);
  const [chosen, setChosen] = useState<string | null>(rememberedProfile());
  const [switching, setSwitching] = useState(false);
  const [path, navigate] = useLocationPath();
  const [unread, setUnread] = useState(0);

  const profile = profiles.find((p) => p.id === chosen) ?? null;

  // A remembered profile that no longer exists is dropped, so the picker is shown again.
  useEffect(() => {
    if (chosen && !profile) {
      forgetProfile();
      setChosen(null);
    }
  }, [chosen, profile]);

  setActiveProfile(profile ? profile.id : null);

  // The theme is part of the profile's saved preferences, so it follows the profile to this device.
  // If the preferences cannot be read, the theme remembered on this device stays.
  const profileId = profile?.id ?? null;
  useEffect(() => {
    if (!profileId) return;
    let current = true;
    api.preferences(profileId).then(
      (prefs) => {
        if (current) applyTheme(parseTheme(prefs["theme"]));
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, [profileId]);

  // The count beside the alerts link follows the profile, and is read again on every page change
  // and whenever alerts are read, so it stays right without polling. If it cannot be read, the
  // last count stays.
  const refreshUnread = () => {
    if (!profileId) return;
    api.alertCount().then(
      (r) => setUnread(r.unread),
      () => {},
    );
  };
  useEffect(refreshUnread, [profileId, path]);

  if (!profile || switching) {
    return (
      <ProfilePicker
        profiles={profiles}
        current={profile?.id ?? null}
        onCancel={profile ? () => setSwitching(false) : undefined}
        onChoose={(id) => {
          rememberProfile(id);
          setChosen(id);
          setSwitching(false);
        }}
      />
    );
  }

  const route = routeFor(path);
  const propertyRoute = propertyRouteFor(path);

  return (
    <Shell
      profile={profile}
      path={path}
      navigate={navigate}
      onSwitchProfile={() => setSwitching(true)}
      unread={unread}
    >
      {route?.path === "/" ? <MarketPage key={profile.id} profile={profile} navigate={navigate} /> : null}
      {route?.path === "/data" ? <DataPage profiles={profiles} navigate={navigate} /> : null}
      {route?.path === "/alerts" ? (
        <AlertsPage key={profile.id} profiles={profiles} navigate={navigate} onChanged={refreshUnread} />
      ) : null}
      {propertyRoute ? (
        <PropertyPage
          route={propertyRoute}
          profiles={profiles}
          me={profile.id}
          navigate={navigate}
          onViewed={refreshUnread}
        />
      ) : null}
      {route?.path === "/settings" ? (
        <SettingsPage profile={profile} profiles={profiles} isLocal={session.is_local} onProfilesChanged={setProfiles} />
      ) : null}
      {route === null && propertyRoute === null ? <NotFound navigate={navigate} /> : null}
    </Shell>
  );
}

function NotFound({ navigate }: { navigate: (to: string) => void }) {
  return (
    <>
      <PageHead title="Page not found" />
      <Message>
        <p>
          There is no page at this address.{" "}
          <a
            href="/"
            onClick={(e) => {
              if (!isPlainClick(e)) return;
              e.preventDefault();
              navigate("/");
            }}
          >
            Go to the market page
          </a>
          .
        </p>
      </Message>
    </>
  );
}

export { ApiError };
