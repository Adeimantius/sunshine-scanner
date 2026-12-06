import type { ComponentChildren, RefObject } from "preact";
import { useEffect, useRef } from "preact/hooks";
import type { Loaded } from "./hooks";
import { unreadLabel } from "./alerts";
import { ROUTES, isPlainClick } from "./router";
import type { Profile } from "./types";

export function Logo({ size = 36 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 40 40" aria-hidden="true" focusable="false">
      <circle cx="20" cy="15" r="8" fill="none" stroke="currentColor" stroke-width="2.5" />
      <path d="M3 27h34M7 32h26M12 37h16" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" fill="none" />
    </svg>
  );
}

/** An ordinary link that moves within the app when clicked plainly and works as a link otherwise. */
export function AppLink({
  to,
  navigate,
  class: className,
  children,
}: {
  to: string;
  navigate: (to: string) => void;
  class?: string;
  children: ComponentChildren;
}) {
  return (
    <a
      href={to}
      class={className}
      onClick={(e) => {
        if (!isPlainClick(e)) return;
        e.preventDefault();
        navigate(to);
      }}
    >
      {children}
    </a>
  );
}

export function Message({
  kind = "info",
  title,
  children,
}: {
  kind?: "info" | "problem" | "ok";
  title?: string;
  children?: ComponentChildren;
}) {
  const className = kind === "problem" ? "message is-problem" : kind === "ok" ? "message is-ok" : "message";
  return (
    <div class={className} role={kind === "problem" ? "alert" : "status"}>
      {title ? <strong>{title}</strong> : null}
      {children}
    </div>
  );
}

/** Renders loading and error states; calls `children` once the value is ready. */
export function Async<T>({
  result,
  onRetry,
  children,
}: {
  result: Loaded<T>;
  onRetry: () => void;
  children: (value: T) => ComponentChildren;
}) {
  if (result.state === "loading") {
    return (
      <p class="loading" role="status">
        Loading
      </p>
    );
  }
  if (result.state === "error") {
    return (
      <Message kind="problem" title="This could not be loaded.">
        <p>{result.message}</p>
        <p>
          <button type="button" class="link-button" onClick={onRetry}>
            Try again
          </button>
        </p>
      </Message>
    );
  }
  return <>{children(result.value)}</>;
}

export function PageHead({
  title,
  lede,
  tag,
  headingRef,
}: {
  title: string;
  lede?: string;
  tag?: string;
  headingRef?: RefObject<HTMLHeadingElement>;
}) {
  return (
    <header class="page-head">
      <h1 tabIndex={-1} ref={headingRef}>
        {title}
        {tag ? <span class="tag">{tag}</span> : null}
      </h1>
      {lede ? <p class="lede">{lede}</p> : null}
    </header>
  );
}

function Icon({ children }: { children: ComponentChildren }) {
  return (
    <svg
      width="24"
      height="24"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

/** One icon per route, drawn so each reads without its label: house, bar chart, gear. */
const ROUTE_ICONS: Record<string, ComponentChildren> = {
  "/": (
    <Icon>
      <path d="M3 11.5 12 4l9 7.5" />
      <path d="M5.5 10v10h13V10" />
      <path d="M10 20v-6h4v6" />
    </Icon>
  ),
  "/alerts": (
    <Icon>
      <path d="M6 17V11a6 6 0 0 1 12 0v6l1.5 2h-15z" />
      <path d="M10 21h4" />
    </Icon>
  ),
  "/data": (
    <Icon>
      <path d="M4 4v16h16" />
      <path d="M8.5 16v-4M12.5 16V8M16.5 16v-6" />
    </Icon>
  ),
  "/settings": (
    <Icon>
      <circle cx="12" cy="12" r="7" />
      <circle cx="12" cy="12" r="2.75" />
      <path d="M12 2.5V5M12 19v2.5M2.5 12H5M19 12h2.5M5.28 5.28l1.77 1.77M16.95 16.95l1.77 1.77M5.28 18.72l1.77-1.77M16.95 7.05l1.77-1.77" />
    </Icon>
  ),
};

export function Nav({
  path,
  navigate,
  unread = 0,
}: {
  path: string;
  navigate: (to: string) => void;
  /** Alerts this profile has not read. Shown beside the alerts link. */
  unread?: number;
}) {
  const badge = unreadLabel(unread);
  return (
    <nav class="nav" aria-label="Main">
      <ul>
        {ROUTES.map((route) => (
          <li key={route.path}>
            <a
              href={route.path}
              aria-current={route.path === path ? "page" : undefined}
              title={route.label}
              onClick={(e) => {
                if (!isPlainClick(e)) return;
                e.preventDefault();
                navigate(route.path);
              }}
            >
              {ROUTE_ICONS[route.path] ?? null}
              <span class="visually-hidden">
                {route.label}
                {route.path === "/alerts" && badge ? `, ${unread} unread` : ""}
              </span>
              {route.path === "/alerts" && badge ? (
                <span class="nav-badge" aria-hidden="true">
                  {badge}
                </span>
              ) : null}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}

export function Shell({
  profile,
  path,
  navigate,
  onSwitchProfile,
  unread,
  children,
}: {
  profile: Profile;
  path: string;
  navigate: (to: string) => void;
  onSwitchProfile: () => void;
  unread?: number;
  children: ComponentChildren;
}) {
  const mainRef = useRef<HTMLElement>(null);
  const first = useRef(true);

  // After in-page navigation, move focus to the new page so keyboard and screen-reader users
  // start at the top of it. Skipped on the first load so the page is not stolen from the browser.
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    mainRef.current?.focus({ preventScroll: false });
  }, [path]);

  return (
    <div class="shell">
      <a class="skip-link" href="#main" onClick={(e) => {
        e.preventDefault();
        mainRef.current?.focus();
      }}>
        Skip to the page
      </a>
      <main id="main" class="main" tabIndex={-1} ref={mainRef}>
        {children}
      </main>
      <aside class="rail">
        <a class="brand" href="/" title="Sunshine Scanner" onClick={(e) => {
          if (!isPlainClick(e)) return;
          e.preventDefault();
          navigate("/");
        }}>
          <Logo size={28} />
          <span class="visually-hidden">Sunshine Scanner, home</span>
        </a>
        <Nav path={path} navigate={navigate} unread={unread} />
        <div class="rail-user">
          <span class="visually-hidden">Using this device as</span>
          <span class="rail-user-name">{profile.name}</span>
          <button type="button" class="link-button" onClick={onSwitchProfile}>
            Switch profile
          </button>
        </div>
      </aside>
    </div>
  );
}

export function ProfilePicker({
  profiles,
  current,
  onChoose,
  onCancel,
}: {
  profiles: Profile[];
  current: string | null;
  onChoose: (id: string) => void;
  onCancel?: () => void;
}) {
  const headingRef = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    headingRef.current?.focus();
  }, []);
  return (
    <div class="picker">
      <main class="picker-panel">
        <h1 tabIndex={-1} ref={headingRef}>
          Who is using Sunshine Scanner on this device?
        </h1>
        <p>
          Your choice is saved on this device and used to label what you rate and write. You can
          switch at any time.
        </p>
        <ul class="picker-list">
          {profiles.map((p) => (
            <li key={p.id}>
              <button
                type="button"
                class={p.id === current ? "button" : "button is-secondary"}
                onClick={() => onChoose(p.id)}
                aria-current={p.id === current ? "true" : undefined}
              >
                {p.name}
                {p.id === current ? " (current)" : ""}
              </button>
            </li>
          ))}
        </ul>
        {onCancel ? (
          <p class="fine">
            <button type="button" class="link-button" onClick={onCancel}>
              Keep the current profile
            </button>
          </p>
        ) : null}
        <p class="fine">
          This is not a login. Anyone on this network can pick either profile, so names show who
          chose them, not who they really are.
        </p>
      </main>
    </div>
  );
}
