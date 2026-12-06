// Light and dark appearance. The choice belongs to a profile and is saved with the rest of that
// profile's preferences on the server, so it follows the profile to every device. The last choice
// is also kept in a cookie on the device, so the page can be painted in the right colours before
// the profile's preferences arrive (otherwise a dark-mode user would see a flash of light).
// Cookies, not localStorage, for the same reason the profile is: they ignore the port.

export type ThemeChoice = "system" | "light" | "dark";
export type ResolvedTheme = "light" | "dark";

export const THEME_CHOICES: { value: ThemeChoice; label: string }[] = [
  { value: "system", label: "Match this device" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

export const THEME_COOKIE = "sunshine_theme";
const ONE_YEAR_SECONDS = 60 * 60 * 24 * 365;

/** Anything that is not a known choice (a missing or damaged preference) means "match the device". */
export function parseTheme(value: unknown): ThemeChoice {
  return value === "light" || value === "dark" || value === "system" ? value : "system";
}

export function resolveTheme(choice: ThemeChoice, systemPrefersDark: boolean): ResolvedTheme {
  if (choice === "system") return systemPrefersDark ? "dark" : "light";
  return choice;
}

/** Returns the preferences with the theme set, leaving every other preference as it was. */
export function withTheme(prefs: Record<string, unknown>, choice: ThemeChoice): Record<string, unknown> {
  return { ...prefs, theme: choice };
}

/** Reads the remembered choice from a `document.cookie` string. */
export function readThemeCookie(cookieString: string): ThemeChoice {
  for (const part of cookieString.split(";")) {
    const trimmed = part.trim();
    const eq = trimmed.indexOf("=");
    if (eq < 0 || trimmed.slice(0, eq) !== THEME_COOKIE) continue;
    return parseTheme(trimmed.slice(eq + 1));
  }
  return "system";
}

/** The string to assign to `document.cookie` to remember `choice`. */
export function themeCookie(choice: ThemeChoice): string {
  return `${THEME_COOKIE}=${choice}; Max-Age=${ONE_YEAR_SECONDS}; Path=/; SameSite=Strict`;
}

// ---- the page -------------------------------------------------------------------------------

let current: ThemeChoice = "system";
let query: MediaQueryList | null = null;

function paint(): void {
  document.documentElement.dataset.theme = resolveTheme(current, query?.matches ?? false);
}

/** The choice remembered on this device, or "system" on a first visit. */
export function storedTheme(): ThemeChoice {
  return readThemeCookie(document.cookie);
}

/** Paints the page in `choice`, remembers it on this device, and follows the device while it is "system". */
export function applyTheme(choice: ThemeChoice): void {
  current = choice;
  if (!query && typeof window.matchMedia === "function") {
    query = window.matchMedia("(prefers-color-scheme: dark)");
    query.addEventListener("change", paint);
  }
  paint();
  document.cookie = themeCookie(choice);
}
