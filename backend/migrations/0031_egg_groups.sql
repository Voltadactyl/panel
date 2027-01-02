ALTER TABLE eggs
    ADD COLUMN group_name TEXT,
    -- Which of the panel's own eggs this is, until someone replaces it.
    ADD COLUMN default_egg TEXT UNIQUE;

-- The panel's own eggs that were already added once. Those that were removed stay away.
CREATE TABLE default_eggs (
    id TEXT PRIMARY KEY
);
