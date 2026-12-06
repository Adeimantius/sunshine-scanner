//! The weekly scan schedule: every Sunday at 8:00 am Vancouver time.
//!
//! The scan only collects data and writes a run log. It never writes or sends reports.
//!
//! Vancouver time is read from the time-zone database, never hard-coded as an offset. British
//! Columbia moved to permanent daylight time (UTC-7 all year) on 2026-11-01, so from then on
//! 8:00 am is 15:00 UTC all year. The database bundled with the app must be recent enough to
//! know that; `bundled_database_knows_bc_permanent_time` fails if it is not.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use jiff::civil::{Date, Weekday};
use jiff::{Span, Timestamp};
use tokio::sync::watch;

use crate::db::Db;
use crate::error::Result;

/// A run that starts more than this long after its slot is reported as late.
pub const LATE_AFTER_MINUTES: i64 = 10;
/// How often the loop looks at the wall clock. Polling (rather than one long sleep) means a
/// computer waking from sleep notices a missed slot within this time.
pub const POLL_SECONDS: u64 = 30;
const ORIGIN_KEY: &str = "scheduler_origin";
const ZONE_NAME: &str = "America/Vancouver";

/// The work a scan does. Later tickets register sources and replace [`NoSourcesTask`].
pub trait ScanTask: Send + Sync {
    /// Returns a one-line summary for the run log.
    fn run(&self) -> Result<String>;
}

/// The scan before any data source is approved: nothing to refresh, and the log says so.
pub struct NoSourcesTask;

impl ScanTask for NoSourcesTask {
    fn run(&self) -> Result<String> {
        Ok("No approved data sources are registered yet, so there was nothing to refresh.".into())
    }
}

fn to_jiff(t: DateTime<Utc>) -> Timestamp {
    Timestamp::from_second(t.timestamp()).expect("a UTC time is within jiff's range")
}

fn to_chrono(t: Timestamp) -> DateTime<Utc> {
    DateTime::from_timestamp(t.as_second(), 0).expect("a jiff timestamp is within chrono's range")
}

/// 8:00 am Vancouver time on `date`, as UTC. 08:00 is never inside a daylight-saving gap or
/// overlap (those happen at 02:00), so the conversion is unambiguous.
fn slot_on(date: Date) -> Option<DateTime<Utc>> {
    let zoned = date.at(8, 0, 0, 0).in_tz(ZONE_NAME).ok()?;
    Some(to_chrono(zoned.timestamp()))
}

fn sundays_around(now: DateTime<Utc>, forward: bool) -> impl Iterator<Item = DateTime<Utc>> {
    let today = to_jiff(now)
        .in_tz(ZONE_NAME)
        .expect("the time-zone database must include America/Vancouver")
        .date();
    (0..=14i64).filter_map(move |d| {
        let span = Span::new().days(if forward { d } else { -d });
        let date = today.checked_add(span).ok()?;
        (date.weekday() == Weekday::Sunday)
            .then(|| slot_on(date))
            .flatten()
    })
}

/// The first Sunday 8:00 am Vancouver time strictly after `now`.
pub fn next_slot_after(now: DateTime<Utc>) -> DateTime<Utc> {
    sundays_around(now, true)
        .find(|slot| *slot > now)
        .expect("a Sunday slot always exists within two weeks")
}

/// The most recent Sunday 8:00 am Vancouver time at or before `now`.
pub fn latest_slot_at_or_before(now: DateTime<Utc>) -> DateTime<Utc> {
    sundays_around(now, false)
        .find(|slot| *slot <= now)
        .expect("a Sunday slot always exists within two weeks")
}

#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Idle,
    Ran { run_id: i64, late: bool },
}

/// Looks at the clock and runs the latest due slot if it has not run yet.
///
/// Only the most recent slot is caught up, and slots before `origin` (the first time the app
/// started) are ignored so a new install does not report a scan that was never due.
pub fn tick(
    db: &Db,
    now: DateTime<Utc>,
    origin: DateTime<Utc>,
    task: &dyn ScanTask,
) -> Result<Tick> {
    let slot = latest_slot_at_or_before(now);
    if slot < origin || db.slot_has_run(slot)? {
        return Ok(Tick::Idle);
    }
    let late = now - slot > Duration::minutes(LATE_AFTER_MINUTES);
    let Some(run_id) = db.begin_scheduled_run(slot, now, late)? else {
        return Ok(Tick::Idle);
    };
    match task.run() {
        Ok(message) => db.finish_run(run_id, "completed", &message)?,
        Err(e) => db.finish_run(run_id, "failed", &e.to_string())?,
    }
    Ok(Tick::Ran { run_id, late })
}

/// Runs the scan now at a user's request. Returns `None` if a run is already in progress.
pub fn run_now(
    db: &Db,
    now: DateTime<Utc>,
    task: &dyn ScanTask,
) -> Result<Option<crate::db::ScanRun>> {
    let Some(run_id) = db.begin_manual_run(now)? else {
        return Ok(None);
    };
    match task.run() {
        Ok(message) => db.finish_run(run_id, "completed", &message)?,
        Err(e) => db.finish_run(run_id, "failed", &e.to_string())?,
    }
    db.get_run(run_id)
}

/// Runs until `shutdown` flips to true.
pub async fn run(db: Arc<Db>, task: Arc<dyn ScanTask>, mut shutdown: watch::Receiver<bool>) {
    let origin = match db.get_or_init_setting(ORIGIN_KEY, &Utc::now().to_rfc3339()) {
        Ok(raw) => DateTime::parse_from_rfc3339(&raw)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        Err(e) => {
            tracing::error!("scheduler could not read its start time: {e}");
            return;
        }
    };
    if let Ok(n) = db.mark_interrupted_runs()
        && n > 0
    {
        tracing::warn!("marked {n} unfinished scan run(s) as interrupted");
    }
    loop {
        let (db2, task2) = (db.clone(), task.clone());
        let outcome =
            tokio::task::spawn_blocking(move || tick(&db2, Utc::now(), origin, task2.as_ref()))
                .await;
        match outcome {
            Ok(Ok(Tick::Ran { run_id, late })) => {
                tracing::info!(
                    "scan run {run_id} finished{}",
                    if late { " (late)" } else { "" }
                )
            }
            Ok(Ok(Tick::Idle)) => {}
            Ok(Err(e)) => tracing::error!("scan scheduler error: {e}"),
            Err(e) => tracing::error!("scan scheduler task failed: {e}"),
        }
        tokio::select! {
            _ = tokio::time::sleep(StdDuration::from_secs(POLL_SECONDS)) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
    }

    #[test]
    fn bundled_database_knows_bc_permanent_time() {
        // From 2026-11-01 BC stays on UTC-7 all year (no fall back). A database older than the
        // 2026 change would answer UTC-8 for December and put the scan an hour late.
        for when in [
            utc(2026, 12, 6, 15, 0),
            utc(2027, 1, 10, 15, 0),
            utc(2027, 7, 4, 15, 0),
        ] {
            let zoned = to_jiff(when).in_tz(ZONE_NAME).unwrap();
            assert_eq!(
                zoned.offset().seconds(),
                -7 * 3600,
                "{when}: the bundled time-zone data is out of date; update the jiff dependency"
            );
        }
    }

    #[test]
    fn slot_is_15_00_utc_all_year_since_november_2026() {
        // 8:00 am at UTC-7.
        assert_eq!(
            next_slot_after(utc(2026, 12, 5, 12, 0)),
            utc(2026, 12, 6, 15, 0)
        );
        assert_eq!(
            next_slot_after(utc(2027, 1, 20, 0, 0)),
            utc(2027, 1, 24, 15, 0)
        );
        assert_eq!(
            next_slot_after(utc(2027, 7, 1, 0, 0)),
            utc(2027, 7, 4, 15, 0)
        );
    }

    #[test]
    fn next_slot_is_strictly_after_now() {
        let slot = utc(2026, 12, 6, 15, 0);
        assert_eq!(next_slot_after(slot - Duration::seconds(1)), slot);
        assert_eq!(next_slot_after(slot), utc(2026, 12, 13, 15, 0));
    }

    #[test]
    fn history_before_the_change_still_follows_the_old_clock() {
        // Before 2026-03-08 BC was on UTC-8: 8:00 am = 16:00 UTC.
        assert_eq!(
            latest_slot_at_or_before(utc(2026, 3, 7, 12, 0)),
            utc(2026, 3, 1, 16, 0)
        );
        // After the spring change that year, UTC-7: 8:00 am = 15:00 UTC.
        assert_eq!(
            next_slot_after(utc(2026, 3, 1, 17, 0)),
            utc(2026, 3, 8, 15, 0)
        );
        // 2026-11-01 was the Sunday the clocks would have gone back; they did not.
        assert_eq!(
            latest_slot_at_or_before(utc(2026, 11, 1, 20, 0)),
            utc(2026, 11, 1, 15, 0)
        );
        assert_eq!(
            latest_slot_at_or_before(utc(2026, 10, 31, 20, 0)),
            utc(2026, 10, 25, 15, 0)
        );
    }

    #[test]
    fn saturday_evening_in_vancouver_belongs_to_the_previous_slot() {
        // Sunday 2026-12-06 03:00 UTC is Saturday 8:00 pm in Vancouver.
        assert_eq!(
            latest_slot_at_or_before(utc(2026, 12, 6, 3, 0)),
            utc(2026, 11, 29, 15, 0)
        );
    }

    struct Fails;
    impl ScanTask for Fails {
        fn run(&self) -> Result<String> {
            Err(crate::error::Error::Internal("source unreachable".into()))
        }
    }

    #[test]
    fn runs_once_on_time_and_not_again() {
        let db = Db::open_in_memory().unwrap();
        let origin = utc(2026, 12, 1, 0, 0);
        let now = utc(2026, 12, 6, 15, 0) + Duration::seconds(3);
        assert_eq!(
            tick(&db, now, origin, &NoSourcesTask).unwrap(),
            Tick::Ran {
                run_id: 1,
                late: false
            }
        );
        assert_eq!(
            tick(&db, now + Duration::minutes(5), origin, &NoSourcesTask).unwrap(),
            Tick::Idle
        );
        let runs = db.recent_runs(5).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "completed");
        assert_eq!(runs[0].trigger, "scheduled");
        assert!(!runs[0].late);
    }

    #[test]
    fn does_nothing_before_the_slot_arrives() {
        let db = Db::open_in_memory().unwrap();
        let origin = utc(2026, 12, 1, 0, 0);
        // Saturday: the latest slot (Nov 29) is before the origin, so nothing is due.
        assert_eq!(
            tick(&db, utc(2026, 12, 5, 12, 0), origin, &NoSourcesTask).unwrap(),
            Tick::Idle
        );
        assert!(db.recent_runs(5).unwrap().is_empty());
    }

    #[test]
    fn a_missed_slot_runs_when_the_computer_is_back_and_is_marked_late() {
        let db = Db::open_in_memory().unwrap();
        let origin = utc(2026, 12, 1, 0, 0);
        // Computer was off at 8:00 and is switched on at 3:30 pm Vancouver (22:30 UTC).
        let now = utc(2026, 12, 6, 22, 30);
        assert_eq!(
            tick(&db, now, origin, &NoSourcesTask).unwrap(),
            Tick::Ran {
                run_id: 1,
                late: true
            }
        );
        let runs = db.recent_runs(5).unwrap();
        assert_eq!(runs[0].trigger, "catch-up");
        assert!(runs[0].late);
    }

    #[test]
    fn only_the_latest_missed_slot_is_caught_up() {
        let db = Db::open_in_memory().unwrap();
        let origin = utc(2026, 12, 1, 0, 0);
        // Off for two weeks: Dec 6 and Dec 13 were missed; only Dec 13 runs.
        let now = utc(2026, 12, 15, 9, 0);
        tick(&db, now, origin, &NoSourcesTask).unwrap();
        let runs = db.recent_runs(5).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs[0].scheduled_for.as_deref(),
            Some(utc(2026, 12, 13, 15, 0).to_rfc3339().as_str())
        );
    }

    #[test]
    fn a_slot_before_first_start_is_not_reported_as_missed() {
        let db = Db::open_in_memory().unwrap();
        // First started on Sunday after the slot: wait for next Sunday.
        let origin = utc(2026, 12, 6, 18, 0);
        assert_eq!(
            tick(&db, utc(2026, 12, 6, 19, 0), origin, &NoSourcesTask).unwrap(),
            Tick::Idle
        );
        assert_eq!(
            tick(&db, utc(2026, 12, 13, 15, 0), origin, &NoSourcesTask).unwrap(),
            Tick::Ran {
                run_id: 1,
                late: false
            }
        );
    }

    #[test]
    fn a_failing_task_is_logged_as_failed() {
        let db = Db::open_in_memory().unwrap();
        let origin = utc(2026, 12, 1, 0, 0);
        let now = utc(2026, 12, 6, 15, 0);
        tick(&db, now, origin, &Fails).unwrap();
        let runs = db.recent_runs(5).unwrap();
        assert_eq!(runs[0].status, "failed");
        assert!(runs[0].message.contains("source unreachable"));
        // A failed slot is not retried in a loop.
        assert_eq!(
            tick(&db, now + Duration::minutes(1), origin, &Fails).unwrap(),
            Tick::Idle
        );
    }
}
