//! BC Property Transfer Tax (PTT): parsing the publisher's municipal monthly files, importing
//! them as append-only observations, and refreshing from the publisher.
//!
//! Rules this module keeps (ticket #05, `plan/BC-PTT-DATASET-EVALUATION.md`):
//!
//! * Only the selected mainland communities are kept; island and Nation-land rows are not.
//! * A withheld value (`nr`) is stored as withheld, never as zero.
//! * A later value for the same community, month and metric is added as a new row. Earlier
//!   rows stay as history; nothing is updated or deleted (the database enforces this).
//! * Imports are all-or-nothing. A file that breaks the structure the app relies on is
//!   rejected with a readable reason, and the rejection is recorded.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, Utc};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::db::Db;
use crate::error::{Error, Result};
use crate::fetch::Fetcher;
use crate::sources::{self, PTT_ID, Use};

/// 2019 onward share one column layout. Earlier files use a different one and are not used.
pub const FIRST_YEAR: i32 = 2019;
const REGIONAL_DISTRICT: &str = "27 - Sunshine Coast";

/// Selected communities: BC Assessment jurisdiction code and label.
pub const SELECTED: [(&str, &str); 2] =
    [("524", "Town of Gibsons"), ("570", "District of Sechelt")];

const REQUIRED_COLUMNS: [&str; 17] = [
    "RegionalDistrict",
    "Municipality",
    "Year",
    "Month",
    "tot_mkt_trans",
    "n_res_trans",
    "n_res_1fam",
    "n_res_strata",
    "n_res_fam",
    "n_res_strata_rental",
    "n_res_acreage_trans",
    "n_res_unkn",
    "n_comm_tran",
    "n_farm_tran",
    "n_recr_tran",
    "n_forest_tran",
    "n_unkn_tran",
];
const RES_COMPONENTS: [&str; 6] = [
    "n_res_1fam",
    "n_res_strata",
    "n_res_fam",
    "n_res_strata_rental",
    "n_res_acreage_trans",
    "n_res_unkn",
];
const TOTAL_COMPONENTS: [&str; 6] = [
    "n_res_trans",
    "n_comm_tran",
    "n_farm_tran",
    "n_recr_tran",
    "n_forest_tran",
    "n_unkn_tran",
];

/// Source column -> stored metric key.
const METRIC_COLUMNS: [(&str, &str); 6] = [
    ("n_res_1fam", "ptt.res_1fam"),
    ("n_res_acreage_trans", "ptt.res_acreage"),
    ("n_res_trans", "ptt.res_total"),
    ("n_res_unkn", "ptt.res_unknown"),
    ("n_unkn_tran", "ptt.unknown_class"),
    ("tot_mkt_trans", "ptt.all_classes"),
];

pub fn file_name(year: i32) -> String {
    format!("municipal_monthly_{year}.csv")
}

#[derive(Clone, Debug)]
pub struct RawFile {
    pub source_file: String,
    pub resource_url: String,
    pub resource_modified: String,
    pub retrieved_at: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedValue {
    pub geography_code: String,
    pub geography_name: String,
    /// Calendar month of registration, `YYYY-MM`.
    pub period: String,
    pub metric: &'static str,
    /// `None` means the publisher withheld the value.
    pub value: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct ParsedFile {
    pub rows_in_file: usize,
    pub rows_used: usize,
    pub sha256: String,
    pub values: Vec<ParsedValue>,
}

fn bad(file: &str, message: impl std::fmt::Display) -> Error {
    Error::Validation(format!("{file}: {message}"))
}

fn parse_count(raw: &str, column: &str, ctx: &str) -> Result<Option<i64>> {
    match raw.trim() {
        "" | "nr" => Ok(None),
        text => match text.parse::<i64>() {
            Ok(n) if n >= 0 => Ok(Some(n)),
            _ => Err(Error::Validation(format!(
                "{ctx}: {column} is \"{text}\", which is not a count."
            ))),
        },
    }
}

fn parse_geography(municipality: &str) -> Option<(String, String)> {
    let (code, name) = municipality.split_once('-')?;
    let code = code.trim();
    (!code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (code.to_string(), name.trim().to_string()))
}

/// Reads one year's file. Validation failures come back as `Error::Validation` with a message
/// that says which file and row broke which rule.
pub fn parse_file(raw: &RawFile, year: i32) -> Result<ParsedFile> {
    let file = raw.source_file.as_str();
    let body = raw
        .bytes
        .strip_prefix(b"\xEF\xBB\xBF")
        .unwrap_or(&raw.bytes);
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(body);

    let headers = reader
        .headers()
        .map_err(|e| bad(file, format!("the header row could not be read ({e})")))?
        .clone();
    let mut index = HashMap::new();
    let mut missing = Vec::new();
    for column in REQUIRED_COLUMNS {
        match headers.iter().position(|h| h == column) {
            Some(i) => {
                index.insert(column, i);
            }
            None => missing.push(column),
        }
    }
    if !missing.is_empty() {
        return Err(bad(
            file,
            format!(
                "the publisher's layout changed. Missing columns: {}. Nothing was imported.",
                missing.join(", ")
            ),
        ));
    }

    let mut rows_in_file = 0;
    let mut rows_used = 0;
    let mut values = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();

    for (n, record) in reader.records().enumerate() {
        let line = n + 2;
        let record =
            record.map_err(|e| bad(file, format!("row {line} could not be read ({e})")))?;
        rows_in_file += 1;
        let cell = |column: &str| record.get(index[column]).unwrap_or_default();

        if cell("RegionalDistrict") != REGIONAL_DISTRICT {
            continue;
        }
        let Some((code, _published_name)) = parse_geography(cell("Municipality")) else {
            continue;
        };
        let Some(&(_, name)) = SELECTED.iter().find(|(c, _)| *c == code) else {
            continue;
        };
        rows_used += 1;

        let ctx = format!(
            "{file} row {line} ({name}, {}-{})",
            cell("Year"),
            cell("Month")
        );
        let file_year: i32 = cell("Year")
            .parse()
            .map_err(|_| bad(file, format!("row {line}: Year is not a number")))?;
        if file_year != year {
            return Err(Error::Validation(format!(
                "{ctx}: the Year column does not match the file's year {year}."
            )));
        }
        let month: u32 = match cell("Month").parse() {
            Ok(m @ 1..=12) => m,
            _ => {
                return Err(Error::Validation(format!(
                    "{ctx}: Month must be a number from 1 to 12."
                )));
            }
        };
        let period = format!("{year}-{month:02}");
        if !seen.insert((code.clone(), period.clone())) {
            return Err(Error::Validation(format!(
                "{ctx}: {name} appears twice for {period}."
            )));
        }

        let mut counts: HashMap<&str, Option<i64>> = HashMap::new();
        for column in REQUIRED_COLUMNS.iter().skip(4) {
            counts.insert(column, parse_count(cell(column), column, &ctx)?);
        }

        // The class counts are exclusive and exhaustive in every released month so far. If a
        // release breaks that, the definitions have changed and the data must not be trusted.
        for (parts, total, what) in [
            (&RES_COMPONENTS, "n_res_trans", "the residential classes"),
            (&TOTAL_COMPONENTS, "tot_mkt_trans", "the property classes"),
        ] {
            let all: Option<Vec<i64>> = parts.iter().map(|c| counts[c]).collect();
            if let (Some(parts), Some(total_value)) = (all, counts[total])
                && parts.iter().sum::<i64>() != total_value
            {
                return Err(Error::Validation(format!(
                    "{ctx}: {what} do not add up to {total}. The publisher's definitions may have changed. Nothing was imported."
                )));
            }
        }

        for (column, metric) in METRIC_COLUMNS {
            values.push(ParsedValue {
                geography_code: code.clone(),
                geography_name: name.to_string(),
                period: period.clone(),
                metric,
                value: counts[column],
            });
        }
    }

    for (code, name) in SELECTED {
        if !seen.iter().any(|(c, _)| c == code) {
            return Err(bad(
                file,
                format!(
                    "no rows were found for {name} (jurisdiction {code}). Nothing was imported."
                ),
            ));
        }
    }

    Ok(ParsedFile {
        rows_in_file,
        rows_used,
        sha256: hex(&Sha256::digest(&raw.bytes)),
        values,
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- import -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    pub import_id: i64,
    pub status: String,
    pub rows_read: i64,
    pub values_new: i64,
    pub values_revised: i64,
    pub values_unchanged: i64,
    pub values_withheld: i64,
    pub latest_period: Option<String>,
    pub message: String,
    pub details: String,
}

fn latest_reported_period(db: &Db) -> Result<Option<String>> {
    db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT MAX(period) FROM observations WHERE source_id = ?1 AND status = 'reported'",
            [PTT_ID],
            |r| r.get::<_, Option<String>>(0),
        )?)
    })
}

fn insert_import_row(
    db: &Db,
    origin: &str,
    status: &str,
    message: &str,
    details: &str,
    data_retrieved_at: Option<&str>,
    now: DateTime<Utc>,
) -> Result<i64> {
    let latest = latest_reported_period(db)?;
    db.with_conn(|c| {
        c.execute(
            "INSERT INTO imports(source_id, origin, data_sha256, started_at, finished_at, status,
                                 data_retrieved_at, latest_period, message, details)
             VALUES (?1, ?2, '', ?3, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                PTT_ID,
                origin,
                now.to_rfc3339(),
                status,
                data_retrieved_at,
                latest,
                message,
                details
            ],
        )?;
        Ok(c.last_insert_rowid())
    })
}

/// Records that an import or refresh could not complete. Nothing from it is stored, but the
/// failure stays reviewable on the Data page.
pub fn record_failure(
    db: &Db,
    origin: &str,
    message: &str,
    now: DateTime<Utc>,
) -> Result<ImportSummary> {
    let id = insert_import_row(db, origin, "failed", message, "", None, now)?;
    Ok(ImportSummary {
        import_id: id,
        status: "failed".into(),
        rows_read: 0,
        values_new: 0,
        values_revised: 0,
        values_unchanged: 0,
        values_withheld: 0,
        latest_period: latest_reported_period(db)?,
        message: message.to_string(),
        details: String::new(),
    })
}

/// Imports already-fetched files. `checked_at` is when the publisher was last asked (it sets
/// the freshness of everything from this source). `files` may be empty: that records a
/// successful check that found nothing new.
pub fn import(
    db: &Db,
    origin: &str,
    method: &str,
    files: Vec<(RawFile, i32)>,
    checked_at: &str,
    now: DateTime<Utc>,
) -> Result<ImportSummary> {
    sources::require(db, PTT_ID, Use::Retention)?;

    let mut parsed = Vec::new();
    for (raw, year) in &files {
        match parse_file(raw, *year) {
            Ok(p) => parsed.push(p),
            Err(Error::Validation(message)) => return record_failure(db, origin, &message, now),
            Err(e) => return Err(e),
        }
    }

    let mut digest = Sha256::new();
    for p in &parsed {
        digest.update(p.sha256.as_bytes());
    }
    let data_sha = hex(&digest.finalize());

    let (mut new, mut revised, mut unchanged, mut withheld) = (0i64, 0i64, 0i64, 0i64);
    let mut details = Vec::new();
    let mut revisions = Vec::new();
    let mut rows_read = 0i64;
    let metric_name = |key: &str| key.trim_start_matches("ptt.").replace('_', " ");

    let import_id = db.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO imports(source_id, origin, data_sha256, started_at, finished_at, status, data_retrieved_at, message)
             VALUES (?1, ?2, ?3, ?4, ?4, 'completed', ?5, '')",
            params![PTT_ID, origin, data_sha, now.to_rfc3339(), checked_at],
        )?;
        let import_id = tx.last_insert_rowid();

        for ((raw, _), file) in files.iter().zip(&parsed) {
            tx.execute(
                "INSERT INTO import_files(import_id, source_file, resource_url, resource_modified, retrieved_at,
                                          bytes, sha256, rows_in_file, rows_used)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    import_id, raw.source_file, raw.resource_url, raw.resource_modified, raw.retrieved_at,
                    raw.bytes.len() as i64, file.sha256, file.rows_in_file as i64, file.rows_used as i64
                ],
            )?;
            rows_read += file.rows_in_file as i64;
            let newest_in_file = file.values.iter().filter(|v| v.value.is_some()).map(|v| v.period.as_str()).max();
            details.push(format!(
                "{}: used {} of {} rows, newest period {}",
                raw.source_file,
                file.rows_used,
                file.rows_in_file,
                newest_in_file.unwrap_or("none")
            ));

            for v in &file.values {
                let existing: Option<(Option<i64>, String)> = tx
                    .query_row(
                        "SELECT value, status FROM observations
                         WHERE source_id = ?1 AND geography_code = ?2 AND metric = ?3 AND period = ?4
                         ORDER BY id DESC LIMIT 1",
                        params![PTT_ID, v.geography_code, v.metric, v.period],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let status = if v.value.is_some() { "reported" } else { "withheld" };
                if v.value.is_none() {
                    withheld += 1;
                }
                match &existing {
                    Some((value, st)) if *value == v.value && st == status => {
                        unchanged += 1;
                        continue;
                    }
                    Some((value, _)) => {
                        revised += 1;
                        if revisions.len() < 12 {
                            let show = |x: &Option<i64>| x.map_or("withheld".to_string(), |n| n.to_string());
                            revisions.push(format!(
                                "{} {} {}: {} -> {}",
                                v.geography_name, v.period, metric_name(v.metric), show(value), show(&v.value)
                            ));
                        }
                    }
                    None => new += 1,
                }
                tx.execute(
                    "INSERT INTO observations(source_id, import_id, metric, geography_code, geography_name, period,
                                              value, status, collection_method, source_file, source_resource_modified,
                                              observed_at, recorded_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                    params![
                        PTT_ID, import_id, v.metric, v.geography_code, v.geography_name, v.period, v.value, status,
                        method, raw.source_file, raw.resource_modified, raw.retrieved_at, now.to_rfc3339()
                    ],
                )?;
            }
        }

        // The newest period now held for the source, which may come from an earlier import.
        let latest: Option<String> = tx.query_row(
            "SELECT MAX(period) FROM observations WHERE source_id = ?1 AND status = 'reported'",
            [PTT_ID],
            |r| r.get(0),
        )?;

        let message = if files.is_empty() {
            "Checked the publisher. No new release since the last import.".to_string()
        } else {
            format!(
                "Imported {} file(s): {new} new value(s), {revised} revised, {unchanged} unchanged{}.",
                files.len(),
                if withheld > 0 { format!(", {withheld} withheld by the publisher") } else { String::new() }
            )
        };
        let mut all_details = details.clone();
        if !revisions.is_empty() {
            all_details.push("Revised values (earlier values are kept as history):".to_string());
            all_details.extend(revisions.iter().map(|r| format!("  {r}")));
        }
        tx.execute(
            "UPDATE imports SET rows_read = ?1, values_new = ?2, values_revised = ?3, values_unchanged = ?4,
                                values_withheld = ?5, latest_period = ?6, message = ?7, details = ?8
             WHERE id = ?9",
            params![rows_read, new, revised, unchanged, withheld, latest, message, all_details.join("\n"), import_id],
        )?;
        tx.commit()?;
        Ok(import_id)
    })?;

    let record = import_record(db, import_id)?
        .ok_or_else(|| Error::Internal("import record missing".into()))?;
    Ok(ImportSummary {
        import_id,
        status: record.status,
        rows_read: record.rows_read,
        values_new: record.values_new,
        values_revised: record.values_revised,
        values_unchanged: record.values_unchanged,
        values_withheld: record.values_withheld,
        latest_period: record.latest_period,
        message: record.message,
        details: record.details,
    })
}

// ---- refresh ----------------------------------------------------------------------------------

fn last_imported_modified(db: &Db, source_file: &str) -> Result<Option<String>> {
    db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT resource_modified FROM import_files WHERE source_file = ?1 ORDER BY id DESC LIMIT 1",
            [source_file],
            |r| r.get(0),
        )
        .optional()?)
    })
}

/// Asks the publisher what is new and imports only the files that changed since the last
/// import. A successful check with nothing new is recorded too, so freshness reflects it.
pub fn refresh(
    db: &Db,
    fetcher: &dyn Fetcher,
    origin: &str,
    now: DateTime<Utc>,
) -> Result<ImportSummary> {
    sources::require(db, PTT_ID, Use::AutomatedRetrieval)?;

    let mut files = Vec::new();
    let mut checked_at = String::new();
    for year in FIRST_YEAR..=now.year() {
        let package = match fetcher.package(year) {
            Ok(Some(p)) => p,
            Ok(None) if year == now.year() => continue, // this year's file is not published yet
            Ok(None) => {
                return record_failure(
                    db,
                    origin,
                    &format!("The publisher has no {year} dataset, which it had before."),
                    now,
                );
            }
            Err(e) => return record_failure(db, origin, &e.to_string(), now),
        };
        if package.retrieved_at > checked_at {
            checked_at = package.retrieved_at.clone();
        }
        let name = file_name(year);
        if !package.resource_modified.is_empty()
            && last_imported_modified(db, &name)?.as_deref()
                == Some(package.resource_modified.as_str())
        {
            continue;
        }
        match fetcher.csv(&package) {
            Ok((bytes, retrieved_at)) => files.push((
                RawFile {
                    source_file: name,
                    resource_url: package.resource_url.clone(),
                    resource_modified: package.resource_modified.clone(),
                    retrieved_at,
                    bytes,
                },
                year,
            )),
            Err(e) => return record_failure(db, origin, &e.to_string(), now),
        }
    }
    if checked_at.is_empty() {
        return record_failure(
            db,
            origin,
            "The publisher returned no datasets at all.",
            now,
        );
    }
    import(db, origin, "automated", files, &checked_at, now)
}

// ---- the scan's data task ---------------------------------------------------------------------

/// What the weekly (and on-demand) scan does: check the publisher and import what is new.
pub struct RefreshTask {
    db: std::sync::Arc<Db>,
    fetcher: std::sync::Arc<dyn Fetcher>,
}

impl RefreshTask {
    pub fn new(db: std::sync::Arc<Db>, fetcher: std::sync::Arc<dyn Fetcher>) -> Self {
        RefreshTask { db, fetcher }
    }
}

impl crate::scheduler::ScanTask for RefreshTask {
    fn run(&self) -> Result<String> {
        let summary = refresh(
            &self.db,
            self.fetcher.as_ref(),
            "BC Data Catalogue",
            Utc::now(),
        )?;
        if summary.status == "failed" {
            return Err(Error::Upstream(summary.message));
        }
        Ok(format!("BC Property Transfer Tax: {}", summary.message))
    }
}

// ---- reading import history ------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportFile {
    pub source_file: String,
    pub resource_url: String,
    pub resource_modified: String,
    pub retrieved_at: String,
    pub bytes: i64,
    pub sha256: String,
    pub rows_in_file: i64,
    pub rows_used: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImportRecord {
    pub id: i64,
    pub source_id: String,
    pub origin: String,
    pub started_at: String,
    pub status: String,
    pub data_retrieved_at: Option<String>,
    pub latest_period: Option<String>,
    pub rows_read: i64,
    pub values_new: i64,
    pub values_revised: i64,
    pub values_unchanged: i64,
    pub values_withheld: i64,
    pub message: String,
    pub details: String,
    pub files: Vec<ImportFile>,
}

const IMPORT_COLUMNS: &str = "id, source_id, origin, started_at, status, data_retrieved_at, latest_period, rows_read, \
     values_new, values_revised, values_unchanged, values_withheld, message, details";

fn read_import(r: &rusqlite::Row) -> rusqlite::Result<ImportRecord> {
    Ok(ImportRecord {
        id: r.get(0)?,
        source_id: r.get(1)?,
        origin: r.get(2)?,
        started_at: r.get(3)?,
        status: r.get(4)?,
        data_retrieved_at: r.get(5)?,
        latest_period: r.get(6)?,
        rows_read: r.get(7)?,
        values_new: r.get(8)?,
        values_revised: r.get(9)?,
        values_unchanged: r.get(10)?,
        values_withheld: r.get(11)?,
        message: r.get(12)?,
        details: r.get(13)?,
        files: Vec::new(),
    })
}

fn attach_files(db: &Db, records: &mut [ImportRecord]) -> Result<()> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT source_file, resource_url, resource_modified, retrieved_at, bytes, sha256, rows_in_file, rows_used
             FROM import_files WHERE import_id = ?1 ORDER BY id",
        )?;
        for record in records.iter_mut() {
            let rows = stmt.query_map([record.id], |r| {
                Ok(ImportFile {
                    source_file: r.get(0)?,
                    resource_url: r.get(1)?,
                    resource_modified: r.get(2)?,
                    retrieved_at: r.get(3)?,
                    bytes: r.get(4)?,
                    sha256: r.get(5)?,
                    rows_in_file: r.get(6)?,
                    rows_used: r.get(7)?,
                })
            })?;
            record.files = rows.collect::<std::result::Result<Vec<_>, _>>()?;
        }
        Ok(())
    })
}

pub fn import_record(db: &Db, id: i64) -> Result<Option<ImportRecord>> {
    let found = db.with_conn(|c| {
        Ok(c.query_row(
            &format!("SELECT {IMPORT_COLUMNS} FROM imports WHERE id = ?1"),
            [id],
            read_import,
        )
        .optional()?)
    })?;
    Ok(match found {
        Some(r) => {
            let mut one = [r];
            attach_files(db, &mut one)?;
            let [r] = one;
            Some(r)
        }
        None => None,
    })
}

/// Newest first.
pub fn recent_imports(db: &Db, limit: u32) -> Result<Vec<ImportRecord>> {
    let mut records = db.with_conn(|c| {
        let mut stmt = c.prepare(&format!(
            "SELECT {IMPORT_COLUMNS} FROM imports ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit], read_import)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })?;
    attach_files(db, &mut records)?;
    Ok(records)
}

/// The most recent import that completed. Its `data_retrieved_at` sets the source's freshness.
pub fn latest_completed(db: &Db, source_id: &str) -> Result<Option<ImportRecord>> {
    let id: Option<i64> = db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT id FROM imports WHERE source_id = ?1 AND status = 'completed' ORDER BY id DESC LIMIT 1",
            [source_id],
            |r| r.get(0),
        )
        .optional()?)
    })?;
    match id {
        Some(id) => import_record(db, id),
        None => Ok(None),
    }
}

/// Every value ever stored for one community, month and metric, oldest first.
pub fn history(
    db: &Db,
    geography_code: &str,
    metric: &str,
    period: &str,
) -> Result<Vec<(Option<i64>, String, String)>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT value, status, observed_at FROM observations
             WHERE source_id = ?1 AND geography_code = ?2 AND metric = ?3 AND period = ?4 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![PTT_ID, geography_code, metric, period], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

/// Counts of stored observations by status, for review and tests.
pub fn observation_counts(db: &Db) -> Result<BTreeMap<String, i64>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare("SELECT status, COUNT(*) FROM observations GROUP BY status")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        Ok(rows.collect::<std::result::Result<BTreeMap<_, _>, _>>()?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_observations_cannot_be_changed_or_deleted() {
        let db = Db::open_in_memory().unwrap();
        sources::register_defaults(&db).unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO imports(source_id, origin, data_sha256, started_at, finished_at, status, message)
                 VALUES ('bc-ptt', 't', '', 'a', 'a', 'completed', '')",
                [],
            )?;
            c.execute(
                "INSERT INTO observations(source_id, import_id, metric, geography_code, geography_name, period, value,
                                          status, collection_method, source_file, source_resource_modified, observed_at, recorded_at)
                 VALUES ('bc-ptt', 1, 'ptt.res_1fam', '524', 'Town of Gibsons', '2025-01', 5, 'reported',
                         'automated', 'f', 'm', 'o', 'r')",
                [],
            )?;
            Ok(())
        })
        .unwrap();

        let update = db.with_conn(|c| Ok(c.execute("UPDATE observations SET value = 99", [])));
        assert!(
            update
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("append-only")
        );
        let delete = db.with_conn(|c| Ok(c.execute("DELETE FROM observations", [])));
        assert!(
            delete
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("append-only")
        );
        assert_eq!(
            history(&db, "524", "ptt.res_1fam", "2025-01").unwrap()[0].0,
            Some(5)
        );
    }

    #[test]
    fn the_database_refuses_a_reported_value_without_a_number_or_a_withheld_one_with_a_number() {
        let db = Db::open_in_memory().unwrap();
        sources::register_defaults(&db).unwrap();
        let insert = |value: &str, status: &str| {
            db.with_conn(|c| {
                c.execute(
                    "INSERT INTO imports(source_id, origin, data_sha256, started_at, finished_at, status, message)
                     VALUES ('bc-ptt', 't', '', 'a', 'a', 'completed', '')",
                    [],
                )?;
                Ok(c.execute(
                    &format!(
                        "INSERT INTO observations(source_id, import_id, metric, geography_code, geography_name, period, value,
                                                  status, collection_method, source_file, source_resource_modified, observed_at, recorded_at)
                         VALUES ('bc-ptt', last_insert_rowid(), 'ptt.res_1fam', '524', 'x', '2025-01', {value}, '{status}',
                                 'automated', 'f', 'm', 'o', 'r')"
                    ),
                    [],
                ))
            })
            .unwrap()
        };
        assert!(
            insert("NULL", "reported").is_err(),
            "a reported value needs a number"
        );
        assert!(
            insert("0", "withheld").is_err(),
            "a withheld value must not be stored as zero"
        );
        assert!(insert("-1", "reported").is_err(), "counts are not negative");
        assert!(insert("0", "reported").is_ok(), "a real zero is fine");
    }
}
