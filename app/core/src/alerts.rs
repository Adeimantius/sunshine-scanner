//! Alerts about tracked properties, kept in a queue in the local database (ticket #16).
//!
//! Nothing is sent anywhere. An alert is a row that waits in one profile's queue until that profile
//! reads or dismisses it. A profile is a self-selected name, not a verified identity.
//!
//! * **Who is alerted.** Every profile except the one that made the change, so the person who
//!   typed a sighting is not told about it. A change that came from a file or a feed has no
//!   profile and alerts all of them.
//! * **What alerts.** A property being added, and a *current* sighting that shows a listing added,
//!   a price cut or raised, a status change, a relisting, or a listing after a sale (see
//!   `history`). A sighting for an older day than one already seen is history, not news, so it
//!   does not alert.
//! * **Rules belong to a profile.** Each profile has defaults for every alert type, and can treat
//!   any one property differently: use the defaults, choose its own types, or turn it off. A type
//!   or a default with no saved choice is on, so a type added later is on until it is turned off.
//! * **One alert per sighting.** A sighting that cut the price and changed the status is one alert
//!   that names both, and the same sighting never alerts the same profile twice.
//! * **Honest about what it knows.** An alert keeps a snapshot of the sighting as it looked, with
//!   who recorded it and the day it was seen, and flags it as old when that day is more than
//!   [`STALE_AFTER_DAYS`] days back. It never says a change is confirmed, because every sighting
//!   is what a person or a feed saw on a day.

use std::collections::{BTreeMap, HashSet};

use chrono::{NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::Db;
use crate::error::{Error, Result};
use crate::history::EventKind;
use crate::listings;
use crate::market;
use crate::properties;

/// A sighting seen longer ago than this is flagged as old in its alert. This is the app's own
/// choice for a listing that can change daily; the benchmark data's 90 days (PRD 6.8) is too long.
pub const STALE_AFTER_DAYS: i64 = 14;

/// The time zone a "day" is read in, as everywhere in the app.
const ZONE: &str = "America/Vancouver";

/// How many alerts the inbox returns.
const INBOX_LIMIT: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct KindInfo {
    pub id: &'static str,
    /// The name the interface uses, a few words.
    pub label: &'static str,
    /// One short line saying when it alerts.
    pub help: &'static str,
    /// False for a type that cannot be set for one property, because there is no property yet.
    pub per_property: bool,
}

pub const KINDS: [KindInfo; 7] = [
    KindInfo {
        id: "new_property",
        label: "New property",
        help: "A property is added.",
        per_property: false,
    },
    KindInfo {
        id: "listing_added",
        label: "Listing added",
        help: "A listing is added to a property.",
        per_property: true,
    },
    KindInfo {
        id: "price_cut",
        label: "Price cut",
        help: "The asking price goes down.",
        per_property: true,
    },
    KindInfo {
        id: "price_raised",
        label: "Price raised",
        help: "The asking price goes up.",
        per_property: true,
    },
    KindInfo {
        id: "status_changed",
        label: "Status change",
        help: "Active, pending, sold or another status changes.",
        per_property: true,
    },
    KindInfo {
        id: "relisted",
        label: "Relisted",
        help: "A listing follows one that expired, was cancelled or withdrawn.",
        per_property: true,
    },
    KindInfo {
        id: "listed_after_sale",
        label: "Listed after sale",
        help: "A listing follows one that sold.",
        per_property: true,
    },
];

fn kind_info(id: &str) -> Option<&'static KindInfo> {
    KINDS.iter().find(|k| k.id == id)
}

fn kind_label(id: &str) -> String {
    kind_info(id).map(|k| k.label).unwrap_or(id).to_string()
}

/// The alert type a sighting's event belongs to, if it is one that alerts. A first sighting alerts
/// as a listing added: it is only ever the first of a *current* sighting on a property that
/// already existed, since a new property alerts as a new property.
pub fn alert_kind(event: EventKind) -> Option<&'static str> {
    match event {
        EventKind::FirstSeen | EventKind::NewListing => Some("listing_added"),
        EventKind::Relisted => Some("relisted"),
        EventKind::ListedAfterSale => Some("listed_after_sale"),
        EventKind::PriceCut => Some("price_cut"),
        EventKind::PriceRaised => Some("price_raised"),
        EventKind::StatusChanged => Some("status_changed"),
        EventKind::PriceShown
        | EventKind::PriceBlank
        | EventKind::SourcesDiffer
        | EventKind::Unchanged => None,
    }
}

// ---- rules -----------------------------------------------------------------------------------

fn default_on(conn: &Connection, profile_id: &str, kind: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT enabled FROM alert_rules WHERE profile_id = ?1 AND property_id = 0 AND kind = ?2",
            params![profile_id, kind],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|v| v != 0)
        .unwrap_or(true))
}

/// Whether the profile wants an alert when a property is added in this region. No saved choice
/// is on.
fn region_on(conn: &Connection, profile_id: &str, community: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT enabled FROM alert_regions WHERE profile_id = ?1 AND community = ?2",
            params![profile_id, community],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|v| v != 0)
        .unwrap_or(true))
}

fn property_mode(conn: &Connection, profile_id: &str, property_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT mode FROM alert_property_modes WHERE profile_id = ?1 AND property_id = ?2",
            params![profile_id, property_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Whether the profile wants an alert of this type about this property.
fn wanted(conn: &Connection, profile_id: &str, property_id: i64, kind: &str) -> Result<bool> {
    match property_mode(conn, profile_id, property_id)?.as_deref() {
        Some("off") => Ok(false),
        Some("custom") => {
            let own = conn
                .query_row(
                    "SELECT enabled FROM alert_rules
                     WHERE profile_id = ?1 AND property_id = ?2 AND kind = ?3",
                    params![profile_id, property_id, kind],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            match own {
                Some(v) => Ok(v != 0),
                None => default_on(conn, profile_id, kind),
            }
        }
        _ => default_on(conn, profile_id, kind),
    }
}

// ---- making alerts ---------------------------------------------------------------------------

/// The profiles to tell about something `actor` did: everyone else, or everyone when it came from
/// a file or a feed.
fn recipients(conn: &Connection, actor: Option<&str>) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT id FROM profiles WHERE (?1 IS NULL OR id <> ?1) ORDER BY id")?;
    let rows = stmt.query_map(params![actor], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// Queues a "new property" alert for each profile that wants one. Called inside the transaction
/// that adds the property.
pub(crate) fn notify_new_property(
    conn: &Connection,
    property_id: i64,
    actor: Option<&str>,
    at: &str,
) -> Result<()> {
    let community: String = conn.query_row(
        "SELECT community FROM properties WHERE id = ?1",
        [property_id],
        |r| r.get(0),
    )?;
    for profile in recipients(conn, actor)? {
        // On for the type, and on for the region the property is in.
        if !default_on(conn, &profile, "new_property")? || !region_on(conn, &profile, &community)? {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO alerts(profile_id, property_id, kinds, caused_by, created_at)
             VALUES (?1, ?2, 'new_property', ?3, ?4)",
            params![profile, property_id, actor, at],
        )?;
    }
    Ok(())
}

/// Queues alerts for a sighting that was just saved, for each profile whose rules want it. Called
/// inside the transaction that saves it. Does nothing unless the sighting is now the listing's
/// current state, and the same sighting never alerts the same profile twice.
pub(crate) fn notify_sighting(
    conn: &Connection,
    property_id: i64,
    observation_id: i64,
    actor: Option<&str>,
    at: &str,
) -> Result<()> {
    let views = listings::for_property(conn, property_id)?;
    let found = views.iter().find_map(|v| {
        v.observations
            .iter()
            .find(|o| o.id == observation_id)
            .map(|o| (v, o))
    });
    let Some((view, observation)) = found else {
        return Ok(());
    };
    if view.current.as_ref().map(|c| c.id) != Some(observation_id) {
        return Ok(());
    }

    let mut triggered: Vec<&'static str> = Vec::new();
    for event in &observation.events {
        if let Some(kind) = alert_kind(event.kind) {
            if !triggered.contains(&kind) {
                triggered.push(kind);
            }
        }
    }
    if triggered.is_empty() {
        return Ok(());
    }
    let snapshot = serde_json::to_string(observation)
        .map_err(|e| Error::Internal(format!("could not keep the sighting with its alert: {e}")))?;

    for profile in recipients(conn, actor)? {
        let mut on = Vec::new();
        for kind in &triggered {
            if wanted(conn, &profile, property_id, kind)? {
                on.push(*kind);
            }
        }
        if on.is_empty() {
            continue;
        }
        conn.execute(
            "INSERT OR IGNORE INTO alerts(profile_id, property_id, kinds, observation_id, snapshot,
                                          caused_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                profile,
                property_id,
                on.join(","),
                observation_id,
                snapshot,
                actor,
                at
            ],
        )?;
    }
    Ok(())
}

// ---- reading the queue -----------------------------------------------------------------------

/// One sighting's alert: what it said when it was made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertEntry {
    pub id: i64,
    pub kinds: Vec<String>,
    pub kind_labels: Vec<String>,
    /// The self-selected profile that made the change, not a verified identity. `None` for a file
    /// or a feed.
    pub caused_by: Option<String>,
    pub created_at: String,
    pub read_at: Option<String>,
    pub dismissed_at: Option<String>,
    /// The sighting as it looked when the alert was made, with its events. `None` for a new
    /// property.
    pub observation: Option<Value>,
    /// True when the sighting was seen more than [`STALE_AFTER_DAYS`] days before now.
    pub stale: bool,
}

/// What the inbox lists. With the profile's frequency set to `each` it is one alert. Set to
/// `daily` it is a summary of every alert about one property on one Vancouver day, made from the
/// same alerts when the inbox is read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertItem {
    /// The newest entry's id.
    pub id: i64,
    /// Every entry's id, newest first. Reading or dismissing the item does this to all of them.
    pub ids: Vec<i64>,
    pub property_id: i64,
    pub address: String,
    pub community_name: String,
    pub archived: bool,
    /// The Vancouver day of the newest entry.
    pub day: String,
    /// Every type any entry triggered, in the order they happened.
    pub kinds: Vec<String>,
    pub kind_labels: Vec<String>,
    /// When the newest entry was made.
    pub created_at: String,
    /// `None` while any entry is unread.
    pub read_at: Option<String>,
    /// Set only when every entry is dismissed.
    pub dismissed_at: Option<String>,
    /// Newest first. One entry unless the profile asked for a daily summary.
    pub entries: Vec<AlertEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Inbox {
    /// Items neither read nor dismissed, as the profile sees them: a summary counts once.
    pub unread: i64,
    /// `each` or `daily`.
    pub frequency: String,
    /// Newest first.
    pub alerts: Vec<AlertItem>,
}

pub(crate) fn is_stale(observed_on: &str, today: NaiveDate) -> bool {
    NaiveDate::parse_from_str(observed_on, "%Y-%m-%d")
        .map(|day| (today - day).num_days() > STALE_AFTER_DAYS)
        .unwrap_or(false)
}

/// The day an alert was made, in Vancouver, as `YYYY-MM-DD`. A time that cannot be read falls
/// back to its own date, which is at worst a day out.
pub(crate) fn day_of(created_at: &str) -> String {
    created_at
        .parse::<jiff::Timestamp>()
        .ok()
        .and_then(|t| t.in_tz(ZONE).ok())
        .map(|z| z.date().to_string())
        .unwrap_or_else(|| created_at.chars().take(10).collect())
}

fn frequency_in(conn: &Connection, profile_id: &str) -> Result<String> {
    Ok(conn
        .query_row(
            "SELECT frequency FROM alert_profile_settings WHERE profile_id = ?1",
            [profile_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "each".into()))
}

/// How many items in the inbox are unread, counting a daily summary once.
pub fn unread_count(db: &Db, profile_id: &str) -> Result<i64> {
    db.with_conn(|c| {
        let daily = frequency_in(c, profile_id)? == "daily";
        let mut stmt = c.prepare(
            "SELECT property_id, created_at FROM alerts
             WHERE profile_id = ?1 AND read_at IS NULL AND dismissed_at IS NULL",
        )?;
        let rows = stmt
            .query_map([profile_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if !daily {
            return Ok(rows.len() as i64);
        }
        let items: HashSet<(i64, String)> = rows
            .into_iter()
            .map(|(property, at)| (property, day_of(&at)))
            .collect();
        Ok(items.len() as i64)
    })
}

/// What a property looks like to the inbox, taken from its newest alert.
struct Head {
    property_id: i64,
    address: String,
    community_name: String,
    archived: bool,
}

/// The profile's alerts, newest first. Dismissed ones are left out unless asked for. With a daily
/// frequency, alerts about one property on one Vancouver day are one item.
pub fn inbox(db: &Db, profile_id: &str, include_dismissed: bool) -> Result<Inbox> {
    let today = Utc::now().date_naive();
    let unread = unread_count(db, profile_id)?;
    let (frequency, rows) = db.with_conn(|c| {
        let frequency = frequency_in(c, profile_id)?;
        let mut stmt = c.prepare(&format!(
            "SELECT a.id, a.property_id, p.address, p.community, p.archived_at IS NOT NULL,
                    a.kinds, a.caused_by, a.created_at, a.read_at, a.dismissed_at, a.snapshot
             FROM alerts a JOIN properties p ON p.id = a.property_id
             WHERE a.profile_id = ?1 {}
             ORDER BY a.id DESC LIMIT ?2",
            if include_dismissed {
                ""
            } else {
                "AND a.dismissed_at IS NULL"
            }
        ))?;
        let rows = stmt.query_map(params![profile_id, INBOX_LIMIT], |r| {
            let community: String = r.get(3)?;
            let kinds: String = r.get(5)?;
            let snapshot: Option<String> = r.get(10)?;
            let observation: Option<Value> = snapshot.and_then(|s| serde_json::from_str(&s).ok());
            let stale = observation
                .as_ref()
                .and_then(|o| o.get("observed_on"))
                .and_then(Value::as_str)
                .map(|day| is_stale(day, today))
                .unwrap_or(false);
            let kinds: Vec<String> = kinds.split(',').map(String::from).collect();
            let head = Head {
                property_id: r.get(1)?,
                address: r.get(2)?,
                community_name: market::community(&community)
                    .map(|c| c.name.to_string())
                    .unwrap_or(community),
                archived: r.get(4)?,
            };
            let entry = AlertEntry {
                id: r.get(0)?,
                kind_labels: kinds.iter().map(|k| kind_label(k)).collect(),
                kinds,
                caused_by: r.get(6)?,
                created_at: r.get(7)?,
                read_at: r.get(8)?,
                dismissed_at: r.get(9)?,
                observation,
                stale,
            };
            Ok((head, entry))
        })?;
        Ok((frequency, rows.collect::<std::result::Result<Vec<_>, _>>()?))
    })?;

    // Newest first, so the first entry of an item is its newest and the item sits where its
    // newest entry would.
    let daily = frequency == "daily";
    let mut alerts: Vec<AlertItem> = Vec::new();
    for (head, entry) in rows {
        let day = day_of(&entry.created_at);
        let same = alerts
            .iter_mut()
            .find(|a| daily && a.property_id == head.property_id && a.day == day);
        match same {
            Some(item) => item.entries.push(entry),
            None => alerts.push(AlertItem {
                id: entry.id,
                ids: Vec::new(),
                property_id: head.property_id,
                address: head.address,
                community_name: head.community_name,
                archived: head.archived,
                day,
                kinds: Vec::new(),
                kind_labels: Vec::new(),
                created_at: entry.created_at.clone(),
                read_at: None,
                dismissed_at: None,
                entries: vec![entry],
            }),
        }
    }
    for item in &mut alerts {
        item.ids = item.entries.iter().map(|e| e.id).collect();
        // In the order they happened, each type once.
        for entry in item.entries.iter().rev() {
            for (kind, label) in entry.kinds.iter().zip(&entry.kind_labels) {
                if !item.kinds.contains(kind) {
                    item.kinds.push(kind.clone());
                    item.kind_labels.push(label.clone());
                }
            }
        }
        let any_unread = item
            .entries
            .iter()
            .any(|e| e.read_at.is_none() && e.dismissed_at.is_none());
        item.read_at = if any_unread {
            None
        } else {
            item.entries.iter().filter_map(|e| e.read_at.clone()).max()
        };
        item.dismissed_at = if item.entries.iter().all(|e| e.dismissed_at.is_some()) {
            item.entries
                .iter()
                .filter_map(|e| e.dismissed_at.clone())
                .max()
        } else {
            None
        };
    }
    Ok(Inbox {
        unread,
        frequency,
        alerts,
    })
}

/// Reads or dismisses each alert named, all or none. An alert that is not this profile's is the
/// same as none: it is not the profile's to touch.
fn touch_many(db: &Db, profile_id: &str, ids: &[i64], dismiss: bool) -> Result<()> {
    if ids.is_empty() {
        return Err(Error::validation("Choose an alert."));
    }
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for id in ids {
            let changed = if dismiss {
                tx.execute(
                    "UPDATE alerts SET dismissed_at = COALESCE(dismissed_at, ?3),
                                       read_at = COALESCE(read_at, ?3)
                     WHERE id = ?1 AND profile_id = ?2",
                    params![id, profile_id, at],
                )?
            } else {
                tx.execute(
                    "UPDATE alerts SET read_at = COALESCE(read_at, ?3)
                     WHERE id = ?1 AND profile_id = ?2",
                    params![id, profile_id, at],
                )?
            };
            if changed == 0 {
                return Err(Error::NotFound(
                    "There is no alert with that number.".into(),
                ));
            }
        }
        tx.commit()?;
        Ok(())
    })
}

pub fn mark_read(db: &Db, profile_id: &str, id: i64) -> Result<()> {
    touch_many(db, profile_id, &[id], false)
}

pub fn dismiss(db: &Db, profile_id: &str, id: i64) -> Result<()> {
    touch_many(db, profile_id, &[id], true)
}

/// Reads every alert named, as when a daily summary is read.
pub fn mark_read_many(db: &Db, profile_id: &str, ids: &[i64]) -> Result<()> {
    touch_many(db, profile_id, ids, false)
}

/// Dismisses every alert named, as when a daily summary is dismissed.
pub fn dismiss_many(db: &Db, profile_id: &str, ids: &[i64]) -> Result<()> {
    touch_many(db, profile_id, ids, true)
}

/// Marks every unread alert of the profile as read. Returns how many.
pub fn mark_all_read(db: &Db, profile_id: &str) -> Result<usize> {
    let at = Utc::now().to_rfc3339();
    db.with_conn(|c| {
        Ok(c.execute(
            "UPDATE alerts SET read_at = ?2
             WHERE profile_id = ?1 AND read_at IS NULL AND dismissed_at IS NULL",
            params![profile_id, at],
        )?)
    })
}

// ---- settings --------------------------------------------------------------------------------

/// How one profile treats one property.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PropertySetting {
    pub property_id: i64,
    pub address: String,
    pub community_name: String,
    /// `default` (use the profile's defaults), `custom` (this property's own choices) or `off`.
    pub mode: String,
    /// What this profile gets for each per-property type, however the mode arrives at it.
    pub effective: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Settings {
    pub kinds: Vec<KindInfo>,
    /// The profile's defaults for every type, including a new property.
    pub defaults: BTreeMap<String, bool>,
    /// `each` (every change is its own alert) or `daily` (one summary per property per day).
    pub frequency: String,
    /// Where a new property has to be to alert, one entry per region. Used only while the new
    /// property type is on.
    pub regions: Vec<RegionSetting>,
    /// Properties not archived, by address.
    pub properties: Vec<PropertySetting>,
}

/// A region a new property can alert for: one of the communities in `market::COMMUNITIES`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RegionSetting {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DefaultsInput {
    pub rules: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RegionsInput {
    pub rules: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FrequencyInput {
    pub frequency: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PropertyRulesInput {
    pub mode: String,
    #[serde(default)]
    pub rules: Option<BTreeMap<String, bool>>,
}

pub fn settings(db: &Db, profile_id: &str) -> Result<Settings> {
    db.with_conn(|c| {
        let mut defaults = BTreeMap::new();
        for k in &KINDS {
            defaults.insert(k.id.to_string(), default_on(c, profile_id, k.id)?);
        }
        let mut stmt = c.prepare(
            "SELECT id, address, community FROM properties
             WHERE archived_at IS NULL ORDER BY address COLLATE NOCASE, id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut properties = Vec::new();
        for (id, address, community) in rows {
            let mode = property_mode(c, profile_id, id)?.unwrap_or_else(|| "default".into());
            let mut effective = BTreeMap::new();
            for k in KINDS.iter().filter(|k| k.per_property) {
                effective.insert(k.id.to_string(), wanted(c, profile_id, id, k.id)?);
            }
            properties.push(PropertySetting {
                property_id: id,
                address,
                community_name: market::community(&community)
                    .map(|c| c.name.to_string())
                    .unwrap_or(community),
                mode,
                effective,
            });
        }
        let mut regions = Vec::new();
        for community in &market::COMMUNITIES {
            regions.push(RegionSetting {
                id: community.id.to_string(),
                name: community.name.to_string(),
                enabled: region_on(c, profile_id, community.id)?,
            });
        }
        Ok(Settings {
            kinds: KINDS.to_vec(),
            defaults,
            frequency: frequency_in(c, profile_id)?,
            regions,
            properties,
        })
    })
}

fn audit(conn: &Connection, at: &str, profile_id: &str, action: &str, detail: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
        params![at, profile_id, action, detail],
    )?;
    Ok(())
}

fn on_off(rules: &BTreeMap<String, bool>) -> String {
    rules
        .iter()
        .map(|(k, v)| format!("{k}={}", if *v { "on" } else { "off" }))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Sets the profile's defaults for the alert types named. Types not named keep their setting.
pub fn set_defaults(db: &Db, profile_id: &str, input: &DefaultsInput) -> Result<()> {
    if input.rules.is_empty() {
        return Err(Error::validation("Choose which changes to hear about."));
    }
    for kind in input.rules.keys() {
        if kind_info(kind).is_none() {
            return Err(Error::validation("That is not a kind of alert."));
        }
    }
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for (kind, enabled) in &input.rules {
            tx.execute(
                "INSERT INTO alert_rules(profile_id, property_id, kind, enabled) VALUES (?1, 0, ?2, ?3)
                 ON CONFLICT(profile_id, property_id, kind) DO UPDATE SET enabled = excluded.enabled",
                params![profile_id, kind, *enabled as i64],
            )?;
        }
        audit(&tx, &at, profile_id, "alerts.defaults", &on_off(&input.rules))?;
        tx.commit()?;
        Ok(())
    })
}

/// Sets whether the profile hears about each alert as it happens or as one summary per property
/// per day. The alerts themselves are the same either way, so this can be changed back at any time.
pub fn set_frequency(db: &Db, profile_id: &str, input: &FrequencyInput) -> Result<()> {
    if !matches!(input.frequency.as_str(), "each" | "daily") {
        return Err(Error::validation("Choose each change or a daily summary."));
    }
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO alert_profile_settings(profile_id, frequency) VALUES (?1, ?2)
             ON CONFLICT(profile_id) DO UPDATE SET frequency = excluded.frequency",
            params![profile_id, input.frequency],
        )?;
        audit(&tx, &at, profile_id, "alerts.frequency", &input.frequency)?;
        tx.commit()?;
        Ok(())
    })
}

/// Sets the regions the profile wants new-property alerts for. Regions not named keep their
/// setting.
pub fn set_regions(db: &Db, profile_id: &str, input: &RegionsInput) -> Result<()> {
    if input.rules.is_empty() {
        return Err(Error::validation("Choose which regions to hear about."));
    }
    for region in input.rules.keys() {
        if market::community(region).is_none() {
            return Err(Error::validation("That is not a region."));
        }
    }
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for (region, enabled) in &input.rules {
            tx.execute(
                "INSERT INTO alert_regions(profile_id, community, enabled) VALUES (?1, ?2, ?3)
                 ON CONFLICT(profile_id, community) DO UPDATE SET enabled = excluded.enabled",
                params![profile_id, region, *enabled as i64],
            )?;
        }
        audit(
            &tx,
            &at,
            profile_id,
            "alerts.regions",
            &on_off(&input.rules),
        )?;
        tx.commit()?;
        Ok(())
    })
}

/// Sets how the profile treats one property: its defaults, its own choices, or no alerts at all.
pub fn set_property(
    db: &Db,
    profile_id: &str,
    property_id: i64,
    input: &PropertyRulesInput,
) -> Result<()> {
    let mode = input.mode.as_str();
    if !matches!(mode, "default" | "custom" | "off") {
        return Err(Error::validation("Choose default, custom or off."));
    }
    let rules = match (mode, &input.rules) {
        ("custom", Some(rules)) if !rules.is_empty() => Some(rules),
        ("custom", _) => {
            return Err(Error::validation("Choose which changes to hear about."));
        }
        _ => None,
    };
    if let Some(rules) = rules {
        for kind in rules.keys() {
            if !kind_info(kind).is_some_and(|k| k.per_property) {
                return Err(Error::validation(
                    "That is not a kind of alert a property can have.",
                ));
            }
        }
    }
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let property = properties::load(&tx, property_id)?;
        tx.execute(
            "DELETE FROM alert_rules WHERE profile_id = ?1 AND property_id = ?2",
            params![profile_id, property_id],
        )?;
        tx.execute(
            "DELETE FROM alert_property_modes WHERE profile_id = ?1 AND property_id = ?2",
            params![profile_id, property_id],
        )?;
        if mode != "default" {
            tx.execute(
                "INSERT INTO alert_property_modes(profile_id, property_id, mode) VALUES (?1, ?2, ?3)",
                params![profile_id, property_id, mode],
            )?;
        }
        if let Some(rules) = rules {
            for (kind, enabled) in rules {
                tx.execute(
                    "INSERT INTO alert_rules(profile_id, property_id, kind, enabled)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![profile_id, property_id, kind, *enabled as i64],
                )?;
            }
        }
        let detail = match rules {
            Some(rules) => format!("record {property_id} ({}): custom: {}", property.address, on_off(rules)),
            None => format!("record {property_id} ({}): {mode}", property.address),
        };
        audit(&tx, &at, profile_id, "alerts.property", &detail)?;
        tx.commit()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listings::{NewListing, ObservationInput};
    use crate::properties::{CollectionMethod, NewProperty, PropertyInput};
    use crate::viewed;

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

    fn seen(day: &str, status: &str, price: Option<i64>) -> ObservationInput {
        ObservationInput {
            observed_on: day.into(),
            status: status.into(),
            asking_price: price,
            source_name: "Zealty".into(),
            ..Default::default()
        }
    }

    fn list(db: &Db, id: i64, number: Option<&str>, o: ObservationInput, by: Option<&str>) -> i64 {
        listings::add(
            db,
            id,
            &NewListing {
                listing_number: number.map(String::from),
                observation: o,
            },
            by,
            CollectionMethod::Manual,
        )
        .unwrap()
        .listings
        .iter()
        .map(|l| l.listing.id)
        .max()
        .unwrap()
    }

    fn observe(db: &Db, lid: i64, o: ObservationInput, by: Option<&str>) {
        listings::observe(db, lid, &o, by, CollectionMethod::Manual).unwrap();
    }

    fn kinds_of(db: &Db, profile: &str) -> Vec<Vec<String>> {
        inbox(db, profile, true)
            .unwrap()
            .alerts
            .into_iter()
            .rev()
            .map(|a| a.kinds)
            .collect()
    }

    fn rules(pairs: &[(&str, bool)]) -> BTreeMap<String, bool> {
        pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
    }

    fn count(db: &Db, sql: &str) -> i64 {
        db.with_conn(|c| Ok(c.query_row(sql, [], |r| r.get(0))?))
            .unwrap()
    }

    #[test]
    fn a_new_property_alerts_the_other_profile_and_not_the_one_who_added_it() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        assert!(inbox(&db, "p1", true).unwrap().alerts.is_empty());
        let other = inbox(&db, "p2", false).unwrap();
        assert_eq!(other.unread, 1);
        let a = &other.alerts[0];
        assert_eq!(
            (
                a.property_id,
                a.kinds.clone(),
                a.entries[0].caused_by.as_deref()
            ),
            (id, vec!["new_property".to_string()], Some("p1"))
        );
        assert_eq!(a.kind_labels, ["New property"]);
        assert_eq!(a.address, "12 Test Road");
        assert_eq!(a.community_name, "Gibsons, BC");
        assert!(a.entries[0].observation.is_none());
    }

    #[test]
    fn a_property_from_a_file_alerts_both_profiles() {
        let db = db();
        property(&db, "12 Test Road", None);
        for p in ["p1", "p2"] {
            assert_eq!(inbox(&db, p, false).unwrap().unread, 1, "{p}");
        }
    }

    #[test]
    fn a_property_added_with_a_listing_is_one_new_property_alert_and_not_a_listing_alert() {
        let db = db();
        properties::create(
            &db,
            &NewProperty {
                details: PropertyInput {
                    address: "12 Test Road".into(),
                    community: "gibsons".into(),
                    ..Default::default()
                },
                notes: Vec::new(),
                listings: vec![NewListing {
                    listing_number: Some("R1".into()),
                    observation: seen("2026-12-01", "active", Some(949_000)),
                }],
            },
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(kinds_of(&db, "p2"), [["new_property"]]);
    }

    #[test]
    fn a_price_cut_alerts_the_other_profile_with_the_sighting_kept_as_it_looked() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );

        assert_eq!(
            kinds_of(&db, "p2"),
            [
                vec!["new_property"],
                vec!["listing_added"],
                vec!["price_cut"]
            ]
        );
        assert!(
            inbox(&db, "p1", true).unwrap().alerts.is_empty(),
            "the one who typed it is not told"
        );

        let cut = &inbox(&db, "p2", false).unwrap().alerts[0];
        let o = cut.entries[0].observation.as_ref().unwrap();
        assert_eq!(o["observed_on"], "2026-12-05");
        assert_eq!(o["asking_price"], 925_000);
        assert_eq!(o["source_name"], "Zealty");
        assert_eq!(o["events"][0]["kind"], "price_cut");
        assert_eq!(o["events"][0]["change_dollars"], -24_000);
        assert_eq!(o["compared_with"]["observed_on"], "2026-12-01");
        assert_eq!(cut.entries[0].caused_by.as_deref(), Some("p1"));
    }

    #[test]
    fn a_status_change_and_a_price_change_together_are_one_alert_naming_both() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "pending", Some(925_000)),
            Some("p1"),
        );
        let newest = &inbox(&db, "p2", false).unwrap().alerts[0];
        // In the order the sighting's events came.
        assert_eq!(
            newest.kinds,
            ["status_changed", "price_cut"].map(String::from)
        );
        assert_eq!(newest.kind_labels, ["Status change", "Price cut"]);
    }

    #[test]
    fn what_is_not_news_does_not_alert() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-11-20", "active", Some(925_000)),
            Some("p1"),
        );
        let before = count(&db, "SELECT COUNT(*) FROM alerts");
        // Seen again, unchanged.
        observe(
            &db,
            lid,
            seen("2026-11-21", "active", Some(925_000)),
            Some("p1"),
        );
        // A price that went blank and one that came back: no direction, so no alert.
        observe(&db, lid, seen("2026-11-22", "active", None), Some("p1"));
        observe(
            &db,
            lid,
            seen("2026-11-23", "active", Some(925_000)),
            Some("p1"),
        );
        // An older day typed in late is history, not a change to how the listing looks now.
        observe(
            &db,
            lid,
            seen("2026-11-01", "active", Some(999_000)),
            Some("p1"),
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alerts"), before);
    }

    #[test]
    fn two_sources_that_disagree_on_one_day_do_not_alert() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-05", "active", Some(949_000)),
            Some("p1"),
        );
        let before = count(&db, "SELECT COUNT(*) FROM alerts");
        let mut other = seen("2026-12-05", "active", Some(925_000));
        other.source_name = "REW".into();
        observe(&db, lid, other, Some("p1"));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alerts"), before);
    }

    #[test]
    fn a_relisting_and_a_listing_after_a_sale_alert_as_themselves() {
        let db = db();
        let a = property(&db, "12 Test Road", Some("p1"));
        list(
            &db,
            a,
            Some("R1"),
            seen("2026-06-01", "expired", Some(1_000_000)),
            Some("p1"),
        );
        list(
            &db,
            a,
            Some("R2"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        let b = property(&db, "14 Other Road", Some("p1"));
        list(
            &db,
            b,
            Some("R3"),
            seen("2020-06-01", "sold", Some(700_000)),
            Some("p1"),
        );
        list(
            &db,
            b,
            Some("R4"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        let kinds = kinds_of(&db, "p2");
        assert!(kinds.contains(&vec!["relisted".to_string()]), "{kinds:?}");
        assert!(
            kinds.contains(&vec!["listed_after_sale".to_string()]),
            "{kinds:?}"
        );
    }

    #[test]
    fn the_same_sighting_never_alerts_the_same_profile_twice() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );
        let before = count(&db, "SELECT COUNT(*) FROM alerts");
        let obs: i64 = count(&db, "SELECT MAX(id) FROM listing_observations");
        db.with_conn(|c| notify_sighting(c, id, obs, Some("p1"), "t"))
            .unwrap();
        db.with_conn(|c| notify_sighting(c, id, obs, Some("p1"), "t"))
            .unwrap();
        db.with_conn(|c| notify_new_property(c, id, Some("p1"), "t"))
            .unwrap();
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alerts"), before);
    }

    #[test]
    fn a_feed_sighting_with_no_profile_alerts_everyone() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            None,
        );
        observe(&db, lid, seen("2026-12-05", "active", Some(925_000)), None);
        assert!(kinds_of(&db, "p1").contains(&vec!["price_cut".to_string()]));
        assert!(kinds_of(&db, "p2").contains(&vec!["price_cut".to_string()]));
        assert_eq!(
            inbox(&db, "p1", false).unwrap().alerts[0].entries[0].caused_by,
            None
        );
    }

    #[test]
    fn settings_default_to_everything_on() {
        let db = db();
        let s = settings(&db, "p1").unwrap();
        assert_eq!(s.kinds.len(), 7);
        assert!(s.defaults.values().all(|on| *on));
        assert_eq!(s.defaults.len(), 7);
    }

    #[test]
    fn a_profile_can_turn_off_a_type_and_the_other_profile_is_unaffected() {
        let db = db();
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("price_cut", false)]),
            },
        )
        .unwrap();
        assert!(!settings(&db, "p2").unwrap().defaults["price_cut"]);
        assert!(settings(&db, "p1").unwrap().defaults["price_cut"]);

        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "pending", Some(925_000)),
            Some("p1"),
        );
        // p2 gets the status change but not the price cut that came with it.
        let newest = &inbox(&db, "p2", false).unwrap().alerts[0];
        assert_eq!(newest.kinds, ["status_changed"].map(String::from));

        // p1 would have been told of p2's changes, and p2's choice did not touch p1's rules.
        let lid2 = list(
            &db,
            id,
            Some("R2"),
            seen("2026-12-06", "active", Some(900_000)),
            Some("p2"),
        );
        observe(
            &db,
            lid2,
            seen("2026-12-07", "active", Some(890_000)),
            Some("p2"),
        );
        assert!(kinds_of(&db, "p1").contains(&vec!["price_cut".to_string()]));
    }

    #[test]
    fn a_profile_can_turn_off_new_property_alerts() {
        let db = db();
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("new_property", false)]),
            },
        )
        .unwrap();
        property(&db, "12 Test Road", Some("p1"));
        assert!(inbox(&db, "p2", true).unwrap().alerts.is_empty());
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("new_property", true)]),
            },
        )
        .unwrap();
        property(&db, "14 Other Road", Some("p1"));
        assert_eq!(inbox(&db, "p2", true).unwrap().alerts.len(), 1);
    }

    #[test]
    fn one_property_can_be_turned_off_or_given_its_own_choices() {
        let db = db();
        let quiet = property(&db, "12 Test Road", Some("p1"));
        let custom = property(&db, "14 Other Road", Some("p1"));
        let normal = property(&db, "16 Third Road", Some("p1"));
        set_property(
            &db,
            "p2",
            quiet,
            &PropertyRulesInput {
                mode: "off".into(),
                rules: None,
            },
        )
        .unwrap();
        set_property(
            &db,
            "p2",
            custom,
            &PropertyRulesInput {
                mode: "custom".into(),
                rules: Some(rules(&[("price_cut", false), ("status_changed", true)])),
            },
        )
        .unwrap();
        let before = count(&db, "SELECT COUNT(*) FROM alerts WHERE profile_id = 'p2'");
        for id in [quiet, custom, normal] {
            let lid = list(
                &db,
                id,
                None,
                seen("2026-12-01", "active", Some(949_000)),
                Some("p1"),
            );
            observe(
                &db,
                lid,
                seen("2026-12-05", "pending", Some(925_000)),
                Some("p1"),
            );
        }
        let mine: Vec<_> = inbox(&db, "p2", true).unwrap().alerts;
        let new: Vec<_> = mine.iter().take(mine.len() - before as usize).collect();
        let for_property = |id: i64| -> Vec<Vec<String>> {
            new.iter()
                .filter(|a| a.property_id == id)
                .map(|a| a.kinds.clone())
                .collect()
        };
        assert!(for_property(quiet).is_empty(), "off means nothing");
        // Newest first. Its own choices turn price cuts off and leave status changes on, and a
        // type it does not name follows the default, which is on.
        assert_eq!(
            for_property(custom),
            [vec!["status_changed"], vec!["listing_added"]]
        );
        assert_eq!(
            for_property(normal),
            [vec!["status_changed", "price_cut"], vec!["listing_added"]]
        );
    }

    #[test]
    fn a_custom_property_falls_back_to_the_default_for_a_type_it_does_not_name() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("price_raised", false)]),
            },
        )
        .unwrap();
        set_property(
            &db,
            "p2",
            id,
            &PropertyRulesInput {
                mode: "custom".into(),
                rules: Some(rules(&[("price_cut", false)])),
            },
        )
        .unwrap();
        let s = settings(&db, "p2").unwrap();
        let eff = &s.properties[0].effective;
        assert!(!eff["price_cut"], "its own choice");
        assert!(!eff["price_raised"], "the default, since it names none");
        assert!(eff["status_changed"]);
    }

    #[test]
    fn going_back_to_default_forgets_the_property_choices() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        set_property(
            &db,
            "p2",
            id,
            &PropertyRulesInput {
                mode: "off".into(),
                rules: None,
            },
        )
        .unwrap();
        assert_eq!(settings(&db, "p2").unwrap().properties[0].mode, "off");
        set_property(
            &db,
            "p2",
            id,
            &PropertyRulesInput {
                mode: "default".into(),
                rules: None,
            },
        )
        .unwrap();
        let s = settings(&db, "p2").unwrap();
        assert_eq!(s.properties[0].mode, "default");
        assert!(s.properties[0].effective.values().all(|v| *v));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alert_property_modes"), 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alert_rules"), 0);
    }

    #[test]
    fn settings_break_down_by_tracked_property_and_leave_out_archived_ones() {
        let db = db();
        let a = property(&db, "14 Other Road", Some("p1"));
        let b = property(&db, "12 Test Road", Some("p1"));
        properties::archive(&db, a, Some("p1"), "").unwrap();
        let s = settings(&db, "p1").unwrap();
        assert_eq!(s.properties.len(), 1);
        assert_eq!(s.properties[0].property_id, b);
        assert_eq!(s.properties[0].address, "12 Test Road");
        assert_eq!(s.properties[0].community_name, "Gibsons, BC");
        assert_eq!(s.properties[0].mode, "default");
        assert!(
            !s.properties[0].effective.contains_key("new_property"),
            "no property yet to set it for"
        );
        assert_eq!(s.properties[0].effective.len(), 6);
    }

    #[test]
    fn bad_settings_are_refused_in_plain_words() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let bad = |r: Result<()>| match r {
            Err(Error::Validation(m)) => m,
            other => panic!("expected a validation error, got {other:?}"),
        };
        assert!(
            bad(set_defaults(
                &db,
                "p1",
                &DefaultsInput {
                    rules: rules(&[("nope", true)])
                }
            ))
            .contains("not a kind")
        );
        assert!(
            bad(set_defaults(
                &db,
                "p1",
                &DefaultsInput {
                    rules: BTreeMap::new()
                }
            ))
            .contains("Choose")
        );
        assert!(
            bad(set_property(
                &db,
                "p1",
                id,
                &PropertyRulesInput {
                    mode: "loud".into(),
                    rules: None
                }
            ))
            .contains("default, custom or off")
        );
        assert!(
            bad(set_property(
                &db,
                "p1",
                id,
                &PropertyRulesInput {
                    mode: "custom".into(),
                    rules: None
                }
            ))
            .contains("Choose")
        );
        assert!(
            bad(set_property(
                &db,
                "p1",
                id,
                &PropertyRulesInput {
                    mode: "custom".into(),
                    rules: Some(rules(&[("new_property", true)]))
                }
            ))
            .contains("a property can have")
        );
        assert!(matches!(
            set_property(
                &db,
                "p1",
                99,
                &PropertyRulesInput {
                    mode: "off".into(),
                    rules: None
                }
            ),
            Err(Error::NotFound(_))
        ));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alert_rules"), 0);
    }

    #[test]
    fn changing_settings_is_recorded_with_the_profile() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("price_cut", false)]),
            },
        )
        .unwrap();
        set_property(
            &db,
            "p2",
            id,
            &PropertyRulesInput {
                mode: "off".into(),
                rules: None,
            },
        )
        .unwrap();
        assert_eq!(db.audit_count("alerts.defaults").unwrap(), 1);
        assert_eq!(db.audit_count("alerts.property").unwrap(), 1);
    }

    #[test]
    fn reading_and_dismissing_belong_to_the_profile_and_dismissed_alerts_are_kept() {
        let db = db();
        property(&db, "12 Test Road", None);
        property(&db, "14 Other Road", None);
        let mine = inbox(&db, "p1", false).unwrap();
        assert_eq!((mine.unread, mine.alerts.len()), (2, 2));
        let (first, second) = (mine.alerts[1].id, mine.alerts[0].id);

        mark_read(&db, "p1", first).unwrap();
        assert_eq!(inbox(&db, "p1", false).unwrap().unread, 1);
        assert_eq!(
            inbox(&db, "p2", false).unwrap().unread,
            2,
            "p2's alerts are its own"
        );
        // Another profile's alert is not found, not an error that reveals it exists.
        assert!(matches!(
            mark_read(&db, "p2", 9999),
            Err(Error::NotFound(_))
        ));
        let others = inbox(&db, "p2", false).unwrap().alerts[0].id;
        assert!(matches!(
            dismiss(&db, "p1", others),
            Err(Error::NotFound(_))
        ));

        dismiss(&db, "p1", second).unwrap();
        assert_eq!(
            inbox(&db, "p1", false).unwrap().alerts.len(),
            1,
            "dismissed is hidden"
        );
        assert_eq!(inbox(&db, "p1", true).unwrap().alerts.len(), 2, "but kept");
        assert_eq!(inbox(&db, "p1", false).unwrap().unread, 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alerts"), 4);

        assert_eq!(mark_all_read(&db, "p2").unwrap(), 2);
        assert_eq!(mark_all_read(&db, "p2").unwrap(), 0);
        assert_eq!(unread_count(&db, "p2").unwrap(), 0);
    }

    #[test]
    fn reading_an_alert_keeps_the_time_of_the_first_read() {
        let db = db();
        property(&db, "12 Test Road", None);
        let id = inbox(&db, "p1", false).unwrap().alerts[0].id;
        mark_read(&db, "p1", id).unwrap();
        let first = inbox(&db, "p1", false).unwrap().alerts[0].read_at.clone();
        std::thread::sleep(std::time::Duration::from_millis(5));
        mark_read(&db, "p1", id).unwrap();
        assert_eq!(inbox(&db, "p1", false).unwrap().alerts[0].read_at, first);
    }

    #[test]
    fn opening_a_property_reads_that_profiles_alerts_about_it_and_no_others() {
        let db = db();
        let a = property(&db, "12 Test Road", None);
        property(&db, "14 Other Road", None);
        viewed::mark(&db, "p1", a).unwrap();
        let after = inbox(&db, "p1", false).unwrap();
        assert_eq!(after.unread, 1);
        assert_eq!(inbox(&db, "p2", false).unwrap().unread, 2);
    }

    #[test]
    fn what_an_alert_says_cannot_be_changed_or_deleted() {
        let db = db();
        property(&db, "12 Test Road", Some("p1"));
        for sql in [
            "UPDATE alerts SET kinds = 'price_cut'",
            "UPDATE alerts SET snapshot = 'x'",
            "UPDATE alerts SET profile_id = 'p1'",
            "UPDATE alerts SET created_at = 't'",
            "DELETE FROM alerts",
        ] {
            assert!(
                db.with_conn(|c| Ok(c.execute(sql, []))).unwrap().is_err(),
                "{sql}"
            );
        }
        db.with_conn(|c| Ok(c.execute("UPDATE alerts SET read_at = 't', dismissed_at = 't'", [])))
            .unwrap()
            .unwrap();
    }

    #[test]
    fn an_old_sighting_is_flagged_and_a_recent_one_is_not() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert!(!is_stale("2026-12-20", today));
        assert!(!is_stale("2026-12-06", today), "exactly 14 days is not old");
        assert!(is_stale("2026-12-05", today));
        assert!(
            !is_stale("not a day", today),
            "an unreadable day is not called old"
        );
    }

    #[test]
    fn an_alert_for_an_old_sighting_says_so_when_it_is_read() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2020-01-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2020-01-05", "active", Some(925_000)),
            Some("p1"),
        );
        let alerts = inbox(&db, "p2", false).unwrap().alerts;
        assert!(
            alerts[0].entries[0].stale,
            "the price cut was seen years ago"
        );
        assert!(
            !alerts[2].entries[0].stale,
            "a new property has no sighting to call old"
        );
    }

    #[test]
    fn archived_properties_keep_their_alerts_and_say_so() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        properties::archive(&db, id, Some("p1"), "").unwrap();
        let a = &inbox(&db, "p2", false).unwrap().alerts[0];
        assert!(a.archived);
    }

    #[test]
    fn moving_a_listing_does_not_alert() {
        let db = db();
        let a = property(&db, "12 Test Road", Some("p1"));
        let b = property(&db, "14 Other Road", Some("p1"));
        let lid = list(
            &db,
            a,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        let before = count(&db, "SELECT COUNT(*) FROM alerts");
        listings::move_to(&db, lid, b, "Wrong house.", Some("p1")).unwrap();
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alerts"), before);
    }

    // ---- daily summaries ----------------------------------------------------------------------

    fn property_in(db: &Db, address: &str, community: &str, by: Option<&str>) -> i64 {
        properties::create(
            db,
            &NewProperty {
                details: PropertyInput {
                    address: address.into(),
                    community: community.into(),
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

    fn daily(db: &Db, profile: &str) {
        set_frequency(
            db,
            profile,
            &FrequencyInput {
                frequency: "daily".into(),
            },
        )
        .unwrap();
    }

    /// An alert made at a chosen moment, which a real change cannot be.
    fn alert_at(db: &Db, profile: &str, property_id: i64, kinds: &str, at: &str) -> i64 {
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO alerts(profile_id, property_id, kinds, caused_by, created_at)
                 VALUES (?1, ?2, ?3, 'p1', ?4)",
                params![profile, property_id, kinds, at],
            )?;
            Ok(c.last_insert_rowid())
        })
        .unwrap()
    }

    #[test]
    fn alerts_are_each_change_until_a_profile_asks_for_a_daily_summary() {
        let db = db();
        assert_eq!(settings(&db, "p2").unwrap().frequency, "each");
        assert_eq!(inbox(&db, "p2", false).unwrap().frequency, "each");
        daily(&db, "p2");
        assert_eq!(settings(&db, "p2").unwrap().frequency, "daily");
        assert_eq!(
            settings(&db, "p1").unwrap().frequency,
            "each",
            "the other profile's is its own"
        );
        assert_eq!(db.audit_count("alerts.frequency").unwrap(), 1);
        set_frequency(
            &db,
            "p2",
            &FrequencyInput {
                frequency: "each".into(),
            },
        )
        .unwrap();
        assert_eq!(settings(&db, "p2").unwrap().frequency, "each");
        assert!(matches!(
            set_frequency(&db, "p2", &FrequencyInput { frequency: "hourly".into() }),
            Err(Error::Validation(m)) if m.contains("daily summary")
        ));
    }

    #[test]
    fn a_daily_summary_is_one_item_for_one_property_on_one_day_and_changes_nothing_stored() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-06", "pending", Some(925_000)),
            Some("p1"),
        );

        let each = inbox(&db, "p2", false).unwrap();
        assert_eq!((each.alerts.len(), each.unread), (4, 4));
        assert!(
            each.alerts
                .iter()
                .all(|a| a.entries.len() == 1 && a.ids.len() == 1)
        );

        daily(&db, "p2");
        let summary = inbox(&db, "p2", false).unwrap();
        assert_eq!(summary.frequency, "daily");
        assert_eq!((summary.alerts.len(), summary.unread), (1, 1));
        let item = &summary.alerts[0];
        assert_eq!(item.entries.len(), 4);
        assert_eq!(item.ids.len(), 4);
        assert_eq!(item.id, item.ids[0], "the newest entry names the item");
        assert!(item.ids.windows(2).all(|w| w[0] > w[1]), "newest first");
        // Every type that happened, once each, in the order they happened.
        assert_eq!(
            item.kinds,
            [
                "new_property",
                "listing_added",
                "price_cut",
                "status_changed"
            ]
            .map(String::from)
        );
        assert_eq!(
            item.kind_labels,
            [
                "New property",
                "Listing added",
                "Price cut",
                "Status change"
            ]
        );
        assert_eq!(item.entries[0].kinds, ["status_changed"].map(String::from));
        assert_eq!(item.address, "12 Test Road");

        // The alerts themselves are untouched, so going back shows each of them again.
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM alerts WHERE profile_id = 'p2'"),
            4
        );
        set_frequency(
            &db,
            "p2",
            &FrequencyInput {
                frequency: "each".into(),
            },
        )
        .unwrap();
        assert_eq!(inbox(&db, "p2", false).unwrap().alerts.len(), 4);
    }

    #[test]
    fn a_daily_summary_keeps_properties_and_days_apart() {
        let db = db();
        let a = property(&db, "12 Test Road", Some("p1"));
        let b = property(&db, "14 Other Road", Some("p1"));
        daily(&db, "p1");
        // Vancouver is on permanent UTC-7 from November 2026, so midnight there is 07:00 UTC.
        // 06:30 UTC is 23:30 on Dec 5 and 07:30 UTC is 00:30 on Dec 6: an hour apart, and on two
        // different days.
        let late = alert_at(&db, "p1", a, "price_cut", "2026-12-06T06:30:00+00:00");
        let early = alert_at(&db, "p1", a, "price_cut", "2026-12-06T07:30:00+00:00");
        let early2 = alert_at(&db, "p1", a, "status_changed", "2026-12-06T20:00:00+00:00");
        let other = alert_at(&db, "p1", b, "price_cut", "2026-12-06T20:00:00+00:00");

        let items = inbox(&db, "p1", false).unwrap().alerts;
        let find = |id: i64| items.iter().find(|i| i.ids.contains(&id)).unwrap();
        assert_eq!(find(late).ids, [late]);
        assert_eq!(find(late).day, "2026-12-05");
        assert_eq!(
            find(early).ids,
            [early2, early],
            "one summary for that property that day"
        );
        assert_eq!(find(early).day, "2026-12-06");
        assert_eq!(find(other).ids, [other], "another property is its own item");
        assert_eq!(items.len(), 3);
        assert_eq!(inbox(&db, "p1", false).unwrap().unread, 3);
    }

    #[test]
    fn the_day_is_the_day_in_vancouver() {
        // Permanent UTC-7 from November 2026: midnight in Vancouver is 07:00 UTC.
        assert_eq!(day_of("2026-12-06T06:59:59+00:00"), "2026-12-05");
        assert_eq!(day_of("2026-12-06T07:00:00+00:00"), "2026-12-06");
        assert_eq!(day_of("2026-12-06T17:00:00.123456+00:00"), "2026-12-06");
        assert_eq!(day_of("2026-12-06T17:00:00Z"), "2026-12-06");
        assert_eq!(
            day_of("nonsense"),
            "nonsense",
            "an unreadable time is not guessed at"
        );
    }

    #[test]
    fn a_summary_is_read_and_dismissed_as_one_and_counts_once() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );
        daily(&db, "p2");
        assert_eq!(unread_count(&db, "p2").unwrap(), 1);

        let item = inbox(&db, "p2", false).unwrap().alerts.remove(0);
        // Reading part of it leaves it unread: something in it has not been read.
        mark_read(&db, "p2", item.ids[0]).unwrap();
        let partly = inbox(&db, "p2", false).unwrap().alerts.remove(0);
        assert_eq!(partly.read_at, None);
        assert_eq!(unread_count(&db, "p2").unwrap(), 1);

        mark_read_many(&db, "p2", &item.ids).unwrap();
        let read = inbox(&db, "p2", false).unwrap();
        assert_eq!(read.unread, 0);
        assert!(read.alerts[0].read_at.is_some());
        assert_eq!(read.alerts[0].dismissed_at, None);

        dismiss_many(&db, "p2", &item.ids).unwrap();
        assert!(inbox(&db, "p2", false).unwrap().alerts.is_empty());
        let kept = inbox(&db, "p2", true).unwrap();
        assert_eq!(kept.alerts.len(), 1);
        assert_eq!(kept.alerts[0].entries.len(), 3);
        assert!(kept.alerts[0].dismissed_at.is_some());
        assert_eq!(
            count(&db, "SELECT COUNT(*) FROM alerts WHERE profile_id = 'p2'"),
            3
        );
    }

    #[test]
    fn a_new_alert_after_a_summary_was_dismissed_starts_a_new_summary() {
        let db = db();
        let id = property(&db, "12 Test Road", Some("p1"));
        daily(&db, "p2");
        let first = inbox(&db, "p2", false).unwrap().alerts.remove(0);
        dismiss_many(&db, "p2", &first.ids).unwrap();
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );

        let now = inbox(&db, "p2", false).unwrap();
        assert_eq!(now.alerts.len(), 1, "only what has not been dismissed");
        assert_eq!(now.alerts[0].entries.len(), 2);
        assert_eq!(now.alerts[0].dismissed_at, None);
        assert_eq!(now.unread, 1);
        // With dismissed ones shown, the same day is one summary holding all three, and it is not
        // called dismissed because part of it is not.
        let all = inbox(&db, "p2", true).unwrap();
        assert_eq!(all.alerts.len(), 1);
        assert_eq!(all.alerts[0].entries.len(), 3);
        assert_eq!(all.alerts[0].dismissed_at, None);
    }

    #[test]
    fn several_alerts_are_read_or_dismissed_all_or_none() {
        let db = db();
        property(&db, "12 Test Road", None);
        property(&db, "14 Other Road", None);
        let mine: Vec<i64> = inbox(&db, "p1", false)
            .unwrap()
            .alerts
            .iter()
            .flat_map(|a| a.ids.clone())
            .collect();
        let theirs = inbox(&db, "p2", false).unwrap().alerts[0].id;
        let mut ids = mine.clone();
        ids.push(theirs);
        assert!(matches!(
            mark_read_many(&db, "p1", &ids),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            dismiss_many(&db, "p1", &ids),
            Err(Error::NotFound(_))
        ));
        assert_eq!(unread_count(&db, "p1").unwrap(), 2, "none of them changed");
        assert_eq!(inbox(&db, "p1", false).unwrap().alerts.len(), 2);
        assert!(
            matches!(mark_read_many(&db, "p1", &[]), Err(Error::Validation(m)) if m.contains("Choose"))
        );
        mark_read_many(&db, "p1", &mine).unwrap();
        assert_eq!(unread_count(&db, "p1").unwrap(), 0);
    }

    // ---- regions for new properties -----------------------------------------------------------

    #[test]
    fn every_region_is_on_until_a_profile_turns_it_off() {
        let db = db();
        let s = settings(&db, "p1").unwrap();
        assert_eq!(s.regions.len(), market::COMMUNITIES.len());
        assert!(s.regions.iter().all(|r| r.enabled));
        let sechelt = s.regions.iter().find(|r| r.id == "sechelt").unwrap();
        assert_eq!(sechelt.name, "Sechelt, BC");
    }

    #[test]
    fn a_new_property_alerts_only_for_the_regions_the_profile_chose() {
        let db = db();
        set_regions(
            &db,
            "p2",
            &RegionsInput {
                rules: rules(&[("sechelt", false), ("area-d", false)]),
            },
        )
        .unwrap();
        let s = settings(&db, "p2").unwrap();
        let off: Vec<_> = s
            .regions
            .iter()
            .filter(|r| !r.enabled)
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(off, ["area-d", "sechelt"]);
        assert_eq!(db.audit_count("alerts.regions").unwrap(), 1);

        property_in(&db, "1 Beach Ave", "gibsons", Some("p1"));
        property_in(&db, "2 Wharf Rd", "sechelt", Some("p1"));
        property_in(&db, "3 Creek Rd", "area-d", Some("p1"));
        property_in(&db, "4 Bay Rd", "area-b", Some("p1"));
        let told: Vec<_> = inbox(&db, "p2", false)
            .unwrap()
            .alerts
            .into_iter()
            .map(|a| a.address)
            .collect();
        assert_eq!(
            told,
            ["4 Bay Rd", "1 Beach Ave"],
            "Sechelt and Area D were turned off"
        );
        // The other profile's regions are its own.
        assert_eq!(
            inbox(&db, "p1", false).unwrap().alerts.len(),
            0,
            "p1 added them all"
        );
        property_in(&db, "5 Hill Rd", "sechelt", None);
        assert_eq!(
            inbox(&db, "p1", false).unwrap().alerts.len(),
            1,
            "a file's property alerts p1 in Sechelt"
        );
        assert_eq!(
            inbox(&db, "p2", false).unwrap().alerts.len(),
            2,
            "and not p2, who turned Sechelt off"
        );
    }

    #[test]
    fn turning_a_region_back_on_alerts_for_properties_added_after_and_not_before() {
        let db = db();
        set_regions(
            &db,
            "p2",
            &RegionsInput {
                rules: rules(&[("sechelt", false)]),
            },
        )
        .unwrap();
        property_in(&db, "2 Wharf Rd", "sechelt", Some("p1"));
        set_regions(
            &db,
            "p2",
            &RegionsInput {
                rules: rules(&[("sechelt", true)]),
            },
        )
        .unwrap();
        assert!(
            inbox(&db, "p2", true).unwrap().alerts.is_empty(),
            "nothing is made up after the fact"
        );
        property_in(&db, "6 Dock Rd", "sechelt", Some("p1"));
        assert_eq!(inbox(&db, "p2", true).unwrap().alerts.len(), 1);
    }

    #[test]
    fn the_new_property_type_being_off_wins_over_every_region() {
        let db = db();
        set_defaults(
            &db,
            "p2",
            &DefaultsInput {
                rules: rules(&[("new_property", false)]),
            },
        )
        .unwrap();
        property_in(&db, "1 Beach Ave", "gibsons", Some("p1"));
        assert!(inbox(&db, "p2", true).unwrap().alerts.is_empty());
        // Regions are kept, so turning the type back on brings them back as they were.
        assert!(
            settings(&db, "p2")
                .unwrap()
                .regions
                .iter()
                .all(|r| r.enabled)
        );
    }

    #[test]
    fn a_region_does_not_change_what_an_added_property_alerts_about() {
        let db = db();
        set_regions(
            &db,
            "p2",
            &RegionsInput {
                rules: rules(&[("gibsons", false)]),
            },
        )
        .unwrap();
        let id = property(&db, "12 Test Road", Some("p1"));
        let lid = list(
            &db,
            id,
            Some("R1"),
            seen("2026-12-01", "active", Some(949_000)),
            Some("p1"),
        );
        observe(
            &db,
            lid,
            seen("2026-12-05", "active", Some(925_000)),
            Some("p1"),
        );
        assert_eq!(
            kinds_of(&db, "p2"),
            [vec!["listing_added"], vec!["price_cut"]]
        );
    }

    #[test]
    fn bad_regions_and_frequencies_are_refused_in_plain_words() {
        let db = db();
        let bad = |r: Result<()>| match r {
            Err(Error::Validation(m)) => m,
            other => panic!("expected a validation error, got {other:?}"),
        };
        assert!(
            bad(set_regions(
                &db,
                "p1",
                &RegionsInput {
                    rules: rules(&[("atlantis", true)])
                }
            ))
            .contains("not a region")
        );
        assert!(
            bad(set_regions(
                &db,
                "p1",
                &RegionsInput {
                    rules: BTreeMap::new()
                }
            ))
            .contains("Choose")
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM alert_regions"), 0);
    }

    #[test]
    fn only_the_events_that_mean_news_have_an_alert_type() {
        use EventKind::*;
        for (event, kind) in [
            (FirstSeen, "listing_added"),
            (NewListing, "listing_added"),
            (Relisted, "relisted"),
            (ListedAfterSale, "listed_after_sale"),
            (PriceCut, "price_cut"),
            (PriceRaised, "price_raised"),
            (StatusChanged, "status_changed"),
        ] {
            assert_eq!(alert_kind(event), Some(kind));
            assert!(kind_info(kind).is_some());
        }
        for event in [PriceShown, PriceBlank, SourcesDiffer, Unchanged] {
            assert_eq!(alert_kind(event), None, "{event:?}");
        }
    }
}
