ALTER TABLE eggs
    -- The egg as it was imported, to give it back. Older ones don't have it.
    ADD COLUMN file TEXT,
    -- Where it was downloaded from.
    ADD COLUMN url TEXT,
    ADD COLUMN imported_by TEXT,
    ADD COLUMN imported_at TIMESTAMPTZ;

ALTER TABLE services
    ADD COLUMN egg_id BIGINT REFERENCES eggs (id) ON DELETE SET NULL;

UPDATE services SET egg_id = eggs.id
FROM eggs WHERE lower(services.egg ->> 'name') = lower(eggs.name);
