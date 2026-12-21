-- Originals, their hashes, promotion links and approval histories remain immutable.
-- Keep completed trash/restore cycles as an audit trail as well.
CREATE TABLE asset_trash (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES assets(job_id),
    trashed_at INTEGER NOT NULL,
    restored_at INTEGER
) STRICT;
CREATE UNIQUE INDEX active_asset_trash ON asset_trash(job_id) WHERE restored_at IS NULL;
CREATE VIEW trashed_assets AS
    SELECT job_id,trashed_at FROM asset_trash WHERE restored_at IS NULL;
PRAGMA user_version = 6;
