ALTER TABLE services
    -- Visitors reach the service here over HTTPS. Always stored in lowercase.
    ADD COLUMN domain TEXT,
    ADD CONSTRAINT services_domain_key UNIQUE (domain);
