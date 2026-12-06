// Screenshots the comparison states with SYNTHETIC data, which the app cannot show yet because it
// has one source. Renders src/testing/previewPage.tsx on the server with Vite, wraps it in the
// app's built stylesheet, and photographs it in headless Edge at two widths.
//
//   npm run build      (so dist/ has the stylesheet)
//   node branding/preview.mjs
// Output: target/preview/compare-wide.png and compare-narrow.png

import { mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { createServer } from "vite";
import { launch } from "./cdp.mjs";

const root = join(import.meta.dirname, "..");
const out = join(root, "target", "preview");
mkdirSync(out, { recursive: true });

const css = readdirSync(join(root, "dist", "assets")).filter((f) => f.endsWith(".css"));
if (css.length === 0) throw new Error("Run `npm run build` first: dist/ has no stylesheet.");

const server = await createServer({ root, server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
let body;
try {
  const mod = await server.ssrLoadModule("/src/testing/previewPage.tsx");
  body = mod.page();
} finally {
  await server.close();
}

const href = relative(out, join(root, "dist", "assets", css[0])).replaceAll("\\", "/");
const html = `<!doctype html><html lang="en-CA"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="${href}">
<style>.preview-title{margin:3rem 0 0;padding:.4rem .8rem;background:#315F70;color:#fff;font-weight:700;display:inline-block}
.preview-state{margin-bottom:2rem}</style></head>
<body><main class="main" style="max-width:62rem;margin:0 auto">${body}</main></body></html>`;
const file = join(out, "compare.html");
writeFileSync(file, html);

const session = await launch({ profileDir: join(root, "target", "preview-edge-profile"), port: 9335 });
try {
  for (const [label, width, mobile] of [["wide", 1100, false], ["narrow", 390, true]]) {
    await session.send("Emulation.setDeviceMetricsOverride", { width, height: 900, deviceScaleFactor: 1, mobile });
    await session.goto("file:///" + file.replaceAll("\\", "/"));
    const h = await session.eval("document.documentElement.scrollHeight");
    const overflow = await session.eval("document.documentElement.scrollWidth - document.documentElement.clientWidth");
    const shot = await session.send("Page.captureScreenshot", {
      format: "png",
      captureBeyondViewport: true,
      clip: { x: 0, y: 0, width, height: Math.min(h, 4000), scale: 1 },
    });
    writeFileSync(join(out, `compare-${label}.png`), Buffer.from(shot.data, "base64"));
    console.log(`compare-${label}: ${width}x${h} horizontalOverflow=${overflow}`);
  }
} finally {
  await session.close();
}
