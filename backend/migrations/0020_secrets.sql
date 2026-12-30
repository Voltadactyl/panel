-- Holds encrypted JSON from now on. The panel encrypts what's already there when it starts.
ALTER TABLE services ALTER COLUMN env DROP DEFAULT;
ALTER TABLE services ALTER COLUMN env TYPE TEXT USING env::text;
ALTER TABLE services ALTER COLUMN env SET DEFAULT '';

-- Tells whether the panel still has the key that everything was encrypted with. Empty until then.
ALTER TABLE settings ADD COLUMN secret_check TEXT;
