-- The identity of the panel's SFTP server, so that people's programs recognize it.
CREATE TABLE sftp_key (
    only_row BOOLEAN PRIMARY KEY DEFAULT true CHECK (only_row),
    private_key TEXT NOT NULL
);
