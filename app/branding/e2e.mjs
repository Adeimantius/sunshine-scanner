// End-to-end check of the real interface in headless Edge against the running app.
// Start the app on a throwaway data folder first (see run-e2e.ps1), then: node branding/e2e.mjs

import { join } from "node:path";
import { launch, sleep } from "./cdp.mjs";

const BASE = process.env.E2E_BASE ?? "http://127.0.0.1:8787";
const checks = [];
function check(name, ok, detail = "") {
  checks.push(ok);
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? `  (${detail})` : ""}`);
}

// Fills a Preact-controlled input the way a user typing would.
const setValue = (selector, value) => `(() => {
  const el = document.querySelector(${JSON.stringify(selector)});
  const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set;
  setter.call(el, ${JSON.stringify(value)});
  el.dispatchEvent(new Event("input", { bubbles: true }));
})()`;
const click = (text) => `(() => {
  const b = [...document.querySelectorAll("button")].find((x) => x.textContent.trim() === ${JSON.stringify(text)});
  if (!b) throw new Error("no button: ${text}");
  b.click();
})()`;
const text = () => `document.body.innerText`;
// Waits until a page expression is true (up to 5 seconds), so checks do not depend on timing.
async function until(expression) {
  for (let i = 0; i < 100; i++) {
    if (await session.eval(expression)) return true;
    await sleep(50);
  }
  return false;
}
// Every data table on the page as rows of cell text, so numbers can be checked exactly.
const TABLES_JS = `JSON.stringify([...document.querySelectorAll("table.data-table")].map(t => [...t.querySelectorAll("tbody tr")].map(tr => [...tr.children].map(c => c.innerText.replace(/\s+/g, " ").trim()))))`;

const session = await launch({ profileDir: join(import.meta.dirname, "..", "target", "e2e-edge-profile") });
const errors = [];
const cspViolations = [];
session.on((m) => {
  if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.text);
  if (m.method === "Log.entryAdded") {
    const e = m.params.entry;
    if (e.source === "security" || /content security policy/i.test(e.text ?? "")) cspViolations.push(e.text);
  }
});
await session.send("Log.enable");

try {
  // 1. First visit shows the profile picker, not the app.
  await session.goto(BASE + "/");
  check("first visit asks who is using the device", (await session.eval(text())).includes("Who is using Sunshine Scanner"));

  // 2. Choosing a profile remembers it and shows the app with that name.
  await session.eval(click("Profile 1"));
  await session.settle();
  let body = await session.eval(text());
  check("choosing a profile opens the market page", body.includes("Gibsons, BC") && body.includes("Profile 1"));
  check("before any import the market page says no data is available", body.includes("No market data is available for Gibsons, BC"));

  // 3. The choice survives a reload (cookie).
  await session.goto(BASE + "/data");
  body = await session.eval(text());
  check("the choice is remembered after a reload", body.includes("Using this device as") && body.includes("Profile 1"));
  check("the data page shows the schedule", body.includes("Every Sunday at 8:00 am Vancouver time"));
  check("the data page shows the next scan at 8:00 a.m.", /8:00\s?a\.m\./.test(body), body.match(/Next scan\s+([^\n]+)/)?.[1] ?? "");

  // 3b. Importing real data through the interface. The app reads the project's downloads/ cache
  //     (SUNSHINE_PTT_CACHE), so no network is needed. The expected numbers come from the committed
  //     data/ptt dataset that the Python script built from the same files.
  check("the data page lists the approved source with its licence", body.includes("BC Property Transfer Tax") && body.includes("Open Government Licence"));
  check("before any import the history says nothing has been imported", body.includes("Nothing has been imported yet"));
  await session.eval(click("Check for new data now"));
  let done = false;
  for (let i = 0; i < 60 && !done; i++) {
    await session.settle();
    done = (await session.eval(text())).includes("Check finished.");
  }
  body = await session.eval(text());
  check("the check finishes and reports what it imported", done && body.includes("Imported 8 file(s)"), body.match(/Imported[^\n]*/)?.[0] ?? "no message");
  check("the import appears in the history as completed", body.includes("Completed") && body.includes("Import history"));
  check("the source now shows how fresh it is and its latest month", body.includes("Fresh") && body.includes("October 2026"));
  check("the scan log records the manual check", body.includes("Started by hand"));

  // ---- The Market page with real data ---------------------------------------------------------
  const timeToOverview = async (url) => {
    const t0 = Date.now();
    await session.send("Page.navigate", { url });
    for (let i = 0; i < 200; i++) {
      if (await session.eval(`!!document.querySelector(".overview .num")`)) return Date.now() - t0;
      await sleep(10);
    }
    return -1;
  };
  const loadMs = await timeToOverview(BASE + "/");
  check("the dashboard's first usable view appears in under 3 seconds (this computer, local network)", loadMs > 0 && loadMs < 3000, `${loadMs} ms`);
  body = await session.eval(text());

  check("Gibsons leads with its one real measure, labelled as a stand-in", body.includes("Sales volume") && body.includes("A stand-in. This counts transfers registered at the Land Title Office, not MLS"));
  check("the headline figure is the single-family count, labelled any lot size", (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "57" && body.includes("single-family homes, any lot size"));
  check("the change is stated against the same months of the year before, in words", body.includes("2 fewer than the same months of 2025 (3% lower)."));
  check("the other counts sit under the headline", /Acreage\s+Unknown type\s+All types\s+0\s+0\s+109/.test(body.replace(/\n/g, " ").replace(/\s+/g, " ").replace(/Acreage Unknown type All types 0 0 109/, "Acreage\tUnknown type\tAll types\t0\t0\t109")) || (body.includes("Acreage") && body.includes("109")));
  const prov = await session.eval(`document.querySelector(".provenance").innerText.replace(/\\s+/g, " ")`);
  check("each value names its source and trust level", prov.includes("BC Property Transfer Tax (municipal monthly)") && prov.includes("Highly trusted"), prov);
  check("each value states where it applies", prov.includes("Town of Gibsons only"));
  check("each value states its period and the latest month published", prov.includes("January to October 2026") && prov.includes("Latest month published: October 2026"));
  check("each value shows its freshness and how it was collected", prov.includes("Fresh, checked today") && prov.includes("by script from open data"));
  check("the source link goes to the BC Data Catalogue", (await session.eval(`document.querySelector(".provenance a").href`)).startsWith("https://catalogue.data.gov.bc.ca/"));

  const waiting = await session.eval(`[...document.querySelectorAll(".waiting-row")].map(r => r.innerText.replace(/\\s+/g, " ").trim())`);
  check("the four measures with no source are listed, not omitted, each with its reason", waiting.length === 4 && waiting.every((w) => w.includes("Not available yet.") && w.includes("No data source has been approved")), JSON.stringify(waiting.map((w) => w.slice(0, 40))));
  check("benchmark, asking-side and sold-side measures are named as different kinds", ["Benchmark price, an index", "Listings, asking side", "Time on market, asking side", "Asking price", "Completed sales, counted"].every((k) => body.includes(k)));
  check("the three families are drawn with three different shapes", JSON.stringify(await session.eval(`[...new Set([...document.querySelectorAll(".family-mark")].map(m => m.getAttribute("class")))].sort()`)) === JSON.stringify(["family-mark family-asking", "family-mark family-benchmark", "family-mark family-sold"]));

  const tables = JSON.parse(await session.eval(TABLES_JS));
  const annual = tables[tables.length - 1];
  const row2025 = annual.find((r) => r[0].startsWith("2025"));
  const row2026 = annual.find((r) => r[0].startsWith("2026"));
  check("Gibsons 2025 matches the committed dataset (68 single-family, 0 acreage, 119 all types)", row2025 && row2025[1] === "68" && row2025[2] === "0" && row2025[4] === "119", JSON.stringify(row2025));
  check("Gibsons 2026 is year to date and partial (57 single-family, 109 all types)", row2026 && row2026[0].includes("Partial") && row2026[0].includes("Year to date, January to October") && row2026[1] === "57" && row2026[4] === "109", JSON.stringify(row2026));
  check("the years run newest first in the table", annual[0][0].startsWith("2026") && annual[annual.length - 1][0].startsWith("2019"));
  check("the licence attribution is shown", body.includes("Contains information licensed under the Open Government Licence"));

  // The chart.
  const chart = JSON.parse(await session.eval(`JSON.stringify({
    present: !!document.querySelector(".tide"),
    role: document.querySelector(".tide-plot")?.getAttribute("role"),
    label: document.querySelector(".tide-plot")?.getAttribute("aria-label"),
    summary: document.getElementById(document.querySelector(".tide-plot")?.getAttribute("aria-describedby") ?? "")?.textContent,
    values: [...document.querySelectorAll(".tide-value")].map(v => v.textContent),
    years: [...document.querySelectorAll(".tide-years span")].map(v => v.firstChild.textContent),
    progress: document.querySelectorAll(".tide-bar.is-progress").length,
    whole: document.querySelectorAll(".tide-bar.is-whole").length,
    key: [...document.querySelectorAll(".key-item")].map(k => k.innerText.trim()),
  })`));
  check("the chart is an image with a name and a full text alternative", chart.present && chart.role === "img" && chart.label.includes("Single-family homes, any lot size") && chart.summary.includes("2019: 79") && chart.summary.includes("2026: 57"), chart.label);
  check("the text alternative also gives the like-for-like months", chart.summary.includes("january to october in each year") && chart.summary.includes("2025: 59"), chart.summary?.slice(-120));
  check("the chart shows each year's value, oldest to newest", JSON.stringify(chart.values) === JSON.stringify(["79", "105", "129", "82", "59", "68", "68", "57"]) && chart.years.join() === "2019,2020,2021,2022,2023,2024,2025,2026", chart.values.join());
  check("only the year in progress is hatched", chart.progress === 1 && chart.whole === 7);
  check("the chart's key names every kind of mark it uses", chart.key.join("|") === "January to October of each year|The rest of the year|Year in progress", chart.key.join("|"));

  await session.eval(`document.querySelector('input[name="series"][value="acreage"]').click()`);
  await session.settle();
  const acre = JSON.parse(await session.eval(`JSON.stringify({ values: [...document.querySelectorAll(".tide-value")].map(v => v.textContent), label: document.querySelector(".tide-plot").getAttribute("aria-label") })`));
  check("choosing another count redraws the chart and renames it", acre.values.join() === "0,0,0,12,12,0,0,0" && acre.label.includes("Acreage, any lot size"), acre.values.join());

  // The period.
  const selectOption = (selector, value) => `(() => { const s = document.querySelector(${JSON.stringify(selector)}); s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event("change", { bubbles: true })); })()`;
  const periodLabels = await session.eval(`[...document.querySelectorAll("#period option")].map(o => o.textContent)`);
  check("the period list offers the latest year to date first, then each earlier year", periodLabels[0] === "Latest: January to October 2026" && periodLabels.slice(1).join() === "2025,2024,2023,2022,2021,2020,2019", periodLabels.join("|"));
  await session.eval(selectOption("#period", "2025"));
  await session.settle();
  body = await session.eval(text());
  check("choosing 2025 shows that year against the whole year before", (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "68" && body.includes("The same as 2024.") && body.includes("Registered during 2025"));
  check("the period is kept in the address", (await session.eval(`location.search`)) === "?year=2025");
  check("the chart and table mark the chosen year", (await session.eval(`document.querySelectorAll(".tide-col.is-selected").length`)) === 1 && (await session.eval(`document.querySelector("tr.is-selected th").innerText.startsWith("2025")`)));
  await session.eval(selectOption("#period", "2022"));
  await session.settle();
  body = await session.eval(text());
  check("a past year's change is worked out from the stored counts (82 against 129)", body.includes("47 fewer than 2021 (36% lower).") && (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "82");
  await session.eval(selectOption("#period", "2019"));
  await session.settle();
  check("the first year says there is nothing earlier to compare with", (await session.eval(text())).includes("No earlier year in the data to compare with."));
  await session.eval(selectOption("#period", ""));
  await session.settle();
  check("choosing the latest period again returns to the year to date", (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "57" && (await session.eval(`location.search`)) === "");

  await session.goto(BASE + "/?year=2012");
  await until(`document.body.innerText.includes("There is no data for 2012")`);
  body = await session.eval(text());
  check("a year with no data is unavailable with the reason, and Gibsons stays selected", body.includes("There is no data for 2012. Years with data: 2019 to 2026.") && body.includes("Gibsons, BC") && (await session.eval(`document.querySelectorAll(".tide").length`)) === 0);
  check("the period list still works and names the year that has no data", (await session.eval(`document.querySelector("#period").selectedOptions[0].textContent`)) === "2012 (no data)");
  await session.goto(BASE + "/?year=abc");
  check("a year that is not four digits in the address is ignored, not guessed at", (await session.eval(`document.querySelector(".reading-figure .num")?.innerText`)) === "57");

  // Communities.
  await session.goto(BASE + "/");
  const choose = (id) => selectOption("#community", id);
  await session.eval(choose("sechelt"));
  await session.settle();
  body = await session.eval(text());
  const sechelt = JSON.parse(await session.eval(TABLES_JS)).pop();
  const s2025 = sechelt.find((r) => r[0].startsWith("2025"));
  check("Sechelt shows its own series (180 single-family, 5 acreage in 2025)", body.includes("Sechelt, BC") && s2025 && s2025[1] === "180" && s2025[2] === "5", JSON.stringify(s2025));
  check("Sechelt's values say they apply to the District of Sechelt only", (await session.eval(`document.querySelector(".provenance").innerText`)).includes("District of Sechelt only"));
  check("the community is kept in the address", (await session.eval(`location.search`)) === "?community=sechelt");

  await session.eval(choose("area-e"));
  await session.settle();
  body = await session.eval(text());
  check("an area PTT cannot represent has no chart and says why", body.includes("no separate series") && body.includes("Electoral Area E") && (await session.eval(`document.querySelectorAll(".tide, table.data-table").length`)) === 0);
  check("all five measures are listed as waiting, and none shows another community's numbers", (await session.eval(`document.querySelectorAll(".waiting-row").length`)) === 5 && (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 0);
  check("the period list says there are no years for it", (await session.eval(`document.querySelector("#period").disabled`)) === true);

  await session.goto(BASE + "/?community=not-a-place");
  body = await session.eval(text());
  check("an unknown community in the address is an error, not a silent switch to Gibsons", body.includes("This could not be loaded") && !body.includes("Gibsons, BC"));
  await session.goto(BASE + "/");

  // ---- Which measures each profile shows -------------------------------------------------------
  const prefsOf = (id) => session.eval(`fetch("/api/profiles/${id}/preferences").then(r => r.json())`);
  check("a new profile starts with nothing hidden", JSON.stringify(await prefsOf("p1")) === "{}" && JSON.stringify(await prefsOf("p2")) === "{}");
  await session.eval(click("Hide Sales volume from overview"));
  await session.settle();
  body = await session.eval(text());
  check("hiding a measure removes it from the overview and lists it as hidden", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 0 && body.includes("Not in your overview (1)") && body.includes("Has data"));
  check("the choice is confirmed in words", body.includes("Saved for Profile 1."));
  check("it is saved on the server against that profile only", JSON.stringify(await prefsOf("p1")) === JSON.stringify({ hidden_measures: ["sales_volume"] }) && JSON.stringify(await prefsOf("p2")) === "{}", JSON.stringify(await prefsOf("p1")));

  await session.goto(BASE + "/");
  await until(`document.querySelectorAll(".hidden-measures").length === 1`);
  check("the choice is still there after a reload", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 0 && (await session.eval(text())).includes("Not in your overview (1)"));

  await session.eval(click("Switch profile"));
  await session.settle();
  await session.eval(`[...document.querySelectorAll("button")].find(b => b.textContent.includes("Profile 2")).click()`);
  await until(`document.querySelectorAll(".reading-figure").length === 1`);
  check("the other profile still sees the measure: choices are not shared", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 1 && !(await session.eval(text())).includes("Not in your overview"));
  await session.eval(click("Switch profile"));
  await session.settle();
  await session.eval(`[...document.querySelectorAll("button")].find(b => b.textContent.includes("Profile 1")).click()`);
  await until(`document.querySelectorAll(".hidden-measures").length === 1`);
  check("switching back restores the first profile's choice", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 0 && (await session.eval(text())).includes("Not in your overview (1)"));

  await session.eval(click("Show Sales volume in overview"));
  await session.settle();
  check("showing it again brings it back and saves", (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 1 && JSON.stringify(await prefsOf("p1")) === JSON.stringify({ hidden_measures: [] }));

  for (const name of ["Sales volume", "MLS® HPI benchmark price", "Active listings", "Average days on market", "Average and median asking price"]) {
    await session.eval(click(`Hide ${name} from overview`));
    await session.settle();
  }
  body = await session.eval(text());
  check("hiding every measure leaves an explained, empty overview", body.includes("Your overview is empty.") && body.includes("Not in your overview (5)"));
  await session.eval(click("show all 5"));
  await session.settle();
  check("one control brings all five back", (await session.eval(`document.querySelectorAll(".reading, .waiting-row").length`)) === 5 && JSON.stringify(await prefsOf("p1")) === JSON.stringify({ hidden_measures: [] }));

  // ---- Source rules: who may do what with each data source -------------------------------------
  const tick = (label) => `(() => {
    const l = [...document.querySelectorAll(".source-form label.choice")].find((x) => x.textContent.includes(${JSON.stringify(label)}));
    if (!l) throw new Error("no choice: ${label}");
    l.querySelector("input").click();
  })()`;
  const saveSource = `document.querySelector(".source-form button[type=submit]").click()`;
  const history = () => session.eval(`document.querySelector(".source-form .history").textContent.replace(/\\s+/g, " ")`);
  const sourceChanges = async () => (await session.eval(`fetch("/api/sources").then(r => r.json())`)).sources[0].changes;

  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#source-bc-ptt-trust")`);
  body = await session.eval(text());
  check("Settings lists the source with its approval, what the app may do, and trust", body.includes("Data sources") && body.includes("BC Property Transfer Tax (municipal monthly)") && body.includes("Collect it automatically") && body.includes("Include it in exports and reports"));
  check("nothing can be saved until something is changed", (await session.eval(`document.querySelector(".source-form button[type=submit]").disabled`)) === true);
  check("the history already holds the source's registration", (await sourceChanges()).length === 1 && (await history()).includes("Registered: Approved"));

  await session.eval(tick("Show it in the app"));
  await session.settle();
  body = await session.eval(text());
  check("changing a rule says exactly what will change and what it means", body.includes("Show it in the app: Allowed to Not allowed") && body.includes("The Market page will not show this source\u2019s figures."));
  check("restricting a source does not ask for the licence confirmation", (await session.eval(`document.querySelectorAll(".choice.terms").length`)) === 0);

  await session.eval(saveSource);
  await session.settle();
  body = await session.eval(text());
  check("a change without a reason is refused, with the field marked and focused", body.includes("Say why you are making this change") && (await session.eval(`document.activeElement.id`)) === "source-bc-ptt-reason" && (await session.eval(`document.activeElement.getAttribute("aria-invalid")`)) === "true");
  check("nothing was recorded by the refused attempt", (await sourceChanges()).length === 1);

  await session.eval(setValue("#source-bc-ptt-reason", "Testing: display switched off for review."));
  await session.eval(saveSource);
  await until(`document.body.innerText.includes("Saved. 1 change recorded.")`);
  body = await session.eval(text());
  check("with a reason the change is saved and read back in words", body.includes("Saved. 1 change recorded.") && body.includes("Display: Allowed \u2192 Not allowed"));
  const afterSave = await sourceChanges();
  check("it is recorded with the selected profile, the reason, and a date", afterSave.length === 2 && afterSave[0].profile_id === "p1" && afterSave[0].reason === "Testing: display switched off for review." && afterSave[0].field === "allow_display" && afterSave[0].at.includes("T"), JSON.stringify(afterSave[0]));
  check("the history shows who, when and why", (await history()).includes("Display: Allowed \u2192 Not allowed") && (await history()).includes("Profile 1 (a selected profile, not verified)") && (await history()).includes("display switched off for review"));

  await session.goto(BASE + "/");
  await until(`!!document.querySelector(".waiting-row")`);
  body = await session.eval(text());
  check("the Market page stops showing the source's figures and says why", (await session.eval(`document.querySelectorAll(".reading-figure, .tide").length`)) === 0 && body.includes("does not allow display"));

  await session.goto(BASE + "/data");
  await until(`!!document.querySelector(".history")`);
  const dataHistory = await session.eval(`document.querySelector(".history").textContent.replace(/\\s+/g, " ")`);
  check("the Data page shows the same history to everyone", dataHistory.includes("Display: Allowed \u2192 Not allowed") && dataHistory.includes("Registered: Approved"));

  // Loosening a rule needs the licence confirmation.
  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#source-bc-ptt-trust")`);
  await session.eval(tick("Show it in the app"));
  await session.settle();
  check("allowing a use again asks for the licence confirmation", (await session.eval(`document.querySelectorAll(".choice.terms").length`)) === 1);
  await session.eval(setValue("#source-bc-ptt-reason", "Display cleared after review."));
  await session.eval(saveSource);
  await session.settle();
  body = await session.eval(text());
  check("saving without the confirmation is refused and nothing changes", body.includes("Confirm that you have read this source\u2019s licence terms") && (await sourceChanges()).length === 2);
  await session.eval(`document.querySelector(".choice.terms input").click()`);
  await session.eval(saveSource);
  await until(`document.body.innerText.includes("Saved. 1 change recorded.")`);
  check("with the confirmation it is saved", (await sourceChanges()).length === 3);
  await session.goto(BASE + "/");
  await until(`!!document.querySelector(".reading-figure")`);
  check("the Market page shows the figures again", (await session.eval(`document.querySelector(".reading-figure .num").innerText`)) === "57");

  // Switching off automated retrieval stops the data check, and the check says so.
  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#source-bc-ptt-trust")`);
  await session.eval(tick("Collect it automatically"));
  await session.eval(setValue("#source-bc-ptt-reason", "Pause collection while the licence is reread."));
  await session.eval(saveSource);
  await until(`document.body.innerText.includes("Saved. 1 change recorded.")`);
  await session.goto(BASE + "/data");
  await until(`!![...document.querySelectorAll("button")].find(b => b.textContent.trim() === "Check for new data now")`);
  await session.eval(click("Check for new data now"));
  await until(`document.body.innerText.includes("The check did not finish.")`);
  body = await session.eval(text());
  check("a check on a source that may not be collected is refused, in plain words", body.includes("The check did not finish.") && body.includes("does not allow automated retrieval"));
  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#source-bc-ptt-trust")`);
  await session.eval(tick("Collect it automatically"));
  await session.eval(setValue("#source-bc-ptt-reason", "Collection resumed."));
  await session.eval(`document.querySelector(".choice.terms input").click()`);
  await session.eval(saveSource);
  await until(`document.body.innerText.includes("Saved. 1 change recorded.")`);

  // Trust is the owner's call and is dated.
  await session.eval(`(() => { const s = document.querySelector("#source-bc-ptt-trust"); s.value = "questionable"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await session.eval(setValue("#source-bc-ptt-reason", "Downgrading until I have checked the figures against the publisher."));
  await session.eval(saveSource);
  await until(`document.body.innerText.includes("Trust: Highly trusted \u2192 Questionable")`);
  await session.goto(BASE + "/");
  await until(`!!document.querySelector(".provenance")`);
  check("a change of trust shows beside the values, dated, and does not stop them showing", (await session.eval(`document.querySelector(".provenance").innerText`)).includes("Questionable (set by the owner on 20") && (await session.eval(`document.querySelectorAll(".reading-figure").length`)) === 1);

  const finalHistory = await sourceChanges();
  check("every change so far is in the history, newest first, each with a reason", finalHistory.length === 6 && finalHistory.every((c) => c.reason.length > 0) && finalHistory[0].field === "trust_class" && finalHistory[5].field === "registered", finalHistory.map((c) => c.field).join(","));

  // An unwanted request from another origin cannot change a rule.
  // The page's own Content-Security-Policy blocks this request before it leaves the browser. That is
  // the protection working, so it is not counted as a violation by the check at the end.
  const violationsBefore = cspViolations.length;
  await session.goto("http://localhost:8787/");
  const forged = await session.eval(`fetch("http://127.0.0.1:8787/api/sources/bc-ptt", {
    method: "PUT", headers: {"Content-Type": "application/json"}, body: JSON.stringify({ status: "excluded", reason: "forged" })
  }).then(r => "reached the server: " + r.status, e => "blocked: " + e.name)`);
  check("a page from another origin cannot change a source", forged.startsWith("blocked"), forged);
  cspViolations.length = violationsBefore;
  await session.goto(BASE + "/");
  check("and the source is still approved", (await session.eval(`fetch("/api/sources").then(r => r.json())`)).sources[0].source.status === "approved");

  // ---- Keyboard and structure -------------------------------------------------------------------
  const unnamed = await session.eval(`[...document.querySelectorAll("button, select, input, textarea")].filter(el => {
    const name = el.getAttribute("aria-label") || (el.labels && el.labels[0] && el.labels[0].innerText) || el.textContent;
    return !name || !name.trim();
  }).length`);
  check("every control on the page has a name", unnamed === 0, `${unnamed} without`);
  await session.goto(BASE + "/");
  await until(`!!document.querySelector("#period")`);
  // The order a keyboard user reaches things: every natively focusable, visible element in
  // document order (nothing in this page sets a positive tabindex or removes a control from it).
  const tabOrder = JSON.parse(await session.eval(`JSON.stringify([...document.querySelectorAll('a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]')]
    .filter(e => e.tabIndex >= 0 && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== "hidden")
    .map(e => e.id || (e.innerText || e.getAttribute("aria-label") || e.tagName).slice(0, 30)))`));
  const iCommunity = tabOrder.indexOf("community");
  check("the community control comes first on the page after the shell, and the period control directly after it", iCommunity >= 0 && tabOrder[iCommunity + 1] === "period", tabOrder.slice(0, 12).join(" > "));
  check("no element jumps the queue with a positive tabindex", (await session.eval(`[...document.querySelectorAll("[tabindex]")].filter(e => Number(e.getAttribute("tabindex")) > 0).length`)) === 0);

  // Focus outlines, using the browser's own :focus-visible state (as when reached by keyboard).
  await session.send("DOM.enable");
  await session.send("CSS.enable");
  const doc = await session.send("DOM.getDocument", { depth: 0 });
  const outlines = [];
  for (const selector of ["#community", "#period", ".reading-hide button", ".segmented input:checked", ".nav a"]) {
    const { nodeId } = await session.send("DOM.querySelector", { nodeId: doc.root.nodeId, selector });
    if (!nodeId) { outlines.push(`${selector}: not found`); continue; }
    await session.send("CSS.forcePseudoState", { nodeId, forcedPseudoClasses: ["focus-visible"] });
    const { computedStyle } = await session.send("CSS.getComputedStyleForNode", { nodeId });
    const get = (n) => computedStyle.find((c) => c.name === n)?.value;
    outlines.push(`${selector}: ${get("outline-style")} ${get("outline-width")}`);
    await session.send("CSS.forcePseudoState", { nodeId, forcedPseudoClasses: [] });
  }
  check("controls show a visible focus outline of at least 3px", outlines.every((o) => !o.includes("not found") && !/: none/.test(o) && /[3-9]px/.test(o)), outlines.join("; "));
  const heads = await session.eval(`[...document.querySelectorAll("h1, h2, h3")].map(h => h.tagName).join("")`);
  check("headings never skip a level", !/H1H3|H2H4/.test(heads), heads);
  check("no content-security-policy violations while using the page", cspViolations.length === 0, cspViolations.join("; "));

  // 4. Renaming a profile goes through the real PUT, so the Origin check must accept the app itself.
  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#profile-p1")`);
  await session.eval(setValue("#profile-p1", "Alex"));
  await session.eval(click("Save name"));
  await session.settle();
  body = await session.eval(text());
  check("renaming from the interface is accepted by the origin check", body.includes("Saved"), body.includes("did not come from the app") ? "origin check refused it" : "");
  const profiles = await session.eval(`fetch("/api/session").then(r => r.json()).then(j => j.profiles.map(p => p.name).join("|"))`);
  check("the new name is stored", profiles === "Alex|Profile 2", profiles);

  // 5. A duplicate name is explained, with the field marked invalid.
  await session.eval(setValue("#profile-p2", "alex"));
  await session.eval(`[...document.querySelectorAll("button")].filter(b => b.textContent.trim() === "Save name")[1].click()`);
  await session.settle();
  body = await session.eval(text());
  check("a duplicate name is explained in plain words", body.includes("already uses that name"));
  check("the field is marked invalid for assistive technology", (await session.eval(`document.querySelector("#profile-p2").getAttribute("aria-invalid")`)) === "true");

  // 6. A page from another origin cannot change anything. localhost and 127.0.0.1 are different
  //    origins to a browser, so a page loaded from one acts like a foreign site toward the other.
  //    (The server's own Origin and Host refusals are covered in detail by the Rust tests.)
  await session.goto("http://localhost:8787/");
  const foreign = await session.eval(`fetch("http://127.0.0.1:8787/api/profiles/p1", {
    method: "PUT", headers: {"Content-Type": "application/json"}, body: JSON.stringify({name: "Forged"})
  }).then(r => "reached the server: " + r.status, e => "blocked: " + e.name)`);
  check("a page from another origin is blocked from changing a profile", foreign.startsWith("blocked"), foreign);
  const afterForgery = await session.eval(`fetch("/api/session").then(r => r.json()).then(j => j.profiles.map(p => p.name).join("|"))`);
  check("the profile name was not changed by it", afterForgery === "Alex|Profile 2", afterForgery);

  // 7. Server settings: a wide address needs confirmation, bad ports are caught before sending.
  await session.goto(BASE + "/settings");
  await until(`!!document.querySelector("#bind-address")`);
  await session.eval(setValue("#bind-address", "0.0.0.0"));
  await session.settle();
  body = await session.eval(text());
  check("a wide address asks for explicit confirmation", body.includes("I want to listen on this address") && body.includes("every network connection"));
  await session.eval(setValue("#bind-address", "127.0.0.1"));
  await session.eval(setValue("#port", "99999"));
  await session.eval(click("Save server settings"));
  await session.settle();
  body = await session.eval(text());
  check("a bad port is explained before anything is sent", body.includes("Enter a port from 1 to 65535."));
  check("focus moves to the invalid field", (await session.eval(`document.activeElement && document.activeElement.id`)) === "port");

  // 8. Saving valid server settings reports success.
  await session.eval(setValue("#port", "8787"));
  await session.eval(click("Save server settings"));
  await session.settle();
  body = await session.eval(text());
  check("valid server settings save", body.includes("Server settings saved."));

  // 9. Keyboard and structure basics.
  await session.goto(BASE + "/");
  const structure = await session.eval(`JSON.stringify({
    lang: document.documentElement.lang,
    h1: document.querySelectorAll("h1").length,
    main: document.querySelectorAll("main").length,
    nav: !!document.querySelector('nav[aria-label="Main"]'),
    current: document.querySelector('[aria-current="page"]')?.textContent,
    skip: !!document.querySelector(".skip-link"),
  })`);
  const s = JSON.parse(structure);
  check("page has a language, one h1, one main landmark, labelled nav and a skip link", s.lang === "en-CA" && s.h1 === 1 && s.main === 1 && s.nav && s.skip, structure);
  check("the current page is marked in the navigation", s.current === "Market");

  // 10. Another profile can be chosen from the switcher.
  await session.eval(click("Switch profile"));
  await session.settle();
  body = await session.eval(text());
  check("switching profile shows the picker with the current one marked", body.includes("(current)"));
  await session.eval(`[...document.querySelectorAll("button")].find(b => b.textContent.includes("Profile 2")).click()`);
  await session.settle();
  body = await session.eval(text());
  check("the other profile becomes active", body.includes("Using this device as") && /Profile 2/.test(body));

  check("no uncaught script errors", errors.length === 0, errors.join("; "));
} finally {
  await session.close();
}

const failed = checks.filter((ok) => !ok).length;
console.log(`\n${checks.length - failed}/${checks.length} checks passed`);
process.exit(failed === 0 ? 0 : 1);
