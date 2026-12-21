CREATE TABLE trends (
    id TEXT PRIMARY KEY,
    input_json TEXT NOT NULL CHECK (json_valid(input_json)),
    collected_at INTEGER NOT NULL
) STRICT;
PRAGMA user_version = 2;
