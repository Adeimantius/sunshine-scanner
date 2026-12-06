-- Property records kept by hand (ticket #11): one row per physical property.
--
-- Everything here is typed in by a person or loaded from a file a person saved, so none of it is
-- confirmed against a source. Listings, prices and status history are separate (tickets #10 and
-- #12) and will refer to a property by id.
CREATE TABLE properties (
    id                INTEGER PRIMARY KEY,
    address           TEXT NOT NULL,
    -- One of the community ids in `market::COMMUNITIES`. Chosen by a person, not checked against
    -- boundary data.
    community         TEXT NOT NULL,
    postal_code       TEXT,
    -- BC parcel identifier, always stored as NNN-NNN-NNN.
    pid               TEXT,
    bedrooms          INTEGER CHECK (bedrooms IS NULL OR bedrooms BETWEEN 0 AND 30),
    bathrooms         REAL    CHECK (bathrooms IS NULL OR (bathrooms >= 0 AND bathrooms <= 30)),
    floor_area_sqft   INTEGER CHECK (floor_area_sqft IS NULL OR floor_area_sqft > 0),
    year_built        INTEGER CHECK (year_built IS NULL OR year_built BETWEEN 1800 AND 2300),
    -- Lot size as a person entered it, in square feet. Parcel-fabric lot size is separate (PRD 6.10).
    lot_size_sqft     INTEGER CHECK (lot_size_sqft IS NULL OR lot_size_sqft > 0),
    -- How the record got here: 'manual' (typed in the app) or 'imported' (loaded from a saved file).
    collection_method TEXT NOT NULL CHECK (collection_method IN ('manual', 'imported')),
    created_at        TEXT NOT NULL,
    -- The self-selected profile, not a verified identity. NULL when loaded from a file.
    created_by        TEXT REFERENCES profiles(id),
    updated_at        TEXT NOT NULL,
    updated_by        TEXT REFERENCES profiles(id),
    -- Archiving hides a record from lists. Nothing is ever deleted.
    archived_at       TEXT,
    archived_by       TEXT REFERENCES profiles(id)
);

-- One PID is one parcel, so two records cannot share it. A person who needs the old record back
-- restores it instead of adding a second one.
CREATE UNIQUE INDEX properties_pid ON properties(pid) WHERE pid IS NOT NULL;

-- Source notes and external references. Append-only: a mistaken note is answered by a newer one,
-- so the record of what was written, by whom and when stays intact.
CREATE TABLE property_notes (
    id                INTEGER PRIMARY KEY,
    property_id       INTEGER NOT NULL REFERENCES properties(id),
    -- 'source_note' says what was seen and where. 'reference' is a link to follow.
    kind              TEXT NOT NULL CHECK (kind IN ('source_note', 'reference')),
    -- The note text, or for a reference the label that says what the link is.
    body              TEXT NOT NULL,
    url               TEXT,
    source_name       TEXT,
    -- The day the person looked at the source (YYYY-MM-DD), which can be before it was typed in.
    observed_on       TEXT,
    collection_method TEXT NOT NULL CHECK (collection_method IN ('manual', 'imported')),
    created_at        TEXT NOT NULL,
    created_by        TEXT REFERENCES profiles(id),
    CHECK (kind <> 'reference' OR url IS NOT NULL)
);

CREATE INDEX property_notes_by_property ON property_notes(property_id, id);

CREATE TRIGGER property_notes_no_update BEFORE UPDATE ON property_notes
BEGIN
    SELECT RAISE(ABORT, 'property notes are append-only and cannot be changed');
END;

CREATE TRIGGER property_notes_no_delete BEFORE DELETE ON property_notes
BEGIN
    SELECT RAISE(ABORT, 'property notes are append-only and cannot be deleted');
END;

-- Every change to a property record, with who made it, when, and the value before and after.
-- Append-only, like the source history.
CREATE TABLE property_changes (
    id          INTEGER PRIMARY KEY,
    property_id INTEGER NOT NULL REFERENCES properties(id),
    at          TEXT NOT NULL,
    profile_id  TEXT REFERENCES profiles(id),
    -- 'created', 'edited', 'archived' or 'restored'.
    action      TEXT NOT NULL CHECK (action IN ('created', 'edited', 'archived', 'restored')),
    -- The detail that changed, or 'record' for the record as a whole.
    field       TEXT NOT NULL,
    old_value   TEXT,
    new_value   TEXT,
    reason      TEXT NOT NULL DEFAULT ''
);

CREATE INDEX property_changes_by_property ON property_changes(property_id, id);

CREATE TRIGGER property_changes_no_update BEFORE UPDATE ON property_changes
BEGIN
    SELECT RAISE(ABORT, 'the property history is append-only and cannot be changed');
END;

CREATE TRIGGER property_changes_no_delete BEFORE DELETE ON property_changes
BEGIN
    SELECT RAISE(ABORT, 'the property history is append-only and cannot be deleted');
END;
