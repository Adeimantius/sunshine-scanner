# Sunshine Scanner app

A Tauri desktop app that hosts a private, LAN-only property research tool for two people. 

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
