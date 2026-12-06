//! Loads a saved property record (JSON) into the app's database, as an imported record.
//!
//!   cargo run -p sunshine-core --example add_property -- <data folder> <record.json> [profile id]
//!
//! `<data folder>` is the folder that holds `sunshine.db` (the same folder `SUNSHINE_DATA_DIR`
//! names). It is required, so the record never lands in a database by accident. Without a profile
//! id the record is attributed to no profile ("loaded from a file"), not to either household
//! member. Pass `p1` or `p2` only if that person is the one adding it.
//!
//! Close the app first if you can: the database is shared, and this opens it like the app does.
//! A record that is already there (same PID, or the same address in the same community) is refused,
//! so running this twice is safe.

use std::path::PathBuf;

use sunshine_core::db::Db;
use sunshine_core::properties::{self, CollectionMethod};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(folder), Some(file)) = (args.next(), args.next()) else {
        eprintln!("usage: add_property <data folder> <record.json> [profile id]");
        std::process::exit(2);
    };
    let profile = args.next();

    let json = std::fs::read_to_string(&file)
        .unwrap_or_else(|e| fail(&format!("cannot read {file}: {e}")));
    let record = properties::parse_record(&json).unwrap_or_else(|e| fail(&e.to_string()));

    let database = PathBuf::from(&folder).join("sunshine.db");
    if !database.exists() {
        fail(&format!(
            "{} does not exist. Start the app once so it creates its database, or check the folder.",
            database.display()
        ));
    }
    let db =
        Db::open(&database).unwrap_or_else(|e| fail(&format!("cannot open the database: {e}")));
    if let Some(id) = &profile {
        match db.get_profile(id) {
            Ok(Some(_)) => {}
            _ => fail(&format!(
                "there is no profile with the id \"{id}\" (use p1 or p2)"
            )),
        }
    }

    match properties::create(&db, &record, profile.as_deref(), CollectionMethod::Imported) {
        Ok(made) => {
            let p = made.property;
            println!(
                "Added record {}: {} ({}), {} note(s).",
                p.id,
                p.address,
                p.community_name,
                made.notes.len()
            );
        }
        Err(e) => fail(&e.to_string()),
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}
