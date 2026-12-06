//! What the Market and Data pages show, built from the stored observations.
//!
//! Rules (PRD sections 6.1 to 6.8, `data/ptt/README.md`):
//!
//! * Registered-transaction counts are labelled as such, "any lot size", and never as detached
//!   homes within the lot-size rule, listings, or prices.
//! * A total is shown only when every month it covers was published and reported. A gap or a
//!   withheld month leaves the total empty and says why. Nothing is zero-filled or estimated.
//! * The current year is year to date and labelled partial, and is compared with the same months
//!   of the prior year.
//! * A community the source cannot represent is shown as unavailable with the reason, and the
//!   app never substitutes another community.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use rusqlite::params;
use serde::Serialize;
use serde_json::{Value, json};

use crate::compare;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::freshness::{self, Freshness};
use crate::ptt::{self, ImportRecord};
use crate::sources::{self, PTT_ID, Use};

pub const DEFAULT_COMMUNITY: &str = "gibsons";

pub struct CommunityDef {
    pub id: &'static str,
    pub name: &'static str,
    /// BC Assessment jurisdiction code in PTT, when PTT has a series for this community.
    pub ptt_code: Option<&'static str>,
    pub note: &'static str,
}

const NO_PTT_SERIES: &str = "BC Property Transfer Tax publishes no separate series for this area. Its rural areas share one \
     \"Sechelt Rural\" row with the islands and Electoral Area A, so that row is not used.";

/// The corridor from the Langdale ferry terminal to Halfmoon Bay (PRD section 4). The corridor
/// itself still has to be confirmed against source coverage (PRD open decision 13).
pub const COMMUNITIES: [CommunityDef; 6] = [
    CommunityDef {
        id: DEFAULT_COMMUNITY,
        name: "Gibsons, BC",
        ptt_code: Some("524"),
        note: "The Town of Gibsons only (BC Assessment jurisdiction 524), not the wider \"Gibsons and area\". \
               Some Gibsons mailing addresses lie outside the Town.",
    },
    CommunityDef {
        id: "area-f",
        name: "Electoral Area F, mainland (Langdale to Granthams Landing)",
        ptt_code: None,
        note: NO_PTT_SERIES,
    },
    CommunityDef {
        id: "area-e",
        name: "Electoral Area E (Elphinstone)",
        ptt_code: None,
        note: NO_PTT_SERIES,
    },
    CommunityDef {
        id: "area-d",
        name: "Electoral Area D (Roberts Creek)",
        ptt_code: None,
        note: NO_PTT_SERIES,
    },
    CommunityDef {
        id: "sechelt",
        name: "Sechelt, BC",
        ptt_code: Some("570"),
        note: "The District of Sechelt only (jurisdiction 570). It excludes shishalh Nation lands and the Sechelt Rural area.",
    },
    CommunityDef {
        id: "area-b",
        name: "Electoral Area B (Halfmoon Bay)",
        ptt_code: None,
        note: NO_PTT_SERIES,
    },
];

pub fn community(id: &str) -> Option<&'static CommunityDef> {
    COMMUNITIES.iter().find(|c| c.id == id)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month_name(m: u32) -> &'static str {
    MONTHS[(m.clamp(1, 12) - 1) as usize]
}

/// `2026-10` -> `October 2026`.
pub fn period_label(period: &str) -> String {
    match period.split_once('-') {
        Some((y, m)) => match m.parse::<u32>() {
            Ok(m) if (1..=12).contains(&m) => format!("{} {y}", month_name(m)),
            _ => period.to_string(),
        },
        None => period.to_string(),
    }
}

// ---- rollup ---------------------------------------------------------------------------------

/// `(metric, period) -> value`. `None` is a value the publisher withheld.
pub type Cells = BTreeMap<(String, String), Option<i64>>;

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize)]
pub struct Totals {
    pub single_family: Option<i64>,
    pub acreage: Option<i64>,
    pub unknown_type: Option<i64>,
    pub all_classes: Option<i64>,
}

const TOTAL_METRICS: [&str; 4] = [
    "ptt.res_1fam",
    "ptt.res_acreage",
    "ptt.res_unknown",
    "ptt.all_classes",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AnnualRow {
    pub year: i32,
    /// How the period is named: `2025`, or `January to October 2026` for a year to date.
    pub label: String,
    pub is_partial: bool,
    pub coverage: String,
    pub months_published: u32,
    pub missing_months: Vec<u32>,
    pub withheld_values: u32,
    pub totals: Totals,
    /// The same months as the newest published year covers (January to the latest month), for
    /// every year. This is what makes a like-for-like comparison possible. `None` when the
    /// latest year is complete, because then the full years already compare.
    pub through: Option<Totals>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Comparison {
    pub current_label: String,
    pub prior_label: String,
    pub current: Totals,
    pub prior: Totals,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rollup {
    /// Newest year first.
    pub rows: Vec<AnnualRow>,
    pub comparison: Option<Comparison>,
    pub latest_period: Option<String>,
    /// `January to October`, when the newest year is incomplete.
    pub through_label: Option<String>,
}

fn split_period(period: &str) -> Option<(i32, u32)> {
    let (y, m) = period.split_once('-')?;
    Some((
        y.parse().ok()?,
        m.parse().ok().filter(|m| (1..=12).contains(m))?,
    ))
}

/// Sums a metric over `months` of `year`. Empty unless every month has a reported value.
fn sum_months(cells: &Cells, metric: &str, year: i32, months: &[u32]) -> Option<i64> {
    months.iter().try_fold(0i64, |total, m| {
        let key = (metric.to_string(), format!("{year}-{m:02}"));
        cells.get(&key).copied().flatten().map(|v| total + v)
    })
}

fn totals_for(cells: &Cells, year: i32, months: &[u32]) -> Totals {
    let sum = |i: usize| sum_months(cells, TOTAL_METRICS[i], year, months);
    Totals {
        single_family: sum(0),
        acreage: sum(1),
        unknown_type: sum(2),
        all_classes: sum(3),
    }
}

pub fn rollup(cells: &Cells) -> Rollup {
    let periods: BTreeSet<(i32, u32)> = cells.keys().filter_map(|(_, p)| split_period(p)).collect();
    let (Some(&(first_year, _)), Some(&(latest_year, latest_month))) =
        (periods.first(), periods.last())
    else {
        return Rollup {
            rows: Vec::new(),
            comparison: None,
            latest_period: None,
            through_label: None,
        };
    };

    let mut rows = Vec::new();
    for year in first_year..=latest_year {
        let expected: Vec<u32> = if year == latest_year {
            (1..=latest_month).collect()
        } else {
            (1..=12).collect()
        };
        let present: BTreeSet<u32> = periods
            .iter()
            .filter(|(y, _)| *y == year)
            .map(|(_, m)| *m)
            .collect();
        let missing: Vec<u32> = expected
            .iter()
            .copied()
            .filter(|m| !present.contains(m))
            .collect();
        let withheld = cells
            .iter()
            .filter(|((metric, p), v)| {
                v.is_none()
                    && TOTAL_METRICS.contains(&metric.as_str())
                    && split_period(p).is_some_and(|(y, _)| y == year)
            })
            .count() as u32;
        let year_to_date = year == latest_year && latest_month < 12;

        let mut coverage = if !missing.is_empty() {
            format!(
                "{} of {} months published. No data for {}.",
                expected.len() - missing.len(),
                expected.len(),
                missing
                    .iter()
                    .map(|m| &month_name(*m)[..3])
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else if year_to_date && latest_month == 1 {
            "Year to date, January only".to_string()
        } else if year_to_date {
            format!("Year to date, January to {}", month_name(latest_month))
        } else {
            "All 12 months".to_string()
        };
        if withheld > 0 {
            coverage.push_str(&format!(" {withheld} value(s) withheld by the publisher."));
        }

        let label = if year_to_date && latest_month == 1 {
            format!("January {year}")
        } else if year_to_date {
            format!("January to {} {year}", month_name(latest_month))
        } else {
            year.to_string()
        };
        let through = (latest_month < 12).then(|| {
            let months: Vec<u32> = (1..=latest_month).collect();
            totals_for(cells, year, &months)
        });

        rows.push(AnnualRow {
            year,
            label,
            is_partial: year_to_date || !missing.is_empty(),
            coverage,
            months_published: present.len() as u32,
            missing_months: missing,
            withheld_values: withheld,
            totals: totals_for(cells, year, &expected),
            through,
        });
    }

    let comparison = (latest_month < 12 && latest_year > first_year).then(|| {
        let months: Vec<u32> = (1..=latest_month).collect();
        let span = if latest_month == 1 {
            "January".to_string()
        } else {
            format!("January to {}", month_name(latest_month))
        };
        Comparison {
            current_label: format!("{span} {latest_year}"),
            prior_label: format!("{span} {}", latest_year - 1),
            current: totals_for(cells, latest_year, &months),
            prior: totals_for(cells, latest_year - 1, &months),
        }
    });

    rows.reverse();
    let through_label = (latest_month < 12).then(|| {
        if latest_month == 1 {
            "January".to_string()
        } else {
            format!("January to {}", month_name(latest_month))
        }
    });
    Rollup {
        rows,
        comparison,
        latest_period: Some(format!("{latest_year}-{latest_month:02}")),
        through_label,
    }
}

// ---- the headline reading for a chosen period ---------------------------------------------

/// Change from one period to another, for one count.
#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct Change {
    /// Later minus earlier. Empty when either count is not available.
    pub amount: Option<i64>,
    /// Percent change. Shown only when the earlier count is at least [`MIN_BASE_FOR_PERCENT`]:
    /// a percentage of a handful of transfers says more about luck than about the market.
    pub percent: Option<f64>,
}

pub const MIN_BASE_FOR_PERCENT: i64 = 20;

fn change(now: Option<i64>, before: Option<i64>) -> Change {
    match (now, before) {
        (Some(n), Some(b)) => Change {
            amount: Some(n - b),
            percent: (b >= MIN_BASE_FOR_PERCENT).then(|| (n - b) as f64 * 100.0 / b as f64),
        },
        _ => Change::default(),
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct Changes {
    pub single_family: Change,
    pub acreage: Change,
    pub unknown_type: Change,
    pub all_classes: Change,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadingComparison {
    /// What the earlier figures are: `the same months of 2025`, or `2024`.
    pub label: String,
    pub prior: Totals,
    pub changes: Changes,
}

/// The counts for the period the user selected, with the comparison that fits it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reading {
    pub year: i32,
    pub label: String,
    pub is_partial: bool,
    pub is_latest: bool,
    pub totals: Totals,
    pub comparison: Option<ReadingComparison>,
}

/// Picks the reading for `year` (the newest year when `None`). `None` means the data has no
/// such year. A year to date is compared with the same months of the year before; any other
/// year is compared with the whole year before.
pub fn reading(rollup: &Rollup, year: Option<i32>) -> Option<Reading> {
    let latest = rollup.rows.first()?;
    let target_year = year.unwrap_or(latest.year);
    let row = rollup.rows.iter().find(|r| r.year == target_year)?;
    let before = rollup.rows.iter().find(|r| r.year == target_year - 1);
    let year_to_date = row.year == latest.year && rollup.through_label.is_some();

    let comparison = before.map(|prior_row| {
        let (prior, label) = if year_to_date {
            (
                prior_row.through.clone().unwrap_or_default(),
                format!("the same months of {}", prior_row.year),
            )
        } else {
            (prior_row.totals.clone(), prior_row.year.to_string())
        };
        let now = &row.totals;
        ReadingComparison {
            label,
            changes: Changes {
                single_family: change(now.single_family, prior.single_family),
                acreage: change(now.acreage, prior.acreage),
                unknown_type: change(now.unknown_type, prior.unknown_type),
                all_classes: change(now.all_classes, prior.all_classes),
            },
            prior,
        }
    });

    Some(Reading {
        year: row.year,
        label: row.label.clone(),
        is_partial: row.is_partial,
        is_latest: row.year == latest.year,
        totals: row.totals.clone(),
        comparison,
    })
}

/// The current value of every metric and month for one PTT jurisdiction: the newest row for each.
pub fn load_cells(db: &Db, geography_code: &str) -> Result<Cells> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT o.metric, o.period, o.value FROM observations o
             WHERE o.source_id = ?1 AND o.geography_code = ?2
               AND o.id = (SELECT MAX(id) FROM observations
                           WHERE source_id = o.source_id AND geography_code = o.geography_code
                             AND metric = o.metric AND period = o.period)",
        )?;
        let rows = stmt.query_map(params![PTT_ID, geography_code], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                r.get::<_, Option<i64>>(2)?,
            ))
        })?;
        Ok(rows.collect::<std::result::Result<Cells, _>>()?)
    })
}

// ---- views --------------------------------------------------------------------------------------

#[derive(Serialize)]
pub struct FreshnessView {
    pub label: &'static str,
    pub class: Freshness,
    pub age_days: i64,
    pub age_text: String,
    pub collected_at: String,
}

fn freshness_of(import: Option<&ImportRecord>, now: DateTime<Utc>) -> Option<FreshnessView> {
    let collected = import?.data_retrieved_at.as_deref()?;
    let collected_at = DateTime::parse_from_rfc3339(collected)
        .ok()?
        .with_timezone(&Utc);
    let (class, age_days) = freshness::classify(collected_at, now);
    Some(FreshnessView {
        label: class.label(),
        class,
        age_days,
        age_text: freshness::describe_age(age_days),
        collected_at: collected.to_string(),
    })
}

/// Which family a measure belongs to. Asking, benchmark and sold-side figures must never look
/// interchangeable (PRD section 5), so the interface draws each family differently.
struct MeasureDef {
    id: &'static str,
    name: &'static str,
    family: &'static str,
    kind_label: &'static str,
}

const MEASURES: [MeasureDef; 5] = [
    MeasureDef {
        id: "hpi_benchmark",
        name: "MLS\u{ae} HPI benchmark price",
        family: "benchmark",
        kind_label: "Benchmark price, an index",
    },
    MeasureDef {
        id: "active_listings",
        name: "Active listings",
        family: "asking",
        kind_label: "Listings, asking side",
    },
    MeasureDef {
        id: "sales_volume",
        name: "Sales volume",
        family: "sold",
        kind_label: "Completed sales, counted",
    },
    MeasureDef {
        id: "days_on_market",
        name: "Average days on market",
        family: "asking",
        kind_label: "Time on market, asking side",
    },
    MeasureDef {
        id: "asking_price",
        name: "Average and median asking price",
        family: "asking",
        kind_label: "Asking price",
    },
];

fn measure(def: &MeasureDef, status: &str, reason: &str) -> Value {
    json!({
        "id": def.id,
        "name": def.name,
        "family": def.family,
        "kind_label": def.kind_label,
        "status": status,
        "reason": reason,
    })
}

/// The newest import attempt (successful or not) and the last time data was actually collected,
/// so a failed refresh is visible beside the data that is still on screen.
fn refresh_view(db: &Db) -> Result<Value> {
    let last = ptt::recent_imports(db, 1)?.into_iter().next();
    let collected = ptt::latest_completed(db, PTT_ID)?.and_then(|i| i.data_retrieved_at);
    Ok(json!({
        "last_attempt_at": last.as_ref().map(|i| i.started_at.clone()),
        "last_attempt_status": last.as_ref().map(|i| i.status.clone()),
        "last_attempt_message": last.as_ref().map(|i| i.message.clone()),
        "last_success_collected_at": collected,
    }))
}

// ---- comparing sources ----------------------------------------------------------------------

/// PTT's figures for the chosen community and period, as candidates for comparison. Each source
/// supplies its own candidates, because only it knows how its observations add up to a period.
/// A source added later (ticket #09) adds a function like this one.
fn ptt_candidates(
    db: &Db,
    def: &CommunityDef,
    year: Option<i32>,
    now: DateTime<Utc>,
) -> Result<Vec<compare::Candidate>> {
    let Some(code) = def.ptt_code else { return Ok(Vec::new()) };
    // Comparing shows stored figures, so it follows the same rules as showing them.
    let Ok(source) = sources::require(db, PTT_ID, Use::Retention)
        .and_then(|_| sources::require(db, PTT_ID, Use::Display))
    else {
        return Ok(Vec::new());
    };
    let rolled = rollup(&load_cells(db, code)?);
    let Some(reading) = reading(&rolled, year) else { return Ok(Vec::new()) };
    let freshness = freshness_of(ptt::latest_completed(db, PTT_ID)?.as_ref(), now);
    let metrics = sources::metrics(db, PTT_ID)?;
    let geography = ptt::SELECTED.iter().find(|(c, _)| *c == code).map(|(_, n)| *n).unwrap_or(def.name);

    let series: [(&str, Option<i64>); 4] = [
        ("ptt.res_1fam", reading.totals.single_family),
        ("ptt.res_acreage", reading.totals.acreage),
        ("ptt.res_unknown", reading.totals.unknown_type),
        ("ptt.all_classes", reading.totals.all_classes),
    ];
    Ok(series
        .into_iter()
        .filter_map(|(key, value)| {
            let m = metrics.iter().find(|m| m.key == key)?;
            Some(compare::Candidate {
                source_id: source.id.clone(),
                source_name: source.name.clone(),
                source_url: source.source_url.clone(),
                trust_label: source.trust_level.clone(),
                collection_method: "automated".into(),
                metric_key: m.key.clone(),
                metric_label: m.label.clone(),
                value: value.map(|v| v as f64),
                collected_at: freshness.as_ref().map(|f| f.collected_at.clone()),
                freshness: freshness.as_ref().map(|f| f.class),
                age_days: freshness.as_ref().map(|f| f.age_days),
                scope: compare::Scope {
                    measure: m.measure.clone().unwrap_or_default(),
                    unit: m.unit.clone(),
                    price_meaning: m.price_meaning.clone(),
                    scope_code: m.scope_code.clone(),
                    scope_label: m.scope_label.clone(),
                    period_basis: m.period_basis.clone(),
                    period_label: reading.label.clone(),
                    geography_kind: "community".into(),
                    geography_label: geography.to_string(),
                },
            })
        })
        .collect())
}

/// One comparison per measure that has any figure for this community and period, in the
/// dashboard's measure order. `extra` adds candidates from other sources (used by tests until a
/// second source exists).
pub fn comparisons(
    db: &Db,
    def: &CommunityDef,
    year: Option<i32>,
    now: DateTime<Utc>,
    extra: &[compare::Candidate],
) -> Result<Vec<Value>> {
    let mut all = ptt_candidates(db, def, year, now)?;
    all.extend(extra.iter().cloned());
    let mut out = Vec::new();
    for m in &MEASURES {
        let of_measure: Vec<compare::Candidate> = all.iter().filter(|c| c.scope.measure == m.id).cloned().collect();
        if of_measure.is_empty() {
            continue;
        }
        let mut v = serde_json::to_value(compare::compare(m.id, &of_measure)).map_err(|e| Error::Internal(e.to_string()))?;
        v["measure_name"] = json!(m.name);
        v["measure_kind"] = json!(m.kind_label);
        out.push(v);
    }
    Ok(out)
}

/// The Market page for the default period (the newest year).
pub fn dashboard(db: &Db, community_id: &str, now: DateTime<Utc>) -> Result<Value> {
    dashboard_for(db, community_id, None, now)
}

/// The Market page. `community_id` must be one of [`COMMUNITIES`]; an unknown one is an error,
/// never a silent switch to another community. `year` selects the reporting period; a year with
/// no data is shown as unavailable, never as an estimate.
pub fn dashboard_for(
    db: &Db,
    community_id: &str,
    year: Option<i32>,
    now: DateTime<Utc>,
) -> Result<Value> {
    let def = community(community_id)
        .ok_or_else(|| Error::NotFound("There is no community with that name.".into()))?;

    let generic = "No data source has been approved and imported for this measure yet.";
    let mut sales_reason = def.note.to_string();
    let mut sales_status = "unavailable";
    let mut sales_volume = Value::Null;
    let mut attributions = Vec::new();
    let mut years: Vec<i32> = Vec::new();
    let mut selected_year: Option<i32> = None;

    if let Some(code) = def.ptt_code {
        // Showing stored figures is keeping and displaying a copy, so both rules apply.
        match sources::require(db, PTT_ID, Use::Retention)
            .and_then(|_| sources::require(db, PTT_ID, Use::Display))
        {
            Err(e) => sales_reason = e.to_string(),
            Ok(source) => {
                let cells = load_cells(db, code)?;
                let rolled = rollup(&cells);
                years = rolled.rows.iter().map(|r| r.year).collect();
                if rolled.rows.is_empty() {
                    sales_reason = "No registered-transaction data has been imported yet. Use \"Check for new data\" on the Data page."
                        .to_string();
                } else if let Some(reading) = reading(&rolled, year) {
                    selected_year = Some(reading.year);
                    sales_status = "proxy";
                    sales_reason = "Registered property transfers (BC Property Transfer Tax), not MLS\u{ae} sales. \
                                    Counts cover any lot size."
                        .to_string();
                    let freshness = freshness_of(ptt::latest_completed(db, PTT_ID)?.as_ref(), now);
                    let labels: Vec<Value> = sources::metrics(db, PTT_ID)?
                        .into_iter()
                        .filter(|m| TOTAL_METRICS.contains(&m.key.as_str()))
                        .map(|m| json!({ "key": m.key, "label": m.label, "scope": m.scope_label, "caveat": m.caveat }))
                        .collect();
                    let latest = rolled.latest_period.clone().unwrap_or_default();
                    let geography = ptt::SELECTED
                        .iter()
                        .find(|(c, _)| *c == code)
                        .map(|(_, n)| *n)
                        .unwrap_or(def.name);
                    sales_volume = json!({
                        "source": {
                            "name": source.name,
                            "url": source.source_url,
                            "licence_name": source.licence_name,
                            "licence_url": source.licence_url,
                            "trust_level": source.trust_level,
                            "collection_method": "automated",
                        },
                        // Where the numbers actually apply. A regional series shown under a
                        // community would say `regional` here and be labelled as such.
                        "geography": { "kind": "community", "label": geography },
                        "metrics": labels,
                        "reading": reading,
                        "rows": rolled.rows,
                        "comparison": rolled.comparison,
                        "through_label": rolled.through_label,
                        "latest_period": latest,
                        "latest_period_label": period_label(&latest),
                        "freshness": freshness,
                        "refresh": refresh_view(db)?,
                        "meaning": "Transfers registered at the Land Title Office in each calendar month. They are not listings, asking prices, benchmark prices or sale prices, and they lag the sale date.",
                    });
                    attributions.push(json!({ "source": source.name, "text": source.attribution, "url": source.licence_url }));
                } else {
                    sales_reason = format!(
                        "There is no data for {}. Years with data: {} to {}.",
                        year.map(|y| y.to_string()).unwrap_or_default(),
                        years.last().copied().unwrap_or_default(),
                        years.first().copied().unwrap_or_default()
                    );
                }
            }
        }
    }

    let measures: Vec<Value> = MEASURES
        .iter()
        .map(|m| {
            if m.id == "sales_volume" {
                measure(m, sales_status, &sales_reason)
            } else {
                measure(m, "unavailable", generic)
            }
        })
        .collect();

    let communities: Vec<Value> = COMMUNITIES
        .iter()
        .map(|c| json!({ "id": c.id, "name": c.name, "has_series": c.ptt_code.is_some() }))
        .collect();

    Ok(json!({
        "community": {
            "id": def.id,
            "name": def.name,
            "is_default": def.id == DEFAULT_COMMUNITY,
            "note": def.note,
        },
        "communities": communities,
        // Historical views are annual. `years` lists the years the data covers, newest first.
        "periods": {
            "years": years,
            "latest_year": years.first(),
            "selected_year": selected_year,
            "requested_year": year,
        },
        "measures": measures,
        "sales_volume": sales_volume,
        "comparisons": comparisons(db, def, year, now, &[])?,
        "attributions": attributions,
        "notes": [
            "Gibsons stays selected even when its data is unavailable. The app does not switch communities for you.",
            "Historical years are annual. The current year is year to date and is compared with the same months of the year before.",
        ],
    }))
}
/// The Data page's view of each source: its rules, how fresh it is, and how it last imported.
pub fn data_overview(db: &Db, now: DateTime<Utc>) -> Result<Value> {
    let mut out = Vec::new();
    for source in sources::list(db)? {
        let latest = ptt::latest_completed(db, &source.id)?;
        let freshness = freshness_of(latest.as_ref(), now);
        out.push(json!({
            "source": source,
            "freshness": freshness,
            "latest_period": latest.as_ref().and_then(|i| i.latest_period.clone()),
            "latest_period_label": latest.as_ref().and_then(|i| i.latest_period.as_deref()).map(period_label),
            "last_check": latest.as_ref().map(|i| i.started_at.clone()),
            "changes": sources::changes(db, &source.id, 25)?,
        }));
    }
    Ok(json!({ "sources": out, "imports": ptt::recent_imports(db, 12)? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds cells for the four displayed metrics. `months` is `(year, month, single_family,
    /// acreage, unknown, all)`; `None` marks a withheld value.
    fn cells(months: &[(i32, u32, Option<i64>)]) -> Cells {
        let mut c = Cells::new();
        for &(y, m, sf) in months {
            let p = format!("{y}-{m:02}");
            c.insert(("ptt.res_1fam".into(), p.clone()), sf);
            c.insert(("ptt.res_acreage".into(), p.clone()), Some(0));
            c.insert(("ptt.res_unknown".into(), p.clone()), Some(1));
            c.insert(("ptt.all_classes".into(), p), Some(10));
        }
        c
    }

    fn full_year(y: i32, sf: i64) -> Vec<(i32, u32, Option<i64>)> {
        (1..=12).map(|m| (y, m, Some(sf))).collect()
    }

    #[test]
    fn empty_input_has_no_rows() {
        let r = rollup(&Cells::new());
        assert!(r.rows.is_empty() && r.comparison.is_none() && r.latest_period.is_none());
    }

    #[test]
    fn complete_years_total_all_twelve_months() {
        let r = rollup(&cells(&full_year(2024, 2)));
        assert_eq!(r.rows.len(), 1);
        let row = &r.rows[0];
        assert_eq!(row.totals.single_family, Some(24));
        assert_eq!(row.totals.all_classes, Some(120));
        assert_eq!(row.coverage, "All 12 months");
        assert!(!row.is_partial);
        assert!(r.comparison.is_none());
        assert_eq!(r.latest_period.as_deref(), Some("2024-12"));
    }

    #[test]
    fn the_current_year_is_year_to_date_and_compared_with_the_same_months_before() {
        let mut data = full_year(2025, 3);
        data.extend((1..=10).map(|m| (2026, m, Some(5))));
        let r = rollup(&cells(&data));
        assert_eq!(r.rows[0].year, 2026, "newest first");
        assert_eq!(r.rows[0].coverage, "Year to date, January to October");
        assert!(r.rows[0].is_partial);
        assert_eq!(r.rows[0].totals.single_family, Some(50));
        assert_eq!(r.rows[1].totals.single_family, Some(36));

        let c = r.comparison.expect("comparison");
        assert_eq!(c.current_label, "January to October 2026");
        assert_eq!(c.prior_label, "January to October 2025");
        assert_eq!(c.current.single_family, Some(50));
        assert_eq!(
            c.prior.single_family,
            Some(30),
            "only the same ten months of 2025"
        );
        assert_eq!(r.latest_period.as_deref(), Some("2026-10"));
    }

    #[test]
    fn a_gap_leaves_the_total_empty_instead_of_adding_zero() {
        let mut data = full_year(2025, 3);
        data.retain(|(_, m, _)| *m != 4 && *m != 5);
        let r = rollup(&cells(&data));
        let row = &r.rows[0];
        assert_eq!(row.totals.single_family, None);
        assert_eq!(row.missing_months, vec![4, 5]);
        assert_eq!(row.months_published, 10);
        assert_eq!(
            row.coverage,
            "10 of 12 months published. No data for Apr, May."
        );
        assert!(row.is_partial);
    }

    #[test]
    fn a_withheld_month_leaves_that_metric_empty_and_is_reported() {
        let mut data = full_year(2025, 3);
        data[6].2 = None; // July single-family withheld
        let r = rollup(&cells(&data));
        let row = &r.rows[0];
        assert_eq!(row.totals.single_family, None);
        assert_eq!(
            row.totals.all_classes,
            Some(120),
            "other metrics are unaffected"
        );
        assert_eq!(row.withheld_values, 1);
        assert!(row.coverage.contains("1 value(s) withheld"));
        assert!(!row.is_partial, "a withheld value is not a missing month");
    }

    #[test]
    fn a_withheld_month_in_the_comparison_leaves_it_empty() {
        let mut data = full_year(2025, 3);
        data.extend((1..=3).map(|m| (2026, m, Some(5))));
        data.iter_mut()
            .find(|(y, m, _)| *y == 2025 && *m == 2)
            .unwrap()
            .2 = None;
        let c = rollup(&cells(&data)).comparison.unwrap();
        assert_eq!(c.prior.single_family, None);
        assert_eq!(c.current.single_family, Some(15));
        assert_eq!(c.prior_label, "January to March 2025");
    }

    #[test]
    fn january_only_reads_naturally() {
        let mut data = full_year(2025, 1);
        data.push((2026, 1, Some(4)));
        let r = rollup(&cells(&data));
        assert_eq!(r.rows[0].coverage, "Year to date, January only");
        assert_eq!(r.comparison.unwrap().current_label, "January 2026");
    }

    #[test]
    fn period_labels() {
        assert_eq!(period_label("2026-10"), "October 2026");
        assert_eq!(period_label("2026-13"), "2026-13");
        assert_eq!(period_label("bad"), "bad");
    }

    #[test]
    fn communities_are_unique_and_gibsons_is_the_default() {
        let ids: BTreeSet<_> = COMMUNITIES.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), COMMUNITIES.len());
        assert_eq!(COMMUNITIES[0].id, DEFAULT_COMMUNITY);
        assert_eq!(community("gibsons").unwrap().ptt_code, Some("524"));
        assert!(community("nanaimo").is_none());
        assert!(
            COMMUNITIES
                .iter()
                .filter(|c| c.ptt_code.is_none())
                .all(|c| c.note.contains("no separate series"))
        );
    }
}

#[cfg(test)]
mod reading_tests {
    use super::*;

    fn cells(months: &[(i32, u32, Option<i64>, i64)]) -> Cells {
        let mut c = Cells::new();
        for &(y, m, sf, all) in months {
            let p = format!("{y}-{m:02}");
            c.insert(("ptt.res_1fam".into(), p.clone()), sf);
            c.insert(("ptt.res_acreage".into(), p.clone()), Some(0));
            c.insert(("ptt.res_unknown".into(), p.clone()), Some(1));
            c.insert(("ptt.all_classes".into(), p), Some(all));
        }
        c
    }

    fn year(
        y: i32,
        months: std::ops::RangeInclusive<u32>,
        sf: i64,
    ) -> Vec<(i32, u32, Option<i64>, i64)> {
        months.map(|m| (y, m, Some(sf), 10)).collect()
    }

    fn sample() -> Rollup {
        // 2024 and 2025: 3 a month. 2026: 5 a month for ten months.
        let mut d = year(2024, 1..=12, 3);
        d.extend(year(2025, 1..=12, 3));
        d.extend(year(2026, 1..=10, 5));
        rollup(&cells(&d))
    }

    #[test]
    fn every_year_carries_the_same_months_as_the_newest_year() {
        let r = sample();
        assert_eq!(r.through_label.as_deref(), Some("January to October"));
        for row in &r.rows {
            let through = row.through.as_ref().expect("through");
            assert_eq!(
                through.single_family,
                Some(if row.year == 2026 { 50 } else { 30 }),
                "{}",
                row.year
            );
        }
        assert_eq!(
            r.rows[1].totals.single_family,
            Some(36),
            "the full year is still the full year"
        );
    }

    #[test]
    fn a_complete_latest_year_has_no_through_figures() {
        let r = rollup(&cells(&year(2025, 1..=12, 3)));
        assert!(r.through_label.is_none());
        assert!(r.rows[0].through.is_none());
        assert_eq!(r.rows[0].label, "2025");
    }

    #[test]
    fn the_default_reading_is_the_year_to_date_against_the_same_months_before() {
        let r = reading(&sample(), None).unwrap();
        assert_eq!(
            (r.year, r.label.as_str(), r.is_partial, r.is_latest),
            (2026, "January to October 2026", true, true)
        );
        assert_eq!(r.totals.single_family, Some(50));
        let c = r.comparison.unwrap();
        assert_eq!(c.label, "the same months of 2025");
        assert_eq!(c.prior.single_family, Some(30), "not the full 36");
        assert_eq!(c.changes.single_family.amount, Some(20));
        assert_eq!(
            c.changes.single_family.percent.map(|p| p.round()),
            Some(67.0)
        );
    }

    #[test]
    fn a_past_year_is_compared_with_the_whole_year_before() {
        let r = reading(&sample(), Some(2025)).unwrap();
        assert_eq!(
            (r.label.as_str(), r.is_partial, r.is_latest),
            ("2025", false, false)
        );
        assert_eq!(r.totals.single_family, Some(36));
        let c = r.comparison.unwrap();
        assert_eq!(c.label, "2024");
        assert_eq!(c.prior.single_family, Some(36));
        assert_eq!(c.changes.single_family.amount, Some(0));
        assert_eq!(c.changes.single_family.percent, Some(0.0));
    }

    #[test]
    fn choosing_the_newest_year_by_number_is_the_same_as_the_default() {
        assert_eq!(reading(&sample(), Some(2026)), reading(&sample(), None));
    }

    #[test]
    fn the_first_year_has_nothing_to_compare_with_and_unknown_years_have_no_reading() {
        let r = reading(&sample(), Some(2024)).unwrap();
        assert!(r.comparison.is_none());
        assert!(reading(&sample(), Some(2018)).is_none());
        assert!(reading(&sample(), Some(2027)).is_none());
        assert!(reading(&rollup(&Cells::new()), None).is_none());
    }

    #[test]
    fn percentages_are_not_given_for_small_counts() {
        // 2025: 1 a month = 12 for the year. 2026 so far: 2 a month.
        let mut d = year(2025, 1..=12, 1);
        d.extend(year(2026, 1..=12, 2));
        let r = reading(&rollup(&cells(&d)), None).unwrap();
        let ch = r.comparison.unwrap().changes;
        assert_eq!(
            ch.single_family.amount,
            Some(12),
            "the count change is still given"
        );
        assert_eq!(
            ch.single_family.percent, None,
            "12 is under the threshold of {MIN_BASE_FOR_PERCENT}"
        );
        assert_eq!(ch.acreage.amount, Some(0));
        assert_eq!(
            ch.acreage.percent, None,
            "a zero base never gives a percentage"
        );
    }

    #[test]
    fn a_gap_in_the_comparison_year_leaves_the_change_empty() {
        let mut d = year(2025, 1..=12, 3);
        d.retain(|(_, m, ..)| *m != 4);
        d.extend(year(2026, 1..=10, 5));
        let r = reading(&rollup(&cells(&d)), None).unwrap();
        let c = r.comparison.unwrap();
        assert_eq!(c.prior.single_family, None);
        assert_eq!(c.changes.single_family, Change::default());
        assert_eq!(
            r.totals.single_family,
            Some(50),
            "this year's own total is unaffected"
        );
    }

    #[test]
    fn a_withheld_value_in_the_chosen_year_is_not_zero_or_compared() {
        let mut d = year(2025, 1..=12, 3);
        d.extend(year(2026, 1..=10, 5));
        d.iter_mut()
            .find(|(y, m, ..)| *y == 2026 && *m == 3)
            .unwrap()
            .2 = None;
        let r = reading(&rollup(&cells(&d)), None).unwrap();
        assert_eq!(r.totals.single_family, None);
        assert_eq!(
            r.comparison.unwrap().changes.single_family,
            Change::default()
        );
    }

    #[test]
    fn change_math() {
        assert_eq!(
            change(Some(110), Some(100)),
            Change {
                amount: Some(10),
                percent: Some(10.0)
            }
        );
        assert_eq!(
            change(Some(90), Some(120)),
            Change {
                amount: Some(-30),
                percent: Some(-25.0)
            }
        );
        assert_eq!(
            change(Some(5), Some(0)),
            Change {
                amount: Some(5),
                percent: None
            }
        );
        assert_eq!(change(None, Some(10)), Change::default());
        assert_eq!(change(Some(10), None), Change::default());
    }
}
