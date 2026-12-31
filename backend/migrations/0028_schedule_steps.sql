-- A schedule can do several things after each other, such as {"action": "wait", "seconds": 300}.
ALTER TABLE schedules
    ADD COLUMN steps JSONB,
    -- Whether it goes on after a step that failed.
    ADD COLUMN keep_going BOOLEAN NOT NULL DEFAULT false,
    -- The step it's at while it runs, counted from 0, and when that began. For waiting, when it ends.
    ADD COLUMN step INTEGER,
    ADD COLUMN step_at TIMESTAMPTZ,
    ADD CHECK ((step IS NULL) = (step_at IS NULL));

UPDATE schedules SET steps = jsonb_build_array(
    jsonb_strip_nulls(jsonb_build_object('action', action, 'command', command))
);

ALTER TABLE schedules
    ALTER COLUMN steps SET NOT NULL,
    DROP COLUMN action,
    DROP COLUMN command;
