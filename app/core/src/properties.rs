//! Property records kept by hand (ticket #11).
//!
//! A property record is one physical property in the mainland Sunshine Coast corridor, with the
//! single-family details a person knows about it. It works with no listing feed at all: a person
//! types it in, or loads a file they saved.
//!
//! What the records promise, and what they do not:
//!
//! * **Nothing here is confirmed.** Every detail is as a person entered it. The app does not check
//!   it against a source, and the interface says so. Source notes and links say where a detail
//!   came from without turning it into a confirmed fact.
//! * **History is kept.** Every create, edit, archive and restore is written to an append-only
//!   change log with the self-selected profile and the time. Notes are append-only too. Nothing is
//!   deleted: a record is archived, and can be restored.
//! * **No identity rules beyond the obvious.** One PID is one parcel, so two records cannot share
//!   one, and an exact address match in the same community is refused. Anything fuzzier (listing
//!   versus property, uncertain matches) belongs to ticket #10 and is not guessed at here.
//!
//! **The property is the root for every physical detail**, and the lot is not the house: the lot's
//! area and sides are one set of details, the house's floor area, rooms and age another. A
//! **listing** (an agreement to sell, seen on a source) is not a detail of the property. It is an
//! event that happens to it, kept in its own records that are mapped to a property (see
//! `listings`). So asking price, status and listing number never live here.

use chrono::{Datelike, Duration, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::alerts;
use crate::db::Db;
use crate::error::{Error, Result};
use crate::listings::{self, ListingView, NewListing};
use crate::market;
use crate::viewed;

pub const MAX_ADDRESS_CHARS: usize = 120;
pub const MAX_NOTE_CHARS: usize = 1000;
pub const MAX_LABEL_CHARS: usize = 120;
pub const MAX_SOURCE_NAME_CHARS: usize = 80;
pub const MAX_URL_CHARS: usize = 500;
pub const MAX_REASON_CHARS: usize = 300;
pub const MAX_FLOOR_AREA_SQFT: i64 = 100_000;
pub const MAX_LOT_SIZE_SQFT: i64 = 100_000_000;
pub const MAX_LOT_SIDE_FT: i64 = 100_000;
/// How many history entries one record returns.
const HISTORY_LIMIT: u32 = 500;

/// How a record or note got into the app. It is kept with the data (PRD 6.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionMethod {
    /// Typed into the app by a person.
    Manual,
    /// Loaded from a file a person saved.
    Imported,
}

impl CollectionMethod {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            CollectionMethod::Manual => "manual",
            CollectionMethod::Imported => "imported",
        }
    }
}

// ---- what people send ------------------------------------------------------------------------

/// The details of a property as a person enters them. Every detail but the address and the
/// community may be left out; a missing detail stays missing and is never filled in.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct PropertyInput {
    // A missing address or community reads as empty, so validation can say what to do about it.
    #[serde(default)]
    pub address: String,
    /// A community id from [`market::COMMUNITIES`].
    #[serde(default)]
    pub community: String,
    pub postal_code: Option<String>,
    pub pid: Option<String>,
    pub bedrooms: Option<i64>,
    pub bathrooms: Option<f64>,
    /// The house's floor area. The house is not the lot: they have different sizes.
    pub floor_area_sqft: Option<i64>,
    pub year_built: Option<i64>,
    /// The lot's area as the person entered it. It is not parcel-fabric data (PRD 6.10).
    pub lot_size_sqft: Option<i64>,
    /// The lot's own sides. They need not multiply to its area: lots are often irregular.
    pub lot_frontage_ft: Option<i64>,
    pub lot_depth_ft: Option<i64>,
}

/// A source note ("what I saw, and where") or an external reference (a link to follow).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct NoteInput {
    /// `source_note` or `reference`.
    pub kind: String,
    /// The note, or for a reference the label that says what the link is.
    pub body: String,
    pub url: Option<String>,
    /// Where it came from, for example "Zealty listing page".
    pub source_name: Option<String>,
    /// The day the person looked at the source, as `YYYY-MM-DD`.
    pub observed_on: Option<String>,
}

/// A new record with its first notes and the listings it has been seen under. The same shape is
/// used by the API and by saved files.
#[derive(Clone, Debug, Deserialize)]
pub struct NewProperty {
    #[serde(flatten)]
    pub details: PropertyInput,
    #[serde(default)]
    pub notes: Vec<NoteInput>,
    /// Listings are separate records mapped to this property, not details of it.
    #[serde(default)]
    pub listings: Vec<NewListing>,
}

/// Reads a saved record file (see `data/manual/housing-examples`).
pub fn parse_record(json: &str) -> Result<NewProperty> {
    serde_json::from_str(json)
        .map_err(|e| Error::validation(format!("That property file could not be read: {e}")))
}

// ---- what the app returns --------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Property {
    pub id: i64,
    pub address: String,
    pub community: String,
    pub community_name: String,
    pub postal_code: Option<String>,
    pub pid: Option<String>,
    pub bedrooms: Option<i64>,
    pub bathrooms: Option<f64>,
    pub floor_area_sqft: Option<i64>,
    pub year_built: Option<i64>,
    pub lot_size_sqft: Option<i64>,
    pub lot_frontage_ft: Option<i64>,
    pub lot_depth_ft: Option<i64>,
    pub collection_method: String,
    pub created_at: String,
    /// The self-selected profile id, not a verified identity. `None` when loaded from a file.
    pub created_by: Option<String>,
    pub updated_at: String,
    pub updated_by: Option<String>,
    pub archived_at: Option<String>,
    pub archived_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub id: i64,
    pub property_id: i64,
    pub kind: String,
    pub body: String,
    pub url: Option<String>,
    pub source_name: Option<String>,
    pub observed_on: Option<String>,
    pub collection_method: String,
    pub created_at: String,
    pub created_by: Option<String>,
}

/// One entry of a record's history, worded for people.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub id: i64,
    pub property_id: i64,
    pub at: String,
    pub profile_id: Option<String>,
    pub action: String,
    pub field: String,
    pub field_label: String,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PropertyDetail {
    pub property: Property,
    /// Newest first.
    pub notes: Vec<Note>,
    /// Newest first.
    pub changes: Vec<Change>,
    /// The listings mapped to this property, the one seen most recently first.
    pub listings: Vec<ListingView>,
}

// ---- validation ------------------------------------------------------------------------------

fn has_control(text: &str, allow_newline: bool) -> bool {
    text.chars()
        .any(|c| c.is_control() && !(allow_newline && (c == '\n' || c == '\r')))
}

/// Trims, collapses runs of white space, and checks the length and characters.
pub(crate) fn one_line(raw: &str, max: usize, what: &str) -> Result<String> {
    // Tabs and line breaks (from pasting) become spaces; anything else non-printing is refused.
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if has_control(&text, false) {
        return Err(Error::validation(format!(
            "The {what} cannot contain control characters."
        )));
    }
    if text.chars().count() > max {
        return Err(Error::validation(format!(
            "Use {max} characters or fewer for the {what}."
        )));
    }
    Ok(text)
}

pub(crate) fn optional_line(
    raw: &Option<String>,
    max: usize,
    what: &str,
) -> Result<Option<String>> {
    match raw {
        None => Ok(None),
        Some(text) => {
            let text = one_line(text, max, what)?;
            Ok(if text.is_empty() { None } else { Some(text) })
        }
    }
}

/// `V0N 1V5` for any spelling of a Canadian postal code.
fn clean_postal_code(raw: &str) -> Result<Option<String>> {
    let text: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    if text.is_empty() {
        return Ok(None);
    }
    let shape_ok = text.len() == 6
        && text.chars().enumerate().all(|(i, c)| {
            if i % 2 == 0 {
                c.is_ascii_uppercase()
            } else {
                c.is_ascii_digit()
            }
        });
    if !shape_ok {
        return Err(Error::validation("Postal looks like V0N 1V5."));
    }
    Ok(Some(format!("{} {}", &text[..3], &text[3..])))
}

/// `008-724-806` for nine digits written with or without dashes or spaces.
fn clean_pid(raw: &str) -> Result<Option<String>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    if !raw
        .chars()
        .all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-')
    {
        return Err(Error::validation("PID is nine digits."));
    }
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 9 {
        return Err(Error::validation("PID is nine digits."));
    }
    Ok(Some(format!(
        "{}-{}-{}",
        &digits[..3],
        &digits[3..6],
        &digits[6..]
    )))
}

fn in_range(value: i64, low: i64, high: i64, message: &str) -> Result<i64> {
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(Error::validation(message))
    }
}

/// Checks and normalises the details. The result is what is stored.
pub fn clean_details(input: &PropertyInput) -> Result<PropertyInput> {
    let address = one_line(&input.address, MAX_ADDRESS_CHARS, "address")?;
    if address.is_empty() {
        return Err(Error::validation("Enter the address."));
    }
    let community = input.community.trim().to_string();
    if community.is_empty() {
        return Err(Error::validation("Choose a community."));
    }
    if market::community(&community).is_none() {
        return Err(Error::validation("Choose a listed community."));
    }
    let postal_code = match &input.postal_code {
        Some(raw) => clean_postal_code(raw)?,
        None => None,
    };
    let pid = match &input.pid {
        Some(raw) => clean_pid(raw)?,
        None => None,
    };
    let bedrooms = input
        .bedrooms
        .map(|v| in_range(v, 0, 30, "Beds: whole number, 0 to 30."))
        .transpose()?;
    let bathrooms = match input.bathrooms {
        None => None,
        Some(b) if b.is_finite() && (0.0..=30.0).contains(&b) && (b * 2.0).fract() == 0.0 => {
            Some(b)
        }
        Some(_) => {
            return Err(Error::validation("Baths: 0 to 30, in steps of .5."));
        }
    };
    let floor_area_sqft = input
        .floor_area_sqft
        .map(|v| in_range(v, 1, MAX_FLOOR_AREA_SQFT, "Floor: whole ft² above zero."))
        .transpose()?;
    let latest_year = i64::from(Utc::now().year()) + 1;
    let year_built = input
        .year_built
        .map(|v| {
            in_range(
                v,
                1800,
                latest_year,
                &format!("Built: 1800 to {latest_year}."),
            )
        })
        .transpose()?;
    let lot_size_sqft = input
        .lot_size_sqft
        .map(|v| in_range(v, 1, MAX_LOT_SIZE_SQFT, "Lot: ft² above zero."))
        .transpose()?;
    let lot_frontage_ft = input
        .lot_frontage_ft
        .map(|v| in_range(v, 1, MAX_LOT_SIDE_FT, "Frontage: whole feet above zero."))
        .transpose()?;
    let lot_depth_ft = input
        .lot_depth_ft
        .map(|v| in_range(v, 1, MAX_LOT_SIDE_FT, "Depth: whole feet above zero."))
        .transpose()?;
    Ok(PropertyInput {
        address,
        community,
        postal_code,
        pid,
        bedrooms,
        bathrooms,
        floor_area_sqft,
        year_built,
        lot_size_sqft,
        lot_frontage_ft,
        lot_depth_ft,
    })
}

/// Accepts only a plain web address. Links with a user name in them are refused, because they can
/// make a link look like it goes somewhere it does not.
pub(crate) fn clean_url(raw: &str) -> Result<String> {
    let url = raw.trim();
    let problem = || Error::validation("Link must start with http:// or https://.");
    if url.is_empty() || url.chars().count() > MAX_URL_CHARS {
        return Err(if url.is_empty() {
            problem()
        } else {
            Error::validation(format!(
                "Use {MAX_URL_CHARS} characters or fewer for the web address."
            ))
        });
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(problem());
    }
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or_else(problem)?;
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty() || host.contains('@') || !host.contains('.') && host != "localhost" {
        return Err(problem());
    }
    Ok(url.to_string())
}

/// Checks a `YYYY-MM-DD` day that a person says they looked at something. It must exist and
/// cannot be in the future. `what` finishes the sentence "The ... must be a real date."
pub(crate) fn clean_day(raw: &str, what: &str) -> Result<String> {
    let day = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .map_err(|_| Error::validation(format!("The {what} must be a real date.")))?;
    // A day of slack covers a clock in a time zone ahead of UTC.
    if day > Utc::now().date_naive() + Duration::days(1) {
        return Err(Error::validation(format!(
            "The {what} cannot be in the future."
        )));
    }
    Ok(day.format("%Y-%m-%d").to_string())
}

pub fn clean_note(note: &NoteInput) -> Result<NoteInput> {
    let kind = note.kind.trim();
    if !matches!(kind, "source_note" | "reference") {
        return Err(Error::validation("Choose note or link."));
    }
    let is_reference = kind == "reference";
    let body = if is_reference {
        one_line(&note.body, MAX_LABEL_CHARS, "link label")?
    } else {
        if has_control(&note.body, true) {
            return Err(Error::validation(
                "The note cannot contain control characters.",
            ));
        }
        let text = note.body.replace("\r\n", "\n").trim().to_string();
        if text.chars().count() > MAX_NOTE_CHARS {
            return Err(Error::validation(format!(
                "Use {MAX_NOTE_CHARS} characters or fewer for the note."
            )));
        }
        text
    };
    if body.is_empty() {
        return Err(Error::validation(if is_reference {
            "Name the link."
        } else {
            "Write the note."
        }));
    }
    let url = match note.url.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(clean_url(raw)?),
    };
    if is_reference && url.is_none() {
        return Err(Error::validation("Enter the link address."));
    }
    let source_name = optional_line(&note.source_name, MAX_SOURCE_NAME_CHARS, "source name")?;
    let observed_on = match note.observed_on.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(clean_day(raw, "day")?),
    };
    Ok(NoteInput {
        kind: kind.to_string(),
        body,
        url,
        source_name,
        observed_on,
    })
}

fn clean_reason(raw: &str) -> Result<String> {
    let reason = one_line(raw, MAX_REASON_CHARS, "reason")?;
    Ok(reason)
}

// ---- duplicates ------------------------------------------------------------------------------

struct Existing {
    id: i64,
    address: String,
    archived: bool,
}

/// Lower case, no punctuation, single spaces. It catches the same address typed twice. It does
/// not know that "Rd" and "Road" are the same word, and it does not pretend to (ticket #10).
fn address_key(address: &str) -> String {
    address
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_duplicate(
    conn: &Connection,
    details: &PropertyInput,
    except: Option<i64>,
) -> Result<Option<(bool, Existing)>> {
    let except = except.unwrap_or(-1);
    let read = |r: &Row| -> rusqlite::Result<Existing> {
        Ok(Existing {
            id: r.get(0)?,
            address: r.get(1)?,
            archived: r.get(2)?,
        })
    };
    if let Some(pid) = &details.pid {
        let found = conn
            .query_row(
                "SELECT id, address, archived_at IS NOT NULL FROM properties
                 WHERE pid = ?1 AND id <> ?2",
                params![pid, except],
                read,
            )
            .optional()?;
        if let Some(e) = found {
            return Ok(Some((true, e)));
        }
    }
    let key = address_key(&details.address);
    let mut stmt = conn.prepare(
        "SELECT id, address, archived_at IS NOT NULL FROM properties
         WHERE community = ?1 AND id <> ?2",
    )?;
    let rows = stmt.query_map(params![details.community, except], read)?;
    for row in rows {
        let e = row?;
        if address_key(&e.address) == key {
            return Ok(Some((false, e)));
        }
    }
    Ok(None)
}

fn duplicate_error(by_pid: bool, e: &Existing) -> Error {
    let what = if by_pid { "PID" } else { "Address" };

    let advice = if e.archived {
        "Archived: restore it."
    } else {
        "Open it."
    };
    Error::validation(format!(
        "{what} already used by {} (record {}). {advice}",
        e.address, e.id
    ))
}

// ---- reading ---------------------------------------------------------------------------------

const COLUMNS: &str = "id, address, community, postal_code, pid, bedrooms, bathrooms, \
     floor_area_sqft, year_built, lot_size_sqft, collection_method, created_at, created_by, \
     updated_at, updated_by, archived_at, archived_by, lot_frontage_ft, lot_depth_ft";

fn read_property(r: &Row) -> rusqlite::Result<Property> {
    let community: String = r.get(2)?;
    let community_name = market::community(&community)
        .map(|c| c.name.to_string())
        .unwrap_or_else(|| community.clone());
    Ok(Property {
        id: r.get(0)?,
        address: r.get(1)?,
        community,
        community_name,
        postal_code: r.get(3)?,
        pid: r.get(4)?,
        bedrooms: r.get(5)?,
        bathrooms: r.get(6)?,
        floor_area_sqft: r.get(7)?,
        year_built: r.get(8)?,
        lot_size_sqft: r.get(9)?,
        collection_method: r.get(10)?,
        created_at: r.get(11)?,
        created_by: r.get(12)?,
        updated_at: r.get(13)?,
        updated_by: r.get(14)?,
        archived_at: r.get(15)?,
        archived_by: r.get(16)?,
        lot_frontage_ft: r.get(17)?,
        lot_depth_ft: r.get(18)?,
    })
}

pub(crate) fn load(conn: &Connection, id: i64) -> Result<Property> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM properties WHERE id = ?1"),
        [id],
        read_property,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound("There is no property record with that number.".into()))
}

/// Active records first, then archived ones, each by address.
pub fn list(db: &Db, include_archived: bool) -> Result<Vec<Property>> {
    db.with_conn(|c| {
        let filter = if include_archived {
            ""
        } else {
            "WHERE archived_at IS NULL"
        };
        let mut stmt = c.prepare(&format!(
            "SELECT {COLUMNS} FROM properties {filter}
             ORDER BY archived_at IS NOT NULL, address COLLATE NOCASE, id"
        ))?;
        let rows = stmt.query_map([], read_property)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    })
}

pub fn archived_count(db: &Db) -> Result<i64> {
    db.with_conn(|c| {
        Ok(c.query_row(
            "SELECT COUNT(*) FROM properties WHERE archived_at IS NOT NULL",
            [],
            |r| r.get(0),
        )?)
    })
}

fn field_label(field: &str) -> &'static str {
    match field {
        "record" => "Record",
        "address" => "Address",
        "community" => "Community",
        // One word each. The web client uses the same words for these numbers everywhere.
        "postal_code" => "Postal",
        "pid" => "PID",
        "bedrooms" => "Beds",
        "bathrooms" => "Baths",
        "floor_area_sqft" => "Floor",
        "year_built" => "Built",
        "lot_size_sqft" => "Lot",
        "lot_frontage_ft" => "Frontage",
        "lot_depth_ft" => "Depth",
        _ => "Other",
    }
}

fn with_thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn value_text(field: &str, raw: &str) -> String {
    match field {
        "community" => market::community(raw)
            .map(|c| c.name.to_string())
            .unwrap_or_else(|| raw.to_string()),
        "floor_area_sqft" | "lot_size_sqft" => raw
            .parse::<i64>()
            .map(|n| format!("{} ft²", with_thousands(n)))
            .unwrap_or_else(|_| raw.to_string()),
        "lot_frontage_ft" | "lot_depth_ft" => raw
            .parse::<i64>()
            .map(|n| format!("{} ft", with_thousands(n)))
            .unwrap_or_else(|_| raw.to_string()),
        _ => raw.to_string(),
    }
}

fn read_change(r: &Row) -> rusqlite::Result<Change> {
    let field: String = r.get(5)?;
    let old: Option<String> = r.get(6)?;
    let new: Option<String> = r.get(7)?;
    Ok(Change {
        id: r.get(0)?,
        property_id: r.get(1)?,
        at: r.get(2)?,
        profile_id: r.get(3)?,
        action: r.get(4)?,
        field_label: field_label(&field).to_string(),
        old_text: old.as_deref().map(|o| value_text(&field, o)),
        new_text: new.as_deref().map(|n| value_text(&field, n)),
        field,
        reason: r.get(8)?,
    })
}

fn read_note(r: &Row) -> rusqlite::Result<Note> {
    Ok(Note {
        id: r.get(0)?,
        property_id: r.get(1)?,
        kind: r.get(2)?,
        body: r.get(3)?,
        url: r.get(4)?,
        source_name: r.get(5)?,
        observed_on: r.get(6)?,
        collection_method: r.get(7)?,
        created_at: r.get(8)?,
        created_by: r.get(9)?,
    })
}

const NOTE_COLUMNS: &str = "id, property_id, kind, body, url, source_name, observed_on, \
     collection_method, created_at, created_by";

/// One record with its notes and history, newest first.
pub fn detail(db: &Db, id: i64) -> Result<PropertyDetail> {
    db.with_conn(|c| detail_in(c, id))
}

pub(crate) fn detail_in(conn: &Connection, id: i64) -> Result<PropertyDetail> {
    let property = load(conn, id)?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {NOTE_COLUMNS} FROM property_notes WHERE property_id = ?1 ORDER BY id DESC"
    ))?;
    let notes = stmt
        .query_map([id], read_note)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT id, property_id, at, profile_id, action, field, old_value, new_value, reason
         FROM property_changes WHERE property_id = ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let changes = stmt
        .query_map(params![id, HISTORY_LIMIT], read_change)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(PropertyDetail {
        property,
        notes,
        changes,
        listings: listings::for_property(conn, id)?,
    })
}

// ---- writing ---------------------------------------------------------------------------------

struct ChangeRow<'a> {
    property_id: i64,
    at: &'a str,
    actor: Option<&'a str>,
    action: &'a str,
    field: &'a str,
    old: Option<&'a str>,
    new: Option<&'a str>,
    reason: &'a str,
}

fn record_change(tx: &Connection, c: &ChangeRow) -> Result<()> {
    tx.execute(
        "INSERT INTO property_changes(property_id, at, profile_id, action, field, old_value, new_value, reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![c.property_id, c.at, c.actor, c.action, c.field, c.old, c.new, c.reason],
    )?;
    Ok(())
}

fn audit(tx: &Connection, at: &str, actor: Option<&str>, action: &str, detail: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO audit_log(at, profile_id, action, detail) VALUES (?1, ?2, ?3, ?4)",
        params![at, actor, action, detail],
    )?;
    Ok(())
}

fn insert_note(
    tx: &Connection,
    property_id: i64,
    note: &NoteInput,
    actor: Option<&str>,
    method: CollectionMethod,
    at: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO property_notes(property_id, kind, body, url, source_name, observed_on,
                                    collection_method, created_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            property_id,
            note.kind,
            note.body,
            note.url,
            note.source_name,
            note.observed_on,
            method.as_str(),
            at,
            actor
        ],
    )?;
    Ok(())
}

/// Adds a property record, with any notes that say where its details came from, all or nothing.
/// `actor` is the self-selected profile; `None` means the record was loaded from a file.
pub fn create(
    db: &Db,
    new: &NewProperty,
    actor: Option<&str>,
    method: CollectionMethod,
) -> Result<PropertyDetail> {
    let details = clean_details(&new.details)?;
    let notes = new
        .notes
        .iter()
        .map(clean_note)
        .collect::<Result<Vec<_>>>()?;
    let new_listings = new
        .listings
        .iter()
        .map(listings::clean_new)
        .collect::<Result<Vec<_>>>()?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        if let Some((by_pid, existing)) = find_duplicate(&tx, &details, None)? {
            return Err(duplicate_error(by_pid, &existing));
        }
        tx.execute(
            "INSERT INTO properties(address, community, postal_code, pid, bedrooms, bathrooms,
                                    floor_area_sqft, year_built, lot_size_sqft, collection_method,
                                    created_at, created_by, updated_at, updated_by,
                                    lot_frontage_ft, lot_depth_ft)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?11, ?12, ?13, ?14)",
            params![
                details.address,
                details.community,
                details.postal_code,
                details.pid,
                details.bedrooms,
                details.bathrooms,
                details.floor_area_sqft,
                details.year_built,
                details.lot_size_sqft,
                method.as_str(),
                at,
                actor,
                details.lot_frontage_ft,
                details.lot_depth_ft
            ],
        )?;
        let id = tx.last_insert_rowid();
        record_change(
            &tx,
            &ChangeRow {
                property_id: id,
                at: &at,
                actor,
                action: "created",
                field: "record",
                old: None,
                new: Some(&details.address),
                reason: "",
            },
        )?;
        for note in &notes {
            insert_note(&tx, id, note, actor, method, &at)?;
        }
        for listing in &new_listings {
            listings::insert_in(&tx, id, listing, actor, method, &at)?;
        }
        // The profile that added it has seen it. The other profile is told it is new.
        if let Some(profile) = actor {
            viewed::record_in(&tx, profile, id, &at)?;
        }
        alerts::notify_new_property(&tx, id, actor, &at)?;
        audit(
            &tx,
            &at,
            actor,
            "property.create",
            &format!("record {id}: {} ({})", details.address, method.as_str()),
        )?;
        tx.commit()?;
        detail_in(conn, id)
    })
}

/// The details as the text each is stored and compared as.
fn field_values(d: &PropertyInput) -> Vec<(&'static str, Option<String>)> {
    vec![
        ("address", Some(d.address.clone())),
        ("community", Some(d.community.clone())),
        ("postal_code", d.postal_code.clone()),
        ("pid", d.pid.clone()),
        ("bedrooms", d.bedrooms.map(|v| v.to_string())),
        ("bathrooms", d.bathrooms.map(|v| v.to_string())),
        ("floor_area_sqft", d.floor_area_sqft.map(|v| v.to_string())),
        ("year_built", d.year_built.map(|v| v.to_string())),
        ("lot_size_sqft", d.lot_size_sqft.map(|v| v.to_string())),
        ("lot_frontage_ft", d.lot_frontage_ft.map(|v| v.to_string())),
        ("lot_depth_ft", d.lot_depth_ft.map(|v| v.to_string())),
    ]
}

impl From<&Property> for PropertyInput {
    fn from(p: &Property) -> Self {
        PropertyInput {
            address: p.address.clone(),
            community: p.community.clone(),
            postal_code: p.postal_code.clone(),
            pid: p.pid.clone(),
            bedrooms: p.bedrooms,
            bathrooms: p.bathrooms,
            floor_area_sqft: p.floor_area_sqft,
            year_built: p.year_built,
            lot_size_sqft: p.lot_size_sqft,
            lot_frontage_ft: p.lot_frontage_ft,
            lot_depth_ft: p.lot_depth_ft,
        }
    }
}

/// Replaces a record's details with `input`. Each detail that changed is written to the history
/// with its old and new value. An edit that changes nothing is refused rather than recorded.
pub fn update(
    db: &Db,
    id: i64,
    input: &PropertyInput,
    actor: Option<&str>,
) -> Result<PropertyDetail> {
    let details = clean_details(input)?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let current = load(&tx, id)?;
        if current.archived_at.is_some() {
            return Err(Error::validation("Archived. Restore it first."));
        }
        let before = field_values(&PropertyInput::from(&current));
        let after = field_values(&details);
        let changed: Vec<_> = before
            .iter()
            .zip(after.iter())
            .filter(|(b, a)| b.1 != a.1)
            .collect();
        if changed.is_empty() {
            return Err(Error::validation("Nothing changed."));
        }
        if let Some((by_pid, existing)) = find_duplicate(&tx, &details, Some(id))? {
            return Err(duplicate_error(by_pid, &existing));
        }
        tx.execute(
            "UPDATE properties SET address = ?1, community = ?2, postal_code = ?3, pid = ?4,
                    bedrooms = ?5, bathrooms = ?6, floor_area_sqft = ?7, year_built = ?8,
                    lot_size_sqft = ?9, updated_at = ?10, updated_by = ?11,
                    lot_frontage_ft = ?13, lot_depth_ft = ?14
             WHERE id = ?12",
            params![
                details.address,
                details.community,
                details.postal_code,
                details.pid,
                details.bedrooms,
                details.bathrooms,
                details.floor_area_sqft,
                details.year_built,
                details.lot_size_sqft,
                at,
                actor,
                id,
                details.lot_frontage_ft,
                details.lot_depth_ft
            ],
        )?;
        let mut summary = Vec::new();
        for (before, after) in &changed {
            record_change(
                &tx,
                &ChangeRow {
                    property_id: id,
                    at: &at,
                    actor,
                    action: "edited",
                    field: before.0,
                    old: before.1.as_deref(),
                    new: after.1.as_deref(),
                    reason: "",
                },
            )?;
            summary.push(field_label(before.0));
        }
        audit(
            &tx,
            &at,
            actor,
            "property.edit",
            &format!("record {id}: changed {}", summary.join(", ")),
        )?;
        tx.commit()?;
        detail_in(conn, id)
    })
}

/// Hides a record from lists. The record, its notes and its history all stay. `reason` is
/// optional.
pub fn archive(db: &Db, id: i64, actor: Option<&str>, reason: &str) -> Result<PropertyDetail> {
    let reason = clean_reason(reason)?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let current = load(&tx, id)?;
        if current.archived_at.is_some() {
            return Err(Error::validation("This property is already archived."));
        }
        tx.execute(
            "UPDATE properties SET archived_at = ?1, archived_by = ?2 WHERE id = ?3",
            params![at, actor, id],
        )?;
        record_change(
            &tx,
            &ChangeRow {
                property_id: id,
                at: &at,
                actor,
                action: "archived",
                field: "record",
                old: None,
                new: None,
                reason: &reason,
            },
        )?;
        audit(
            &tx,
            &at,
            actor,
            "property.archive",
            &format!("record {id}: {}", current.address),
        )?;
        tx.commit()?;
        detail_in(conn, id)
    })
}

pub fn restore(db: &Db, id: i64, actor: Option<&str>) -> Result<PropertyDetail> {
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let current = load(&tx, id)?;
        if current.archived_at.is_none() {
            return Err(Error::validation("This property is not archived."));
        }
        tx.execute(
            "UPDATE properties SET archived_at = NULL, archived_by = NULL WHERE id = ?1",
            [id],
        )?;
        record_change(
            &tx,
            &ChangeRow {
                property_id: id,
                at: &at,
                actor,
                action: "restored",
                field: "record",
                old: None,
                new: None,
                reason: "",
            },
        )?;
        audit(
            &tx,
            &at,
            actor,
            "property.restore",
            &format!("record {id}: {}", current.address),
        )?;
        tx.commit()?;
        detail_in(conn, id)
    })
}

/// Adds a source note or an external reference to a record. A note is never edited or removed;
/// a wrong one is answered by a newer one.
pub fn add_note(
    db: &Db,
    id: i64,
    note: &NoteInput,
    actor: Option<&str>,
    method: CollectionMethod,
) -> Result<PropertyDetail> {
    let note = clean_note(note)?;
    let at = Utc::now().to_rfc3339();
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        let current = load(&tx, id)?;
        if current.archived_at.is_some() {
            return Err(Error::validation("Archived. Restore it first."));
        }
        insert_note(&tx, id, &note, actor, method, &at)?;
        audit(
            &tx,
            &at,
            actor,
            "property.note",
            &format!("record {id}: added a {}", note.kind.replace('_', " ")),
        )?;
        tx.commit()?;
        detail_in(conn, id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_FILE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/manual/housing-examples/1646-grandview-road.property.json"
    );

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn details(address: &str) -> PropertyInput {
        PropertyInput {
            address: address.into(),
            community: "gibsons".into(),
            ..Default::default()
        }
    }

    fn new(address: &str) -> NewProperty {
        NewProperty {
            details: details(address),
            notes: Vec::new(),
            listings: Vec::new(),
        }
    }

    fn source_note(body: &str) -> NoteInput {
        NoteInput {
            kind: "source_note".into(),
            body: body.into(),
            ..Default::default()
        }
    }

    fn reference(label: &str, url: &str) -> NoteInput {
        NoteInput {
            kind: "reference".into(),
            body: label.into(),
            url: Some(url.into()),
            ..Default::default()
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

    // ---- creating and reading ----

    #[test]
    fn creates_a_record_with_who_and_when_and_how() {
        let db = db();
        let made = create(
            &db,
            &new("12 Test Road"),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let p = &made.property;
        assert_eq!(p.address, "12 Test Road");
        assert_eq!(p.community_name, "Gibsons, BC");
        assert_eq!(p.collection_method, "manual");
        assert_eq!(p.created_by.as_deref(), Some("p1"));
        assert_eq!(p.updated_by.as_deref(), Some("p1"));
        assert!(p.archived_at.is_none());
        assert!(chrono::DateTime::parse_from_rfc3339(&p.created_at).is_ok());
        assert_eq!(made.changes.len(), 1);
        assert_eq!(made.changes[0].action, "created");
        assert_eq!(made.changes[0].profile_id.as_deref(), Some("p1"));
        assert_eq!(db.audit_count("property.create").unwrap(), 1);
    }

    #[test]
    fn a_record_loaded_from_a_file_has_no_profile() {
        let db = db();
        let made = create(&db, &new("12 Test Road"), None, CollectionMethod::Imported).unwrap();
        assert_eq!(made.property.created_by, None);
        assert_eq!(made.property.collection_method, "imported");
    }

    #[test]
    fn details_other_than_address_and_community_may_be_left_out() {
        let db = db();
        let p = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual)
            .unwrap()
            .property;
        assert_eq!(p.postal_code, None);
        assert_eq!(p.pid, None);
        assert_eq!(p.bedrooms, None);
        assert_eq!(p.bathrooms, None);
        assert_eq!(p.floor_area_sqft, None);
        assert_eq!(p.year_built, None);
        assert_eq!(p.lot_size_sqft, None);
    }

    #[test]
    fn details_are_normalised_before_they_are_stored() {
        let db = db();
        let mut n = new("  12   Test \t Road ");
        n.details.postal_code = Some(" v0n-1v5 ".into());
        n.details.pid = Some("008 724 806".into());
        n.details.bathrooms = Some(2.5);
        let p = create(&db, &n, None, CollectionMethod::Manual)
            .unwrap()
            .property;
        assert_eq!(p.address, "12 Test Road");
        assert_eq!(p.postal_code.as_deref(), Some("V0N 1V5"));
        assert_eq!(p.pid.as_deref(), Some("008-724-806"));
        assert_eq!(p.bathrooms, Some(2.5));
    }

    #[test]
    fn blank_optional_text_is_stored_as_missing() {
        let db = db();
        let mut n = new("12 Test Road");
        n.details.postal_code = Some("  ".into());
        n.details.pid = Some("".into());
        let p = create(&db, &n, None, CollectionMethod::Manual)
            .unwrap()
            .property;
        assert_eq!((p.postal_code, p.pid), (None, None));
    }

    // ---- validation ----

    #[test]
    fn rejects_bad_details_with_readable_messages() {
        let db = db();
        let bad = |edit: &dyn Fn(&mut PropertyInput)| {
            let mut n = new("12 Test Road");
            edit(&mut n.details);
            message(create(&db, &n, None, CollectionMethod::Manual))
        };
        assert!(bad(&|d| d.address = "  ".into()).contains("Enter the address"));
        assert!(
            bad(&|d| d.address = "x".repeat(MAX_ADDRESS_CHARS + 1)).contains("characters or fewer")
        );
        assert!(bad(&|d| d.address = "12 Test\u{7} Road".into()).contains("control characters"));
        assert!(bad(&|d| d.community = "".into()).contains("Choose a community"));
        assert!(bad(&|d| d.community = "area-a".into()).contains("listed community"));
        assert!(bad(&|d| d.postal_code = Some("12345".into())).contains("V0N 1V5"));
        assert!(bad(&|d| d.postal_code = Some("V0N 1V".into())).contains("V0N 1V5"));
        assert!(bad(&|d| d.pid = Some("12345678".into())).contains("nine digits"));
        assert!(bad(&|d| d.pid = Some("00A-724-806".into())).contains("nine digits"));
        assert!(bad(&|d| d.bedrooms = Some(-1)).contains("Beds"));
        assert!(bad(&|d| d.bedrooms = Some(31)).contains("Beds"));
        assert!(bad(&|d| d.bathrooms = Some(2.3)).contains("Baths"));
        assert!(bad(&|d| d.bathrooms = Some(-1.0)).contains("Baths"));
        assert!(bad(&|d| d.bathrooms = Some(f64::NAN)).contains("Baths"));
        assert!(bad(&|d| d.floor_area_sqft = Some(0)).contains("Floor"));
        assert!(bad(&|d| d.floor_area_sqft = Some(MAX_FLOOR_AREA_SQFT + 1)).contains("Floor"));
        assert!(bad(&|d| d.year_built = Some(1799)).contains("Built"));
        assert!(bad(&|d| d.year_built = Some(3000)).contains("Built"));
        assert!(bad(&|d| d.lot_size_sqft = Some(0)).contains("Lot:"));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM properties"), 0);
    }

    #[test]
    fn a_bad_note_stops_the_whole_record_from_being_saved() {
        let db = db();
        let mut n = new("12 Test Road");
        n.notes = vec![
            source_note("fine"),
            reference("link", "javascript:alert(1)"),
        ];
        assert!(message(create(&db, &n, None, CollectionMethod::Manual)).contains("http"));
        assert_eq!(count(&db, "SELECT COUNT(*) FROM properties"), 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_notes"), 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_changes"), 0);
    }

    // ---- duplicates ----

    #[test]
    fn refuses_a_second_record_for_the_same_pid() {
        let db = db();
        let mut a = new("12 Test Road");
        a.details.pid = Some("008-724-806".into());
        create(&db, &a, None, CollectionMethod::Manual).unwrap();
        let mut b = new("14 Other Road");
        b.details.pid = Some("008724806".into());
        let m = message(create(&db, &b, None, CollectionMethod::Manual));
        assert!(
            m.contains("PID already used") && m.contains("12 Test Road"),
            "{m}"
        );
    }

    #[test]
    fn refuses_the_same_address_typed_again_in_the_same_community() {
        let db = db();
        create(&db, &new("12 Test Road"), None, CollectionMethod::Manual).unwrap();
        let m = message(create(
            &db,
            &new("12  TEST road."),
            None,
            CollectionMethod::Manual,
        ));
        assert!(m.contains("Address already used"), "{m}");
        // The same street address in another community is a different place.
        let mut elsewhere = new("12 Test Road");
        elsewhere.details.community = "sechelt".into();
        create(&db, &elsewhere, None, CollectionMethod::Manual).unwrap();
    }

    #[test]
    fn a_duplicate_of_an_archived_record_says_to_restore_it() {
        let db = db();
        let first = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual).unwrap();
        archive(&db, first.property.id, Some("p1"), "").unwrap();
        let m = message(create(
            &db,
            &new("12 Test Road"),
            None,
            CollectionMethod::Manual,
        ));
        assert!(m.contains("Archived") && m.contains("restore"), "{m}");
    }

    // ---- editing ----

    #[test]
    fn an_edit_records_each_changed_detail_with_its_old_and_new_value() {
        let db = db();
        let made = create(
            &db,
            &new("12 Test Road"),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let id = made.property.id;
        let mut next = PropertyInput::from(&made.property);
        next.bedrooms = Some(3);
        next.lot_size_sqft = Some(43_560);
        next.community = "sechelt".into();
        let edited = update(&db, id, &next, Some("p2")).unwrap();

        assert_eq!(edited.property.bedrooms, Some(3));
        assert_eq!(edited.property.updated_by.as_deref(), Some("p2"));
        assert_eq!(edited.property.created_by.as_deref(), Some("p1"));
        let edits: Vec<_> = edited
            .changes
            .iter()
            .filter(|c| c.action == "edited")
            .collect();
        assert_eq!(edits.len(), 3);
        let lot = edits.iter().find(|c| c.field == "lot_size_sqft").unwrap();
        assert_eq!(lot.old_text, None);
        assert_eq!(lot.new_text.as_deref(), Some("43,560 ft²"));
        assert_eq!(lot.profile_id.as_deref(), Some("p2"));
        let community = edits.iter().find(|c| c.field == "community").unwrap();
        assert_eq!(community.old_text.as_deref(), Some("Gibsons, BC"));
        assert_eq!(community.new_text.as_deref(), Some("Sechelt, BC"));
        assert_eq!(db.audit_count("property.edit").unwrap(), 1);
    }

    #[test]
    fn clearing_a_detail_is_recorded_as_cleared() {
        let db = db();
        let mut n = new("12 Test Road");
        n.details.bedrooms = Some(3);
        let made = create(&db, &n, None, CollectionMethod::Manual).unwrap();
        let mut next = PropertyInput::from(&made.property);
        next.bedrooms = None;
        let edited = update(&db, made.property.id, &next, Some("p1")).unwrap();
        assert_eq!(edited.property.bedrooms, None);
        let c = edited
            .changes
            .iter()
            .find(|c| c.field == "bedrooms")
            .unwrap();
        assert_eq!(c.old_text.as_deref(), Some("3"));
        assert_eq!(c.new_text, None);
    }

    #[test]
    fn an_edit_that_changes_nothing_is_refused_and_writes_nothing() {
        let db = db();
        let made = create(
            &db,
            &new("12 Test Road"),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let same = PropertyInput::from(&made.property);
        assert!(
            message(update(&db, made.property.id, &same, Some("p1"))).contains("Nothing changed")
        );
        // Re-typing a value in another spelling is still no change.
        let mut respelled = same.clone();
        respelled.address = "  12  Test Road ".into();
        assert!(
            message(update(&db, made.property.id, &respelled, Some("p1")))
                .contains("Nothing changed")
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_changes"), 1);
    }

    #[test]
    fn an_edit_cannot_take_another_records_pid_or_address() {
        let db = db();
        let mut a = new("12 Test Road");
        a.details.pid = Some("008-724-806".into());
        create(&db, &a, None, CollectionMethod::Manual).unwrap();
        let b = create(&db, &new("14 Other Road"), None, CollectionMethod::Manual).unwrap();

        let mut next = PropertyInput::from(&b.property);
        next.pid = Some("008-724-806".into());
        assert!(message(update(&db, b.property.id, &next, None)).contains("PID already used"));

        let mut next = PropertyInput::from(&b.property);
        next.address = "12 test road".into();
        assert!(message(update(&db, b.property.id, &next, None)).contains("Address already used"));
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM property_changes WHERE action = 'edited'"
            ),
            0
        );
    }

    #[test]
    fn an_unknown_record_is_not_found() {
        let db = db();
        assert!(matches!(detail(&db, 99), Err(Error::NotFound(_))));
        assert!(matches!(
            update(&db, 99, &details("x"), None),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            archive(&db, 99, None, ""),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(restore(&db, 99, None), Err(Error::NotFound(_))));
        assert!(matches!(
            add_note(&db, 99, &source_note("x"), None, CollectionMethod::Manual),
            Err(Error::NotFound(_))
        ));
    }

    // ---- archiving ----

    #[test]
    fn archiving_hides_a_record_from_the_list_but_keeps_everything() {
        let db = db();
        let mut n = new("12 Test Road");
        n.notes = vec![source_note("Seen on a listing page.")];
        let made = create(&db, &n, Some("p1"), CollectionMethod::Manual).unwrap();
        let other = create(&db, &new("14 Other Road"), None, CollectionMethod::Manual).unwrap();
        let id = made.property.id;

        let archived = archive(&db, id, Some("p2"), "Sold to someone else.").unwrap();
        assert!(archived.property.archived_at.is_some());
        assert_eq!(archived.property.archived_by.as_deref(), Some("p2"));
        let entry = &archived.changes[0];
        assert_eq!(
            (entry.action.as_str(), entry.reason.as_str()),
            ("archived", "Sold to someone else.")
        );
        assert_eq!(entry.profile_id.as_deref(), Some("p2"));

        let active = list(&db, false).unwrap();
        assert_eq!(
            active.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![other.property.id]
        );
        let all = list(&db, true).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all.last().unwrap().id, id, "archived records come last");
        assert_eq!(archived_count(&db).unwrap(), 1);

        let kept = detail(&db, id).unwrap();
        assert_eq!(kept.notes.len(), 1);
        assert_eq!(kept.changes.len(), 2);
    }

    #[test]
    fn an_archived_record_cannot_be_edited_or_added_to_until_restored() {
        let db = db();
        let made = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual).unwrap();
        let id = made.property.id;
        archive(&db, id, Some("p1"), "").unwrap();

        let mut next = PropertyInput::from(&made.property);
        next.bedrooms = Some(2);
        assert!(message(update(&db, id, &next, None)).contains("Restore"));
        assert!(
            message(add_note(
                &db,
                id,
                &source_note("x"),
                None,
                CollectionMethod::Manual
            ))
            .contains("Restore")
        );
        assert!(message(archive(&db, id, None, "")).contains("already archived"));

        let back = restore(&db, id, Some("p2")).unwrap();
        assert!(back.property.archived_at.is_none());
        assert_eq!(back.property.archived_by, None);
        assert_eq!(back.changes[0].action, "restored");
        assert!(message(restore(&db, id, None)).contains("not archived"));
        update(&db, id, &next, None).unwrap();
        assert_eq!(list(&db, false).unwrap().len(), 1);
    }

    #[test]
    fn the_reason_for_archiving_is_optional_but_checked() {
        let db = db();
        let made = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual).unwrap();
        let long = "x".repeat(MAX_REASON_CHARS + 1);
        assert!(
            message(archive(&db, made.property.id, None, &long)).contains("characters or fewer")
        );
        assert!(archive(&db, made.property.id, None, "").is_ok());
    }

    // ---- notes ----

    #[test]
    fn source_notes_and_references_keep_who_when_and_how() {
        let db = db();
        let made = create(
            &db,
            &new("12 Test Road"),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let id = made.property.id;
        let with_note = add_note(
            &db,
            id,
            &NoteInput {
                kind: "source_note".into(),
                body: "  Details typed from the saved page.  ".into(),
                url: None,
                source_name: Some("  Zealty   listing ".into()),
                observed_on: Some("2026-12-06".into()),
            },
            Some("p2"),
            CollectionMethod::Manual,
        )
        .unwrap();
        let n = &with_note.notes[0];
        assert_eq!(n.body, "Details typed from the saved page.");
        assert_eq!(n.source_name.as_deref(), Some("Zealty listing"));
        assert_eq!(n.observed_on.as_deref(), Some("2026-12-06"));
        assert_eq!(n.created_by.as_deref(), Some("p2"));
        assert_eq!(n.collection_method, "manual");
        assert!(chrono::DateTime::parse_from_rfc3339(&n.created_at).is_ok());

        let with_link = add_note(
            &db,
            id,
            &reference("Listing page", "https://www.zealty.ca/property/x"),
            Some("p1"),
            CollectionMethod::Manual,
        )
        .unwrap();
        assert_eq!(with_link.notes.len(), 2);
        assert_eq!(with_link.notes[0].kind, "reference", "newest first");
        assert_eq!(db.audit_count("property.note").unwrap(), 2);
    }

    #[test]
    fn rejects_bad_notes() {
        let db = db();
        let id = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual)
            .unwrap()
            .property
            .id;
        let bad = |n: NoteInput| message(add_note(&db, id, &n, None, CollectionMethod::Manual));
        assert!(
            bad(NoteInput {
                kind: "other".into(),
                body: "x".into(),
                ..Default::default()
            })
            .contains("note or link")
        );
        assert!(bad(source_note("   ")).contains("Write the note"));
        assert!(bad(source_note(&"x".repeat(MAX_NOTE_CHARS + 1))).contains("characters or fewer"));
        assert!(bad(source_note("bad\u{0}note")).contains("control characters"));
        assert!(bad(reference("", "https://example.com")).contains("Name the link"));
        assert!(
            bad(NoteInput {
                kind: "reference".into(),
                body: "Listing".into(),
                ..Default::default()
            })
            .contains("link address")
        );
        assert!(
            bad(NoteInput {
                observed_on: Some("12/06/2026".into()),
                ..source_note("x")
            })
            .contains("real date")
        );
        assert!(
            bad(NoteInput {
                observed_on: Some("2026-02-30".into()),
                ..source_note("x")
            })
            .contains("real date")
        );
        assert!(
            bad(NoteInput {
                observed_on: Some("2999-01-01".into()),
                ..source_note("x")
            })
            .contains("future")
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_notes"), 0);
    }

    #[test]
    fn only_plain_web_addresses_are_accepted_for_links() {
        for ok in [
            "https://www.zealty.ca/property/bc/gibsons/1646-grandview-road-mls_r3164590",
            "http://example.com",
            "HTTPS://Example.com/Path?q=1#frag",
        ] {
            assert!(clean_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///C:/secret.txt",
            "ftp://example.com",
            "//example.com",
            "example.com",
            "https://",
            "https:///path",
            "https://user@evil.example/",
            "https://zealty.ca@evil.example/",
            "https://exa mple.com",
            "https://exam\nple.com/",
            "https://nodot",
        ] {
            assert!(clean_url(bad).is_err(), "{bad}");
        }
        assert!(
            clean_url(&format!(
                "https://example.com/{}",
                "a".repeat(MAX_URL_CHARS)
            ))
            .is_err()
        );
    }

    #[test]
    fn notes_and_history_cannot_be_changed_or_deleted() {
        let db = db();
        let mut n = new("12 Test Road");
        n.notes = vec![source_note("kept")];
        create(&db, &n, None, CollectionMethod::Manual).unwrap();
        for sql in [
            "UPDATE property_notes SET body = 'changed'",
            "DELETE FROM property_notes",
            "UPDATE property_changes SET new_value = 'changed'",
            "DELETE FROM property_changes",
        ] {
            let result = db.with_conn(|c| Ok(c.execute(sql, [])));
            assert!(result.unwrap().is_err(), "{sql}");
        }
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_notes"), 1);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM property_changes"), 1);
    }

    #[test]
    fn a_reference_without_a_link_cannot_be_stored_even_by_a_bug() {
        let db = db();
        let id = create(&db, &new("12 Test Road"), None, CollectionMethod::Manual)
            .unwrap()
            .property
            .id;
        let result = db.with_conn(|c| {
            Ok(c.execute(
                "INSERT INTO property_notes(property_id, kind, body, collection_method, created_at)
                 VALUES (?1, 'reference', 'label', 'manual', 't')",
                [id],
            ))
        });
        assert!(result.unwrap().is_err());
    }

    // ---- the example record ----

    #[test]
    fn the_example_record_for_1646_grandview_road_loads() {
        let json = std::fs::read_to_string(EXAMPLE_FILE).expect("the example file exists");
        let record = parse_record(&json).unwrap();
        let db = db();
        let made = create(&db, &record, None, CollectionMethod::Imported).unwrap();
        let p = &made.property;
        assert_eq!(p.address, "1646 Grandview Road");
        assert_eq!(p.postal_code.as_deref(), Some("V0N 1V5"));
        assert_eq!(p.pid.as_deref(), Some("008-724-806"));
        assert_eq!(p.community, "gibsons");
        assert_eq!(p.bedrooms, Some(3));
        assert_eq!(p.bathrooms, Some(2.0));
        assert_eq!(p.floor_area_sqft, Some(1903));
        assert_eq!(p.year_built, Some(1995));
        // The lot and the house are different things with different sizes.
        assert_eq!(p.lot_size_sqft, Some(43_560));
        assert_eq!((p.lot_frontage_ft, p.lot_depth_ft), (Some(306), Some(117)));
        assert_ne!(p.lot_size_sqft, p.floor_area_sqft);
        assert_eq!(p.collection_method, "imported");
        assert_eq!(p.created_by, None);

        // The sale listing is its own record, mapped to the property.
        assert_eq!(made.listings.len(), 1);
        let l = &made.listings[0];
        assert_eq!(l.listing.property_id, p.id);
        assert_eq!(l.listing.listing_number.as_deref(), Some("R3164590"));
        let seen = l.current.as_ref().unwrap();
        assert_eq!(
            (
                seen.status.as_str(),
                seen.asking_price,
                seen.observed_on.as_str()
            ),
            ("active", Some(949_000), "2026-12-06")
        );
        assert_eq!(seen.source_name, "Zealty");
        assert!(
            seen.source_url
                .as_deref()
                .unwrap()
                .contains("zealty.ca/property/bc/gibsons/1646-grandview-road")
        );

        assert_eq!(made.notes.len(), 3);
        // Notes are shown as written, so they are short, and each says where and when.
        for n in &made.notes {
            assert_eq!(n.kind, "source_note");
            assert_eq!(n.observed_on.as_deref(), Some("2026-12-06"));
            assert_eq!(n.source_name.as_deref(), Some("Zealty PDF"));
            assert!(n.body.chars().count() < 100, "{}", n.body);
        }
        // Price and status are on the listing and not repeated in prose.
        assert!(made.notes.iter().all(|n| !n.body.contains("949,000")));
        // The listing's own wording is not copied into the record.
        assert!(
            made.notes
                .iter()
                .all(|n| !n.body.contains("Bonniebrook Beach"))
        );
        // Loading the same file twice is refused rather than duplicated, and nothing of the
        // second attempt is kept.
        assert!(
            message(create(&db, &record, None, CollectionMethod::Imported))
                .contains("PID already used")
        );
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listings"), 1);
    }

    #[test]
    fn the_lots_sides_are_its_own_details_apart_from_the_house() {
        let db = db();
        let mut n = new("12 Test Road");
        n.details.lot_size_sqft = Some(43_560);
        n.details.lot_frontage_ft = Some(306);
        n.details.lot_depth_ft = Some(117);
        n.details.floor_area_sqft = Some(1903);
        let made = create(&db, &n, None, CollectionMethod::Manual).unwrap();
        let p = &made.property;
        // They need not multiply to the area: lots are often irregular, and nothing is "fixed".
        assert_eq!((p.lot_frontage_ft, p.lot_depth_ft), (Some(306), Some(117)));
        assert_eq!(
            (p.lot_size_sqft, p.floor_area_sqft),
            (Some(43_560), Some(1903))
        );

        let mut next = PropertyInput::from(p);
        next.lot_depth_ft = Some(140);
        let edited = update(&db, p.id, &next, Some("p1")).unwrap();
        let c = edited
            .changes
            .iter()
            .find(|c| c.field == "lot_depth_ft")
            .unwrap();
        assert_eq!(c.field_label, "Depth");
        assert_eq!(
            (c.old_text.as_deref(), c.new_text.as_deref()),
            (Some("117 ft"), Some("140 ft"))
        );

        for (side, field) in [(0, "frontage"), (MAX_LOT_SIDE_FT + 1, "depth")] {
            let mut bad = new("14 Other Road");
            bad.details.lot_frontage_ft = Some(side);
            bad.details.lot_depth_ft = Some(side);
            let m = message(create(&db, &bad, None, CollectionMethod::Manual));
            assert!(m.contains("Frontage"), "{field}: {m}");
        }
        let mut bad = new("14 Other Road");
        bad.details.lot_depth_ft = Some(-3);
        assert!(message(create(&db, &bad, None, CollectionMethod::Manual)).contains("Depth"));
    }

    #[test]
    fn a_property_whose_listing_is_already_recorded_is_not_created() {
        let db = db();
        let seen = || crate::listings::NewListing {
            listing_number: Some("R1".into()),
            observation: crate::listings::ObservationInput {
                observed_on: "2026-12-06".into(),
                status: "active".into(),
                source_name: "Zealty".into(),
                ..Default::default()
            },
        };
        let mut first = new("12 Test Road");
        first.listings = vec![seen()];
        create(&db, &first, None, CollectionMethod::Manual).unwrap();

        let mut second = new("14 Other Road");
        second.listings = vec![seen()];
        let m = message(create(&db, &second, None, CollectionMethod::Manual));
        assert!(
            m.contains("already exists") && m.contains("12 Test Road"),
            "{m}"
        );
        // All or nothing: the second property was not left behind without its listing.
        assert_eq!(count(&db, "SELECT COUNT(*) FROM properties"), 1);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM listings"), 1);
    }

    #[test]
    fn a_bad_file_says_so() {
        assert!(message(parse_record("not json")).contains("could not be read"));
        assert!(message(parse_record(r#"{"bedrooms": "three"}"#)).contains("could not be read"));
    }

    #[test]
    fn thousands_separators() {
        assert_eq!(with_thousands(0), "0");
        assert_eq!(with_thousands(999), "999");
        assert_eq!(with_thousands(1903), "1,903");
        assert_eq!(with_thousands(43_560), "43,560");
        assert_eq!(with_thousands(1_000_000), "1,000,000");
    }
}
