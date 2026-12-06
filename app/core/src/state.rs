//! Shared application state.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde::Serialize;

use crate::db::Db;
use crate::scheduler::ScanTask;
use crate::settings::ServerSettings;

/// Which socket accepted a request. This, not anything in the request, decides whether the
/// caller is on the computer running the app: a loopback socket only accepts local connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerKind {
    /// Loopback socket. Server settings and profile names can be changed here.
    Local,
    /// The configured LAN address. Everything except the local-only actions is available.
    Lan,
}

#[derive(Clone, Copy, Debug)]
pub struct Listener {
    pub kind: ListenerKind,
    pub port: u16,
}

/// A static file from the built interface.
pub struct Asset {
    pub bytes: Vec<u8>,
    pub mime: String,
}

pub trait Assets: Send + Sync {
    /// `path` has no leading slash, for example `index.html` or `assets/app.js`.
    fn get(&self, path: &str) -> Option<Asset>;
}

/// What the running server actually bound, which can differ from the saved settings.
#[derive(Clone, Debug, Serialize)]
pub struct RuntimeInfo {
    /// Loopback address the desktop window uses.
    pub local_addr: SocketAddr,
    /// The address the LAN listener holds, if there is one.
    pub lan_addr: Option<SocketAddr>,
    /// Why the configured address could not be used, if it could not.
    pub lan_error: Option<String>,
    /// The saved address and port the server was started with.
    pub started_with: Option<SocketAddr>,
}

impl RuntimeInfo {
    pub fn new(local_addr: SocketAddr) -> Self {
        RuntimeInfo {
            local_addr,
            lan_addr: None,
            lan_error: None,
            started_with: None,
        }
    }
}

pub struct AppState {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub assets: Arc<dyn Assets>,
    settings: RwLock<ServerSettings>,
    runtime: RwLock<RuntimeInfo>,
    scan_task: RwLock<Option<Arc<dyn ScanTask>>>,
}

impl AppState {
    pub fn new(
        db: Arc<Db>,
        data_dir: PathBuf,
        assets: Arc<dyn Assets>,
        settings: ServerSettings,
    ) -> Arc<Self> {
        Arc::new(AppState {
            db,
            data_dir,
            assets,
            settings: RwLock::new(settings),
            runtime: RwLock::new(RuntimeInfo::new(SocketAddr::from(([127, 0, 0, 1], 0)))),
            scan_task: RwLock::new(None),
        })
    }

    /// The work an on-demand check runs. The same task the weekly scan runs.
    pub fn set_scan_task(&self, task: Arc<dyn ScanTask>) {
        *self.scan_task.write().expect("scan task lock") = Some(task);
    }

    pub fn scan_task(&self) -> Option<Arc<dyn ScanTask>> {
        self.scan_task.read().expect("scan task lock").clone()
    }

    pub fn settings(&self) -> ServerSettings {
        self.settings.read().expect("settings lock").clone()
    }

    pub fn set_settings(&self, settings: ServerSettings) {
        *self.settings.write().expect("settings lock") = settings;
    }

    pub fn extra_hosts(&self) -> Vec<String> {
        self.settings
            .read()
            .expect("settings lock")
            .extra_hosts
            .clone()
    }

    pub fn runtime(&self) -> RuntimeInfo {
        self.runtime.read().expect("runtime lock").clone()
    }

    pub fn set_runtime(&self, runtime: RuntimeInfo) {
        *self.runtime.write().expect("runtime lock") = runtime;
    }
}
