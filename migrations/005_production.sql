-- A promoted candidate always points at one specific, immutable generation.
CREATE TABLE reference_origins (
    reference_id TEXT PRIMARY KEY REFERENCES reference_images(id),
    parent_job_id TEXT NOT NULL UNIQUE REFERENCES assets(job_id)
) STRICT;
CREATE TABLE lineage (
    batch_id TEXT PRIMARY KEY REFERENCES recipes(batch_id),
    parent_job_id TEXT REFERENCES assets(job_id),
    revision_of TEXT REFERENCES assets(job_id),
    feedback_json TEXT CHECK (json_valid(feedback_json)),
    CHECK ((revision_of IS NULL) = (feedback_json IS NULL))
) STRICT;
CREATE TABLE rights_reviews (
    id TEXT PRIMARY KEY,
    source_key TEXT NOT NULL,
    input_json TEXT NOT NULL CHECK (json_valid(input_json)),
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX rights_source ON rights_reviews(source_key);
PRAGMA user_version = 5;
