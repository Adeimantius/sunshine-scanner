-- Approved data sources and the usage rules that imports and displays must honour.
CREATE TABLE sources (
    id                        TEXT PRIMARY KEY,
    name                      TEXT NOT NULL,
    provider                  TEXT NOT NULL,
    source_url                TEXT NOT NULL,
    licence_name              TEXT NOT NULL,
    licence_url               TEXT NOT NULL,
    attribution               TEXT NOT NULL,
    access_method             TEXT NOT NULL,
    cost                      TEXT NOT NULL,
    trust_level               TEXT NOT NULL,
    refresh_cadence           TEXT NOT NULL,
    caveats                   TEXT NOT NULL,
    status                    TEXT NOT NULL CHECK (status IN ('approved', 'unverified', 'excluded')),
    allow_automated_retrieval INTEGER NOT NULL,
    allow_retention           INTEGER NOT NULL,
    allow_display             INTEGER NOT NULL,
    allow_export              INTEGER NOT NULL,
    updated_at                TEXT NOT NULL
);

-- What each metric means, so a stored value is never separated from its definition.
CREATE TABLE metrics (
    key                 TEXT PRIMARY KEY,
    source_id           TEXT NOT NULL REFERENCES sources(id),
    label               TEXT NOT NULL,
    unit                TEXT NOT NULL,
    price_meaning       TEXT NOT NULL,
    scope_label         TEXT NOT NULL,
    broader_than_target INTEGER NOT NULL,
    caveat              TEXT NOT NULL
);

CREATE TABLE imports (
    id                INTEGER PRIMARY KEY,
    source_id         TEXT NOT NULL REFERENCES sources(id),
    origin            TEXT NOT NULL,
    data_sha256       TEXT NOT NULL,
    started_at        TEXT NOT NULL,
    finished_at       TEXT NOT NULL,
    status            TEXT NOT NULL CHECK (status IN ('completed', 'failed')),
    -- When the data was collected from the publisher (not when it was imported).
    data_retrieved_at TEXT,
    latest_period     TEXT,
    rows_read         INTEGER NOT NULL DEFAULT 0,
    values_new        INTEGER NOT NULL DEFAULT 0,
    values_revised    INTEGER NOT NULL DEFAULT 0,
    values_unchanged  INTEGER NOT NULL DEFAULT 0,
    values_withheld   INTEGER NOT NULL DEFAULT 0,
    message           TEXT NOT NULL,
    details           TEXT NOT NULL DEFAULT ''
);

CREATE TABLE import_files (
    id                INTEGER PRIMARY KEY,
    import_id         INTEGER NOT NULL REFERENCES imports(id),
    source_file       TEXT NOT NULL,
    resource_url      TEXT NOT NULL,
    resource_modified TEXT NOT NULL,
    retrieved_at      TEXT NOT NULL,
    bytes             INTEGER NOT NULL,
    sha256            TEXT NOT NULL,
    rows_in_file      INTEGER NOT NULL,
    rows_used         INTEGER NOT NULL
);

-- Append-only. A later value for the same metric, place and period is a new row; the latest row
-- is the current value and every earlier row stays as history.
CREATE TABLE observations (
    id                       INTEGER PRIMARY KEY,
    source_id                TEXT NOT NULL REFERENCES sources(id),
    import_id                INTEGER NOT NULL REFERENCES imports(id),
    metric                   TEXT NOT NULL REFERENCES metrics(key),
    geography_code           TEXT NOT NULL,
    geography_name           TEXT NOT NULL,
    -- Calendar month in which the transactions were registered, as YYYY-MM.
    period                   TEXT NOT NULL,
    -- NULL when the publisher withheld the value. A withheld value is never zero.
    value                    INTEGER,
    status                   TEXT NOT NULL CHECK (status IN ('reported', 'withheld')),
    collection_method        TEXT NOT NULL CHECK (collection_method IN ('automated', 'manual', 'imported')),
    source_file              TEXT NOT NULL,
    source_resource_modified TEXT NOT NULL,
    -- When the value was collected from the publisher.
    observed_at              TEXT NOT NULL,
    recorded_at              TEXT NOT NULL,
    CHECK (
        (status = 'reported' AND value IS NOT NULL AND value >= 0)
        OR (status = 'withheld' AND value IS NULL)
    )
);

CREATE INDEX observations_lookup
    ON observations(source_id, geography_code, metric, period, id);

CREATE TRIGGER observations_no_update BEFORE UPDATE ON observations
BEGIN
    SELECT RAISE(ABORT, 'observations are append-only and cannot be changed');
END;

CREATE TRIGGER observations_no_delete BEFORE DELETE ON observations
BEGIN
    SELECT RAISE(ABORT, 'observations are append-only and cannot be deleted');
END;
