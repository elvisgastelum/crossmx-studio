-- Readers the app has seen. same_as points at the record that stands for the
-- whole group of records linked as one reader; it is NULL on that record.
CREATE TABLE readers (
    id           INTEGER PRIMARY KEY,
    device_id    TEXT UNIQUE,
    mac          TEXT,
    model        TEXT,
    name         TEXT,
    last_address TEXT,
    -- Unix time in milliseconds.
    last_seen    INTEGER,
    same_as      INTEGER REFERENCES readers (id)
);

CREATE INDEX readers_mac ON readers (mac);
CREATE INDEX readers_same_as ON readers (same_as);
