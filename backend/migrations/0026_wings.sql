-- Nodes that run Wings instead of only Docker. These run the game servers from eggs.
CREATE TABLE wings (
    node_id BIGINT PRIMARY KEY REFERENCES nodes (id) ON DELETE CASCADE,
    -- Where the panel reaches it, such as https://node.example.com:8080.
    url TEXT NOT NULL,
    -- Where Wings reaches the panel.
    panel_url TEXT NOT NULL,
    -- Whether a proxy in front of it takes care of HTTPS.
    behind_proxy BOOLEAN NOT NULL,
    sftp_port INTEGER NOT NULL CHECK (sftp_port BETWEEN 1 AND 65535),
    -- What its SFTP server identified itself with, since Wings last started.
    sftp_key TEXT,
    token_id TEXT NOT NULL UNIQUE,
    token TEXT NOT NULL
);

-- People who logged in to the SFTP server of a node with Wings, so that the panel can close
-- their connections when they lose access.
CREATE TABLE wings_logins (
    node_id BIGINT NOT NULL REFERENCES nodes (id) ON DELETE CASCADE,
    -- What Wings calls the service.
    server TEXT NOT NULL,
    service_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    -- Changes with the password.
    password_check BYTEA NOT NULL,
    PRIMARY KEY (node_id, server, user_id, password_check)
);
