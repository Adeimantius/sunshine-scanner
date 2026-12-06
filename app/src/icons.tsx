import type { ComponentChildren } from "preact";

// Small icons for property numbers. They replace sentences: a number is shown either with a
// one-word label (the details lists) or with its icon (lists and cards). The word is always in the
// page for screen readers, and colour is never the only signal.

export type IconName = "bed" | "bath" | "floor" | "lot" | "built" | "price" | "seen" | "link" | "warn" | "down" | "up";

const SHAPES: Record<IconName, ComponentChildren> = {
  bed: (
    <>
      <path d="M3 6v12" />
      <path d="M3 14h18v4" />
      <path d="M21 14v-2a3 3 0 0 0-3-3h-7v5" />
      <circle cx="7" cy="11" r="1.5" />
    </>
  ),
  bath: (
    <>
      <path d="M4 12h16v3a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4z" />
      <path d="M6 12V6a2 2 0 0 1 4 0" />
      <path d="M7 19l-1 2M17 19l1 2" />
    </>
  ),
  floor: (
    <>
      <path d="M3 11.5 12 4l9 7.5" />
      <path d="M5.5 10v10h13V10" />
    </>
  ),
  lot: (
    <>
      <path d="M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4" />
      <path d="M9 9h6v6H9z" />
    </>
  ),
  built: (
    <>
      <rect x="4" y="5" width="16" height="15" rx="1" />
      <path d="M4 10h16M9 3v4M15 3v4" />
    </>
  ),
  price: (
    <>
      <path d="M3 12V4h8l10 10-8 8z" />
      <circle cx="8" cy="8" r="1.5" />
    </>
  ),
  seen: (
    <>
      <path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z" />
      <circle cx="12" cy="12" r="3" />
    </>
  ),
  link: (
    <>
      <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1" />
      <path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
    </>
  ),
  warn: (
    <>
      <path d="M12 4 2.5 20h19z" />
      <path d="M12 10v4M12 17v.5" />
    </>
  ),
  down: <path d="M5 8h14l-7 9z" />,
  up: <path d="M5 16h14l-7-9z" />,
};

export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return (
    <svg
      class={`icon icon-${name}`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {SHAPES[name]}
    </svg>
  );
}

/** An icon and a value. The one-word label is read aloud but not shown. */
export function Stat({ icon, label, children }: { icon: IconName; label: string; children: ComponentChildren }) {
  return (
    <span class="stat">
      <Icon name={icon} />
      <span class="visually-hidden">{label} </span>
      {children}
    </span>
  );
}

/**
 * A listing's status as a coloured pill. The word is always shown. Active is green, pending is
 * blue, sold is solid, and the three that ended without a sale (expired, cancelled, withdrawn) are
 * muted with a dashed edge, so they differ by shape as well as colour.
 */
export function StatusPill({ status, label }: { status: string; label: string }) {
  return <span class={`pill pill-${status}`}>{label}</span>;
}
