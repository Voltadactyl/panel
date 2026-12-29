-- What people did in the panel. Names are kept as they were, so that removing an account or
-- service doesn't change what happened.
CREATE TABLE activity (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Nothing means the panel did it by itself.
    username TEXT,
    action TEXT NOT NULL,
    target TEXT NOT NULL
);

CREATE INDEX activity_at ON activity (at);
