// End-to-end check of how the dashboard treats STALE data (collected over 90 days ago).
// PRD 6.8: stale data is kept and flagged, never shown as current, and left out of headline
// figures unless the user includes it. run-e2e.ps1 -Scenario stale starts the app on a cache
// whose files are dated 200 days ago, then runs this.

import { rmSync } from "node:fs";
import { join } from "node:path";
import { launch, sleep } from "./cdp.mjs";

const BASE = process.env.E2E_BASE ?? "http://127.0.0.1:8787";
const checks = [];
function check(name, ok, detail = "") {
  checks.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}
const text = () => `document.body.innerText`;
const click = (label) => `(() => {
  const b = [...document.querySelectorAll("button")].find((x) => x.textContent.trim() === ${JSON.stringify(label)});
  if (!b) throw new Error("no button: ${label}");
  b.click();
})()`;

const session = await launch({ profileDir: join(import.meta.dirname, "..", "target", "e2e-stale-profile"), port: 9334 });
async function until(expression) {
  for (let i = 0; i < 100; i++) {
    if (await session.eval(expression)) return true;
    await sleep(50);
  }
  return false;
}

try {
  await session.goto(BASE + "/");
  await session.eval(click("Profile 1"));
  await until(`!!document.querySelector("#community")`);

  // Collect the (old) data the way a user would.
  await session.goto(BASE + "/data");
  await until(`!![...document.querySelectorAll("button")].find(b => b.textContent.trim() === "Check for new data now")`);
  await session.eval(click("Check for new data now"));
  await until(`document.body.innerText.includes("Check finished.")`);
  const data = await session.eval(text());
  check("the Data page grades the source Stale and says how old it is", /Stale\s+Checked 2\d\d days ago/.test(data.replace(/\n/g, " ")) || (data.includes("Stale") && /Checked 2\d\d days ago/.test(data)), data.match(/Collected[^\n]*\n[^\n]*/)?.[0] ?? "");

  await session.goto(BASE + "/");
  await until(`!!document.querySelector(".stale-hold")`);
  let body = await session.eval(text());
  check("a stale figure is held back from the headline, with the reason", body.includes("This figure is stale.") && body.includes("more than 90 days ago"));
  check("no headline number is shown while it is held back", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 0);
  check("the provenance still says it is stale rather than current", (await session.eval(`document.querySelector(".provenance").innerText`)).includes("Stale, checked"));
  check("the data is kept and visible lower down, flagged stale beside the chart", (await session.eval(`document.querySelectorAll(".tide").length`)) === 1 && (await session.eval(`document.querySelector(".year-fresh")?.innerText`))?.startsWith("Stale: collected"));
  check("the freshness mark is drawn faint and with fewer lines", (await session.eval(`(() => { const m = document.querySelector(".provenance .fresh-mark"); return Number(m.getAttribute("opacity")) <= 0.25 && m.querySelectorAll("path.on").length === 1; })()`)));

  await session.eval(click("Include stale figures"));
  await until(`document.querySelectorAll(".reading-figure").length === 1`);
  body = await session.eval(text());
  check("choosing to include stale figures shows the number, still marked stale", (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "57" && (await session.eval(`document.querySelector(".provenance").innerText`)).includes("Stale, checked"));

  // A refresh that fails must show beside the data that is still on screen. Remove one year's
  // description from the cache, as if the publisher had dropped it, and check again.
  rmSync(join(import.meta.dirname, "..", "target", "stale-cache", "pkg_2022.json"));
  await session.goto(BASE + "/data");
  await until(`!![...document.querySelectorAll("button")].find(b => b.textContent.trim() === "Check for new data now")`);
  await session.eval(click("Check for new data now"));
  await until(`document.body.innerText.includes("The check did not finish.") && document.body.innerText.includes("Nothing from this check was stored")`);
  body = await session.eval(text());
  check("a failed check says so on the Data page and that nothing was stored", body.includes("The check did not finish.") && body.includes("The publisher has no 2022 dataset") && body.includes("Nothing from this check was stored"));

  await session.goto(BASE + "/");
  await until(`!!document.querySelector(".stale-hold, .reading-figure")`);
  body = await session.eval(text());
  check("the Market page warns that the last check failed, and why", body.includes("The last check for new data failed.") && body.includes("The publisher has no 2022 dataset"));
  const flat = body.replace(/\n/g, " ");
  check("it names the last good collection and how old it is", /last good collection \(.*\), which was 200 days ago/.test(flat), flat.match(/last good collection.{0,80}/)?.[0] ?? "");
    check("the figures themselves are unchanged and still flagged stale", (await session.eval(`document.querySelectorAll(".tide").length`)) === 1 && body.includes("Stale"));

  const imports = await session.eval(`fetch("/api/data").then(r => r.json()).then(j => j.imports.map(i => i.status + ":" + i.values_new))`);
  check("the first import was recorded as completed with all values new, and the failure after it", imports[0] === "failed:0" && imports[1] === "completed:1128", JSON.stringify(imports));

} finally {
  await session.close();
}

const failed = checks.filter((ok) => !ok).length;
console.log(`\n${checks.length - failed}/${checks.length} checks passed`);
process.exit(failed === 0 ? 0 : 1);
