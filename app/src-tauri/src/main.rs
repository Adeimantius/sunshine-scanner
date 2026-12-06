// Sunshine Scanner: a desktop host for a private, LAN-only property research app.
//
// The window is a normal browser view pointed at the app's own server on this computer. Other
// devices on the home network reach the same server at the address set in Settings. Closing the
// window hides it and leaves the server (and the weekly scan) running; "Quit" in the tray menu
// stops everything.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;

use std::sync::{Arc, Mutex};

use sunshine_core::fetch::{DirFetcher, Fetcher, HttpFetcher};
use sunshine_core::ptt::RefreshTask;
use sunshine_core::scheduler::{self, ScanTask};
use sunshine_core::server::RunningServer;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::watch;

const MAIN_WINDOW: &str = "main";

/// Held for the life of the app so it can be stopped cleanly on exit.
struct Running {
    server: Mutex<Option<RunningServer>>,
    stop_scheduler: watch::Sender<bool>,
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn main() {
    tracing_subscriber::fmt().init();

    let app = tauri::Builder::default()
        // A second launch brings the running app forward instead of starting a second server.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app)
        }))
        .setup(|app| {
            // SUNSHINE_DATA_DIR keeps test runs and portable setups away from the real data.
            let data_dir = match std::env::var_os("SUNSHINE_DATA_DIR") {
                Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir),
                _ => app.path().app_data_dir()?,
            };
            let assets = Arc::new(assets::TauriAssets::new(app.asset_resolver()));
            let (state, db) = sunshine_core::open_state(&data_dir, assets)?;

            // The weekly scan and the "Check for new data" button run the same task. It reads the
            // BC Data Catalogue, or a folder laid out like the project's downloads/ cache when
            // SUNSHINE_PTT_CACHE is set (offline use and tests).
            let fetcher: Arc<dyn Fetcher> = match std::env::var_os("SUNSHINE_PTT_CACHE") {
                Some(dir) if !dir.is_empty() => Arc::new(DirFetcher::new(dir)),
                _ => Arc::new(HttpFetcher::new()),
            };
            let task: Arc<dyn ScanTask> = Arc::new(RefreshTask::new(db.clone(), fetcher));
            state.set_scan_task(task.clone());

            let server = tauri::async_runtime::block_on(sunshine_core::server::start(state))?;
            let url = server.local_url();

            let (stop_scheduler, stop_rx) = watch::channel(false);
            tauri::async_runtime::spawn(scheduler::run(db, task, stop_rx));
            app.manage(Running {
                server: Mutex::new(Some(server)),
                stop_scheduler,
            });

            WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::External(url.parse()?))
                .title("Sunshine Scanner")
                .inner_size(1180.0, 800.0)
                .min_inner_size(420.0, 560.0)
                .build()?;

            let open = MenuItem::with_id(app, "open", "Open Sunshine Scanner", true, None::<&str>)?;
            let quit = MenuItem::with_id(
                app,
                "quit",
                "Quit (stops sharing and the weekly scan)",
                true,
                None::<&str>,
            )?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("Sunshine Scanner is running")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window must not stop the server the second profile is using.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == MAIN_WINDOW
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .expect("Sunshine Scanner could not start");

    app.run(|app, event| match event {
        // `code` is None when the last window closed; an explicit quit carries an exit code.
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        RunEvent::Exit => {
            if let Some(running) = app.try_state::<Running>() {
                let _ = running.stop_scheduler.send(true);
                let server = running.server.lock().ok().and_then(|mut s| s.take());
                if let Some(server) = server {
                    tauri::async_runtime::block_on(server.shutdown());
                }
            }
        }
        _ => {}
    });
}
