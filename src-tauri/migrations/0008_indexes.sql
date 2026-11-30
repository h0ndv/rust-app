-- Indexes for the queries that grow with the data. Each one maps to a screen or
-- a sync step; the rest of the schema already had its indexes in 0001-0007.

-- Course list and course detail: the live tasks of one course, by due date.
CREATE INDEX idx_activities_course_live_due ON activities(course_id, archived_at, due_at);

-- Resources screen: the live resources in name order.
CREATE INDEX idx_files_live_name ON files(name) WHERE archived_at IS NULL;

-- Grades: the term list and the Banner rows of one term.
CREATE INDEX idx_grade_items_term_source ON grade_items(term, source);

-- Grades: the components of one term, in course and Banner order.
CREATE INDEX idx_grade_components_term_position ON grade_components(term, course_id, position);

-- Settings: the newest sync runs.
CREATE INDEX idx_sync_runs_started ON sync_runs(started_at);

-- Course linking: the course row for a Banner CRN.
CREATE INDEX idx_courses_banner_crn ON courses(banner_crn);

-- Novedades: the announcements still unread, newest first.
CREATE INDEX idx_announcements_unread ON announcements(published_at) WHERE acknowledged_at IS NULL;
