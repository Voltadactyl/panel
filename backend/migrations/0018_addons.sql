-- Mods and plugins that the panel installed, to recognize their files and replace old versions.
CREATE TABLE addons (
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    -- modrinth, hangar or spigot, and the project's id there.
    source TEXT NOT NULL,
    project TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    file TEXT NOT NULL,
    PRIMARY KEY (service_id, source, project)
);
