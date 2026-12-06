//! Import, history, usage-rule and dashboard tests for the BC Property Transfer Tax source.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::{DateTime, Duration, TimeZone, Utc};
use sunshine_core::db::Db;
use sunshine_core::error::{Error, Result};
use sunshine_core::fetch::{DirFetcher, Fetcher, PackageInfo};
use sunshine_core::scheduler::ScanTask;
use sunshine_core::sources::{self, PTT_ID, Use};
use sunshine_core::{market, ptt};

const HEADER: &str = "RegionalDistrict,Municipality,Year,Month,tot_mkt_trans,n_res_trans,n_res_1fam,n_res_strata,\
n_res_fam,n_res_strata_rental,n_res_acreage_trans,n_res_unkn,n_comm_tran,n_farm_tran,n_recr_tran,n_forest_tran,n_unkn_tran,Extra";

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 5, 17, 0, 0).unwrap()
}

fn db() -> Db {
    let db = Db::open_in_memory().unwrap();
    sources::register_defaults(&db).unwrap();
    db
}

/// One publisher row. The five unlisted residential classes and the other property classes are
/// fixed small numbers so the totals always add up, as they do in the real files.
struct Row {
    district: &'static str,
    municipality: &'static str,
    year: i32,
    month: u32,
    single_family: &'static str,
    acreage: &'static str,
}

impl Row {
    fn render(&self) -> String {
        let n = |s: &str| s.parse::<i64>().unwrap_or(0);
        let (strata, fam, rental, unkn) = (2, 1, 0, 1);
        let res = n(self.single_family) + strata + fam + rental + n(self.acreage) + unkn;
        let (comm, farm, recr, forest, unkn_t) = (3, 0, 1, 0, 1);
        let total = res + comm + farm + recr + forest + unkn_t;
        format!(
            "{},{},{},{},{total},{res},{},{strata},{fam},{rental},{},{unkn},{comm},{farm},{recr},{forest},{unkn_t},x",
            self.district,
            self.municipality,
            self.year,
            self.month,
            self.single_family,
            self.acreage
        )
    }
}

const SC: &str = "27 - Sunshine Coast";

fn row(
    municipality: &'static str,
    year: i32,
    month: u32,
    single_family: &'static str,
    acreage: &'static str,
) -> Row {
    Row {
        district: SC,
        municipality,
        year,
        month,
        single_family,
        acreage,
    }
}

fn csv(rows: &[Row]) -> Vec<u8> {
    let mut out = String::from(HEADER);
    for r in rows {
        out.push('\n');
        out.push_str(&r.render());
    }
    out.push('\n');
    out.into_bytes()
}

const GIBSONS: &str = "524 - Town of Gibsons";
const SECHELT: &str = "570 - District of Sechelt";

/// Both selected communities for each of `months`, with Gibsons single-family = `sf`.
fn year_rows(year: i32, months: std::ops::RangeInclusive<u32>, sf: &'static str) -> Vec<Row> {
    let mut rows = Vec::new();
    for m in months {
        rows.push(row(GIBSONS, year, m, sf, "0"));
        rows.push(row(SECHELT, year, m, "9", "1"));
    }
    rows
}

fn raw(year: i32, bytes: Vec<u8>) -> (ptt::RawFile, i32) {
    (
        ptt::RawFile {
            source_file: ptt::file_name(year),
            resource_url: format!(
                "https://catalogue.data.gov.bc.ca/x/{year}/municipal_monthly_{year}.csv"
            ),
            resource_modified: format!("{}-02-01T00:00:00Z", year + 1),
            retrieved_at: "2026-12-05T16:00:00Z".into(),
            bytes,
        },
        year,
    )
}

fn parse(bytes: Vec<u8>, year: i32) -> Result<ptt::ParsedFile> {
    ptt::parse_file(&raw(year, bytes).0, year)
}

fn message(r: Result<ptt::ParsedFile>) -> String {
    match r {
        Err(Error::Validation(m)) => m,
        Err(e) => panic!("unexpected error {e}"),
        Ok(_) => panic!("expected the file to be rejected"),
    }
}

// ---- parsing ---------------------------------------------------------------------------------

#[test]
fn keeps_only_the_selected_mainland_communities() {
    let mut rows = year_rows(2025, 1..=2, "5");
    rows.push(row("746 - Sechelt Rural", 2025, 1, "50", "0"));
    rows.push(row(
        "346 - Sechelt Indian Govt Dist(SD46)",
        2025,
        1,
        "50",
        "0",
    ));
    rows.push(Row {
        district: "01 - Capital",
        municipality: "524 - Town of Gibsons",
        year: 2025,
        month: 1,
        single_family: "77",
        acreage: "0",
    });
    rows.push(row("Region Total", 2025, 1, "99", "0"));
    let p = parse(csv(&rows), 2025).unwrap();
    assert_eq!(p.rows_in_file, 8);
    assert_eq!(p.rows_used, 4);
    assert_eq!(p.values.len(), 4 * 6);
    let codes: std::collections::BTreeSet<_> =
        p.values.iter().map(|v| v.geography_code.as_str()).collect();
    assert_eq!(codes.into_iter().collect::<Vec<_>>(), vec!["524", "570"]);
    assert!(
        p.values
            .iter()
            .all(|v| v.value != Some(50) && v.value != Some(77))
    );
}

#[test]
fn maps_columns_to_metrics_periods_and_names() {
    let p = parse(
        csv(&[
            row(GIBSONS, 2025, 3, "5", "2"),
            row(SECHELT, 2025, 3, "9", "1"),
        ]),
        2025,
    )
    .unwrap();
    let get = |code: &str, metric: &str| {
        p.values
            .iter()
            .find(|v| v.geography_code == code && v.metric == metric)
            .unwrap_or_else(|| panic!("{code} {metric}"))
    };
    let single = get("524", "ptt.res_1fam");
    assert_eq!(
        (
            single.period.as_str(),
            single.value,
            single.geography_name.as_str()
        ),
        ("2025-03", Some(5), "Town of Gibsons")
    );
    assert_eq!(get("524", "ptt.res_acreage").value, Some(2));
    assert_eq!(get("524", "ptt.res_unknown").value, Some(1));
    assert_eq!(get("524", "ptt.unknown_class").value, Some(1));
    assert_eq!(
        get("524", "ptt.res_total").value,
        Some(5 + 2 + 1 + 2 + 1) // single-family + strata + family + acreage + unknown
    );
    assert_eq!(
        get("524", "ptt.all_classes").value,
        Some((5 + 2 + 1 + 2 + 1) + 3 + 1 + 1) // residential + commercial + recreational + no class
    );
    assert_eq!(get("570", "ptt.res_1fam").value, Some(9));
    assert_eq!(
        get("570", "ptt.res_1fam").geography_name,
        "District of Sechelt"
    );
}

#[test]
fn a_withheld_value_is_missing_not_zero() {
    for marker in ["nr", ""] {
        let marker: &'static str = if marker == "nr" { "nr" } else { "" };
        let p = parse(
            csv(&[
                row(GIBSONS, 2025, 1, marker, "0"),
                row(SECHELT, 2025, 1, "9", "1"),
            ]),
            2025,
        )
        .unwrap();
        let v = p
            .values
            .iter()
            .find(|v| v.geography_code == "524" && v.metric == "ptt.res_1fam")
            .unwrap();
        assert_eq!(v.value, None, "marker {marker:?}");
        let acreage = p
            .values
            .iter()
            .find(|v| v.geography_code == "524" && v.metric == "ptt.res_acreage")
            .unwrap();
        assert_eq!(acreage.value, Some(0), "a real zero stays zero");
    }
}

#[test]
fn tolerates_a_byte_order_mark_and_padding() {
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend(csv(&year_rows(2025, 1..=1, "5")));
    assert!(parse(bytes, 2025).is_ok());
    let padded = String::from_utf8(csv(&year_rows(2025, 1..=1, "5")))
        .unwrap()
        .replace(",5,", ", 5 ,");
    assert_eq!(
        parse(padded.into_bytes(), 2025)
            .unwrap()
            .values
            .iter()
            .find(|v| v.metric == "ptt.res_1fam" && v.geography_code == "524")
            .unwrap()
            .value,
        Some(5)
    );
}

#[test]
fn rejects_files_that_break_the_structure_the_app_relies_on() {
    let good = || year_rows(2025, 1..=2, "5");

    let m = message(parse(
        String::from_utf8(csv(&good()))
            .unwrap()
            .replace("n_res_1fam", "n_single")
            .into_bytes(),
        2025,
    ));
    assert!(
        m.contains("layout changed")
            && m.contains("n_res_1fam")
            && m.contains("Nothing was imported"),
        "{m}"
    );

    // Disturb one row's residential total (n_res_trans) so its classes no longer add up.
    let first = good()[0].render();
    let fields: Vec<&str> = first.split(',').collect();
    let mut broken = fields.clone();
    let bumped = (fields[5].parse::<i64>().unwrap() + 1).to_string();
    broken[5] = &bumped;
    let bad_row = broken.join(",");
    let text = String::from_utf8(csv(&good()))
        .unwrap()
        .replacen(&first, &bad_row, 1);
    let m = message(parse(text.into_bytes(), 2025));
    assert!(
        m.contains("do not add up") && m.contains("Town of Gibsons"),
        "{m}"
    );

    let m = message(parse(csv(&good()), 2024));
    assert!(m.contains("does not match the file's year 2024"), "{m}");

    let m = message(parse(
        csv(&[
            row(GIBSONS, 2025, 13, "5", "0"),
            row(SECHELT, 2025, 1, "9", "1"),
        ]),
        2025,
    ));
    assert!(m.contains("Month must be a number from 1 to 12"), "{m}");

    let m = message(parse(
        csv(&[
            row(GIBSONS, 2025, 1, "five", "0"),
            row(SECHELT, 2025, 1, "9", "1"),
        ]),
        2025,
    ));
    assert!(m.contains("not a count"), "{m}");

    let m = message(parse(
        csv(&[
            row(GIBSONS, 2025, 1, "-3", "0"),
            row(SECHELT, 2025, 1, "9", "1"),
        ]),
        2025,
    ));
    assert!(m.contains("not a count"), "{m}");

    let m = message(parse(
        csv(&[
            row(GIBSONS, 2025, 1, "5", "0"),
            row(GIBSONS, 2025, 1, "6", "0"),
            row(SECHELT, 2025, 1, "9", "1"),
        ]),
        2025,
    ));
    assert!(m.contains("appears twice for 2025-01"), "{m}");

    let m = message(parse(csv(&[row(GIBSONS, 2025, 1, "5", "0")]), 2025));
    assert!(
        m.contains("District of Sechelt") && m.contains("no rows were found"),
        "{m}"
    );

    let m = message(parse(b"not,a\nvalid,file".to_vec(), 2025));
    assert!(m.contains("layout changed"), "{m}");
}

// ---- import ----------------------------------------------------------------------------------

fn import_one(db: &Db, year: i32, bytes: Vec<u8>) -> ptt::ImportSummary {
    ptt::import(
        db,
        "test",
        "automated",
        vec![raw(year, bytes)],
        "2026-12-05T16:00:00Z",
        now(),
    )
    .unwrap()
}

#[test]
fn imports_observations_with_their_provenance() {
    let db = db();
    let s = import_one(&db, 2025, csv(&year_rows(2025, 1..=3, "5")));
    assert_eq!(s.status, "completed");
    assert_eq!(s.values_new, 2 * 3 * 6);
    assert_eq!(
        (s.values_revised, s.values_unchanged, s.values_withheld),
        (0, 0, 0)
    );
    assert_eq!(s.latest_period.as_deref(), Some("2025-03"));
    assert!(s.message.contains("36 new value(s)"), "{}", s.message);

    let record = ptt::import_record(&db, s.import_id).unwrap().unwrap();
    assert_eq!(record.files.len(), 1);
    assert_eq!(record.files[0].source_file, "municipal_monthly_2025.csv");
    assert_eq!(record.files[0].sha256.len(), 64);
    assert_eq!(
        (record.files[0].rows_in_file, record.files[0].rows_used),
        (6, 6)
    );
    assert_eq!(
        record.data_retrieved_at.as_deref(),
        Some("2026-12-05T16:00:00Z")
    );
    assert!(
        record
            .details
            .contains("municipal_monthly_2025.csv: used 6 of 6 rows, newest period 2025-03")
    );

    let h = ptt::history(&db, "524", "ptt.res_1fam", "2025-02").unwrap();
    assert_eq!(
        h,
        vec![(
            Some(5),
            "reported".to_string(),
            "2026-12-05T16:00:00Z".to_string()
        )]
    );
}

#[test]
fn importing_the_same_file_again_adds_nothing() {
    let db = db();
    let bytes = csv(&year_rows(2025, 1..=3, "5"));
    import_one(&db, 2025, bytes.clone());
    let before = ptt::observation_counts(&db).unwrap();
    let s = import_one(&db, 2025, bytes);
    assert_eq!(
        (s.values_new, s.values_revised, s.values_unchanged),
        (0, 0, 36)
    );
    assert_eq!(ptt::observation_counts(&db).unwrap(), before);
}

#[test]
fn a_revised_value_is_added_and_the_earlier_one_is_kept_as_history() {
    let db = db();
    import_one(&db, 2025, csv(&year_rows(2025, 1..=2, "5")));

    let mut rows = year_rows(2025, 1..=2, "5");
    rows[2] = row(GIBSONS, 2025, 2, "6", "0"); // February single-family 5 -> 6 (total residential and all classes follow)
    let s = import_one(&db, 2025, csv(&rows));
    assert_eq!(s.values_revised, 3);
    assert_eq!(s.values_new, 0);
    assert!(
        s.details
            .contains("Town of Gibsons 2025-02 res 1fam: 5 -> 6"),
        "{}",
        s.details
    );
    assert!(s.details.contains("earlier values are kept as history"));

    let h = ptt::history(&db, "524", "ptt.res_1fam", "2025-02").unwrap();
    assert_eq!(
        h.iter().map(|(v, ..)| *v).collect::<Vec<_>>(),
        vec![Some(5), Some(6)]
    );

    // The current value is the newest; January is untouched.
    let cells = market::load_cells(&db, "524").unwrap();
    assert_eq!(cells[&("ptt.res_1fam".into(), "2025-02".into())], Some(6));
    assert_eq!(cells[&("ptt.res_1fam".into(), "2025-01".into())], Some(5));
    assert_eq!(
        ptt::history(&db, "524", "ptt.res_1fam", "2025-01")
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_value_that_becomes_withheld_is_recorded_not_zeroed() {
    let db = db();
    import_one(&db, 2025, csv(&year_rows(2025, 1..=1, "5")));
    let mut rows = year_rows(2025, 1..=1, "5");
    rows[0] = row(GIBSONS, 2025, 1, "nr", "0");
    let s = import_one(&db, 2025, csv(&rows));
    assert_eq!(s.values_withheld, 1);
    assert!(s.message.contains("withheld by the publisher"));
    assert!(s.details.contains("5 -> withheld"));
    let h = ptt::history(&db, "524", "ptt.res_1fam", "2025-01").unwrap();
    assert_eq!(
        h.iter()
            .map(|(v, st, _)| (*v, st.as_str()))
            .collect::<Vec<_>>(),
        vec![(Some(5), "reported"), (None, "withheld")]
    );
    let cells = market::load_cells(&db, "524").unwrap();
    assert_eq!(cells[&("ptt.res_1fam".into(), "2025-01".into())], None);
}

#[test]
fn a_bad_file_stores_nothing_and_leaves_earlier_data_alone() {
    let db = db();
    import_one(&db, 2024, csv(&year_rows(2024, 1..=12, "4")));
    let before = ptt::observation_counts(&db).unwrap();

    let mut broken = csv(&year_rows(2025, 1..=2, "5"));
    broken = String::from_utf8(broken)
        .unwrap()
        .replace("n_res_trans", "n_res_total")
        .into_bytes();
    let s = ptt::import(
        &db,
        "test",
        "automated",
        vec![
            raw(2025, csv(&year_rows(2025, 1..=2, "5"))),
            raw(2026, broken),
        ],
        "2026-12-05T16:00:00Z",
        now(),
    )
    .unwrap();
    assert_eq!(s.status, "failed");
    assert!(s.message.contains("layout changed"), "{}", s.message);
    // The good 2025 file in the same import was not stored either: imports are all or nothing.
    assert_eq!(ptt::observation_counts(&db).unwrap(), before);
    // And the failure stays reviewable.
    let imports = ptt::recent_imports(&db, 5).unwrap();
    assert_eq!(imports[0].status, "failed");
    assert!(imports[0].files.is_empty());
    // It does not count as a successful check: freshness still comes from the 2024 import.
    assert_eq!(
        ptt::latest_completed(&db, PTT_ID).unwrap().unwrap().id,
        imports[1].id
    );
}

#[test]
fn usage_rules_are_checked_before_importing_or_retrieving() {
    let db = db();
    sources::set_use(&db, PTT_ID, Use::Retention, false, Some("p1")).unwrap();
    let err = ptt::import(
        &db,
        "test",
        "automated",
        vec![raw(2025, csv(&year_rows(2025, 1..=1, "5")))],
        "t",
        now(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Forbidden(_)), "{err}");
    assert!(err.to_string().contains("keeping a local copy"));
    assert!(ptt::observation_counts(&db).unwrap().is_empty());

    sources::set_use(&db, PTT_ID, Use::Retention, true, Some("p1")).unwrap();
    sources::set_use(&db, PTT_ID, Use::AutomatedRetrieval, false, Some("p1")).unwrap();
    let fetcher = FakeFetcher::new(&[]);
    let err = ptt::refresh(&db, &fetcher, "test", now()).unwrap_err();
    assert!(err.to_string().contains("automated retrieval"), "{err}");
    assert_eq!(
        fetcher.package_calls.load(Ordering::SeqCst),
        0,
        "nothing was requested from the publisher"
    );

    sources::set_status(&db, PTT_ID, "excluded", Some("p1")).unwrap();
    sources::set_use(&db, PTT_ID, Use::AutomatedRetrieval, true, Some("p1")).unwrap();
    assert!(
        ptt::refresh(&db, &fetcher, "test", now())
            .unwrap_err()
            .to_string()
            .contains("not approved")
    );
}

// ---- refresh ---------------------------------------------------------------------------------

struct FakeFetcher {
    files: Mutex<HashMap<i32, (String, Vec<u8>)>>,
    checked_at: Mutex<String>,
    fail_package: Mutex<Option<String>>,
    package_calls: AtomicUsize,
    csv_calls: AtomicUsize,
}

impl FakeFetcher {
    fn new(years: &[(i32, &str, Vec<u8>)]) -> Self {
        FakeFetcher {
            files: Mutex::new(
                years
                    .iter()
                    .map(|(y, m, b)| (*y, (m.to_string(), b.clone())))
                    .collect(),
            ),
            checked_at: Mutex::new("2026-12-05T17:00:00Z".into()),
            fail_package: Mutex::new(None),
            package_calls: AtomicUsize::new(0),
            csv_calls: AtomicUsize::new(0),
        }
    }
    fn publish(&self, year: i32, modified: &str, bytes: Vec<u8>) {
        self.files
            .lock()
            .unwrap()
            .insert(year, (modified.into(), bytes));
    }
}

impl Fetcher for FakeFetcher {
    fn package(&self, year: i32) -> Result<Option<PackageInfo>> {
        self.package_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(m) = self.fail_package.lock().unwrap().clone() {
            return Err(Error::Upstream(m));
        }
        Ok(self
            .files
            .lock()
            .unwrap()
            .get(&year)
            .map(|(modified, _)| PackageInfo {
                year,
                dataset_slug: format!("property-transfer-tax-data-{year}"),
                resource_url: format!(
                    "https://catalogue.data.gov.bc.ca/x/municipal_monthly_{year}.csv"
                ),
                resource_modified: modified.clone(),
                retrieved_at: self.checked_at.lock().unwrap().clone(),
            }))
    }
    fn csv(&self, p: &PackageInfo) -> Result<(Vec<u8>, String)> {
        self.csv_calls.fetch_add(1, Ordering::SeqCst);
        let bytes = self.files.lock().unwrap()[&p.year].1.clone();
        Ok((bytes, self.checked_at.lock().unwrap().clone()))
    }
}

fn published_years() -> Vec<(i32, &'static str, Vec<u8>)> {
    let mut v: Vec<(i32, &'static str, Vec<u8>)> = (2019..=2025)
        .map(|y| (y, "2026-01-20T00:00:00Z", csv(&year_rows(y, 1..=12, "3"))))
        .collect();
    v.push((
        2026,
        "2026-11-16T20:24:02Z",
        csv(&year_rows(2026, 1..=10, "4")),
    ));
    v
}

#[test]
fn the_first_refresh_imports_every_year_and_a_second_downloads_nothing() {
    let db = db();
    let fetcher = FakeFetcher::new(&published_years());
    let s = ptt::refresh(&db, &fetcher, "BC Data Catalogue", now()).unwrap();
    assert_eq!(s.status, "completed");
    assert_eq!(fetcher.csv_calls.load(Ordering::SeqCst), 8);
    assert_eq!(s.latest_period.as_deref(), Some("2026-10"));
    assert_eq!(
        ptt::import_record(&db, s.import_id)
            .unwrap()
            .unwrap()
            .files
            .len(),
        8
    );

    *fetcher.checked_at.lock().unwrap() = "2026-12-12T17:00:00Z".into();
    let again = ptt::refresh(
        &db,
        &fetcher,
        "BC Data Catalogue",
        now() + Duration::days(7),
    )
    .unwrap();
    assert_eq!(
        fetcher.csv_calls.load(Ordering::SeqCst),
        8,
        "no file was downloaded again"
    );
    assert_eq!(again.status, "completed");
    assert!(
        again.message.contains("No new release"),
        "{}",
        again.message
    );
    assert_eq!(again.values_new, 0);
    assert_eq!(again.latest_period.as_deref(), Some("2026-10"));

    // The successful check resets the age, while the data period stays October.
    let latest = ptt::latest_completed(&db, PTT_ID).unwrap().unwrap();
    assert_eq!(
        latest.data_retrieved_at.as_deref(),
        Some("2026-12-12T17:00:00Z")
    );
}

#[test]
fn a_new_release_downloads_only_the_file_that_changed() {
    let db = db();
    let fetcher = FakeFetcher::new(&published_years());
    ptt::refresh(&db, &fetcher, "test", now()).unwrap();
    let downloads = fetcher.csv_calls.load(Ordering::SeqCst);

    fetcher.publish(
        2026,
        "2026-12-16T20:00:00Z",
        csv(&year_rows(2026, 1..=11, "4")),
    );
    let s = ptt::refresh(&db, &fetcher, "test", now() + Duration::days(11)).unwrap();
    assert_eq!(fetcher.csv_calls.load(Ordering::SeqCst), downloads + 1);
    assert_eq!(s.values_new, 2 * 6, "only November is new");
    assert_eq!(s.values_unchanged, 2 * 6 * 10);
    assert_eq!(s.latest_period.as_deref(), Some("2026-11"));
}

#[test]
fn an_unreachable_publisher_is_recorded_as_a_failed_check() {
    let db = db();
    let fetcher = FakeFetcher::new(&published_years());
    ptt::refresh(&db, &fetcher, "test", now()).unwrap();

    *fetcher.fail_package.lock().unwrap() =
        Some("Could not get the 2019 dataset description: timed out.".into());
    let s = ptt::refresh(&db, &fetcher, "test", now() + Duration::days(7)).unwrap();
    assert_eq!(s.status, "failed");
    assert!(s.message.contains("timed out"));
    assert_eq!(
        s.latest_period.as_deref(),
        Some("2026-10"),
        "earlier data is untouched"
    );

    // The scan task turns the failure into a failed run so it shows in the scan log.
    let task = ptt::RefreshTask::new(
        std::sync::Arc::new(Db::open_in_memory().unwrap()),
        std::sync::Arc::new(FakeFetcher::new(&[])),
    );
    assert!(
        task.run().is_err(),
        "an unregistered source is refused, not silently skipped"
    );
}

#[test]
fn the_scan_task_reports_success_and_failure_for_the_run_log() {
    let shared = std::sync::Arc::new(db());
    let fetcher = std::sync::Arc::new(FakeFetcher::new(&published_years()));
    let task = ptt::RefreshTask::new(shared.clone(), fetcher.clone());
    // The task uses the real clock; the fake files cover 2019-2026, and later years are
    // reported as not published yet, so this works whatever year the test runs in.
    let ok = task.run().unwrap();
    assert!(
        ok.starts_with("BC Property Transfer Tax: Imported 8 file(s)"),
        "{ok}"
    );

    *fetcher.fail_package.lock().unwrap() = Some("offline".into());
    let err = task.run().unwrap_err();
    assert!(matches!(err, Error::Upstream(_)));
    assert_eq!(err.to_string(), "offline");
}

#[test]
fn a_year_the_publisher_stops_listing_is_a_failure_not_a_gap() {
    let db = db();
    let mut years = published_years();
    years.retain(|(y, ..)| *y != 2021);
    let s = ptt::refresh(&db, &FakeFetcher::new(&years), "test", now()).unwrap();
    assert_eq!(s.status, "failed");
    assert!(s.message.contains("2021"), "{}", s.message);
    assert!(ptt::observation_counts(&db).unwrap().is_empty());
}

// ---- dashboard -------------------------------------------------------------------------------

fn loaded() -> Db {
    let db = db();
    let fetcher = FakeFetcher::new(&published_years());
    ptt::refresh(&db, &fetcher, "test", now()).unwrap();
    db
}

#[test]
fn gibsons_shows_labelled_registered_transaction_counts() {
    let db = loaded();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    assert_eq!(d["community"]["id"], "gibsons");
    assert_eq!(d["community"]["is_default"], true);

    let sales = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sales["status"], "proxy");
    assert!(sales["reason"].as_str().unwrap().contains("not MLS"));
    let others: Vec<_> = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["id"] != "sales_volume")
        .collect();
    assert_eq!(others.len(), 4);
    assert!(others.iter().all(|m| m["status"] == "unavailable"));

    let sv = &d["sales_volume"];
    assert_eq!(sv["latest_period_label"], "October 2026");
    assert!(
        sv["meaning"]
            .as_str()
            .unwrap()
            .contains("not listings, asking prices")
    );
    let scopes: Vec<_> = sv["metrics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["scope"].as_str().unwrap())
        .collect();
    assert!(
        scopes.iter().any(|s| s.contains("any lot size")),
        "{scopes:?}"
    );

    let rows = sv["rows"].as_array().unwrap();
    assert_eq!(rows[0]["year"], 2026);
    assert_eq!(rows[0]["coverage"], "Year to date, January to October");
    assert_eq!(rows[0]["totals"]["single_family"], 40);
    assert_eq!(rows[1]["year"], 2025);
    assert_eq!(rows[1]["totals"]["single_family"], 36);
    assert_eq!(sv["comparison"]["prior"]["single_family"], 30);

    assert_eq!(
        d["attributions"][0]["text"],
        "Contains information licensed under the Open Government Licence \u{2013} British Columbia."
    );
    assert_eq!(
        sv["source"]["licence_name"],
        "Open Government Licence \u{2013} British Columbia v2.0"
    );
}

#[test]
fn each_community_gets_its_own_series() {
    let db = loaded();
    let sechelt = market::dashboard(&db, "sechelt", now()).unwrap();
    assert_eq!(
        sechelt["sales_volume"]["rows"][0]["totals"]["single_family"],
        90
    );
    let gibsons = market::dashboard(&db, "gibsons", now()).unwrap();
    assert_eq!(
        gibsons["sales_volume"]["rows"][0]["totals"]["single_family"],
        40
    );
}

#[test]
fn a_community_without_a_series_is_unavailable_with_the_reason() {
    let db = loaded();
    for id in ["area-f", "area-e", "area-d", "area-b"] {
        let d = market::dashboard(&db, id, now()).unwrap();
        assert!(d["sales_volume"].is_null(), "{id}");
        let sales = d["measures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "sales_volume")
            .unwrap();
        assert_eq!(sales["status"], "unavailable");
        assert!(
            sales["reason"]
                .as_str()
                .unwrap()
                .contains("no separate series"),
            "{id}"
        );
        assert!(d["attributions"].as_array().unwrap().is_empty());
    }
}

#[test]
fn an_unknown_community_is_an_error_not_a_silent_switch() {
    let db = loaded();
    assert!(matches!(
        market::dashboard(&db, "nanaimo", now()),
        Err(Error::NotFound(_))
    ));
}

#[test]
fn before_any_import_the_measure_says_so() {
    let db = db();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    let sales = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sales["status"], "unavailable");
    assert!(
        sales["reason"]
            .as_str()
            .unwrap()
            .contains("No registered-transaction data has been imported")
    );
    assert!(d["sales_volume"].is_null());
}

#[test]
fn display_is_withheld_when_the_registry_does_not_allow_it() {
    let db = loaded();
    sources::set_use(&db, PTT_ID, Use::Display, false, Some("p1")).unwrap();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    assert!(d["sales_volume"].is_null());
    let sales = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sales["status"], "unavailable");
    assert!(
        sales["reason"]
            .as_str()
            .unwrap()
            .contains("does not allow display")
    );
}

#[test]
fn freshness_follows_collection_age_and_a_clean_check_resets_it() {
    let db = loaded();
    let freshness = |days: i64| {
        let d = market::dashboard(&db, "gibsons", now() + Duration::days(days)).unwrap();
        let f = &d["sales_volume"]["freshness"];
        (
            f["label"].as_str().unwrap().to_string(),
            f["age_days"].as_i64().unwrap(),
        )
    };
    assert_eq!(freshness(3), ("Fresh".to_string(), 3));
    assert_eq!(freshness(20), ("Current".to_string(), 20));
    assert_eq!(freshness(60), ("Aging".to_string(), 60));
    assert_eq!(freshness(120), ("Stale".to_string(), 120));

    // A successful check with nothing new counts as collected at that check.
    let fetcher = FakeFetcher::new(&published_years());
    *fetcher.checked_at.lock().unwrap() = "2027-04-05T17:00:00Z".into();
    ptt::refresh(&db, &fetcher, "test", now() + Duration::days(121)).unwrap();
    let d = market::dashboard(&db, "gibsons", now() + Duration::days(122)).unwrap();
    assert_eq!(d["sales_volume"]["freshness"]["label"], "Fresh");
    // The data period is shown separately and has not moved.
    assert_eq!(d["sales_volume"]["latest_period_label"], "October 2026");
}

#[test]
fn the_data_page_view_lists_sources_and_import_outcomes() {
    let db = loaded();
    let fetcher = FakeFetcher::new(&published_years());
    *fetcher.fail_package.lock().unwrap() = Some("offline".into());
    ptt::refresh(&db, &fetcher, "test", now() + Duration::days(7)).unwrap();

    let v = market::data_overview(&db, now() + Duration::days(8)).unwrap();
    let source = &v["sources"][0];
    assert_eq!(source["source"]["id"], PTT_ID);
    assert_eq!(source["source"]["status"], "approved");
    assert_eq!(source["latest_period_label"], "October 2026");
    assert_eq!(source["freshness"]["label"], "Current");
    let imports = v["imports"].as_array().unwrap();
    assert_eq!(imports[0]["status"], "failed");
    assert_eq!(imports[0]["message"], "offline");
    assert_eq!(imports[1]["status"], "completed");
    assert_eq!(imports[1]["files"].as_array().unwrap().len(), 8);
}

// ---- the real published files ---------------------------------------------------------------------

/// The committed dataset in `data/ptt/` was built from the publisher's files by the Python
/// script. Importing the same cached files with the app must give identical numbers for every
/// community, month and metric. Skipped where the (git-ignored) `downloads/` cache is absent.
#[test]
fn importing_the_real_files_matches_the_committed_dataset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cache = root.join("downloads");
    let committed = root.join("data/ptt/ptt_sunshine_coast_monthly.csv");
    if !cache.join("municipal_monthly_2026.csv").exists() || !committed.exists() {
        eprintln!("skipped: the downloads/ cache or data/ptt dataset is not present");
        return;
    }

    let db = db();
    let summary = ptt::refresh(&db, &DirFetcher::new(&cache), "cache", now()).unwrap();
    assert_eq!(summary.status, "completed", "{}", summary.message);
    assert_eq!(summary.latest_period.as_deref(), Some("2026-10"));
    assert_eq!(summary.values_withheld, 0);

    let mut reader = csv::Reader::from_path(&committed).unwrap();
    let columns = [
        ("n_res_1fam", "ptt.res_1fam"),
        ("n_res_acreage", "ptt.res_acreage"),
        ("n_res_total", "ptt.res_total"),
        ("n_res_unknown", "ptt.res_unknown"),
        ("n_unknown_class", "ptt.unknown_class"),
        ("n_all_classes", "ptt.all_classes"),
    ];
    let headers = reader.headers().unwrap().clone();
    let col = |name: &str| headers.iter().position(|h| h == name).unwrap();
    let mut compared = 0;
    for record in reader.records() {
        let record = record.unwrap();
        let code = &record[col("geography_code")];
        let period = &record[col("period")];
        let cells = market::load_cells(&db, code).unwrap();
        for (column, metric) in columns {
            let expected: i64 = record[col(column)].parse().unwrap();
            assert_eq!(
                cells
                    .get(&(metric.to_string(), period.to_string()))
                    .copied()
                    .flatten(),
                Some(expected),
                "{code} {period} {metric}"
            );
            compared += 1;
        }
    }
    assert_eq!(
        compared,
        188 * 6,
        "every committed row and metric was compared"
    );
    assert_eq!(
        market::load_cells(&db, "524").unwrap().len(),
        94 * 6,
        "no extra months were imported"
    );
}

// ---- period, kinds, geography and refresh status on the dashboard ---------------------------------

fn sales_volume(d: &serde_json::Value) -> &serde_json::Value {
    &d["sales_volume"]
}

#[test]
fn the_period_can_be_chosen_by_year() {
    let db = loaded();
    let d = market::dashboard_for(&db, "gibsons", Some(2025), now()).unwrap();
    assert_eq!(d["periods"]["selected_year"], 2025);
    assert_eq!(d["periods"]["latest_year"], 2026);
    assert_eq!(d["periods"]["years"].as_array().unwrap().len(), 8);
    assert_eq!(d["periods"]["years"][0], 2026);
    let reading = &sales_volume(&d)["reading"];
    assert_eq!(reading["label"], "2025");
    assert_eq!(reading["is_latest"], false);
    assert_eq!(reading["totals"]["single_family"], 36);
    assert_eq!(reading["comparison"]["label"], "2024");
    // The chart still carries every year, so choosing a year does not hide the others.
    assert_eq!(sales_volume(&d)["rows"].as_array().unwrap().len(), 8);

    let latest = market::dashboard(&db, "gibsons", now()).unwrap();
    assert_eq!(
        sales_volume(&latest)["reading"]["label"],
        "January to October 2026"
    );
    assert_eq!(
        sales_volume(&latest)["reading"]["comparison"]["label"],
        "the same months of 2025"
    );
    assert_eq!(sales_volume(&latest)["through_label"], "January to October");
}

#[test]
fn a_year_without_data_is_unavailable_with_the_reason_and_the_selector_still_works() {
    let db = loaded();
    let d = market::dashboard_for(&db, "gibsons", Some(2012), now()).unwrap();
    assert!(d["sales_volume"].is_null());
    let sales = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sales["status"], "unavailable");
    assert_eq!(
        sales["reason"],
        "There is no data for 2012. Years with data: 2019 to 2026."
    );
    assert_eq!(
        d["periods"]["years"].as_array().unwrap().len(),
        8,
        "the year list is still offered"
    );
    assert!(d["periods"]["selected_year"].is_null());
    assert_eq!(
        d["community"]["id"], "gibsons",
        "the community is not switched either"
    );
}

#[test]
fn each_measure_says_which_family_it_belongs_to() {
    let db = loaded();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    let family = |id: &str| {
        d["measures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .unwrap()["family"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(family("hpi_benchmark"), "benchmark");
    assert_eq!(family("sales_volume"), "sold");
    for asking in ["active_listings", "days_on_market", "asking_price"] {
        assert_eq!(family(asking), "asking", "{asking}");
    }
    let sold = d["measures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sales_volume")
        .unwrap();
    assert_eq!(sold["kind_label"], "Completed sales, counted");
    assert!(
        d["measures"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| !m["kind_label"].as_str().unwrap().is_empty())
    );
}

#[test]
fn values_say_where_they_apply_and_how_they_were_collected() {
    let db = loaded();
    let g = market::dashboard(&db, "gibsons", now()).unwrap();
    assert_eq!(sales_volume(&g)["geography"]["kind"], "community");
    assert_eq!(sales_volume(&g)["geography"]["label"], "Town of Gibsons");
    assert_eq!(sales_volume(&g)["source"]["collection_method"], "automated");
    let s = market::dashboard(&db, "sechelt", now()).unwrap();
    assert_eq!(
        sales_volume(&s)["geography"]["label"],
        "District of Sechelt"
    );
}

#[test]
fn a_failed_refresh_is_shown_beside_the_data_that_is_still_on_screen() {
    let db = loaded();
    let before = market::dashboard(&db, "gibsons", now()).unwrap();
    let r = &sales_volume(&before)["refresh"];
    assert_eq!(r["last_attempt_status"], "completed");
    assert_eq!(r["last_success_collected_at"], "2026-12-05T17:00:00Z");

    let fetcher = FakeFetcher::new(&published_years());
    *fetcher.fail_package.lock().unwrap() = Some("The catalogue did not answer.".into());
    ptt::refresh(&db, &fetcher, "test", now() + Duration::days(7)).unwrap();

    let after = market::dashboard(&db, "gibsons", now() + Duration::days(8)).unwrap();
    let r = &sales_volume(&after)["refresh"];
    assert_eq!(r["last_attempt_status"], "failed");
    assert_eq!(r["last_attempt_message"], "The catalogue did not answer.");
    assert_eq!(
        r["last_success_collected_at"], "2026-12-05T17:00:00Z",
        "the last good collection is still named"
    );
    assert_eq!(
        sales_volume(&after)["freshness"]["age_days"],
        8,
        "age runs from the last good collection"
    );
    // The values themselves are untouched.
    assert_eq!(
        sales_volume(&after)["reading"]["totals"]["single_family"],
        40
    );
}

// ---- comparing sources ----------------------------------------------------------------------------

use sunshine_core::compare::{Candidate, Scope};
use sunshine_core::freshness::Freshness;

/// A made-up second source reporting the same kind of figure as PTT's single-family count, for
/// the same place and period, so the comparison path can be exercised before a real one exists.
fn other_source(name: &str, value: Option<f64>, period_label: &str) -> Candidate {
    Candidate {
        source_id: name.to_lowercase().replace(' ', "-"),
        source_name: name.into(),
        source_url: "https://example.test/".into(),
        trust_label: "Questionable".into(),
        collection_method: "manual".into(),
        metric_key: format!("{name}.single_family"),
        metric_label: "Single-family transfers".into(),
        value,
        collected_at: Some("2026-12-05T17:00:00Z".into()),
        freshness: Some(Freshness::Fresh),
        age_days: Some(0),
        scope: Scope {
            measure: "sales_volume".into(),
            unit: "registered transactions".into(),
            price_meaning: "not_a_price".into(),
            scope_code: "single_family_any_lot".into(),
            scope_label: "Single-family residential (Class 1), any lot size".into(),
            period_basis: "registration_month".into(),
            period_label: period_label.into(),
            geography_kind: "community".into(),
            geography_label: "Town of Gibsons".into(),
        },
    }
}

fn comparison_of<'a>(list: &'a [serde_json::Value], measure: &str) -> &'a serde_json::Value {
    list.iter().find(|c| c["measure"] == measure).unwrap_or_else(|| panic!("no comparison for {measure}"))
}

fn gibsons() -> &'static market::CommunityDef {
    market::community("gibsons").unwrap()
}

#[test]
fn with_only_ptt_the_dashboard_says_there_is_nothing_to_compare_and_calculates_nothing() {
    let db = loaded();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    let list = d["comparisons"].as_array().unwrap();
    assert_eq!(list.len(), 1, "only the measure PTT reports");
    let c = &list[0];
    assert_eq!(c["measure"], "sales_volume");
    assert_eq!(c["measure_name"], "Sales volume");
    assert_eq!(c["has_comparable"], false);
    assert_eq!(c["sources"].as_array().unwrap().len(), 1);
    assert_eq!(c["groups"].as_array().unwrap().len(), 4, "one group per PTT count");
    assert!(c["groups"].as_array().unwrap().iter().all(|g| g["variance"].is_null() && g["entries"].as_array().unwrap().len() == 1));
    assert!(c["mismatches"].as_array().unwrap().is_empty());
}

#[test]
fn ptt_candidates_carry_their_registry_definitions() {
    let db = loaded();
    let list = market::comparisons(&db, gibsons(), Some(2025), now(), &[]).unwrap();
    let c = comparison_of(&list, "sales_volume");
    let single = c["groups"].as_array().unwrap().iter().find(|g| g["scope"]["scope_code"] == "single_family_any_lot").unwrap();
    let scope = &single["scope"];
    assert_eq!(scope["unit"], "registered transactions");
    assert_eq!(scope["price_meaning"], "not_a_price");
    assert_eq!(scope["period_basis"], "registration_month");
    assert_eq!(scope["period_label"], "2025");
    assert_eq!(scope["geography_kind"], "community");
    assert_eq!(scope["geography_label"], "Town of Gibsons");
    let e = &single["entries"][0];
    assert_eq!(e["value"], 36.0);
    assert_eq!(e["collection_method"], "automated");
    assert_eq!(e["trust_label"], "Highly trusted (BC government source)");
    assert_eq!(e["freshness"], "fresh");
    assert!(e["source_url"].as_str().unwrap().starts_with("https://catalogue.data.gov.bc.ca/"));
}

#[test]
fn a_second_source_with_an_identical_scope_is_compared_value_by_value() {
    let db = loaded();
    let extra = [other_source("Another Registry", Some(40.0), "2025")];
    let list = market::comparisons(&db, gibsons(), Some(2025), now(), &extra).unwrap();
    let c = comparison_of(&list, "sales_volume");
    assert_eq!(c["has_comparable"], true);
    let g = c["groups"].as_array().unwrap().iter().find(|g| g["entries"].as_array().unwrap().len() == 2).unwrap();
    let names: Vec<_> = g["entries"].as_array().unwrap().iter().map(|e| e["source_name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Another Registry", "BC Property Transfer Tax (municipal monthly)"], "alphabetical");
    let values: Vec<_> = g["entries"].as_array().unwrap().iter().map(|e| e["value"].as_f64().unwrap()).collect();
    assert_eq!(values, vec![40.0, 36.0], "each source's own value, neither merged nor chosen");
    let v = &g["variance"];
    assert_eq!(v["spread"], 4.0);
    assert_eq!(v["lowest"]["source_name"], "BC Property Transfer Tax (municipal monthly)");
    assert_eq!(v["highest"]["source_name"], "Another Registry");
    assert!((v["percent_of_lowest"].as_f64().unwrap() - 11.111).abs() < 0.01);
    assert_eq!(v["unit"], "registered transactions");
}

#[test]
fn a_source_with_a_different_period_is_not_compared_and_the_mismatch_says_why() {
    let db = loaded();
    // Same everything except the period it covers: January to October 2026 against PTT's 2025.
    let extra = [other_source("Another Registry", Some(57.0), "January to October 2026")];
    let list = market::comparisons(&db, gibsons(), Some(2025), now(), &extra).unwrap();
    let c = comparison_of(&list, "sales_volume");
    assert_eq!(c["has_comparable"], false);
    assert!(c["groups"].as_array().unwrap().iter().all(|g| g["variance"].is_null()));
    let reasons: Vec<String> = c["mismatches"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["reasons"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()))
        .collect();
    assert!(reasons.iter().any(|r| r.contains("They cover different periods")), "{reasons:?}");
}

#[test]
fn a_source_that_counts_something_else_or_dates_it_differently_is_not_compared() {
    let db = loaded();
    let mut other = other_source("MLS Board", Some(300.0), "2025");
    other.scope.scope_code = "detached_any_lot".into();
    other.scope.scope_label = "Detached homes, any lot size".into();
    other.scope.period_basis = "contract_month".into();
    other.scope.unit = "sales".into();
    let list = market::comparisons(&db, gibsons(), Some(2025), now(), &[other]).unwrap();
    let c = comparison_of(&list, "sales_volume");
    assert_eq!(c["has_comparable"], false);
    let m = &c["mismatches"].as_array().unwrap()[0];
    let text = m["reasons"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect::<Vec<_>>().join(" ");
    assert!(text.contains("They count different things"), "{text}");
    assert!(text.contains("They date each figure differently"), "{text}");
    assert!(text.contains("They use different units"), "{text}");
    assert!(c["groups"].as_array().unwrap().iter().all(|g| g["variance"].is_null()), "no difference is invented");
}

#[test]
fn a_stale_figure_is_listed_but_left_out_of_the_difference() {
    let db = loaded();
    // Look at the data 200 days after it was collected: PTT is then stale.
    let later = now() + Duration::days(200);
    let mut fresh = other_source("Another Registry", Some(40.0), "2025");
    fresh.collected_at = Some("2027-06-23T17:00:00Z".into());
    let list = market::comparisons(&db, gibsons(), Some(2025), later, &[fresh]).unwrap();
    let c = comparison_of(&list, "sales_volume");
    let g = c["groups"].as_array().unwrap().iter().find(|g| g["entries"].as_array().unwrap().len() == 2).unwrap();
    let ptt = g["entries"].as_array().unwrap().iter().find(|e| e["source_id"] == "bc-ptt").unwrap();
    assert_eq!(ptt["freshness"], "stale");
    assert!(ptt["left_out"].as_str().unwrap().contains("Stale"));
    assert!(g["variance"].is_null());
    assert!(g["variance_note"].as_str().unwrap().contains("Fewer than two sources have a current value"));
}

#[test]
fn a_withheld_value_is_listed_as_not_available_and_not_counted_as_zero() {
    let db = db();
    let mut rows = year_rows(2025, 1..=12, "5");
    rows[0] = row(GIBSONS, 2025, 1, "nr", "0"); // January single-family withheld: the year's total cannot be given
    import_one(&db, 2025, csv(&rows));
    let extra = [other_source("Another Registry", Some(70.0), "2025")];
    let list = market::comparisons(&db, gibsons(), Some(2025), now(), &extra).unwrap();
    let c = comparison_of(&list, "sales_volume");
    let g = c["groups"].as_array().unwrap().iter().find(|g| g["scope"]["scope_code"] == "single_family_any_lot").unwrap();
    let ptt = g["entries"].as_array().unwrap().iter().find(|e| e["source_id"] == "bc-ptt").unwrap();
    assert!(ptt["value"].is_null());
    assert!(ptt["left_out"].as_str().unwrap().contains("Not available"));
    assert!(g["variance"].is_null(), "no difference from a figure that is not there");
}

#[test]
fn comparison_follows_the_display_rules() {
    let db = loaded();
    sources::set_use(&db, PTT_ID, Use::Display, false, Some("p1")).unwrap();
    let d = market::dashboard(&db, "gibsons", now()).unwrap();
    assert!(d["comparisons"].as_array().unwrap().is_empty(), "PTT's figures are not shown, so not compared");
}

#[test]
fn a_community_ptt_cannot_represent_has_no_comparison() {
    let db = loaded();
    let d = market::dashboard(&db, "area-e", now()).unwrap();
    assert!(d["comparisons"].as_array().unwrap().is_empty());
}

#[test]
fn the_chosen_period_is_the_period_compared() {
    let db = loaded();
    let latest = market::dashboard(&db, "gibsons", now()).unwrap();
    assert_eq!(latest["comparisons"][0]["groups"][0]["scope"]["period_label"], "January to October 2026");
    let year = market::dashboard_for(&db, "gibsons", Some(2022), now()).unwrap();
    assert_eq!(year["comparisons"][0]["groups"][0]["scope"]["period_label"], "2022");
}
