-- The panel stops services that use more than this. Nothing means no limit.
ALTER TABLE services ADD COLUMN disk_mb INTEGER CHECK (disk_mb >= 64);
