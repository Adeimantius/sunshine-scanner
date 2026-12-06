//! When each profile last opened each property, and how much has changed since (ticket #16).
//!
//! A profile is a self-selected name, so "last viewed" is the last time someone using that name
//! opened the property, not a verified person. The date belongs to one profile: opening a property
//! as one profile never changes what the other sees as new.
//!
//! What counts as new to a profile is anything **recorded** after it last looked and **by someone
//! else**: a sighting, a note, or a change to the details. Its own entries are not news to it, and
//! the day a sighting was seen on a source does not matter here, so a sighting typed in late still
//! counts. A property a profile has never opened has no date, which the interface shows as new.

use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::db::Db;
use crate::error::Result;
use crate::properties;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ViewState {
    /// When the profile last opened the property. `None` if it never has.
    pub last_viewed_at: Option<String>,
    /// How many things others recorded since then.
    pub unseen: i64,
}

/// Writes the profile's view of a property into an open transaction.
pub(crate) fn record_in(
    conn: &Connection,
    profile_id: &str,
    property_id: i64,
    at: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO property_views(profile_id, property_id, viewed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(profile_id, property_id) DO UPDATE SET viewed_at = excluded.viewed_at",
        params![profile_id, property_id, at],
    )?;
    Ok(())
}

pub fn last_viewed_at(db: &Db, profile_id: &str, property_id: i64) -> Result<Option<String>> {
    db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT viewed_at FROM property_views WHERE profile_id = ?1 AND property_id = ?2",
            params![profile_id, property_id],
            |r| r.get(0),
        )
        .optional()?)
    })
}

/// Records that the profile has now opened the property, and marks that profile's unread alerts
/// about it as read, since it is looking at what they say. Returns the time recorded.
pub fn mark(db: &Db, profile_id: &str, property_id: i64) -> Result<String> {
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        properties::load(&tx, property_id)?;
        record_in(&tx, profile_id, property_id, &at)?;
        tx.execute(
            "UPDATE alerts SET read_at = ?3
             WHERE profile_id = ?1 AND property_id = ?2 AND read_at IS NULL",
            params![profile_id, property_id, at],
        )?;
        tx.commit()?;
        Ok(at.clone())
    })
}

/// For every property: when the profile last opened it and how much others recorded since.
pub fn states(db: &Db, profile_id: &str) -> Result<HashMap<i64, ViewState>> {
    db.with_conn(|c| {
        let mut stmt = c.prepare(
            "SELECT p.id, v.viewed_at,
                    (SELECT COUNT(*) FROM listing_observations o
                       JOIN listings l ON l.id = o.listing_id
                      WHERE l.property_id = p.id
                        AND o.created_at > COALESCE(v.viewed_at, '')
                        AND o.created_by IS NOT ?1)
                  + (SELECT COUNT(*) FROM property_notes n
                      WHERE n.property_id = p.id
                        AND n.created_at > COALESCE(v.viewed_at, '')
                        AND n.created_by IS NOT ?1)
                  + (SELECT COUNT(DISTINCT c.at) FROM property_changes c
                      WHERE c.property_id = p.id
                        AND c.at > COALESCE(v.viewed_at, '')
                        AND c.profile_id IS NOT ?1
                        AND c.action <> 'created')
             FROM properties p
             LEFT JOIN property_views v ON v.property_id = p.id AND v.profile_id = ?1",
        )?;
        let rows = stmt.query_map([profile_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                ViewState {
                    last_viewed_at: r.get(1)?,
                    unseen: r.get(2)?,
                },
            ))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (id, state) = row?;
            out.insert(id, state);
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::listings::{self, NewListing, ObservationInput};
    use crate::properties::{CollectionMethod, NewProperty, NoteInput, PropertyInput};

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn property(db: &Db, address: &str, by: Option<&str>) -> i64 {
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
            by,
            CollectionMethod::Manual,
        )
        .unwrap()
        .property
        .id
    }

    fn seen(day: &str, price: i64) -> ObservationInput {
        ObservationInput {
            observed_on: day.into(),
            status: "active".into(),
            asking_price: Some(price),
            source_name: "Zealty".into(),
            ..Default::default()
        }
    }

    fn state(db: &Db, profile: &str, id: i64) -> ViewState {
        states(db, profile).unwrap().remove(&id).unwrap()
    }

    #[test]
    fn a_profile_that_added_a_property_has_viewed_it_and_the_other_has_not() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let mine = state(&db, "p1", id);
        assert!(mine.last_viewed_at.is_some());
        assert_eq!(mine.unseen, 0);
        let other = state(&db, "p2", id);
        assert_eq!(
            other.last_viewed_at, None,
            "never opened by p2, shown as new"
        );
    }

    #[test]
    fn a_property_loaded_from_a_file_is_new_to_both_profiles() {
        let db = db();
        let id = property(&db, "12 Test Road", None);
        for p in ["p1", "p2"] {
            assert_eq!(state(&db, p, id).last_viewed_at, None);
        }
    }

    #[test]
    fn viewing_is_per_profile() {
        let db = db();
        let id = property(&db, "12 Test Road", None);
        let at = mark(&db, "p1", id).unwrap();
        assert_eq!(
            last_viewed_at(&db, "p1", id).unwrap().as_deref(),
            Some(at.as_str())
        );
        assert_eq!(last_viewed_at(&db, "p2", id).unwrap(), None);
    }

    #[test]
    fn what_others_record_after_a_look_is_new_and_ones_own_entries_are_not() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        mark(&db, "p1", id).unwrap();
        mark(&db, "p2", id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));

        // p2 adds a listing, a sighting and a note; p1 adds a note of its own.
        let lid = listings::add(
            &db,
            id,
            &NewListing {
                listing_number: Some("R1".into()),
                observation: seen("2026-12-01", 949_000),
            },
            Some("p2"),
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        listings::observe(
            &db,
            lid,
            &seen("2026-12-05", 925_000),
            Some("p2"),
            CollectionMethod::Manual,
        )
        .unwrap();
        properties::add_note(
            &db,
            id,
            &NoteInput {
                kind: "source_note".into(),
                body: "Looked at the page.".into(),
                ..Default::default()
            },
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();

        assert_eq!(
            state(&db, "p1", id).unseen,
            2,
            "p2's two sightings, not p1's own note"
        );
        assert_eq!(
            state(&db, "p2", id).unseen,
            1,
            "p1's note, not p2's own sightings"
        );

        mark(&db, "p1", id).unwrap();
        assert_eq!(state(&db, "p1", id).unseen, 0);
        assert_eq!(
            state(&db, "p2", id).unseen,
            1,
            "p1 looking does not change what p2 has seen"
        );
    }

    #[test]
    fn a_sighting_typed_in_late_still_counts_because_it_is_when_it_was_recorded_that_matters() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = listings::add(
            &db,
            id,
            &NewListing {
                listing_number: None,
                observation: seen("2026-12-05", 925_000),
            },
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings[0]
            .listing
            .id;
        mark(&db, "p2", id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        listings::observe(
            &db,
            lid,
            &seen("2026-11-01", 999_000),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(state(&db, "p2", id).unseen, 1);
    }

    #[test]
    fn several_details_changed_in_one_edit_count_once() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        mark(&db, "p2", id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut input = PropertyInput::from(&properties::detail(&db, id).unwrap().property);
        input.bedrooms = Some(4);
        input.bathrooms = Some(2.0);
        properties::update(&db, id, &input, Some("p1")).unwrap();
        assert_eq!(state(&db, "p2", id).unseen, 1);
    }

    #[test]
    fn viewing_an_unknown_property_is_not_found() {
        let db = db();
        assert!(matches!(mark(&db, "p1", 99), Err(Error::NotFound(_))));
    }
}
