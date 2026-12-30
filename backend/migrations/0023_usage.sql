-- What services used, measured every minute while they run.
CREATE TABLE usage (
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- 100 is one whole processor core.
    cpu REAL NOT NULL,
    memory BIGINT NOT NULL,
    -- Bytes per second.
    received BIGINT NOT NULL,
    sent BIGINT NOT NULL,
    -- Empty if it isn't a game, or if it didn't say.
    players INTEGER,
    -- Whether it's the average of a longer time, which older ones are replaced with.
    is_average BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE INDEX usage_service_id_at ON usage (service_id, at);
CREATE INDEX usage_at ON usage (at);
