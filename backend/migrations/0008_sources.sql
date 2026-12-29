-- The GitHub repositories that services are built from.
CREATE TABLE sources (
    service_id BIGINT PRIMARY KEY REFERENCES services (id) ON DELETE CASCADE,
    -- Such as owner/name.
    repo TEXT NOT NULL,
    branch TEXT NOT NULL,
    dockerfile TEXT NOT NULL,
    -- Only needed for private repositories.
    token TEXT NOT NULL DEFAULT '',
    auto_deploy BOOLEAN NOT NULL,
    -- The last commit the panel tried to deploy, which may have failed.
    seen TEXT,
    -- What's running now.
    commit TEXT,
    message TEXT,
    image TEXT,
    deployed_at TIMESTAMPTZ,
    -- How the last try went.
    error TEXT,
    log TEXT NOT NULL DEFAULT ''
);
