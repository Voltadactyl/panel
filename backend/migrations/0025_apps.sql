-- Logins for registries with private Docker images.
CREATE TABLE registries (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- As it's written in the names of images, such as ghcr.io or docker.io.
    host TEXT NOT NULL UNIQUE,
    username TEXT NOT NULL,
    password TEXT NOT NULL
);

-- Only used for repositories without a Dockerfile.
ALTER TABLE sources
    ADD COLUMN build_command TEXT NOT NULL DEFAULT '',
    ADD COLUMN start_command TEXT NOT NULL DEFAULT '',
    -- What kind of app the panel found, if it wrote the Dockerfile itself.
    ADD COLUMN recipe TEXT;

-- The versions that a service can go back to. Their images are still on the node.
CREATE TABLE deploys (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    repo TEXT NOT NULL,
    commit TEXT NOT NULL,
    message TEXT NOT NULL,
    image TEXT NOT NULL,
    recipe TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX deploys_service_id_idx ON deploys (service_id);

INSERT INTO deploys (service_id, repo, commit, message, image, created_at)
SELECT service_id, repo, commit, coalesce(message, ''), image, coalesce(deployed_at, now())
FROM sources WHERE image IS NOT NULL AND commit IS NOT NULL;

-- Services that are made of several containers, with Docker Compose.
CREATE TABLE stacks (
    service_id BIGINT PRIMARY KEY REFERENCES services (id) ON DELETE CASCADE,
    file TEXT NOT NULL,
    -- The one that gets the domain and public port.
    main TEXT NOT NULL,
    -- How the last start went.
    error TEXT,
    log TEXT NOT NULL DEFAULT ''
);
