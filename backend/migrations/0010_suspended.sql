-- A suspended service keeps its data but can't run.
ALTER TABLE services ADD COLUMN suspended BOOLEAN NOT NULL DEFAULT false;
