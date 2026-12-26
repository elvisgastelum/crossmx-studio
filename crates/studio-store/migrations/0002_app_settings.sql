-- One row of app choices. NULL means the default.
CREATE TABLE app_settings (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    theme         TEXT,
    language      TEXT,
    font          TEXT,
    window_width  INTEGER,
    window_height INTEGER
);

-- Reader addresses the user typed, in the order they were saved.
CREATE TABLE saved_addresses (
    position INTEGER PRIMARY KEY,
    address  TEXT NOT NULL UNIQUE
);
