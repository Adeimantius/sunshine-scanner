import { useEffect, useState } from "preact/hooks";

export interface RouteDef {
  path: string;
  label: string;
}

export const ROUTES: RouteDef[] = [
  { path: "/", label: "Market" },
  { path: "/data", label: "Data" },
  { path: "/settings", label: "Settings" },
];

export function normalizePath(pathname: string): string {
  const trimmed = pathname.replace(/\/+$/, "");
  return trimmed === "" ? "/" : trimmed;
}

export function routeFor(pathname: string): RouteDef | null {
  const path = normalizePath(pathname);
  return ROUTES.find((r) => r.path === path) ?? null;
}

/** Tracks the browser location. Links are ordinary anchors, so they work without scripts too. */
export function useLocationPath(): [string, (to: string) => void] {
  const [path, setPath] = useState(() => normalizePath(window.location.pathname));

  useEffect(() => {
    const onPop = () => setPath(normalizePath(window.location.pathname));
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);

  const navigate = (to: string) => {
    const next = normalizePath(to);
    if (next === path) return;
    window.history.pushState({}, "", next);
    setPath(next);
  };
  return [path, navigate];
}

/** True for a plain left click that should be handled in-page rather than by the browser. */
export function isPlainClick(e: MouseEvent): boolean {
  return e.button === 0 && !e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && !e.defaultPrevented;
}
