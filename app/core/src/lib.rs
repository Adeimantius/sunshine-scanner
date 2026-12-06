//! Sunshine Scanner core: storage, settings, the weekly scan schedule, and the LAN server with
//! the request safeguards that stand in for a login (see `plan/LAN-NO-AUTH-DECISION.md`).

pub mod alerts;
pub mod api;
pub mod compare;
pub mod db;
pub mod error;
pub mod fetch;
pub mod freshness;
pub mod guard;
pub mod history;
pub mod listings;
pub mod market;
pub mod properties;
pub mod ptt;
pub mod scheduler;
pub mod server;
pub mod settings;
pub mod sources;
pub mod state;
pub mod viewed;

use std::path::Path;
use std::sync::Arc;

use crate::db::Db;
use crate::error::Result;
use crate::state::{AppState, Assets};

/// Opens (or creates) the database in `data_dir` and builds the shared state.
pub fn open_state(data_dir: &Path, assets: Arc<dyn Assets>) -> Result<(Arc<AppState>, Arc<Db>)> {
    std::fs::create_dir_all(data_dir)?;
    let db = Arc::new(Db::open(&data_dir.join("sunshine.db"))?);
    sources::register_defaults(&db)?;
    let settings = settings::load(&db, data_dir)?;
    if let Err(e) = settings::ensure_writable_dir(&settings.reports_dir) {
        // Not fatal: the app starts, and the settings screen can show the problem.
        tracing::warn!(
            "reports folder {} is not writable: {e}",
            settings.reports_dir.display()
        );
    }
    let state = AppState::new(db.clone(), data_dir.to_path_buf(), assets, settings);
    Ok((state, db))
}
