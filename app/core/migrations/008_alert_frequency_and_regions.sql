-- How often a profile wants to hear, and where a new property has to be for it to alert (#16).

-- `each` shows every change as its own alert. `daily` shows one summary per property per day,
-- made when the inbox is read from the same alerts, so nothing is lost and the choice can be
-- changed back at any time. No row means `each`.
CREATE TABLE alert_profile_settings (
    profile_id TEXT PRIMARY KEY REFERENCES profiles(id),
    frequency  TEXT NOT NULL CHECK (frequency IN ('each', 'daily'))
);

-- Which regions a profile wants new-property alerts for. A region is one of the communities in
-- `market::COMMUNITIES`. No row means on, so a region added later is on until it is turned off.
-- This applies to new properties only: a property already added is set on its own.
CREATE TABLE alert_regions (
    profile_id TEXT    NOT NULL REFERENCES profiles(id),
    community  TEXT    NOT NULL,
    enabled    INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    PRIMARY KEY (profile_id, community)
);
