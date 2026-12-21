CREATE TABLE attempt_metrics (
    attempt_id TEXT PRIMARY KEY REFERENCES attempts(id),
    cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK (cancel_requested IN (0,1)),
    progress_json TEXT CHECK (json_valid(progress_json)),
    timings_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(timings_json))
) STRICT;
INSERT INTO attempt_metrics(attempt_id) SELECT id FROM attempts;
CREATE TABLE resolutions (
    id TEXT PRIMARY KEY,
    attempt_id TEXT NOT NULL REFERENCES attempts(id),
    action TEXT NOT NULL CHECK (action IN ('retry_check','abandon')),
    actor TEXT NOT NULL,
    reason TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE reductions (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id),
    original_id TEXT NOT NULL REFERENCES jobs(id)
) STRICT;
PRAGMA user_version = 4;
