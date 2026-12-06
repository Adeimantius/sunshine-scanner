// The chosen profile is remembered in a cookie, not localStorage. Browser storage is separated by
// address *and port*, and the desktop window's loopback port can change between launches when
// the app is shared on the network; cookies ignore the port, so the choice survives restarts.
// The cookie is a convenience, not a credential: anyone can set it to either profile.

export const PROFILE_COOKIE = "sunshine_profile";
const ONE_YEAR_SECONDS = 60 * 60 * 24 * 365;

/** Reads the remembered profile id from a `document.cookie` string. */
export function readProfileId(cookieString: string): string | null {
  for (const part of cookieString.split(";")) {
    const trimmed = part.trim();
    const eq = trimmed.indexOf("=");
    if (eq < 0 || trimmed.slice(0, eq) !== PROFILE_COOKIE) continue;
    try {
      const value = decodeURIComponent(trimmed.slice(eq + 1));
      return value.length > 0 ? value : null;
    } catch {
      return null;
    }
  }
  return null;
}

/** The string to assign to `document.cookie` to remember `id`. */
export function profileCookie(id: string): string {
  return `${PROFILE_COOKIE}=${encodeURIComponent(id)}; Max-Age=${ONE_YEAR_SECONDS}; Path=/; SameSite=Strict`;
}

export function clearedProfileCookie(): string {
  return `${PROFILE_COOKIE}=; Max-Age=0; Path=/; SameSite=Strict`;
}

export function rememberProfile(id: string): void {
  document.cookie = profileCookie(id);
}

export function forgetProfile(): void {
  document.cookie = clearedProfileCookie();
}

export function rememberedProfile(): string | null {
  return readProfileId(document.cookie);
}
