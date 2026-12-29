-- Databases that a service, such as a game server, has on a database service.
CREATE TABLE databases (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    -- The service it's on. Removing that also removes the database itself.
    host_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    -- Also the name of the user who may use it.
    name TEXT NOT NULL,
    password TEXT NOT NULL,
    UNIQUE (host_id, name)
);

CREATE INDEX databases_service_id ON databases (service_id);
