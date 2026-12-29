-- Apps were only saved settings. Services are containers the panel really runs.
ALTER TABLE apps RENAME TO services;
ALTER TABLE services RENAME CONSTRAINT apps_name_key TO services_name_key;

ALTER TABLE services
    ADD COLUMN template TEXT NOT NULL DEFAULT 'custom',
    -- The port on the server that leads to the service. Without one, it's private.
    ADD COLUMN public_port INTEGER CHECK (public_port BETWEEN 1 AND 65535),
    ADD COLUMN env JSONB NOT NULL DEFAULT '{}',
    -- The name of the service's container and volume.
    ADD COLUMN container TEXT,
    ADD CONSTRAINT services_public_port_key UNIQUE (public_port),
    ADD CONSTRAINT services_container_key UNIQUE (container);

UPDATE services
SET container = 'voltadactyl-' || name || '-' || substr(md5(random()::text), 1, 8);

ALTER TABLE services ALTER COLUMN container SET NOT NULL;
