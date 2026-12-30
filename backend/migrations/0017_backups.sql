-- Storage outside the nodes that works like Amazon S3.
CREATE TABLE buckets (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    endpoint TEXT NOT NULL,
    region TEXT NOT NULL,
    bucket TEXT NOT NULL,
    access_key TEXT NOT NULL,
    secret_key TEXT NOT NULL,
    CONSTRAINT buckets_place_key UNIQUE (endpoint, bucket)
);

-- Where new backups of a node's services go. Nothing means the node itself.
ALTER TABLE nodes ADD COLUMN bucket_id BIGINT REFERENCES buckets (id);

CREATE TABLE backups (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    -- The node it was made on, which also keeps it if there's no bucket.
    node_id BIGINT NOT NULL REFERENCES nodes (id),
    bucket_id BIGINT REFERENCES buckets (id),
    file TEXT NOT NULL UNIQUE,
    -- Made by a schedule. Only the newest of these are kept.
    automatic BOOLEAN NOT NULL,
    size BIGINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Nothing while it's still being made.
    finished_at TIMESTAMPTZ,
    error TEXT
);

CREATE INDEX backups_service_id ON backups (service_id);

ALTER TABLE schedules DROP CONSTRAINT schedules_action_check;
ALTER TABLE schedules ADD CONSTRAINT schedules_action_check
    CHECK (action IN ('start', 'stop', 'restart', 'command', 'backup'));
