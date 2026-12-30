-- The profile pictures that people chose.
CREATE TABLE pictures (
    user_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    image BYTEA NOT NULL,
    type TEXT NOT NULL,
    -- Changes with the image.
    version TEXT NOT NULL
);
