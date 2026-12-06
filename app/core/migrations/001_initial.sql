CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- Profiles are named, self-selected household identities. They are not verified accounts.
-- The id is stable (it names the profile's reports folder); only the display name changes.
CREATE TABLE profiles (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL COLLATE NOCASE UNIQUE,
    preferences TEXT NOT NULL DEFAULT '{}',
    created_at  TEXT NOT NULL
);

INSERT INTO profiles(id, name, created_at) VALUES
    ('p1', 'Profile 1', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    ('p2', 'Profile 2', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));

-- Material actions. profile_id is whichever profile was selected, not a verified identity.
CREATE TABLE audit_log (
    id         INTEGER PRIMARY KEY,
    at         TEXT NOT NULL,
    profile_id TEXT,
    action     TEXT NOT NULL,
    detail     TEXT NOT NULL DEFAULT ''
);

-- One row per scan run. scheduled_for is unique so a slot can never run twice.
CREATE TABLE scan_runs (
    id            INTEGER PRIMARY KEY,
    scheduled_for TEXT UNIQUE,
    trigger       TEXT NOT NULL,
    started_at    TEXT NOT NULL,
    finished_at   TEXT,
    status        TEXT NOT NULL,
    late          INTEGER NOT NULL DEFAULT 0,
    message       TEXT NOT NULL DEFAULT ''
);
