-- The Banner grade components of a course row (title, weight, score, grade).
-- Rows are replaced per (course, term, CRN) on every sync; no raw payload is
-- kept because Banner's answer carries the student's internal id.
CREATE TABLE grade_components (
    id TEXT PRIMARY KEY,
    course_id TEXT NOT NULL,
    term TEXT NOT NULL,
    crn TEXT NOT NULL,
    parent_id TEXT,
    title TEXT NOT NULL,
    weight REAL,
    score REAL,
    max_score REAL,
    grade REAL,
    percentage REAL,
    must_pass INTEGER,
    stage TEXT,
    position INTEGER NOT NULL,
    updated_at TEXT
);

CREATE INDEX idx_grade_components_course ON grade_components(course_id, term);
