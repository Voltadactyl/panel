-- Accounts from before this migration have no name or email until they add them in Settings.
ALTER TABLE users
    ADD COLUMN first_name TEXT NOT NULL DEFAULT '',
    ADD COLUMN last_name TEXT NOT NULL DEFAULT '',
    -- Always stored in lowercase.
    ADD COLUMN email TEXT UNIQUE,
    ADD COLUMN email_confirmed BOOLEAN NOT NULL DEFAULT false,
    -- The account can't use the panel until its email is confirmed.
    ADD COLUMN must_confirm_email BOOLEAN NOT NULL DEFAULT false;

-- The email address each account is currently confirming.
CREATE TABLE email_codes (
    user_id BIGINT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    email TEXT NOT NULL,
    code_hash BYTEA NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    sent_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL
);

-- Panel-wide settings, in a single row.
CREATE TABLE settings (
    id BOOLEAN PRIMARY KEY DEFAULT true CHECK (id),
    signup_enabled BOOLEAN NOT NULL DEFAULT false,
    smtp_host TEXT,
    smtp_port INTEGER NOT NULL DEFAULT 587 CHECK (smtp_port BETWEEN 1 AND 65535),
    smtp_security TEXT NOT NULL DEFAULT 'starttls'
        CHECK (smtp_security IN ('starttls', 'tls', 'none')),
    smtp_username TEXT NOT NULL DEFAULT '',
    smtp_password TEXT NOT NULL DEFAULT '',
    smtp_from TEXT NOT NULL DEFAULT ''
);

INSERT INTO settings DEFAULT VALUES;
