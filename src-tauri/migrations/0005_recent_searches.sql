-- The queries the user already searched, so the search screen can offer them
-- back. One row per query; the oldest entries are trimmed on write.
CREATE TABLE recent_searches (
    query TEXT PRIMARY KEY,
    searched_at TEXT NOT NULL
);
