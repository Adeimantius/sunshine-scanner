//! Imports the real data from the BC Data Catalogue into a throwaway in-memory database.
//!
//! This talks to the internet, so it is an example and not part of the test suite:
//!   cargo run -p sunshine-core --example live_check

use sunshine_core::db::Db;
use sunshine_core::fetch::HttpFetcher;
use sunshine_core::{market, ptt, sources};

fn main() {
    let db = Db::open_in_memory().expect("database");
    sources::register_defaults(&db).expect("registry");
    let now = chrono::Utc::now();

    let started = std::time::Instant::now();
    let summary =
        ptt::refresh(&db, &HttpFetcher::new(), "BC Data Catalogue", now).expect("refresh");
    println!("status:        {}", summary.status);
    println!("message:       {}", summary.message);
    println!("latest period: {:?}", summary.latest_period);
    println!("took:          {:.1}s", started.elapsed().as_secs_f32());
    println!("{}", summary.details);

    if summary.status == "completed" {
        let d = market::dashboard(&db, "gibsons", now).expect("dashboard");
        for row in d["sales_volume"]["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .take(3)
        {
            println!(
                "Gibsons {}: single-family {}, all types {} ({})",
                row["year"],
                row["totals"]["single_family"],
                row["totals"]["all_classes"],
                row["coverage"]
            );
        }
        // A second check should download nothing.
        let again = ptt::refresh(
            &db,
            &HttpFetcher::new(),
            "BC Data Catalogue",
            chrono::Utc::now(),
        )
        .expect("second");
        println!("second check:  {}", again.message);
    }
}
