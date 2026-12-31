ALTER TABLE settings
    -- Why the last update of the panel was undone.
    ADD COLUMN update_error TEXT,
    -- The image of the version before, until the panel has removed it.
    ADD COLUMN old_image TEXT;
