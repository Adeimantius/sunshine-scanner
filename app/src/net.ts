/** Mirrors the server's rule so the form can ask for confirmation. The server stays the authority. */

function parseIpv4(text: string): number[] | null {
  const parts = text.split(".");
  if (parts.length !== 4) return null;
  const octets: number[] = [];
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n > 255) return null;
    octets.push(n);
  }
  return octets;
}

function looksLikeIpv6(text: string): boolean {
  return text.includes(":") && /^[0-9a-f:.]+$/i.test(text) && (text.match(/:/g) ?? []).length >= 2;
}

export function isIpAddress(text: string): boolean {
  const t = text.trim();
  return parseIpv4(t) !== null || looksLikeIpv6(t);
}

/** Loopback, private (RFC 1918 and unique-local) and link-local addresses. */
export function isPrivateOrLocal(text: string): boolean {
  const t = text.trim().toLowerCase();
  const v4 = parseIpv4(t);
  if (v4) {
    const [a, b] = v4 as [number, number, number, number];
    return (
      a === 127 ||
      a === 10 ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 169 && b === 254)
    );
  }
  if (!looksLikeIpv6(t)) return false;
  if (t === "::1") return true;
  const first = t.split(":")[0] ?? "";
  if (first === "") return false;
  const head = Number.parseInt(first, 16);
  if (Number.isNaN(head)) return false;
  const uniqueLocal = head >= 0xfc00 && head <= 0xfdff;
  const linkLocal = head >= 0xfe80 && head <= 0xfebf;
  return uniqueLocal || linkLocal;
}
