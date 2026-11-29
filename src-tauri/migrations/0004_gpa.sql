-- The Banner term GPA. One row per term; never mixed with Moodle totals.
CREATE TABLE grade_gpa (
    term TEXT PRIMARY KEY,
    selected_term REAL,
    cumulative REAL,
    source TEXT NOT NULL,
    updated_at TEXT
);
