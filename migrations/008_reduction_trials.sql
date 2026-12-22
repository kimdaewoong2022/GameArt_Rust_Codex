-- Automatic planning can split a single character's angles into several recipes.
-- Older recipes have no reliable set identifier. Treat each as its own group.
CREATE TABLE IF NOT EXISTS character_sets (
    batch_id TEXT PRIMARY KEY REFERENCES recipes(batch_id),
    set_id TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS character_set_id ON character_sets(set_id);

-- Keep the original job identity across repeated, explicitly approved reductions.
CREATE TABLE IF NOT EXISTS reduction_trials (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id),
    root_id TEXT NOT NULL REFERENCES jobs(id),
    decision TEXT CHECK (decision IN ('pending','apply','keep'))
) STRICT;
-- Before v8 reductions still had explicit original links. Bring forward
-- unfinished requests without starting a new quality pass on historical assets.
WITH RECURSIVE roots(job_id,root_id) AS (
    SELECT d.job_id,d.original_id FROM reductions d
    WHERE NOT EXISTS (SELECT 1 FROM reductions parent WHERE parent.job_id=d.original_id)
    UNION ALL
    SELECT child.job_id,roots.root_id FROM roots
    JOIN reductions child ON child.original_id=roots.job_id
)
INSERT OR IGNORE INTO reduction_trials(job_id,root_id)
SELECT roots.job_id,roots.root_id FROM roots JOIN jobs j ON j.id=roots.job_id
WHERE j.state NOT IN ('succeeded','cancelled');
INSERT OR IGNORE INTO character_checks(job_id)
SELECT t.job_id FROM reduction_trials t JOIN character_checks c ON c.job_id=t.root_id;

-- Change only the execution size of unstarted siblings, never an immutable recipe.
CREATE TABLE IF NOT EXISTS reduction_sizes (
    job_id TEXT PRIMARY KEY REFERENCES jobs(id),
    trial_id TEXT NOT NULL REFERENCES reduction_trials(job_id),
    width INTEGER NOT NULL CHECK (width BETWEEN 512 AND 1536 AND width % 16 = 0),
    height INTEGER NOT NULL CHECK (height BETWEEN 512 AND 1536 AND height % 16 = 0)
) STRICT;
PRAGMA user_version = 8;
