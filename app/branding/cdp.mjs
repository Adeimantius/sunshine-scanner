// A tiny Chrome DevTools Protocol client for driving headless Edge in the screenshot and
// end-to-end scripts. Node 22+ provides fetch and WebSocket, so there are no dependencies.

import { spawn } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export function edgePath() {
  const base = process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)";
  return join(base, "Microsoft", "Edge", "Application", "msedge.exe");
}

/** Starts headless Edge with a clean profile and returns a connected page session. */
export async function launch({ profileDir, port = 9333 }) {
  rmSync(profileDir, { recursive: true, force: true });
  mkdirSync(profileDir, { recursive: true });
  const edge = spawn(
    edgePath(),
    ["--headless=new", "--disable-gpu", `--remote-debugging-port=${port}`, `--user-data-dir=${profileDir}`, "about:blank"],
    { stdio: "ignore" },
  );

  let wsUrl = null;
  for (let i = 0; i < 60 && !wsUrl; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      wsUrl = list.find((t) => t.type === "page")?.webSocketDebuggerUrl ?? null;
    } catch {
      /* not up yet */
    }
    if (!wsUrl) await sleep(250);
  }
  if (!wsUrl) {
    edge.kill();
    throw new Error("Edge did not start");
  }

  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = () => reject(new Error("devtools connection failed"));
  });

  let id = 0;
  const pending = new Map();
  const listeners = [];
  ws.onmessage = (event) => {
    const msg = JSON.parse(event.data);
    if (msg.id && pending.has(msg.id)) {
      const { ok, fail } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) fail(new Error(msg.error.message));
      else ok(msg.result);
    } else if (msg.method) {
      listeners.forEach((l) => l(msg));
    }
  };

  const session = {
    send: (method, params = {}) =>
      new Promise((ok, fail) => {
        const n = ++id;
        pending.set(n, { ok, fail });
        ws.send(JSON.stringify({ id: n, method, params }));
      }),
    on: (fn) => listeners.push(fn),
    /** Evaluates an expression in the page and returns its value (promises are awaited). */
    async eval(expression) {
      const r = await session.send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    },
    /** Navigates, then waits until the page has loaded and the app has finished loading its data. */
    async goto(url) {
      await session.send("Page.navigate", { url });
      await sleep(150);
      await session.settle();
    },
    /** Waits until nothing on the page says "Loading" or is mid-save, and the page has stopped changing. */
    async settle(timeoutMs = 8000) {
      const quiet = `document.readyState === "complete" && !!document.getElementById("app")?.firstChild
        && !document.body.innerText.includes("Loading")
        && document.querySelector(".save-note")?.innerText.trim() !== "Saving"
        && ![...document.querySelectorAll("button[disabled]")].some(b => /^(Saving|Checking)$/.test(b.textContent.trim()))`;
      const until = Date.now() + timeoutMs;
      let stable = 0;
      let last = "";
      while (Date.now() < until) {
        let now = "";
        try {
          now = (await session.eval(quiet)) ? await session.eval(`document.body.innerText.length + ":" + document.querySelectorAll("*").length`) : "";
        } catch {
          now = "";
        }
        stable = now !== "" && now === last ? stable + 1 : 0;
        last = now;
        if (stable >= 2) return;
        await sleep(80);
      }
    },
    async close() {
      ws.close();
      edge.kill();
    },
  };
  await session.send("Page.enable");
  await session.send("Runtime.enable");
  await session.send("Network.enable");
  return session;
}
