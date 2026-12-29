-- The servers that services run on.
CREATE TABLE nodes (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name TEXT NOT NULL CONSTRAINT nodes_name_key UNIQUE,
    -- Where to reach it over SSH. The panel's own server has no host.
    host TEXT,
    port INTEGER NOT NULL DEFAULT 22 CHECK (port BETWEEN 1 AND 65535),
    username TEXT NOT NULL DEFAULT 'root',
    -- What the server identified itself with when it was added.
    known_hosts TEXT NOT NULL DEFAULT '',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX nodes_one_local ON nodes ((true)) WHERE host IS NULL;

INSERT INTO nodes (name) VALUES ('This server');

-- The key the panel logs in to nodes with, made when it's first needed.
CREATE TABLE ssh_key (
    id BOOLEAN PRIMARY KEY DEFAULT true CHECK (id),
    private_key TEXT NOT NULL,
    public_key TEXT NOT NULL
);

ALTER TABLE services ADD COLUMN node_id BIGINT REFERENCES nodes (id);
UPDATE services SET node_id = (SELECT id FROM nodes);
ALTER TABLE services ALTER COLUMN node_id SET NOT NULL;

-- The same port can be used once on every node.
ALTER TABLE services
    DROP CONSTRAINT services_public_port_key,
    ADD CONSTRAINT services_public_port_key UNIQUE (node_id, public_port);
