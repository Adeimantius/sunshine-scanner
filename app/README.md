# Sunshine Scanner app

A Tauri desktop app that hosts a private, LAN-only property research tool for two people. It follows
the plan in `../plan/` (see `LAN-NO-AUTH-DECISION.md` for the access model).

## What exists so far

Ticket #03 (application shell, profiles and LAN safeguards) and ticket #05 (first benchmark source).

- **No login and no email.** Two named profiles, chosen per device and remembered in a cookie. The
  profile is a label, not an identity: it is not verified.
- **LAN-only server.** The app listens on this computer only by default. A private LAN address
  must be chosen on purpose, and any other address needs an explicit confirmation. Server settings
  and profile names can be changed only through the loopback listener (the app window), never from
  another device.
- **Request checks** instead of a login: a `Host` allow-list (blocks DNS rebinding) and a same-origin
  `Origin`/`Referer` check on every state-changing request (blocks cross-site requests).
- **Weekly scan schedule**, Sundays 08:00 Vancouver time. A missed slot runs when the computer is
  back and is logged as late. The scan checks the data sources and logs the result. It writes no
  reports. "Check for new data now" on the Data page runs the same task on demand, and only one
  run can be in progress at a time.
- **BC Property Transfer Tax import.** Monthly registered-transaction counts for the Town of
  Gibsons and the District of Sechelt, 2019 onward, read from the BC Data Catalogue. Only files that
  changed are downloaded. Observations are append-only: a revised value is a new row and the old one
  stays as history. Withheld values are stored as withheld, never zero. A file that breaks the
  structure the app relies on is rejected whole, and the rejection is logged.
- **Source registry.** Each source has its licence, attribution, cost, trust level and four usage
  rules (automated retrieval, local copy, display, export). They are checked before retrieval,
  import and display.
- **The Market page (ticket #06).** Pick a community (six corridor communities, Gibsons by default)
  and a period (the latest year to date, or any earlier year). Your overview shows the measures you
  have chosen; each profile hides or shows measures for itself, saved on the server, so the choice
  follows the profile across devices. Every value says where it comes from, where it applies, which
  period it covers, how it was collected and how fresh it is. The four measures with no source yet
  are listed as waiting, with the reason. Sales volume is a labelled stand-in built from PTT
  registered transfers ("any lot size"). A year chart compares the years like for like: the dark
  part of each bar is the same months the newest year covers, so reading across the dark parts is a
  fair comparison. Stale data (over 90 days) is kept and flagged but held out of the headline until
  the user includes it, and a failed check shows beside the data that is still on screen.
- **Source rules (ticket #04).** On the computer that runs the app, Settings lists each data source
  with its approval (approved, unverified, excluded), trust (highly trusted, trusted, questionable)
  and four rules: collect it automatically, keep a local copy, show it in the app, include it in
  exports. The rules are enforced everywhere the app collects, keeps or shows a source's data. A
  change needs a reason. Approving a source, or allowing a use that was off, also needs a
  confirmation that the licence terms were read. Every change is kept in an append-only history
  (who, when, what, why) that anyone can read on the Data page. Other devices can read the rules
  but not change them. Turning a source off does not delete data already stored; it stops new
  collection and hides the stored figures, and the values stay on disk until removed by hand.
- **The Data page** shows sources, freshness, import history, each source's change history and the
  scan log.

Not built yet: comparing several sources (#07), other data sources, properties, reviews, and reports
on disk (#11, #15, #19). The reports folder is a validated setting already.

## Layout

| Path | What it is |
| --- | --- |
| `core/` | Rust library: SQLite storage, settings, scheduler, request guard, HTTP API and server |
| `src-tauri/` | Tauri shell: window, tray icon, single-instance, starts the core |
| `src/` | Interface (Preact + TypeScript), built to `dist/` and embedded in the executable |
| `branding/` | Icon generator and the browser check scripts |

The window is a plain browser view of the app's own server, so the app window and a browser on the
network use exactly the same interface and API.

## Running it

Prerequisites: Rust (MSVC toolchain), Node, and WebView2 (already on current Windows).
On Windows PowerShell, use `npm.cmd` if script execution is disabled.

```
npm install
npm run build          # type-check and build the interface into dist/
cargo run -p sunshine-scanner
```

The first start creates the database in the app data folder. Set `SUNSHINE_DATA_DIR` to use another
folder, which is how the tests avoid touching real data. Set `SUNSHINE_PTT_CACHE` to a folder laid out
like the project's `downloads/` cache to import from files instead of the internet (offline use and
the browser checks). Then open the Data page and choose "Check for new data now". Closing the window hides it; the server and
scan keep running until you choose Quit from the tray icon.

Build an installer with `npm run tauri -- build`.

## Tests

```
cargo test -p sunshine-core     # unit tests, import tests and HTTP-level tests of the real router
cargo run -p sunshine-core --example live_check   # imports the real data over the internet
npm test                        # interface helper tests
npm run typecheck
```

`cargo test` opens real sockets on this computer's loopback and LAN addresses. Some sandboxes block
that; if a test fails with "access permissions", run it outside the sandbox.

Browser checks drive the built app in headless Edge (build first with `cargo build -p sunshine-scanner`):

```
powershell -ExecutionPolicy Bypass -File branding/run-e2e.ps1                   # 83 end-to-end checks (needs downloads/)
powershell -ExecutionPolicy Bypass -File branding/run-e2e.ps1 -Scenario stale   # stale data and a failed check (dated copy of the cache)
powershell -ExecutionPolicy Bypass -File branding/run-shots.ps1   # screenshots to target/shots
powershell -ExecutionPolicy Bypass -File branding/smoke.ps1       # start, probe over HTTP, stop
```

## Time zone note

British Columbia moved to permanent daylight time (UTC-7 all year) on 2026-11-01. The schedule reads
the time-zone database through `jiff` instead of using a fixed offset, and a test fails if the bundled
database is older than that change. Dates in the interface are labelled "Pacific time" rather than
PST or PDT, which browsers disagree about for this zone.

## Performance and accessibility notes (ticket #06)

- **First usable view.** The browser check times the Market page from navigation until the first
  reading is on screen. On the owner's computer over the local loopback with the real data that is
  about 50 ms. The page reads only the local database, so the data provider cannot slow it. Provider
  latency is measured separately by `cargo run -p sunshine-core --example live_check` (all 8 files in
  about 1.4 s). The 3-second target still has to be measured on the second user's device over the home
  network (ticket #08).
- **Contrast.** `src/contrast.test.ts` reads the palette from the stylesheet and checks every colour
  pair the interface uses: 4.5:1 for text and 3:1 for the parts of a chart that carry meaning. The pale
  part of a bar would fail on its own, so it is outlined.
- **Chart.** The chart is drawn for the eyes. It has a name, a text alternative that states every
  number including the like-for-like months, and the table beside it carries the same figures.
- **Keyboard.** All controls are native elements in reading order with 3px focus outlines. A screen
  reader has not been tried yet.
