//! The registry of data sources and the usage rules that imports and displays must honour.
//!
//! A source can be used only while it is `approved` and the specific use (automated retrieval,
//! keeping a local copy, display, export) is allowed. Every change to approval, trust or a usage
//! rule goes through [`update`]. It needs a reason, it needs a confirmation that the licence
//! terms were read when it loosens a restriction, and it is recorded in an append-only history
//! and in the audit log.

use chrono::Utc;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::error::{Error, Result};

pub const PTT_ID: &str = "bc-ptt";
pub const MAX_REASON_CHARS: usize = 300;

const REGISTERED_REASON: &str = "Registered with the app as free open data under OGL-BC v2.0, a decision recorded in the plan (2026-12-05).";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub source_url: String,
    pub licence_name: String,
    pub licence_url: String,
    pub attribution: String,
    pub access_method: String,
    pub cost: String,
    /// `highly_trusted`, `trusted` or `questionable` (PRD 6.7). It labels confidence in the data.
    /// It does not choose between values and does not grant permission to collect.
    pub trust_class: String,
    /// Why the source has that class, for example "BC government source".
    pub trust_basis: String,
    /// The label shown beside values: the class and its basis.
    pub trust_level: String,
    pub refresh_cadence: String,
    pub caveats: String,
    /// `approved`, `unverified` or `excluded`. Only approved sources may be integrated.
    pub status: String,
    pub allow_automated_retrieval: bool,
    pub allow_retention: bool,
    pub allow_display: bool,
    pub allow_export: bool,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Metric {
    pub key: String,
    pub source_id: String,
    pub label: String,
    pub unit: String,
    /// `asking`, `benchmark`, `sold` or `not_a_price` (a count).
    pub price_meaning: String,
    pub scope_label: String,
    pub broader_than_target: bool,
    pub caveat: String,
    /// Which of the five dashboard measures this reports, if any (for example `sales_volume`).
    pub measure: Option<String>,
    /// A code for the property scope. Figures with different codes are never compared.
    pub scope_code: String,
    /// How the period is dated, for example `registration_month`. Different bases are not compared.
    pub period_basis: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    AutomatedRetrieval,
    Retention,
    Display,
    Export,
}

impl Use {
    pub fn describe(self) -> &'static str {
        match self {
            Use::AutomatedRetrieval => "automated retrieval",
            Use::Retention => "keeping a local copy",
            Use::Display => "display",
            Use::Export => "export",
        }
    }

    fn allowed(self, s: &Source) -> bool {
        match self {
            Use::AutomatedRetrieval => s.allow_automated_retrieval,
            Use::Retention => s.allow_retention,
            Use::Display => s.allow_display,
            Use::Export => s.allow_export,
        }
    }
}

pub fn trust_label(class: &str) -> &'static str {
    match class {
        "highly_trusted" => "Highly trusted",
        "trusted" => "Trusted",
        _ => "Questionable",
    }
}

const SOURCE_COLUMNS: &str = "id, name, provider, source_url, licence_name, licence_url, attribution, \
     access_method, cost, trust_class, trust_basis, refresh_cadence, caveats, status, \
     allow_automated_retrieval, allow_retention, allow_display, allow_export, updated_at";

fn read_source(r: &Row) -> rusqlite::Result<Source> {
    let trust_class: String = r.get(9)?;
    let trust_basis: String = r.get(10)?;
    let trust_level = if trust_basis.is_empty() {
        trust_label(&trust_class).to_string()
    } else {
        format!("{} ({trust_basis})", trust_label(&trust_class))
    };
    Ok(Source {
        id: r.get(0)?,
        name: r.get(1)?,
        provider: r.get(2)?,
        source_url: r.get(3)?,
        licence_name: r.get(4)?,
        licence_url: r.get(5)?,
        attribution: r.get(6)?,
        access_method: r.get(7)?,
        cost: r.get(8)?,
        trust_class,
        trust_basis,
        trust_level,
        refresh_cadence: r.get(11)?,
        caveats: r.get(12)?,
        status: r.get(13)?,
        allow_automated_retrieval: r.get(14)?,
        allow_retention: r.get(15)?,
        allow_display: r.get(16)?,
        allow_export: r.get(17)?,
        updated_at: r.get(18)?,
    })
}

pub fn list(db: &Db) -> Result<Vec<Source>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(&format!(
            "SELECT {SOURCE_COLUMNS} FROM sources ORDER BY name"
        ))?;
        let rows = stmt.query_map([], read_source)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

pub fn get(db: &Db, id: &str) -> Result<Option<Source>> {
    db.with_conn(|c| {
        Ok(c.query_row(
            &format!("SELECT {SOURCE_COLUMNS} FROM sources WHERE id = ?1"),
            [id],
            read_source,
        )
        .optional()?)
    })
}

pub fn metrics(db: &Db, source_id: &str) -> Result<Vec<Metric>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT key, source_id, label, unit, price_meaning, scope_label, broader_than_target, caveat,
                    measure, scope_code, period_basis
             FROM metrics WHERE source_id = ?1 ORDER BY key",
        )?;
        let rows = stmt.query_map([source_id], |r| {
            Ok(Metric {
                key: r.get(0)?,
                source_id: r.get(1)?,
                label: r.get(2)?,
                unit: r.get(3)?,
                price_meaning: r.get(4)?,
                scope_label: r.get(5)?,
                broader_than_target: r.get(6)?,
                caveat: r.get(7)?,
                measure: r.get(8)?,
                scope_code: r.get(9)?,
                period_basis: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

/// Returns the source if it is approved and `use_` is allowed; otherwise a readable refusal.
/// Imports and displays call this before they touch the source's data.
pub fn require(db: &Db, id: &str, use_: Use) -> Result<Source> {
    let source = get(db, id)?
        .ok_or_else(|| Error::NotFound(format!("There is no data source called \"{id}\".")))?;
    if source.status != "approved" {
        return Err(Error::Forbidden(format!(
            "{} is not approved for use (status: {}), so the app will not use it.",
            source.name, source.status
        )));
    }
    if !use_.allowed(&source) {
        return Err(Error::Forbidden(format!(
            "{} does not allow {} in the source registry, so the app will not do it.",
            source.name,
            use_.describe()
        )));
    }
    Ok(source)
}

// ---- changing a source -----------------------------------------------------------------------

/// The changes a user asks for. A field left out stays as it is.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct SourceUpdate {
    pub status: Option<String>,
    pub trust_class: Option<String>,
    pub allow_automated_retrieval: Option<bool>,
    pub allow_retention: Option<bool>,
    pub allow_display: Option<bool>,
    pub allow_export: Option<bool>,
}

/// One recorded change, worded for people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceChange {
    pub id: i64,
    pub source_id: String,
    pub at: String,
    pub profile_id: Option<String>,
    pub field: String,
    pub field_label: String,
    pub old_text: Option<String>,
    pub new_text: String,
    pub reason: String,
}

fn field_label(field: &str) -> &'static str {
    match field {
        "registered" => "Registered",
        "status" => "Approval",
        "trust_class" => "Trust",
        "allow_automated_retrieval" => "Automated retrieval",
        "allow_retention" => "Keeping a local copy",
        "allow_display" => "Display",
        "allow_export" => "Export",
        _ => "Other",
    }
}

fn value_text(field: &str, raw: &str) -> String {
    match field {
        "status" | "registered" => match raw {
            "approved" => "Approved",
            "unverified" => "Unverified",
            "excluded" => "Excluded",
            other => other,
        }
        .to_string(),
        "trust_class" => trust_label(raw).to_string(),
        _ => match raw {
            "1" | "true" => "Allowed",
            "0" | "false" => "Not allowed",
            other => other,
        }
        .to_string(),
    }
}

/// Newest first.
pub fn changes(db: &Db, source_id: &str, limit: u32) -> Result<Vec<SourceChange>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT id, source_id, at, profile_id, field, old_value, new_value, reason
             FROM source_changes WHERE source_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![source_id, limit], |r| {
            let field: String = r.get(4)?;
            let old: Option<String> = r.get(5)?;
            let new: String = r.get(6)?;
            Ok(SourceChange {
                id: r.get(0)?,
                source_id: r.get(1)?,
                at: r.get(2)?,
                profile_id: r.get(3)?,
                field_label: field_label(&field).to_string(),
                old_text: old.as_deref().map(|o| value_text(&field, o)),
                new_text: value_text(&field, &new),
                field,
                reason: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

struct Diff {
    field: &'static str,
    old: String,
    new: String,
    /// Allows something that was not allowed before (approving, or switching a use on).
    loosens: bool,
}

fn flag(b: bool) -> String {
    (b as i32).to_string()
}

fn diffs(current: &Source, update: &SourceUpdate) -> Result<Vec<Diff>> {
    let mut out = Vec::new();
    if let Some(status) = &update.status {
        if !matches!(status.as_str(), "approved" | "unverified" | "excluded") {
            return Err(Error::validation(
                "A source is approved, unverified or excluded.",
            ));
        }
        if *status != current.status {
            out.push(Diff {
                field: "status",
                old: current.status.clone(),
                new: status.clone(),
                loosens: status == "approved",
            });
        }
    }
    if let Some(class) = &update.trust_class {
        if !matches!(
            class.as_str(),
            "highly_trusted" | "trusted" | "questionable"
        ) {
            return Err(Error::validation(
                "Trust is highly trusted, trusted or questionable.",
            ));
        }
        if *class != current.trust_class {
            // Trust is confidence in the data, not permission to use it, so it never needs the
            // licence confirmation.
            out.push(Diff {
                field: "trust_class",
                old: current.trust_class.clone(),
                new: class.clone(),
                loosens: false,
            });
        }
    }
    for (field, now, wanted) in [
        (
            "allow_automated_retrieval",
            current.allow_automated_retrieval,
            update.allow_automated_retrieval,
        ),
        (
            "allow_retention",
            current.allow_retention,
            update.allow_retention,
        ),
        ("allow_display", current.allow_display, update.allow_display),
        ("allow_export", current.allow_export, update.allow_export),
    ] {
        if let Some(wanted) = wanted
            && wanted != now
        {
            out.push(Diff {
                field,
                old: flag(now),
                new: flag(wanted),
                loosens: wanted,
            });
        }
    }
    Ok(out)
}

fn audit_action(field: &str) -> &'static str {
    match field {
        "status" => "source.status",
        "trust_class" => "source.trust",
        _ => "source.usage",
    }
}

/// Applies `update` to a source, all or nothing. Returns the changes recorded; an update that
/// changes nothing returns an empty list and writes nothing.
///
/// `reason` is required whenever something changes. `reviewed_terms` must be true when the
/// update approves the source or allows a use that was off, because that is the moment the
/// licence terms matter (PRD 6.2). Restricting a source needs no such confirmation.
pub fn update(
    db: &Db,
    id: &str,
    update: &SourceUpdate,
    actor: Option<&str>,
    reason: &str,
    reviewed_terms: bool,
) -> Result<Vec<SourceChange>> {
    let current = get(db, id)?
        .ok_or_else(|| Error::NotFound(format!("There is no data source called \"{id}\".")))?;
    let changes = diffs(&current, update)?;
    if changes.is_empty() {
        return Ok(Vec::new());
    }

    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::validation(
            "Say why you are making this change. The reason is kept in the source's history.",
        ));
    }
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(Error::validation(format!(
            "Use {MAX_REASON_CHARS} characters or fewer for the reason."
        )));
    }
    if reason.chars().any(|c| c.is_control() && c != '\n') {
        return Err(Error::validation(
            "The reason cannot contain control characters.",
        ));
    }
    if changes.iter().any(|c| c.loosens) && !reviewed_terms {
        return Err(Error::validation(
            "Confirm that you have read this source's licence terms before approving it or allowing more uses.",
        ));
    }

    let now = Utc::now();
    let stamp = now.to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for c in &changes {
            if c.field == "trust_class" {
                // The class is now the owner's call, so the basis says so and when.
                tx.execute(
                    "UPDATE sources SET trust_class = ?1, trust_basis = ?2 WHERE id = ?3",
                    params![c.new, format!("set by the owner on {}", now.format("%Y-%m-%d")), id],
                )?;
            } else {
                tx.execute(
                    &format!("UPDATE sources SET {} = ?1 WHERE id = ?2", c.field),
                    params![c.new, id],
                )?;
            }
            tx.execute(
                "INSERT INTO source_changes(source_id, at, profile_id, field, old_value, new_value, reason)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, stamp, actor, c.field, c.old, c.new, reason],
            )?;
            tx.execute(
                "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
                params![
                    stamp,
                    actor,
                    audit_action(c.field),
                    format!(
                        "{id}: {} {} -> {} ({reason})",
                        field_label(c.field),
                        value_text(c.field, &c.old),
                        value_text(c.field, &c.new)
                    )
                ],
            )?;
        }
        tx.execute("UPDATE sources SET updated_at = ?1 WHERE id = ?2", params![stamp, id])?;
        tx.commit()?;
        Ok(())
    })?;

    let recorded = self::changes(db, id, changes.len() as u32)?;
    Ok(recorded.into_iter().rev().collect())
}

/// A one-field change made by code rather than by a person at the screen (tests, migrations).
pub fn set_status(db: &Db, id: &str, status: &str, actor: Option<&str>) -> Result<()> {
    let u = SourceUpdate {
        status: Some(status.to_string()),
        ..Default::default()
    };
    update(db, id, &u, actor, "Changed by the app.", true).map(|_| ())
}

/// A one-field change made by code rather than by a person at the screen (tests, migrations).
pub fn set_use(db: &Db, id: &str, use_: Use, allowed: bool, actor: Option<&str>) -> Result<()> {
    let mut u = SourceUpdate::default();
    match use_ {
        Use::AutomatedRetrieval => u.allow_automated_retrieval = Some(allowed),
        Use::Retention => u.allow_retention = Some(allowed),
        Use::Display => u.allow_display = Some(allowed),
        Use::Export => u.allow_export = Some(allowed),
    }
    update(db, id, &u, actor, "Changed by the app.", true).map(|_| ())
}

struct MetricDef {
    key: &'static str,
    label: &'static str,
    scope_code: &'static str,
    scope: &'static str,
    caveat: &'static str,
}

const PTT_METRICS: [MetricDef; 6] = [
    MetricDef {
        key: "ptt.res_1fam",
        scope_code: "single_family_any_lot",
        label: "Single-family residential transactions",
        scope: "Single-family residential (Class 1), any lot size",
        caveat: "Probably includes vacant lots and homes with suites. Cannot be narrowed to the product's lot-size rule.",
    },
    MetricDef {
        key: "ptt.res_acreage",
        scope_code: "acreage_any_lot",
        label: "Acreage residential transactions",
        scope: "Acreage residential (Class 1), any lot size above about 1.24 acres",
        caveat: "Part of this class is above the 2 acre limit and part is inside it. PTT cannot split it.",
    },
    MetricDef {
        key: "ptt.res_total",
        scope_code: "all_residential",
        label: "All residential transactions",
        scope: "All Class 1 residential, including strata, multi-family and rental",
        caveat: "Includes property types outside the product's scope.",
    },
    MetricDef {
        key: "ptt.res_unknown",
        scope_code: "residential_unknown_type",
        label: "Residential transactions of unknown type",
        scope: "Class 1 residential with no recorded improvement type",
        caveat: "New developments are counted here until BC Assessment coding catches up, so this may include new builds.",
    },
    MetricDef {
        key: "ptt.unknown_class",
        scope_code: "no_property_class",
        label: "Transactions with no property class",
        scope: "No property class recorded",
        caveat: "May include new builds while coding catches up.",
    },
    MetricDef {
        key: "ptt.all_classes",
        scope_code: "all_property_types",
        label: "All registered transactions",
        scope: "All property classes (residential, commercial, farm, recreational, forest, unknown)",
        caveat: "Much broader than the product's target.",
    },
];

/// Registers the sources the app ships with. Existing records are left as they are, so changes
/// the owner has made to approval, trust or usage rules are never overwritten.
pub fn register_defaults(db: &Db) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    db.with_conn(|c| {
        let tx = c.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO sources(
                id, name, provider, source_url, licence_name, licence_url, attribution, access_method,
                cost, trust_class, trust_basis, refresh_cadence, caveats, status,
                allow_automated_retrieval, allow_retention, allow_display, allow_export, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'highly_trusted', 'BC government source', ?10, ?11,
                     'approved', 1, 1, 1, 1, ?12)",
            params![
                PTT_ID,
                "BC Property Transfer Tax (municipal monthly)",
                "Government of British Columbia, Property Taxation",
                "https://catalogue.data.gov.bc.ca/dataset/property-transfer-tax-data-2026",
                "Open Government Licence \u{2013} British Columbia v2.0",
                "https://www2.gov.bc.ca/gov/content?id=A519A56BC2BF44E4A008B33FCF527F61",
                "Contains information licensed under the Open Government Licence \u{2013} British Columbia.",
                "Open data CSV files from the BC Data Catalogue, retrieved automatically. Only files that changed since the last check are downloaded.",
                "Free",
                "Monthly. Each month appears about two weeks after it ends (from two observed releases).",
                "Counts of transfers registered at the Land Title Office, not listings, asking prices, benchmark prices or sale prices. \
                 Any lot size. New builds are undercounted. Monthly counts are thin in small communities. Built from returns before audit. \
                 Whether published months are later revised is not documented, so every change is kept as history.",
                now,
            ],
        )?;
        if inserted > 0 {
            for m in &PTT_METRICS {
                tx.execute(
                    "INSERT OR IGNORE INTO metrics(key, source_id, label, unit, price_meaning, scope_label,
                                                   broader_than_target, caveat, measure, scope_code, period_basis)
                     VALUES (?1, ?2, ?3, 'registered transactions', 'not_a_price', ?4, 1, ?5,
                             'sales_volume', ?6, 'registration_month')",
                    params![m.key, PTT_ID, m.label, m.scope, m.caveat, m.scope_code],
                )?;
            }
            tx.execute(
                "INSERT INTO source_changes(source_id, at, profile_id, field, old_value, new_value, reason)
                 VALUES (?1, ?2, NULL, 'registered', NULL, 'approved', ?3)",
                params![PTT_ID, now, REGISTERED_REASON],
            )?;
            tx.execute(
                "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, NULL, 'source.register', ?2)",
                params![now, format!("{PTT_ID}: registered as approved ({REGISTERED_REASON})")],
            )?;
        }
        tx.commit()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        let db = Db::open_in_memory().unwrap();
        register_defaults(&db).unwrap();
        db
    }

    fn ask(f: impl FnOnce(&mut SourceUpdate)) -> SourceUpdate {
        let mut u = SourceUpdate::default();
        f(&mut u);
        u
    }

    #[test]
    fn registers_ptt_with_its_licence_attribution_and_trust() {
        let db = db();
        let s = get(&db, PTT_ID).unwrap().unwrap();
        assert_eq!(s.status, "approved");
        assert!(s.licence_name.contains("Open Government Licence"));
        assert!(
            s.attribution
                .starts_with("Contains information licensed under")
        );
        assert_eq!(s.cost, "Free");
        assert_eq!(s.trust_class, "highly_trusted");
        assert_eq!(s.trust_level, "Highly trusted (BC government source)");
        let m = metrics(&db, PTT_ID).unwrap();
        assert_eq!(m.len(), 6);
        assert!(
            m.iter()
                .all(|m| m.broader_than_target && m.price_meaning == "not_a_price")
        );
    }

    #[test]
    fn a_new_source_has_a_first_entry_in_its_history() {
        let db = db();
        let h = changes(&db, PTT_ID, 10).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(
            (
                h[0].field.as_str(),
                h[0].old_text.as_deref(),
                h[0].new_text.as_str()
            ),
            ("registered", None, "Approved")
        );
        assert!(h[0].reason.contains("OGL-BC"));
        assert_eq!(db.audit_count("source.register").unwrap(), 1);
    }

    #[test]
    fn registering_twice_keeps_the_owners_changes_and_adds_no_second_entry() {
        let db = db();
        set_status(&db, PTT_ID, "excluded", Some("p1")).unwrap();
        register_defaults(&db).unwrap();
        assert_eq!(get(&db, PTT_ID).unwrap().unwrap().status, "excluded");
        assert_eq!(db.audit_count("source.register").unwrap(), 1);
        assert_eq!(changes(&db, PTT_ID, 10).unwrap().len(), 2);
    }

    #[test]
    fn unapproved_or_restricted_sources_are_refused_in_plain_words() {
        let db = db();
        assert!(require(&db, PTT_ID, Use::Retention).is_ok());

        set_use(&db, PTT_ID, Use::Display, false, None).unwrap();
        let err = require(&db, PTT_ID, Use::Display).unwrap_err().to_string();
        assert!(err.contains("does not allow display"), "{err}");
        assert!(require(&db, PTT_ID, Use::Retention).is_ok());

        set_status(&db, PTT_ID, "unverified", None).unwrap();
        let err = require(&db, PTT_ID, Use::Retention)
            .unwrap_err()
            .to_string();
        assert!(err.contains("is not approved"), "{err}");

        assert!(matches!(
            require(&db, "nope", Use::Display),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn code_changes_are_audited_once_each_and_a_no_change_writes_nothing() {
        let db = db();
        set_status(&db, PTT_ID, "unverified", Some("p2")).unwrap();
        set_status(&db, PTT_ID, "unverified", Some("p2")).unwrap();
        set_use(&db, PTT_ID, Use::Export, false, Some("p2")).unwrap();
        set_use(&db, PTT_ID, Use::Export, false, Some("p2")).unwrap();
        assert_eq!(db.audit_count("source.status").unwrap(), 1);
        assert_eq!(db.audit_count("source.usage").unwrap(), 1);
        assert!(set_status(&db, PTT_ID, "maybe", None).is_err());
    }

    // ---- update --------------------------------------------------------------------------------

    #[test]
    fn a_change_needs_a_reason_and_records_who_when_and_why() {
        let db = db();
        let u = ask(|u| u.allow_display = Some(false));
        let none = update(&db, PTT_ID, &u, Some("p1"), "   ", false)
            .unwrap_err()
            .to_string();
        assert!(none.contains("Say why"), "{none}");
        assert!(
            get(&db, PTT_ID).unwrap().unwrap().allow_display,
            "nothing changed without a reason"
        );

        let done = update(
            &db,
            PTT_ID,
            &u,
            Some("p1"),
            "  Terms say no public display.  ",
            false,
        )
        .unwrap();
        assert_eq!(done.len(), 1);
        let c = &done[0];
        assert_eq!(
            (c.field.as_str(), c.field_label.as_str()),
            ("allow_display", "Display")
        );
        assert_eq!(
            (c.old_text.as_deref(), c.new_text.as_str()),
            (Some("Allowed"), "Not allowed")
        );
        assert_eq!(c.reason, "Terms say no public display.");
        assert_eq!(c.profile_id.as_deref(), Some("p1"));
        assert!(c.at.contains('T'));
        assert!(!get(&db, PTT_ID).unwrap().unwrap().allow_display);
    }

    #[test]
    fn restricting_a_source_needs_no_licence_confirmation_but_loosening_does() {
        let db = db();
        update(
            &db,
            PTT_ID,
            &ask(|u| u.allow_export = Some(false)),
            None,
            "Not cleared for export.",
            false,
        )
        .unwrap();
        update(
            &db,
            PTT_ID,
            &ask(|u| u.status = Some("excluded".into())),
            None,
            "Pausing it.",
            false,
        )
        .unwrap();

        let loosen = ask(|u| u.allow_export = Some(true));
        let err = update(&db, PTT_ID, &loosen, None, "Cleared now.", false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("licence terms"), "{err}");
        let err = update(
            &db,
            PTT_ID,
            &ask(|u| u.status = Some("approved".into())),
            None,
            "Back on.",
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("licence terms"), "{err}");
        assert_eq!(get(&db, PTT_ID).unwrap().unwrap().status, "excluded");

        update(
            &db,
            PTT_ID,
            &ask(|u| u.status = Some("approved".into())),
            None,
            "Back on.",
            true,
        )
        .unwrap();
        assert_eq!(get(&db, PTT_ID).unwrap().unwrap().status, "approved");
    }

    #[test]
    fn several_changes_are_applied_together_or_not_at_all() {
        let db = db();
        let u = ask(|u| {
            u.status = Some("unverified".into());
            u.allow_display = Some(false);
            u.allow_export = Some(false);
        });
        let done = update(
            &db,
            PTT_ID,
            &u,
            Some("p2"),
            "Waiting for the licence check.",
            false,
        )
        .unwrap();
        assert_eq!(done.len(), 3);
        assert_eq!(db.audit_count("source.status").unwrap(), 1);
        assert_eq!(db.audit_count("source.usage").unwrap(), 2);
        let s = get(&db, PTT_ID).unwrap().unwrap();
        assert_eq!(
            (s.status.as_str(), s.allow_display, s.allow_export),
            ("unverified", false, false)
        );
        assert!(s.allow_retention, "what was not asked for is untouched");

        // One bad field rejects the whole update.
        let before = changes(&db, PTT_ID, 50).unwrap().len();
        let bad = ask(|u| {
            u.allow_display = Some(true);
            u.status = Some("nonsense".into());
        });
        assert!(update(&db, PTT_ID, &bad, None, "x", true).is_err());
        assert_eq!(changes(&db, PTT_ID, 50).unwrap().len(), before);
        assert!(!get(&db, PTT_ID).unwrap().unwrap().allow_display);
    }

    #[test]
    fn asking_for_what_is_already_true_changes_nothing_and_needs_no_reason() {
        let db = db();
        let u = ask(|u| {
            u.status = Some("approved".into());
            u.allow_display = Some(true);
            u.trust_class = Some("highly_trusted".into());
        });
        assert!(update(&db, PTT_ID, &u, None, "", false).unwrap().is_empty());
        assert_eq!(
            changes(&db, PTT_ID, 10).unwrap().len(),
            1,
            "only the registration entry"
        );
    }

    #[test]
    fn trust_is_the_owners_to_change_and_is_dated() {
        let db = db();
        let u = ask(|u| u.trust_class = Some("questionable".into()));
        let done = update(
            &db,
            PTT_ID,
            &u,
            Some("p1"),
            "Downgrading until I have checked the figures.",
            false,
        )
        .unwrap();
        assert_eq!(
            (done[0].old_text.as_deref(), done[0].new_text.as_str()),
            (Some("Highly trusted"), "Questionable")
        );
        let s = get(&db, PTT_ID).unwrap().unwrap();
        assert_eq!(s.trust_class, "questionable");
        assert!(
            s.trust_level
                .starts_with("Questionable (set by the owner on 20"),
            "{}",
            s.trust_level
        );
        assert_eq!(db.audit_count("source.trust").unwrap(), 1);
        assert!(
            update(
                &db,
                PTT_ID,
                &ask(|u| u.trust_class = Some("excellent".into())),
                None,
                "x",
                true
            )
            .is_err()
        );
    }

    #[test]
    fn trust_does_not_grant_or_remove_permission() {
        let db = db();
        update(
            &db,
            PTT_ID,
            &ask(|u| u.trust_class = Some("questionable".into())),
            None,
            "Checking.",
            false,
        )
        .unwrap();
        assert!(
            require(&db, PTT_ID, Use::AutomatedRetrieval).is_ok(),
            "a questionable source is still permitted"
        );
    }

    #[test]
    fn reasons_are_limited_and_must_be_plain_text() {
        let db = db();
        let u = ask(|u| u.allow_display = Some(false));
        let long = "x".repeat(MAX_REASON_CHARS + 1);
        assert!(
            update(&db, PTT_ID, &u, None, &long, false)
                .unwrap_err()
                .to_string()
                .contains("300 characters")
        );
        assert!(update(&db, PTT_ID, &u, None, "bad\u{7}reason", false).is_err());
        assert!(update(&db, PTT_ID, &u, None, &"x".repeat(MAX_REASON_CHARS), false).is_ok());
    }

    #[test]
    fn an_unknown_source_is_not_found() {
        let db = db();
        let u = ask(|u| u.allow_display = Some(false));
        assert!(matches!(
            update(&db, "nope", &u, None, "x", true),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn the_history_cannot_be_edited_or_erased() {
        let db = db();
        update(
            &db,
            PTT_ID,
            &ask(|u| u.allow_display = Some(false)),
            None,
            "x",
            false,
        )
        .unwrap();
        let edit = db.with_conn(|c| {
            Ok(c.execute("UPDATE source_changes SET reason = 'nothing happened'", []))
        });
        assert!(
            edit.unwrap()
                .unwrap_err()
                .to_string()
                .contains("append-only")
        );
        let erase = db.with_conn(|c| Ok(c.execute("DELETE FROM source_changes", [])));
        assert!(
            erase
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("append-only")
        );
        assert_eq!(changes(&db, PTT_ID, 10).unwrap().len(), 2);
    }

    #[test]
    fn the_history_reads_newest_first_and_is_limited() {
        let db = db();
        for allowed in [false, true, false] {
            update(
                &db,
                PTT_ID,
                &ask(|u| u.allow_export = Some(allowed)),
                None,
                "flip",
                true,
            )
            .unwrap();
        }
        let h = changes(&db, PTT_ID, 3).unwrap();
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].new_text, "Not allowed");
        assert!(h[0].id > h[1].id && h[1].id > h[2].id);
        assert_eq!(changes(&db, PTT_ID, 100).unwrap().len(), 4);
    }
}
