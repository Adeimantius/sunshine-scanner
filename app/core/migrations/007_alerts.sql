-- Alerts and last-viewed dates (ticket #16). Everything here belongs to one profile, so one
-- profile's choices never change the other's. A profile is a self-selected name, not a verified
-- identity.

-- What a profile wants to hear about. `property_id` 0 is the profile's own defaults, and any other
-- value is a rule for that one property. A kind with no row follows the default, and a default
-- with no row is on, so an alert type added later is on until someone turns it off.
CREATE TABLE alert_rules (
    profile_id  TEXT    NOT NULL REFERENCES profiles(id),
    property_id INTEGER NOT NULL DEFAULT 0,
    kind        TEXT    NOT NULL,
    enabled     INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    PRIMARY KEY (profile_id, property_id, kind)
);

-- How one profile treats one property. No row means "use my defaults". `custom` uses that
-- property's own rows in `alert_rules`, and `off` means no alerts about it at all.
CREATE TABLE alert_property_modes (
    profile_id  TEXT    NOT NULL REFERENCES profiles(id),
    property_id INTEGER NOT NULL REFERENCES properties(id),
    mode        TEXT    NOT NULL CHECK (mode IN ('custom', 'off')),
    PRIMARY KEY (profile_id, property_id)
);

-- The queue. An alert waits here until the profile reads or dismisses it. Nothing is sent
-- anywhere: there is no email or push channel (plan/LAN-NO-AUTH-DECISION.md).
CREATE TABLE alerts (
    id             INTEGER PRIMARY KEY,
    profile_id     TEXT    NOT NULL REFERENCES profiles(id),
    property_id    INTEGER NOT NULL REFERENCES properties(id),
    -- The alert types that were switched on and triggered, comma separated, for example
    -- 'price_cut,status_changed'. One alert per sighting, however many things it changed.
    kinds          TEXT    NOT NULL,
    observation_id INTEGER REFERENCES listing_observations(id),
    -- The sighting as it looked when the alert was made, with its events, so the alert still
    -- reads correctly if the history is later corrected. NULL for a new property.
    snapshot       TEXT,
    -- The self-selected profile who made the change. NULL when it came from a file or a feed.
    caused_by      TEXT REFERENCES profiles(id),
    created_at     TEXT    NOT NULL,
    read_at        TEXT,
    dismissed_at   TEXT
);

-- The same sighting never alerts the same profile twice, however often it is checked or loaded.
CREATE UNIQUE INDEX alerts_once_per_sighting ON alerts(profile_id, observation_id)
    WHERE observation_id IS NOT NULL;
CREATE UNIQUE INDEX alerts_once_per_new_property ON alerts(profile_id, property_id)
    WHERE kinds = 'new_property';
CREATE INDEX alerts_inbox ON alerts(profile_id, dismissed_at, id);

-- Only reading and dismissing may change. What an alert says never changes, and none is deleted.
CREATE TRIGGER alerts_content_is_fixed
BEFORE UPDATE OF profile_id, property_id, kinds, observation_id, snapshot, caused_by, created_at ON alerts
BEGIN
    SELECT RAISE(ABORT, 'what an alert says cannot be changed');
END;

CREATE TRIGGER alerts_no_delete BEFORE DELETE ON alerts
BEGIN
    SELECT RAISE(ABORT, 'alerts are kept and cannot be deleted');
END;

-- The last time each profile opened each property, to say what changed since.
CREATE TABLE property_views (
    profile_id  TEXT    NOT NULL REFERENCES profiles(id),
    property_id INTEGER NOT NULL REFERENCES properties(id),
    viewed_at   TEXT    NOT NULL,
    PRIMARY KEY (profile_id, property_id)
);
