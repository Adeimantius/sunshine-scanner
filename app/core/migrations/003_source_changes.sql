-- Trust becomes one of three classes the owner can change (PRD 6.7). The old free-text label
-- stays, renamed, as the basis for the class ("BC government source").
ALTER TABLE sources RENAME COLUMN trust_level TO trust_basis;
ALTER TABLE sources ADD COLUMN trust_class TEXT NOT NULL DEFAULT 'questionable'
    CHECK (trust_class IN ('highly_trusted', 'trusted', 'questionable'));
UPDATE sources SET trust_class = 'highly_trusted', trust_basis = 'BC government source' WHERE id = 'bc-ptt';

-- Every change to a source's approval, trust or usage rules, with who made it, when, and why.
-- Append-only, like observations: the history cannot be edited or erased from the app.
-- profile_id is whichever profile was selected, not a verified identity.
CREATE TABLE source_changes (
    id         INTEGER PRIMARY KEY,
    source_id  TEXT NOT NULL REFERENCES sources(id),
    at         TEXT NOT NULL,
    profile_id TEXT,
    field      TEXT NOT NULL,
    old_value  TEXT,
    new_value  TEXT NOT NULL,
    reason     TEXT NOT NULL
);

CREATE INDEX source_changes_by_source ON source_changes(source_id, id);

CREATE TRIGGER source_changes_no_update BEFORE UPDATE ON source_changes
BEGIN
    SELECT RAISE(ABORT, 'the source history is append-only and cannot be changed');
END;

CREATE TRIGGER source_changes_no_delete BEFORE DELETE ON source_changes
BEGIN
    SELECT RAISE(ABORT, 'the source history is append-only and cannot be deleted');
END;

-- Sources registered before this history existed get a first entry, so every source has a
-- beginning in the record.
INSERT INTO source_changes(source_id, at, profile_id, field, old_value, new_value, reason)
SELECT id, updated_at, NULL, 'registered', NULL, status,
       'Registered with the app before change history was kept.'
FROM sources;
