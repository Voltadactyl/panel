ALTER TABLE settings
    -- What the panel calls itself. Empty means Voltadactyl.
    ADD COLUMN brand_name TEXT NOT NULL DEFAULT '',
    ADD COLUMN logo BYTEA,
    ADD COLUMN logo_type TEXT,
    -- Changes with the logo, so that browsers load the new one.
    ADD COLUMN logo_version TEXT,
    ADD COLUMN captcha_provider TEXT
        CHECK (captcha_provider IN ('turnstile', 'hcaptcha', 'recaptcha')),
    ADD COLUMN captcha_site_key TEXT NOT NULL DEFAULT '',
    ADD COLUMN captcha_secret TEXT NOT NULL DEFAULT '';
