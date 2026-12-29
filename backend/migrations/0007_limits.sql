-- How much of a node a service may use. Nothing means no limit.
ALTER TABLE services
    ADD COLUMN memory_mb INTEGER CHECK (memory_mb >= 64),
    -- Thousandths of a CPU core.
    ADD COLUMN cpu_millis INTEGER CHECK (cpu_millis >= 100);
