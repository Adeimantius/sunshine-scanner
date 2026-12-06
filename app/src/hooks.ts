import { useCallback, useEffect, useRef, useState } from "preact/hooks";

export type Loaded<T> =
  | { state: "loading" }
  | { state: "error"; message: string }
  | { state: "ready"; value: T };

/**
 * Runs `load` on mount, whenever `reload` is called, and whenever `key` changes (for example the
 * selected community). Results that arrive after a newer request started are ignored.
 */
export function useLoad<T>(load: () => Promise<T>, key = ""): { result: Loaded<T>; reload: () => void } {
  const [result, setResult] = useState<Loaded<T>>({ state: "loading" });
  const latest = useRef(0);
  const loadRef = useRef(load);
  loadRef.current = load;

  // A refresh keeps the data already on screen (and the page state around it, such as the
  // message after a button press) instead of swapping the page for "Loading". Only the first
  // load, a changed key, or a retry after an error shows the loading state.
  const run = useCallback((refresh: boolean) => {
    const ticket = ++latest.current;
    setResult((previous) => (refresh && previous.state === "ready" ? previous : { state: "loading" }));
    loadRef.current().then(
      (value) => {
        if (ticket === latest.current) setResult({ state: "ready", value });
      },
      (error: unknown) => {
        if (ticket === latest.current) {
          setResult({
            state: "error",
            message: error instanceof Error ? error.message : "Something went wrong. Try again.",
          });
        }
      },
    );
  }, []);

  useEffect(() => {
    run(false);
    return () => {
      latest.current++;
    };
  }, [run, key]);

  const reload = useCallback(() => run(true), [run]);
  return { result, reload };
}

/** Sets the document title and returns focus handling for the page heading after navigation. */
export function usePageTitle(title: string): void {
  useEffect(() => {
    document.title = `${title} - Sunshine Scanner`;
  }, [title]);
}
