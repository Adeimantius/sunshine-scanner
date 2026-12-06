-- Listings are events that happen to a property (ticket #10 and #12 build on this).
--
-- A property is the physical thing and the root for every physical detail. A listing is an
-- agreement to sell it, seen on a source on certain days. So the house's size, the lot's size and
-- the PID live on `properties`, and the asking price and status live on a listing's observations.
-- A listing is mapped to exactly one property, and that mapping can be corrected (and is kept).

-- The lot is not the house: its frontage and depth are its own details, and they need not multiply
-- to its area (lots are often irregular).
ALTER TABLE properties ADD COLUMN lot_frontage_ft INTEGER
    CHECK (lot_frontage_ft IS NULL OR lot_frontage_ft > 0);
ALTER TABLE properties ADD COLUMN lot_depth_ft INTEGER
    CHECK (lot_depth_ft IS NULL OR lot_depth_ft > 0);

CREATE TABLE listings (
    id                INTEGER PRIMARY KEY,
    -- The property it is mapped to. Changed only by a recorded move (`listing_moves`).
    property_id       INTEGER NOT NULL REFERENCES properties(id),
    -- The MLS(R) number, when it has one. It identifies the listing whichever site it was seen on.
    listing_number    TEXT,
    collection_method TEXT NOT NULL CHECK (collection_method IN ('manual', 'imported')),
    created_at        TEXT NOT NULL,
    created_by        TEXT REFERENCES profiles(id),
    mapped_at         TEXT NOT NULL,
    mapped_by         TEXT REFERENCES profiles(id)
);

-- One listing number is one listing. Seeing it on a second site adds an observation, not a listing.
CREATE UNIQUE INDEX listings_number ON listings(listing_number) WHERE listing_number IS NOT NULL;
CREATE INDEX listings_by_property ON listings(property_id);

CREATE TRIGGER listings_no_delete BEFORE DELETE ON listings
BEGIN
    SELECT RAISE(ABORT, 'listings are kept and cannot be deleted');
END;

-- What a person saw on a source on a day: the status and the asking price. Append-only. The
-- current state of a listing is its newest observation, and the older ones are its history.
-- The day is when the person looked, not an official listing date.
CREATE TABLE listing_observations (
    id                INTEGER PRIMARY KEY,
    listing_id        INTEGER NOT NULL REFERENCES listings(id),
    observed_on       TEXT NOT NULL,
    status            TEXT NOT NULL CHECK (status IN ('active', 'pending', 'sold', 'expired', 'cancelled', 'withdrawn')),
    -- Whole dollars. Blank when the source showed none. This is an asking price, never a sale price.
    asking_price      INTEGER CHECK (asking_price IS NULL OR asking_price > 0),
    source_name       TEXT NOT NULL,
    source_url        TEXT,
    note              TEXT,
    collection_method TEXT NOT NULL CHECK (collection_method IN ('manual', 'imported')),
    created_at        TEXT NOT NULL,
    created_by        TEXT REFERENCES profiles(id)
);

CREATE INDEX listing_observations_by_listing ON listing_observations(listing_id, observed_on, id);

CREATE TRIGGER listing_observations_no_update BEFORE UPDATE ON listing_observations
BEGIN
    SELECT RAISE(ABORT, 'listing observations are append-only and cannot be changed');
END;

CREATE TRIGGER listing_observations_no_delete BEFORE DELETE ON listing_observations
BEGIN
    SELECT RAISE(ABORT, 'listing observations are append-only and cannot be deleted');
END;

-- Every correction of which property a listing belongs to. Append-only.
CREATE TABLE listing_moves (
    id               INTEGER PRIMARY KEY,
    listing_id       INTEGER NOT NULL REFERENCES listings(id),
    at               TEXT NOT NULL,
    profile_id       TEXT REFERENCES profiles(id),
    from_property_id INTEGER NOT NULL REFERENCES properties(id),
    to_property_id   INTEGER NOT NULL REFERENCES properties(id),
    reason           TEXT NOT NULL DEFAULT ''
);

CREATE INDEX listing_moves_by_listing ON listing_moves(listing_id, id);

CREATE TRIGGER listing_moves_no_update BEFORE UPDATE ON listing_moves
BEGIN
    SELECT RAISE(ABORT, 'the listing move history is append-only and cannot be changed');
END;

CREATE TRIGGER listing_moves_no_delete BEFORE DELETE ON listing_moves
BEGIN
    SELECT RAISE(ABORT, 'the listing move history is append-only and cannot be deleted');
END;
