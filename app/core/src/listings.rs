//! Listings: events that happen to a property (tickets #10 and #12 build on this).
//!
//! A **property** is the physical thing (the lot and the house on it) and is the root for every
//! physical detail. A **listing** is an agreement to sell it, seen on a source on certain days.
//! They are separate records because they have different lives: a property is listed, withdrawn
//! and listed again, and its house and lot never change when its price does.
//!
//! * A listing is **mapped to exactly one property**. If it was mapped wrongly it is moved, and
//!   the move is kept (`listing_moves`).
//! * A listing's price and status are **observations**: what a person saw on a source on a day.
//!   They are append-only. The listing's current state is its newest observation, and the older
//!   ones are its history. Dates are when the person looked, not official listing dates.
//! * The **listing number** (the MLS(R) number) identifies a listing whichever site it was seen
//!   on, so seeing it on a second site adds an observation and never a second listing.
//! * Prices are asking prices. A sale price is never recorded here.
//!
//! What counts as a relisting, a price change or a sale event is ticket #10's call. This module
//! keeps the observations those rules will read.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::alerts;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::history::{self, ComparedWith, Event};
use crate::properties::{
    self, CollectionMethod, PropertyDetail, clean_day, clean_url, one_line, optional_line,
};

pub const MAX_LISTING_NUMBER_CHARS: usize = 20;
pub const MAX_NOTE_CHARS: usize = 300;
pub const MAX_SOURCE_NAME_CHARS: usize = 80;
pub const MAX_ASKING_PRICE: i64 = 1_000_000_000;

/// The statuses a source can show, each with the one word the interface uses for it. Keep these
/// single words: the interface shows them as colored pills and in lists, and the web client has
/// the same list (`STATUS_OPTIONS` in `app/src/property.ts`).
/// `pending` means the sale is conditional (offer accepted, not completed).
pub const STATUSES: [(&str, &str); 6] = [
    ("active", "Active"),
    ("pending", "Pending"),
    ("sold", "Sold"),
    ("expired", "Expired"),
    ("cancelled", "Cancelled"),
    ("withdrawn", "Withdrawn"),
];

pub fn status_label(status: &str) -> &str {
    STATUSES
        .iter()
        .find(|(s, _)| *s == status)
        .map(|(_, l)| *l)
        .unwrap_or(status)
}

// ---- what people send ------------------------------------------------------------------------

/// What was seen on a source on a day.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct ObservationInput {
    /// The day the person looked, as `YYYY-MM-DD`.
    #[serde(default)]
    pub observed_on: String,
    #[serde(default)]
    pub status: String,
    /// Whole dollars, or left out when the source showed none.
    pub asking_price: Option<i64>,
    /// Where it was seen, for example "Zealty".
    #[serde(default)]
    pub source_name: String,
    pub source_url: Option<String>,
    pub note: Option<String>,
}

/// A listing, with the first thing seen about it. A listing is only ever known from something
/// that was seen, so it cannot be added without one.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct NewListing {
    pub listing_number: Option<String>,
    #[serde(default)]
    pub observation: ObservationInput,
}

// ---- what the app returns --------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Listing {
    pub id: i64,
    pub property_id: i64,
    pub listing_number: Option<String>,
    pub collection_method: String,
    pub created_at: String,
    pub created_by: Option<String>,
    pub mapped_at: String,
    pub mapped_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Observation {
    pub id: i64,
    pub listing_id: i64,
    pub observed_on: String,
    pub status: String,
    pub status_label: String,
    pub asking_price: Option<i64>,
    pub source_name: String,
    pub source_url: Option<String>,
    pub note: Option<String>,
    pub collection_method: String,
    pub created_at: String,
    pub created_by: Option<String>,
    /// What this sighting shows happened, worked out from the sightings around it every time the
    /// property is loaded and never stored (see `history`).
    pub events: Vec<Event>,
    /// The earlier sighting of this listing that `events` compare it with. `None` for a listing's
    /// first sighting.
    pub compared_with: Option<ComparedWith>,
}

/// A recorded correction of which property a listing belongs to.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Move {
    pub id: i64,
    pub at: String,
    pub profile_id: Option<String>,
    pub from_property_id: i64,
    pub from_address: String,
    pub to_property_id: i64,
    pub to_address: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListingView {
    #[serde(flatten)]
    pub listing: Listing,
    /// Newest first (by the day looked, then by when it was recorded).
    pub observations: Vec<Observation>,
    /// The newest observation: what the listing last looked like.
    pub current: Option<Observation>,
    /// Newest first.
    pub moves: Vec<Move>,
}

/// What a property's listing last looked like, for lists.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CurrentListing {
    pub listing_id: i64,
    pub listing_number: Option<String>,
    pub status: String,
    pub status_label: String,
    pub asking_price: Option<i64>,
    pub observed_on: String,
    pub source_name: String,
}

// ---- validation ------------------------------------------------------------------------------

fn clean_listing_number(raw: &Option<String>) -> Result<Option<String>> {
    let Some(raw) = raw else { return Ok(None) };
    let text = raw.trim().to_ascii_uppercase();
    if text.is_empty() {
        return Ok(None);
    }
    let ok = text.chars().count() <= MAX_LISTING_NUMBER_CHARS
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        return Err(Error::validation(format!(
            "MLS # is letters and digits, up to {MAX_LISTING_NUMBER_CHARS}."
        )));
    }
    Ok(Some(text))
}

pub fn clean_observation(o: &ObservationInput) -> Result<ObservationInput> {
    if o.observed_on.trim().is_empty() {
        return Err(Error::validation("Enter the day."));
    }
    let observed_on = clean_day(&o.observed_on, "day")?;
    let status = o.status.trim();
    if status.is_empty() {
        return Err(Error::validation("Choose a status."));
    }
    if !STATUSES.iter().any(|(s, _)| *s == status) {
        return Err(Error::validation("Choose a listed status."));
    }
    let asking_price = match o.asking_price {
        None => None,
        Some(p) if (1..=MAX_ASKING_PRICE).contains(&p) => Some(p),
        Some(_) => {
            return Err(Error::validation("Price: whole dollars above zero."));
        }
    };
    let source_name = one_line(&o.source_name, MAX_SOURCE_NAME_CHARS, "source name")?;
    if source_name.is_empty() {
        return Err(Error::validation("Enter the source."));
    }
    let source_url = match o.source_url.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(clean_url(raw)?),
    };
    let note = optional_line(&o.note, MAX_NOTE_CHARS, "note")?;
    Ok(ObservationInput {
        observed_on,
        status: status.to_string(),
        asking_price,
        source_name,
        source_url,
        note,
    })
}

pub fn clean_new(n: &NewListing) -> Result<NewListing> {
    Ok(NewListing {
        listing_number: clean_listing_number(&n.listing_number)?,
        observation: clean_observation(&n.observation)?,
    })
}

// ---- writing ---------------------------------------------------------------------------------

fn property_address(conn: &Connection, id: i64) -> Result<String> {
    Ok(properties::load(conn, id)?.address)
}

fn insert_observation(
    tx: &Connection,
    listing_id: i64,
    o: &ObservationInput,
    actor: Option<&str>,
    method: CollectionMethod,
    at: &str,
) -> Result<i64> {
    tx.execute(
        "INSERT INTO listing_observations(listing_id, observed_on, status, asking_price, source_name,
                                          source_url, note, collection_method, created_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            listing_id,
            o.observed_on,
            o.status,
            o.asking_price,
            o.source_name,
            o.source_url,
            o.note,
            method.as_str(),
            at,
            actor
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Adds a (cleaned) listing to a property that is already in the transaction `tx`. Refuses a
/// listing number that already belongs to a listing, wherever that is mapped.
pub(crate) fn insert_in(
    tx: &Connection,
    property_id: i64,
    n: &NewListing,
    actor: Option<&str>,
    method: CollectionMethod,
    at: &str,
) -> Result<(i64, i64)> {
    if let Some(number) = &n.listing_number {
        let existing: Option<(i64, i64)> = tx
            .query_row(
                "SELECT id, property_id FROM listings WHERE listing_number = ?1",
                [number],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((_, on_property)) = existing {
            let address = property_address(tx, on_property)?;
            return Err(Error::validation(format!(
                "Listing {number} already exists on {address} (record {on_property})."
            )));
        }
    }
    tx.execute(
        "INSERT INTO listings(property_id, listing_number, collection_method, created_at, created_by,
                              mapped_at, mapped_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?4, ?5)",
        params![property_id, n.listing_number, method.as_str(), at, actor],
    )?;
    let id = tx.last_insert_rowid();
    let observation_id = insert_observation(tx, id, &n.observation, actor, method, at)?;
    tx.execute(
        "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
        params![
            at,
            actor,
            "listing.create",
            format!(
                "listing {id} on record {property_id}: {} ({})",
                n.listing_number.as_deref().unwrap_or("no listing number"),
                status_label(&n.observation.status)
            )
        ],
    )?;
    Ok((id, observation_id))
}

/// Adds a listing to a property, mapped to it, with the first thing seen about it.
pub fn add(
    db: &Db,
    property_id: i64,
    new: &NewListing,
    actor: Option<&str>,
    method: CollectionMethod,
) -> Result<PropertyDetail> {
    let clean = clean_new(new)?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let property = properties::load(&tx, property_id)?;
        if property.archived_at.is_some() {
            return Err(Error::validation("Archived. Restore it first."));
        }
        let (_, observation_id) = insert_in(&tx, property_id, &clean, actor, method, &at)?;
        alerts::notify_sighting(&tx, property_id, observation_id, actor, &at)?;
        tx.commit()?;
        properties::detail_in(conn, property_id)
    })
}

fn listing_property(conn: &Connection, listing_id: i64) -> Result<i64> {
    conn.query_row(
        "SELECT property_id FROM listings WHERE id = ?1",
        [listing_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| Error::NotFound("There is no listing with that number.".into()))
}

/// Records what was seen on a listing on a day. An older day can be added later; the listing's
/// current state is the newest day, not the last one typed.
pub fn observe(
    db: &Db,
    listing_id: i64,
    o: &ObservationInput,
    actor: Option<&str>,
    method: CollectionMethod,
) -> Result<PropertyDetail> {
    let clean = clean_observation(o)?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let property_id = listing_property(&tx, listing_id)?;
        if properties::load(&tx, property_id)?.archived_at.is_some() {
            return Err(Error::validation("Archived. Restore it first."));
        }
        let observation_id = insert_observation(&tx, listing_id, &clean, actor, method, &at)?;
        tx.execute(
            "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
            params![
                at,
                actor,
                "listing.observe",
                format!(
                    "listing {listing_id}: {} on {}",
                    status_label(&clean.status),
                    clean.observed_on
                )
            ],
        )?;
        alerts::notify_sighting(&tx, property_id, observation_id, actor, &at)?;
        tx.commit()?;
        properties::detail_in(conn, property_id)
    })
}

/// Corrects which property a listing belongs to. The old mapping stays in the listing's history.
/// Returns the property the listing now belongs to.
pub fn move_to(
    db: &Db,
    listing_id: i64,
    to_property_id: i64,
    reason: &str,
    actor: Option<&str>,
) -> Result<PropertyDetail> {
    let reason = one_line(reason, properties::MAX_REASON_CHARS, "reason")?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let from = listing_property(&tx, listing_id)?;
        if from == to_property_id {
            return Err(Error::validation(
                "That listing already belongs to this property.",
            ));
        }
        let to = properties::load(&tx, to_property_id)?;
        if to.archived_at.is_some() {
            return Err(Error::validation(
                "Archived. Restore it first.",
            ));
        }
        tx.execute(
            "UPDATE listings SET property_id = ?1, mapped_at = ?2, mapped_by = ?3 WHERE id = ?4",
            params![to_property_id, at, actor, listing_id],
        )?;
        tx.execute(
            "INSERT INTO listing_moves(listing_id, at, profile_id, from_property_id, to_property_id, reason)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![listing_id, at, actor, from, to_property_id, reason],
        )?;
        tx.execute(
            "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
            params![
                at,
                actor,
                "listing.move",
                format!("listing {listing_id}: record {from} -> record {to_property_id}")
            ],
        )?;
        tx.commit()?;
        properties::detail_in(conn, to_property_id)
    })
}

// ---- reading ---------------------------------------------------------------------------------

fn read_listing(r: &Row) -> rusqlite::Result<Listing> {
    Ok(Listing {
        id: r.get(0)?,
        property_id: r.get(1)?,
        listing_number: r.get(2)?,
        collection_method: r.get(3)?,
        created_at: r.get(4)?,
        created_by: r.get(5)?,
        mapped_at: r.get(6)?,
        mapped_by: r.get(7)?,
    })
}

fn read_observation(r: &Row) -> rusqlite::Result<Observation> {
    let status: String = r.get(3)?;
    Ok(Observation {
        id: r.get(0)?,
        listing_id: r.get(1)?,
        observed_on: r.get(2)?,
        status_label: status_label(&status).to_string(),
        status,
        asking_price: r.get(4)?,
        source_name: r.get(5)?,
        source_url: r.get(6)?,
        note: r.get(7)?,
        collection_method: r.get(8)?,
        created_at: r.get(9)?,
        created_by: r.get(10)?,
        events: Vec::new(),
        compared_with: None,
    })
}

const OBSERVATION_COLUMNS: &str = "id, listing_id, observed_on, status, asking_price, source_name, \
     source_url, note, collection_method, created_at, created_by";

/// The listings mapped to a property, each with its observations and moves. The listing seen
/// most recently comes first.
pub(crate) fn for_property(conn: &Connection, property_id: i64) -> Result<Vec<ListingView>> {
    let mut stmt = conn.prepare(
        "SELECT id, property_id, listing_number, collection_method, created_at, created_by,
                mapped_at, mapped_by
         FROM listings WHERE property_id = ?1",
    )?;
    let listings = stmt
        .query_map([property_id], read_listing)?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut views = Vec::new();
    for listing in listings {
        let mut stmt = conn.prepare(&format!(
            "SELECT {OBSERVATION_COLUMNS} FROM listing_observations WHERE listing_id = ?1
             ORDER BY observed_on DESC, id DESC"
        ))?;
        let observations = stmt
            .query_map([listing.id], read_observation)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut stmt = conn.prepare(
            "SELECT m.id, m.at, m.profile_id, m.from_property_id, f.address, m.to_property_id, t.address, m.reason
             FROM listing_moves m
             JOIN properties f ON f.id = m.from_property_id
             JOIN properties t ON t.id = m.to_property_id
             WHERE m.listing_id = ?1 ORDER BY m.id DESC",
        )?;
        let moves = stmt
            .query_map([listing.id], |r| {
                Ok(Move {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    profile_id: r.get(2)?,
                    from_property_id: r.get(3)?,
                    from_address: r.get(4)?,
                    to_property_id: r.get(5)?,
                    to_address: r.get(6)?,
                    reason: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        views.push(ListingView {
            current: observations.first().cloned(),
            listing,
            observations,
            moves,
        });
    }
    history::classify(&mut views);
    // `current` was copied before the events were worked out, so take it from the classified list.
    for v in &mut views {
        v.current = v.observations.first().cloned();
    }
    views.sort_by(|a, b| {
        let key = |v: &ListingView| v.current.as_ref().map(|o| (o.observed_on.clone(), o.id));
        key(b).cmp(&key(a))
    });
    Ok(views)
}

/// For each property, what its most recently seen listing last looked like.
pub fn current_by_property(db: &Db) -> Result<HashMap<i64, CurrentListing>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT l.property_id, l.id, l.listing_number, o.status, o.asking_price, o.observed_on, o.source_name
             FROM listing_observations o
             JOIN listings l ON l.id = o.listing_id
             WHERE o.id = (SELECT o2.id FROM listing_observations o2 WHERE o2.listing_id = l.id
                           ORDER BY o2.observed_on DESC, o2.id DESC LIMIT 1)
             ORDER BY o.observed_on, o.id",
        )?;
        let rows = stmt.query_map([], |r| {
            let status: String = r.get(3)?;
            Ok((
                r.get::<_, i64>(0)?,
                CurrentListing {
                    listing_id: r.get(1)?,
                    listing_number: r.get(2)?,
                    status_label: status_label(&status).to_string(),
                    status,
                    asking_price: r.get(4)?,
                    observed_on: r.get(5)?,
                    source_name: r.get(6)?,
                },
            ))
        })?;
        let mut out = HashMap::new();
        // Oldest first, so the newest sighting of any of a property's listings is the one kept.
        for row in rows {
            let (property_id, current) = row?;
            out.insert(property_id, current);
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::properties::{NewProperty, PropertyInput};

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn property(db: &Db, address: &str) -> i64 {
        properties::create(
            db,
            &NewProperty {
                details: PropertyInput {
                    address: address.into(),
                    community: "gibsons".into(),
                    ..Default::default()
                },
                notes: Vec::new(),
                listings: Vec::new(),
            },
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap()
        .property
        .id
    }

    fn seen(day: &str, status: &str, price: Option<i64>) -> ObservationInput {
        ObservationInput {
            observed_on: day.into(),
            status: status.into(),
            asking_price: price,
            source_name: "Zealty".into(),
            source_url: Some("https://www.zealty.ca/property/x".into()),
            note: None,
        }
    }

    fn listing(number: Option<&str>, obs: ObservationInput) -> NewListing {
        NewListing {
            listing_number: number.map(String::from),
            observation: obs,
        }
    }

    fn message(r: Result<impl std::fmt::Debug>) -> String {
        match r {
            Err(Error::Validation(m)) => m,
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    fn count(db: &Db, sql: &str) -> i64 {
        db.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .unwrap()
    }

    #[test]
    fn a_listing_is_mapped_to_a_property_and_leaves_its_physical_details_alone() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let before = properties::detail(&db, id).unwrap().property;
        let d = add(
            &db,
            id,
            &listing(
                Some("r3164590"),
                seen("2026-12-06", "active", Some(949_000)),
            ),
            Some("p2"),
            CollectionMethod::Manual,
        )
        .unwrap();

        assert_eq!(d.listings.len(), 1);
        let l = &d.listings[0];
        assert_eq!(l.listing.property_id, id);
        assert_eq!(l.listing.listing_number.as_deref(), Some("R3164590"));
        assert_eq!(l.listing.created_by.as_deref(), Some("p2"));
        assert_eq!(l.listing.mapped_by.as_deref(), Some("p2"));
        let now = l.current.as_ref().unwrap();
        assert_eq!(
            (
                now.status.as_str(),
                now.status_label.as_str(),
                now.asking_price
            ),
            ("active", "Active", Some(949_000))
        );
        assert_eq!(now.source_name, "Zealty");
        assert_eq!(now.created_by.as_deref(), Some("p2"));
        // The property itself is exactly as it was: a listing adds no physical detail.
        assert_eq!(d.property, before);
        assert_eq!(db.audit_count("listing.create").unwrap(), 1);
    }

    #[test]
    fn the_newest_day_seen_is_the_current_state_and_older_days_are_history() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let first = add(
            &db,
            id,
            &listing(Some("R1"), seen("2026-12-03", "active", Some(949_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        let lid = first.listings[0].listing.id;
        observe(
            &db,
            lid,
            &seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        // Something seen earlier, typed in later, does not become the current state.
        let d = observe(
            &db,
            lid,
            &seen("2026-12-01", "active", Some(975_000)),
            Some("p2"),
            CollectionMethod::Manual,
        )
        .unwrap();

        let l = &d.listings[0];
        assert_eq!(l.current.as_ref().unwrap().asking_price, Some(925_000));
        let days: Vec<_> = l
            .observations
            .iter()
            .map(|o| o.observed_on.as_str())
            .collect();
        assert_eq!(days, ["2026-12-05", "2026-12-03", "2026-12-01"]);
        assert_eq!(db.audit_count("listing.observe").unwrap(), 2);
    }

    #[test]
    fn a_status_can_be_seen_without_a_price() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let d = add(
            &db,
            id,
            &listing(None, seen("2026-12-06", "withdrawn", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(d.listings[0].current.as_ref().unwrap().asking_price, None);
        assert_eq!(d.listings[0].listing.listing_number, None);
    }

    #[test]
    fn a_listing_number_belongs_to_one_listing_wherever_it_is_seen() {
        let db = db();
        let a = property(&db, "12 Test Road");
        let b = property(&db, "14 Other Road");
        add(
            &db,
            a,
            &listing(Some("R1"), seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        // The same number on another property, or in another spelling, is the same listing.
        for (to, number) in [(b, "R1"), (a, "r1"), (b, " R1 ")] {
            let m = message(add(
                &db,
                to,
                &listing(Some(number), seen("2026-12-07", "active", None)),
                None,
                CollectionMethod::Manual,
            ));
            assert!(
                m.contains("already exists") && m.contains("12 Test Road"),
                "{m}"
            );
        }
        // Listings with no number do not collide.
        add(
            &db,
            a,
            &listing(None, seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        add(
            &db,
            a,
            &listing(None, seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listings"), 3);
    }

    #[test]
    fn a_property_can_be_listed_again_and_keeps_both_listings() {
        let db = db();
        let id = property(&db, "12 Test Road");
        add(
            &db,
            id,
            &listing(Some("R1"), seen("2026-06-01", "expired", Some(1_000_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        let d = add(
            &db,
            id,
            &listing(Some("R2"), seen("2026-12-06", "active", Some(949_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(d.listings.len(), 2);
        assert_eq!(
            d.listings[0].listing.listing_number.as_deref(),
            Some("R2"),
            "the one seen most recently first"
        );
        let current = current_by_property(&db).unwrap();
        assert_eq!(current[&id].listing_number.as_deref(), Some("R2"));
        assert_eq!(current[&id].asking_price, Some(949_000));
    }

    #[test]
    fn a_wrong_mapping_is_corrected_and_the_correction_is_kept() {
        let db = db();
        let wrong = property(&db, "12 Test Road");
        let right = property(&db, "14 Other Road");
        let added = add(
            &db,
            wrong,
            &listing(Some("R1"), seen("2026-12-06", "active", Some(949_000))),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let lid = added.listings[0].listing.id;

        let moved = move_to(&db, lid, right, "Typed the wrong house.", Some("p2")).unwrap();
        assert_eq!(moved.property.id, right);
        assert_eq!(moved.listings.len(), 1);
        let l = &moved.listings[0];
        assert_eq!(l.listing.property_id, right);
        assert_eq!(l.listing.mapped_by.as_deref(), Some("p2"));
        assert_eq!(
            l.listing.created_by.as_deref(),
            Some("p1"),
            "who first recorded it does not change"
        );
        assert_eq!(
            l.observations.len(),
            1,
            "what was seen goes with the listing"
        );
        let m = &l.moves[0];
        assert_eq!(
            (m.from_address.as_str(), m.to_address.as_str()),
            ("12 Test Road", "14 Other Road")
        );
        assert_eq!(
            (m.reason.as_str(), m.profile_id.as_deref()),
            ("Typed the wrong house.", Some("p2"))
        );
        assert!(properties::detail(&db, wrong).unwrap().listings.is_empty());
        assert_eq!(db.audit_count("listing.move").unwrap(), 1);
    }

    #[test]
    fn a_listing_cannot_be_moved_to_where_it_already_is_or_to_an_archived_property() {
        let db = db();
        let a = property(&db, "12 Test Road");
        let b = property(&db, "14 Other Road");
        let lid = add(
            &db,
            a,
            &listing(Some("R1"), seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        assert!(message(move_to(&db, lid, a, "", None)).contains("already belongs"));
        properties::archive(&db, b, Some("p1"), "").unwrap();
        assert!(message(move_to(&db, lid, b, "", None)).contains("Archived"));
        assert!(matches!(
            move_to(&db, lid, 99, "", None),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            move_to(&db, 99, a, "", None),
            Err(Error::NotFound(_))
        ));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listing_moves"), 0);
    }

    #[test]
    fn an_archived_property_takes_no_new_listing_or_sighting_until_restored() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let lid = add(
            &db,
            id,
            &listing(Some("R1"), seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        properties::archive(&db, id, Some("p1"), "").unwrap();
        assert!(
            message(add(
                &db,
                id,
                &listing(None, seen("2026-12-07", "active", None)),
                None,
                CollectionMethod::Manual
            ))
            .contains("Restore")
        );
        assert!(
            message(observe(
                &db,
                lid,
                &seen("2026-12-07", "sold", None),
                None,
                CollectionMethod::Manual
            ))
            .contains("Restore")
        );
        properties::restore(&db, id, Some("p1")).unwrap();
        observe(
            &db,
            lid,
            &seen("2026-12-07", "sold", None),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
    }

    #[test]
    fn unknown_listings_are_not_found() {
        let db = db();
        assert!(matches!(
            observe(
                &db,
                99,
                &seen("2026-12-06", "active", None),
                None,
                CollectionMethod::Manual
            ),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            add(
                &db,
                99,
                &listing(None, seen("2026-12-06", "active", None)),
                None,
                CollectionMethod::Manual
            ),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn rejects_bad_listings_with_readable_messages() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let bad = |n: NewListing| message(add(&db, id, &n, None, CollectionMethod::Manual));
        let ok = || seen("2026-12-06", "active", Some(949_000));
        let with = |edit: &dyn Fn(&mut ObservationInput)| {
            let mut o = ok();
            edit(&mut o);
            listing(Some("R1"), o)
        };
        assert!(bad(listing(Some("R 1!"), ok())).contains("letters and digits"));
        assert!(bad(listing(Some(&"R".repeat(21)), ok())).contains("letters and digits"));
        assert!(bad(with(&|o| o.observed_on = "".into())).contains("Enter the day"));
        assert!(bad(with(&|o| o.observed_on = "2026-02-30".into())).contains("real date"));
        assert!(bad(with(&|o| o.observed_on = "2999-01-01".into())).contains("future"));
        assert!(bad(with(&|o| o.status = "".into())).contains("status"));
        assert!(bad(with(&|o| o.status = "for sale".into())).contains("listed status"));
        assert!(bad(with(&|o| o.asking_price = Some(0))).contains("Price"));
        assert!(bad(with(&|o| o.asking_price = Some(-5))).contains("Price"));
        assert!(bad(with(&|o| o.asking_price = Some(MAX_ASKING_PRICE + 1))).contains("Price"));
        assert!(bad(with(&|o| o.source_name = "  ".into())).contains("Enter the source"));
        assert!(bad(with(&|o| o.source_url = Some("javascript:alert(1)".into()))).contains("http"));
        assert!(
            bad(with(&|o| o.note = Some("x".repeat(MAX_NOTE_CHARS + 1))))
                .contains("characters or fewer")
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listings"), 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listing_observations"), 0);
    }

    #[test]
    fn observations_and_moves_cannot_be_changed_and_listings_cannot_be_deleted() {
        let db = db();
        let a = property(&db, "12 Test Road");
        let b = property(&db, "14 Other Road");
        let lid = add(
            &db,
            a,
            &listing(Some("R1"), seen("2026-12-06", "active", Some(1))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        move_to(&db, lid, b, "", None).unwrap();
        for sql in [
            "UPDATE listing_observations SET asking_price = 2",
            "DELETE FROM listing_observations",
            "UPDATE listing_moves SET reason = 'x'",
            "DELETE FROM listing_moves",
            "DELETE FROM listings",
        ] {
            assert!(
                db.with_conn(|c| Ok(c.execute(sql, []))).unwrap().is_err(),
                "{sql}"
            );
        }
    }

    #[test]
    fn a_status_the_database_does_not_know_is_refused_even_by_a_bug() {
        let db = db();
        let id = property(&db, "12 Test Road");
        let lid = add(
            &db,
            id,
            &listing(None, seen("2026-12-06", "active", None)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        let r = db.with_conn(|c| {
            Ok(c.execute(
                "INSERT INTO listing_observations(listing_id, observed_on, status, source_name, collection_method, created_at)
                 VALUES (?1, '2026-12-07', 'maybe', 'x', 'manual', 't')",
                [lid],
            ))
        });
        assert!(r.unwrap().is_err());
    }

    #[test]
    fn each_sighting_of_a_loaded_property_carries_its_events() {
        use crate::history::EventKind;
        let db = db();
        let id = property(&db, "12 Test Road");
        let lid = add(
            &db,
            id,
            &listing(Some("R1"), seen("2026-12-01", "active", Some(949_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        observe(
            &db,
            lid,
            &seen("2026-12-05", "active", Some(925_000)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        // Typed last, seen in between: the events are placed by the day, not by when it was typed.
        let d = observe(
            &db,
            lid,
            &seen("2026-12-03", "active", Some(949_000)),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();

        let kinds: Vec<_> = d.listings[0]
            .observations
            .iter()
            .map(|o| (o.observed_on.as_str(), o.events[0].kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("2026-12-05", EventKind::PriceCut),
                ("2026-12-03", EventKind::Unchanged),
                ("2026-12-01", EventKind::FirstSeen),
            ]
        );
        assert_eq!(
            d.listings[0].current.as_ref().unwrap().events[0].kind,
            EventKind::PriceCut,
            "the current sighting carries its events too"
        );
        // Events are read, never stored: the table holds only what was seen.
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listing_observations"), 3);
    }

    #[test]
    fn a_relisting_is_found_across_two_listings_and_survives_a_move() {
        use crate::history::EventKind;
        let db = db();
        let a = property(&db, "12 Test Road");
        let b = property(&db, "14 Other Road");
        add(
            &db,
            a,
            &listing(Some("R1"), seen("2026-06-01", "expired", Some(1_000_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        let d = add(
            &db,
            a,
            &listing(Some("R2"), seen("2026-12-06", "active", Some(949_000))),
            None,
            CollectionMethod::Manual,
        )
        .unwrap();
        let newest = &d.listings[0];
        assert_eq!(newest.listing.listing_number.as_deref(), Some("R2"));
        let e = &newest.observations[0].events[0];
        assert_eq!(e.kind, EventKind::Relisted);
        assert_eq!(e.change_dollars, Some(-51_000));

        // Moving the older listing away takes it out of this property's history: the new listing
        // is then the first thing seen here, not a relisting.
        let r1 = d.listings[1].listing.id;
        move_to(&db, r1, b, "Wrong house.", None).unwrap();
        let d = properties::detail(&db, a).unwrap();
        assert_eq!(
            d.listings[0].observations[0].events[0].kind,
            EventKind::FirstSeen
        );
        assert_eq!(
            properties::detail(&db, b).unwrap().listings[0].observations[0].events[0].kind,
            EventKind::FirstSeen
        );
    }

    #[test]
    fn labels() {
        assert_eq!(status_label("active"), "Active");
        assert_eq!(status_label("withdrawn"), "Withdrawn");
        assert_eq!(status_label("odd"), "odd");
    }
}
