-- The ports on each node that its services can open to the internet.
CREATE TABLE allocations (
    node_id BIGINT NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    PRIMARY KEY (node_id, port)
);

INSERT INTO allocations (node_id, port)
SELECT node_id, public_port FROM services WHERE public_port IS NOT NULL;

ALTER TABLE services
    ADD CONSTRAINT services_allocation_fkey
    FOREIGN KEY (node_id, public_port) REFERENCES allocations (node_id, port);
