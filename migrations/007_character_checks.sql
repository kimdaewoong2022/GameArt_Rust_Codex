CREATE TABLE IF NOT EXISTS character_checks (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id),
    retry_of TEXT UNIQUE REFERENCES jobs(id),
    verdict TEXT
) STRICT;
PRAGMA user_version = 7;
