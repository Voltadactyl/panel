-- Domains at Cloudflare that the panel gives game servers a name on.
CREATE TABLE domains (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    domain TEXT NOT NULL UNIQUE,
    -- What Cloudflare calls it.
    zone TEXT NOT NULL,
    token TEXT NOT NULL,
    -- Where the panel's own server is. Other nodes have their own address.
    server_ip TEXT NOT NULL
);

-- The name that players join a game server with. Without a domain_id, its owner makes the DNS
-- records.
ALTER TABLE services
    ADD COLUMN address TEXT,
    ADD COLUMN domain_id BIGINT REFERENCES domains (id) ON DELETE SET NULL,
    ADD CONSTRAINT services_address_key UNIQUE (address);

-- The records that the panel made at Cloudflare. They stay here when a service is removed, until
-- they're also gone there.
CREATE TABLE dns_records (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    domain_id BIGINT NOT NULL REFERENCES domains (id) ON DELETE CASCADE,
    service_id BIGINT NOT NULL,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    content TEXT NOT NULL,
    -- What Cloudflare calls it.
    record TEXT NOT NULL
);
