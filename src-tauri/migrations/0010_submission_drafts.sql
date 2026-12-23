-- The editor's local draft, one row per activity. It never reaches Moodle: it
-- only keeps the text and comment a restart would otherwise lose.
CREATE TABLE submission_drafts (
    activity_id TEXT PRIMARY KEY REFERENCES activities(id) ON DELETE CASCADE,
    online_text TEXT NOT NULL DEFAULT '',
    comment TEXT NOT NULL DEFAULT '',
    statement_accepted INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
