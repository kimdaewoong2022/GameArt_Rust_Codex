-- One immutable, normalized PNG per import. Its path is derived from its UUID.
CREATE TABLE reference_images (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    width INTEGER NOT NULL CHECK (width > 0),
    height INTEGER NOT NULL CHECK (height > 0),
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    rights_confirmed INTEGER NOT NULL CHECK (rights_confirmed IN (0,1)),
    created_at INTEGER NOT NULL
) STRICT;

-- Pre-existing recipes lack this key and keep their original JSON and identity.
ALTER TABLE recipes ADD COLUMN reference_id TEXT
    GENERATED ALWAYS AS (json_extract(batch_json, '$.referenceId')) VIRTUAL
    REFERENCES reference_images(id);
PRAGMA user_version = 3;
