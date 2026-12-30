-- What the panel does with a service by itself at certain times.
CREATE TABLE schedules (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    service_id BIGINT NOT NULL REFERENCES services (id) ON DELETE CASCADE,
    -- When it runs, as five cron fields in the time zone below.
    cron TEXT NOT NULL,
    timezone TEXT NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('start', 'stop', 'restart', 'command')),
    -- What to send to a game server, for the action "command".
    command TEXT,
    -- The minute it last ran for, so that it never runs twice for the same one.
    last_run_at TIMESTAMPTZ,
    last_error TEXT,
    CHECK ((action = 'command') = (command IS NOT NULL))
);

CREATE INDEX schedules_service_id ON schedules (service_id);
