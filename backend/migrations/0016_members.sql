-- Accounts that aren't admins only see the services they're added to.
CREATE TABLE members (
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    user_id BIGINT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- What they can do besides seeing it, such as console and files.
    permissions TEXT[] NOT NULL,
    PRIMARY KEY (service_id, user_id)
);

CREATE INDEX members_user_id ON members (user_id);

-- The service something happened to. It stays after the service is removed.
ALTER TABLE activity ADD COLUMN service_id BIGINT;
CREATE INDEX activity_service_id ON activity (service_id, id);
