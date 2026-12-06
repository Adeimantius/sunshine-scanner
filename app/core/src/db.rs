//! SQLite storage: settings, profiles, audit log and scan runs.

use std::path::Path;
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{Error, Result};

/// A named household profile. Profiles are not accounts: nothing verifies who selects one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

/// One execution of the weekly scan (or a catch-up for a missed one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanRun {
    pub id: i64,
    /// The scheduled slot this run covers, as UTC RFC 3339. `None` for on-demand runs.
    pub scheduled_for: Option<String>,
    pub trigger: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: String,
    /// True when the run started well after its scheduled slot (computer was off or asleep).
    pub late: bool,
    pub message: String,
}

pub const MAX_PROFILE_NAME_CHARS: usize = 40;
/// Schema steps in order. A database at version N has run the first N of these.
const MIGRATIONS: [&str; 8] = [
    include_str!("../migrations/001_initial.sql"),
    include_str!("../migrations/002_sources_and_observations.sql"),
    include_str!("../migrations/003_source_changes.sql"),
    include_str!("../migrations/004_metric_comparability.sql"),
    include_str!("../migrations/005_properties.sql"),
    include_str!("../migrations/006_listings.sql"),
    include_str!("../migrations/007_alerts.sql"),
    include_str!("../migrations/008_alert_frequency_and_regions.sql"),
];

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn, true)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn, false)
    }

    fn init(conn: Connection, wal: bool) -> Result<Self> {
        if wal {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&conn)?;
        Ok(Db {
            conn: Mutex::new(conn),
        })
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| Error::Internal("database lock poisoned".into()))
    }

    /// Runs `f` with exclusive use of the connection, for modules that need transactions.
    pub(crate) fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn()?;
        f(&mut conn)
    }

    // ---- settings -------------------------------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Returns the stored value, writing `default` first if the key is absent.
    pub fn get_or_init_setting(&self, key: &str, default: &str) -> Result<String> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT OR IGNORE INTO settings(key, value) VALUES(?1, ?2)",
            params![key, default],
        )?;
        Ok(
            conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })?,
        )
    }

    // ---- profiles -------------------------------------------------------------------------

    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare("SELECT id, name FROM profiles ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn get_profile(&self, id: &str) -> Result<Option<Profile>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row("SELECT id, name FROM profiles WHERE id = ?1", [id], |r| {
                Ok(Profile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })
            .optional()?)
    }

    pub fn rename_profile(&self, id: &str, name: &str) -> Result<Profile> {
        let name = validate_profile_name(name)?;
        let conn = self.conn()?;
        let taken: Option<String> = conn
            .query_row(
                "SELECT id FROM profiles WHERE name = ?1 COLLATE NOCASE AND id <> ?2",
                params![name, id],
                |r| r.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Err(Error::validation(
                "The other profile already uses that name.",
            ));
        }
        let changed = conn.execute(
            "UPDATE profiles SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound("That profile does not exist.".into()));
        }
        Ok(Profile {
            id: id.to_string(),
            name,
        })
    }

    pub fn get_preferences(&self, id: &str) -> Result<Map<String, Value>> {
        let conn = self.conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT preferences FROM profiles WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let raw = raw.ok_or_else(|| Error::NotFound("That profile does not exist.".into()))?;
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => Ok(map),
            _ => Ok(Map::new()),
        }
    }

    pub fn set_preferences(&self, id: &str, prefs: &Map<String, Value>) -> Result<()> {
        let raw = serde_json::to_string(prefs).map_err(|e| Error::Internal(e.to_string()))?;
        let conn = self.conn()?;
        let changed = conn.execute(
            "UPDATE profiles SET preferences = ?1 WHERE id = ?2",
            params![raw, id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound("That profile does not exist.".into()));
        }
        Ok(())
    }

    // ---- audit log ------------------------------------------------------------------------

    /// Records a material action. `profile_id` is the self-selected profile, not a verified identity.
    pub fn record_audit(&self, profile_id: Option<&str>, action: &str, detail: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO audit_log(at, profile_id, action, detail) VALUES(?1, ?2, ?3, ?4)",
            params![Utc::now().to_rfc3339(), profile_id, action, detail],
        )?;
        Ok(())
    }

    pub fn audit_count(&self, action: &str) -> Result<i64> {
        let conn = self.conn()?;
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM audit_log WHERE action = ?1",
            [action],
            |r| r.get(0),
        )?)
    }

    // ---- scan runs ------------------------------------------------------------------------

    /// Starts a run for a scheduled slot. Returns `None` if that slot already has a run (which
    /// keeps two schedulers, or a restart, from running the same slot twice) or if another run
    /// is in progress. The slot is then left unrecorded so a later poll can start it.
    pub fn begin_scheduled_run(
        &self,
        slot: DateTime<Utc>,
        started: DateTime<Utc>,
        late: bool,
    ) -> Result<Option<i64>> {
        let conn = self.conn()?;
        let trigger = if late { "catch-up" } else { "scheduled" };
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO scan_runs(scheduled_for, trigger, started_at, status, late)
             SELECT ?1, ?2, ?3, 'running', ?4
             WHERE NOT EXISTS (SELECT 1 FROM scan_runs WHERE status = 'running')",
            params![slot.to_rfc3339(), trigger, started.to_rfc3339(), late],
        )?;
        if inserted == 0 {
            return Ok(None);
        }
        Ok(Some(conn.last_insert_rowid()))
    }

    /// Starts an on-demand run. Returns `None` while another run is in progress.
    pub fn begin_manual_run(&self, started: DateTime<Utc>) -> Result<Option<i64>> {
        let conn = self.conn()?;
        let inserted = conn.execute(
            "INSERT INTO scan_runs(scheduled_for, trigger, started_at, status, late)
             SELECT NULL, 'manual', ?1, 'running', 0
             WHERE NOT EXISTS (SELECT 1 FROM scan_runs WHERE status = 'running')",
            params![started.to_rfc3339()],
        )?;
        if inserted == 0 {
            return Ok(None);
        }
        Ok(Some(conn.last_insert_rowid()))
    }

    pub fn get_run(&self, id: i64) -> Result<Option<ScanRun>> {
        let conn = self.conn()?;
        Ok(conn
            .query_row(
                "SELECT id, scheduled_for, trigger, started_at, finished_at, status, late, message
                 FROM scan_runs WHERE id = ?1",
                [id],
                |r| {
                    Ok(ScanRun {
                        id: r.get(0)?,
                        scheduled_for: r.get(1)?,
                        trigger: r.get(2)?,
                        started_at: r.get(3)?,
                        finished_at: r.get(4)?,
                        status: r.get(5)?,
                        late: r.get(6)?,
                        message: r.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn finish_run(&self, id: i64, status: &str, message: &str) -> Result<()> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE scan_runs SET finished_at = ?1, status = ?2, message = ?3 WHERE id = ?4",
            params![Utc::now().to_rfc3339(), status, message, id],
        )?;
        Ok(())
    }

    pub fn slot_has_run(&self, slot: DateTime<Utc>) -> Result<bool> {
        let conn = self.conn()?;
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM scan_runs WHERE scheduled_for = ?1",
            [slot.to_rfc3339()],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    }

    /// A run still marked `running` at startup was cut off (crash or power loss).
    pub fn mark_interrupted_runs(&self) -> Result<usize> {
        let conn = self.conn()?;
        Ok(conn.execute(
            "UPDATE scan_runs
             SET status = 'interrupted', finished_at = ?1,
                 message = 'The app stopped before this run finished.'
             WHERE status = 'running'",
            [Utc::now().to_rfc3339()],
        )?)
    }

    pub fn recent_runs(&self, limit: u32) -> Result<Vec<ScanRun>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, scheduled_for, trigger, started_at, finished_at, status, late, message
             FROM scan_runs ORDER BY started_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            Ok(ScanRun {
                id: r.get(0)?,
                scheduled_for: r.get(1)?,
                trigger: r.get(2)?,
                started_at: r.get(3)?,
                finished_at: r.get(4)?,
                status: r.get(5)?,
                late: r.get(6)?,
                message: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }
}

/// Trims and checks a profile display name.
pub fn validate_profile_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    let chars = name.chars().count();
    if chars == 0 {
        return Err(Error::validation("Enter a name for the profile."));
    }
    if chars > MAX_PROFILE_NAME_CHARS {
        return Err(Error::validation(format!(
            "Use {MAX_PROFILE_NAME_CHARS} characters or fewer for the profile name."
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(Error::validation(
            "The profile name cannot contain control characters.",
        ));
    }
    Ok(name.to_string())
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let target = index as i32 + 1;
        if version >= target {
            continue;
        }
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", target)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn seeds_two_profiles() {
        let db = Db::open_in_memory().unwrap();
        let profiles = db.list_profiles().unwrap();
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].id, "p1");
        assert_eq!(profiles[1].id, "p2");
    }

    #[test]
    fn rename_keeps_id_and_rejects_duplicates_case_insensitively() {
        let db = Db::open_in_memory().unwrap();
        let renamed = db.rename_profile("p1", "  Alex ").unwrap();
        assert_eq!(
            renamed,
            Profile {
                id: "p1".into(),
                name: "Alex".into()
            }
        );
        assert!(db.rename_profile("p2", "alex").is_err());
        assert_eq!(db.get_profile("p1").unwrap().unwrap().name, "Alex");
    }

    #[test]
    fn rejects_bad_profile_names() {
        assert!(validate_profile_name("   ").is_err());
        assert!(validate_profile_name(&"x".repeat(41)).is_err());
        assert!(validate_profile_name("a\u{0007}b").is_err());
        assert_eq!(validate_profile_name("Sam").unwrap(), "Sam");
    }

    #[test]
    fn preferences_are_stored_per_profile() {
        let db = Db::open_in_memory().unwrap();
        let mut a = Map::new();
        a.insert("metrics".into(), serde_json::json!(["hpi"]));
        db.set_preferences("p1", &a).unwrap();
        assert_eq!(db.get_preferences("p1").unwrap(), a);
        assert!(db.get_preferences("p2").unwrap().is_empty());
        assert!(db.set_preferences("nope", &a).is_err());
    }

    #[test]
    fn a_slot_runs_only_once() {
        let db = Db::open_in_memory().unwrap();
        let slot = Utc.with_ymd_and_hms(2026, 12, 6, 16, 0, 0).unwrap();
        let now = slot + chrono::Duration::seconds(5);
        let id = db.begin_scheduled_run(slot, now, false).unwrap();
        assert!(id.is_some());
        assert!(db.slot_has_run(slot).unwrap());
        assert!(db.begin_scheduled_run(slot, now, false).unwrap().is_none());
    }

    #[test]
    fn only_one_run_can_be_in_progress() {
        let db = Db::open_in_memory().unwrap();
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 16, 0, 0).unwrap();
        let manual = db.begin_manual_run(now).unwrap().unwrap();
        assert!(db.begin_manual_run(now).unwrap().is_none());
        let slot = Utc.with_ymd_and_hms(2026, 12, 6, 15, 0, 0).unwrap();
        assert!(db.begin_scheduled_run(slot, now, false).unwrap().is_none());
        // The blocked slot was not recorded, so it can still run afterwards.
        assert!(!db.slot_has_run(slot).unwrap());
        db.finish_run(manual, "completed", "done").unwrap();
        assert!(db.begin_scheduled_run(slot, now, false).unwrap().is_some());
        assert_eq!(db.get_run(manual).unwrap().unwrap().trigger, "manual");
    }

    #[test]
    fn running_rows_are_marked_interrupted_on_startup() {
        let db = Db::open_in_memory().unwrap();
        let slot = Utc.with_ymd_and_hms(2026, 12, 6, 16, 0, 0).unwrap();
        db.begin_scheduled_run(slot, slot, false).unwrap();
        assert_eq!(db.mark_interrupted_runs().unwrap(), 1);
        let runs = db.recent_runs(5).unwrap();
        assert_eq!(runs[0].status, "interrupted");
        assert!(runs[0].finished_at.is_some());
    }

    #[test]
    fn upgrading_an_existing_install_keeps_its_sources_and_gives_them_a_history() {
        // A database exactly as it was before source change history existed, holding the PTT
        // source (with the old free-text trust label) and some imported data.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.execute_batch(MIGRATIONS[1]).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        conn.execute(
            "INSERT INTO sources(id, name, provider, source_url, licence_name, licence_url, attribution, access_method,
                                 cost, trust_level, refresh_cadence, caveats, status, allow_automated_retrieval,
                                 allow_retention, allow_display, allow_export, updated_at)
             VALUES ('bc-ptt', 'PTT', 'BC', 'u', 'OGL', 'l', 'a', 'm', 'Free', 'Highly trusted (BC government source)',
                     'Monthly', 'c', 'approved', 1, 1, 0, 1, '2026-12-05T17:00:00+00:00')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO imports(source_id, origin, data_sha256, started_at, finished_at, status, message)
             VALUES ('bc-ptt', 't', '', 'a', 'a', 'completed', '')",
            [],
        )
        .unwrap();

        migrate(&conn).unwrap();

        let version: i32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        let (class, basis, display): (String, String, bool) = conn
            .query_row(
                "SELECT trust_class, trust_basis, allow_display FROM sources WHERE id = 'bc-ptt'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (class.as_str(), basis.as_str()),
            ("highly_trusted", "BC government source")
        );
        assert!(!display, "a rule the owner had already changed is kept");
        let (field, new, reason): (String, String, String) = conn
            .query_row(
                "SELECT field, new_value, reason FROM source_changes WHERE source_id = 'bc-ptt'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((field.as_str(), new.as_str()), ("registered", "approved"));
        assert!(reason.contains("before change history"));
        let imports: i64 = conn
            .query_row("SELECT COUNT(*) FROM imports", [], |r| r.get(0))
            .unwrap();
        assert_eq!(imports, 1, "imported data is untouched");

        // Running the upgrade again changes nothing.
        migrate(&conn).unwrap();
        let entries: i64 = conn
            .query_row("SELECT COUNT(*) FROM source_changes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(entries, 1);
    }

    #[test]
    fn a_new_database_starts_at_the_latest_version() {
        let db = Db::open_in_memory().unwrap();
        let version: i32 = db
            .with_conn(|c| Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
    }

    #[test]
    fn settings_round_trip() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.get_setting("k").unwrap(), None);
        db.set_setting("k", "v1").unwrap();
        db.set_setting("k", "v2").unwrap();
        assert_eq!(db.get_setting("k").unwrap().as_deref(), Some("v2"));
        assert_eq!(db.get_or_init_setting("k", "x").unwrap(), "v2");
        assert_eq!(db.get_or_init_setting("new", "x").unwrap(), "x");
    }
}
