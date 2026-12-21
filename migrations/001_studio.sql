-- One database per project. Timestamps are UTC Unix milliseconds, seeds are decimal text.
CREATE TABLE projects (
    id TEXT PRIMARY KEY,
    active_version INTEGER NOT NULL REFERENCES style_revisions(version) DEFERRABLE INITIALLY DEFERRED,
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0,1))
) STRICT;

CREATE TABLE style_revisions (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    version INTEGER NOT NULL UNIQUE CHECK (version > 0),
    input_json TEXT NOT NULL CHECK (json_valid(input_json)),
    created_at INTEGER NOT NULL
) STRICT;

-- A batch UUID identifies one immutable recipe. A retry keeps the original job and recipe.
CREATE TABLE recipes (
    batch_id TEXT PRIMARY KEY,
    version INTEGER NOT NULL REFERENCES style_revisions(version),
    mode TEXT NOT NULL CHECK (mode IN ('simulation','real')),
    kind TEXT NOT NULL CHECK (kind IN ('character','background')),
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    batch_json TEXT NOT NULL CHECK (json_valid(batch_json))
) STRICT;

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES recipes(batch_id),
    ordinal INTEGER NOT NULL,
    view TEXT NOT NULL,
    seed_text TEXT NOT NULL,
    prompt TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'queued'
        CHECK (state IN ('queued','submitting','submitted','running','saving','succeeded',
                         'simulated','failed','cancelled','needs_review')),
    sequence INTEGER NOT NULL DEFAULT 1,
    attempt INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE(batch_id,ordinal)
) STRICT;
CREATE INDEX jobs_state ON jobs(state);
CREATE UNIQUE INDEX single_active_job ON jobs((1))
    WHERE state IN ('submitting','submitted','running','saving');

CREATE TABLE attempts (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id),
    attempt_no INTEGER NOT NULL,
    port INTEGER CHECK (port BETWEEN 1 AND 65535),
    prompt_id TEXT,
    output_prefix TEXT NOT NULL UNIQUE,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    error TEXT,
    UNIQUE(job_id,attempt_no),
    UNIQUE(port,prompt_id)
) STRICT;

CREATE TABLE assets (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL UNIQUE REFERENCES jobs(id),
    relative_path TEXT NOT NULL UNIQUE,
    output_json TEXT NOT NULL CHECK (json_valid(output_json)),
    created_at INTEGER NOT NULL
) STRICT;

CREATE TABLE reviews (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets(id),
    input_json TEXT NOT NULL CHECK (json_valid(input_json)),
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX reviews_asset ON reviews(asset_id);
PRAGMA user_version = 1;
