// Screenshots every page of the running app in headless Edge, at desktop and phone widths.
//
// Start the built app first, on a throwaway data folder:
//   $env:SUNSHINE_DATA_DIR = "<some empty folder>"; target\debug\sunshine-scanner.exe
// Then, from the app folder:  node branding/shots.mjs
// Output: target/shots/*.png (target/shots-dark/*.png when SHOTS_THEME=dark)

import { spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const BASE = process.env.SHOTS_BASE ?? "http://127.0.0.1:8787";
const EDGE = join(process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)", "Microsoft/Edge/Application/msedge.exe");
const THEME = process.env.SHOTS_THEME; // "dark" or "light"; unset follows the browser
const OUT = join(import.meta.dirname, "..", "target", THEME === "dark" ? "shots-dark" : "shots");
const PROFILE_DIR = join(import.meta.dirname, "..", "target", "shots-edge-profile");
const PORT = 9333;

rmSync(OUT, { recursive: true, force: true });
rmSync(PROFILE_DIR, { recursive: true, force: true });
mkdirSync(OUT, { recursive: true });

const edge = spawn(
  EDGE,
  ["--headless=new", "--disable-gpu", `--remote-debugging-port=${PORT}`, `--user-data-dir=${PROFILE_DIR}`, "about:blank"],
  { stdio: "ignore" },
);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitForTarget() {
  for (let i = 0; i < 60; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
      const page = list.find((t) => t.type === "page");
      if (page) return page.webSocketDebuggerUrl;
    } catch {
      /* not up yet */
    }
    await sleep(250);
  }
  throw new Error("Edge did not start");
}

function connect(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    let id = 0;
    const pending = new Map();
    const listeners = [];
    ws.onmessage = (event) => {
      const msg = JSON.parse(event.data);
      if (msg.id && pending.has(msg.id)) {
        const { ok, fail } = pending.get(msg.id);
        pending.delete(msg.id);
        msg.error ? fail(new Error(msg.error.message)) : ok(msg.result);
      } else if (msg.method) {
        listeners.forEach((l) => l(msg));
      }
    };
    ws.onerror = () => reject(new Error("devtools connection failed"));
    ws.onopen = () =>
      resolve({
        send: (method, params = {}) =>
          new Promise((ok, fail) => {
            const n = ++id;
            pending.set(n, { ok, fail });
            ws.send(JSON.stringify({ id: n, method, params }));
          }),
        on: (fn) => listeners.push(fn),
        close: () => ws.close(),
      });
  });
}

async function main() {
  const cdp = await connect(await waitForTarget());
  const messages = [];
  cdp.on((m) => {
    if (m.method === "Runtime.exceptionThrown") messages.push(m.params.exceptionDetails.text);
    if (m.method === "Log.entryAdded" && m.params.entry.level === "error") messages.push(m.params.entry.text);
  });
  await cdp.send("Page.enable");
  await cdp.send("Runtime.enable");
  await cdp.send("Log.enable");
  await cdp.send("Network.enable");

  const sizes = { wide: [1200, 820], narrow: [390, 844] };
  const everyPage = [
    ["picker", "/", null],
    ["market", "/", "p1"],
    ["data", "/data", "p1"],
    ["settings", "/settings", "p1"],
    ["property-new", "/properties/new", "p1"],
    ["property", "/properties/1", "p1"],
    ["property-edit", "/properties/1/edit", "p1"],
  ];
  // SHOTS_PAGES=property takes only the market page and the property pages (needs a record 1).
  const pages =
    process.env.SHOTS_PAGES === "property"
      ? everyPage.filter(([name]) => name === "market" || name.startsWith("property"))
      : everyPage;

  for (const [name, path, profile] of pages) {
    for (const [label, [width, height]] of Object.entries(sizes)) {
      await cdp.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: label === "narrow",
      });
      await cdp.send("Network.clearBrowserCookies");
      if (THEME) {
        const host = new URL(BASE).hostname;
        await cdp.send("Network.setCookie", { name: "sunshine_theme", value: THEME, domain: host, path: "/" });
      }
      if (profile) {
        const host = new URL(BASE).hostname;
        await cdp.send("Network.setCookie", { name: "sunshine_profile", value: profile, domain: host, path: "/" });
      }
      await cdp.send("Page.navigate", { url: BASE + path });
      await sleep(1500);
      const metrics = await cdp.send("Page.getLayoutMetrics");
      const full = metrics.cssContentSize;
      const shot = await cdp.send("Page.captureScreenshot", {
        format: "png",
        captureBeyondViewport: true,
        clip: { x: 0, y: 0, width, height: Math.min(Math.ceil(full.height), 2400), scale: 1 },
      });
      writeFileSync(join(OUT, `${name}-${label}.png`), Buffer.from(shot.data, "base64"));
      // The chart sits low on a long page, so also capture it by itself.
      if (name === "market") {
        const box = await cdp.send("Runtime.evaluate", {
          expression: `(() => { const el = document.querySelector(".tide"); if (!el) return null; const r = el.getBoundingClientRect(); return { x: 0, y: r.top + window.scrollY - 60, width: window.innerWidth, height: r.height + 100 }; })()`,
          returnByValue: true,
        });
        if (box.result.value) {
          const crop = await cdp.send("Page.captureScreenshot", {
            format: "png",
            captureBeyondViewport: true,
            clip: { ...box.result.value, scale: 1 },
          });
          writeFileSync(join(OUT, `chart-${label}.png`), Buffer.from(crop.data, "base64"));
        }
      }
      if (name === "settings") {
        const box = await cdp.send("Runtime.evaluate", {
          expression: `(() => { const el = document.getElementById("sources-heading")?.closest("section"); if (!el) return null; el.querySelectorAll("details").forEach(d => d.open = true); const r = el.getBoundingClientRect(); return { x: 0, y: r.top + window.scrollY - 20, width: window.innerWidth, height: Math.min(r.height + 40, 2300) }; })()`,
          returnByValue: true,
        });
        if (box.result.value) {
          const crop = await cdp.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { ...box.result.value, scale: 1 } });
          writeFileSync(join(OUT, `sources-${label}.png`), Buffer.from(crop.data, "base64"));
        }
      }
      const overflow = await cdp.send("Runtime.evaluate", {
        expression: "document.documentElement.scrollWidth - document.documentElement.clientWidth",
        returnByValue: true,
      });
      console.log(`${name}-${label}: ${width}x${Math.ceil(full.height)} horizontalOverflow=${overflow.result.value}`);
    }
  }
  if (messages.length) console.log("browser errors:", messages);
  else console.log("no browser errors");
  cdp.close();
}

try {
  await main();
} finally {
  edge.kill();
}
