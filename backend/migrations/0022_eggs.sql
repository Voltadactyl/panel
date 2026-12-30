-- Game servers that were imported from Pterodactyl or Pelican.
CREATE TABLE eggs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name TEXT NOT NULL,
    egg JSONB NOT NULL
);

CREATE UNIQUE INDEX eggs_name_key ON eggs (lower(name));

-- Services keep their own copy, so that they still work when the egg is changed or removed.
ALTER TABLE services
    ADD COLUMN egg JSONB,
    ADD COLUMN installed BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN extra_ports INTEGER[] NOT NULL DEFAULT '{}';
