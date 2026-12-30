CREATE TABLE two_factor (
    user_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    -- Encrypted by the panel.
    secret TEXT NOT NULL,
    -- Only once a first code was right.
    enabled BOOLEAN NOT NULL DEFAULT false,
    -- The time of the last code that was used, so that none works twice.
    last_step BIGINT NOT NULL DEFAULT 0,
    -- Wrong codes since the time below.
    failures INTEGER NOT NULL DEFAULT 0,
    failed_at TIMESTAMPTZ NOT NULL DEFAULT '-infinity'
);

-- Each works once, for people who lost their phone.
CREATE TABLE recovery_codes (
    user_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    code_hash BYTEA NOT NULL,
    PRIMARY KEY (user_id, code_hash)
);

-- For people who entered the right password, but not a code yet.
CREATE TABLE login_tickets (
    token_hash BYTEA PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX login_tickets_user_id ON login_tickets (user_id);

-- Codes to choose a new password with.
CREATE TABLE password_codes (
    user_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    code_hash BYTEA NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    sent_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);
