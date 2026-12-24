-- Where each course keeps its announcements. Finding the forum costs the whole
-- course page, so it is looked up once a day; a null url is a course without one.
CREATE TABLE news_forums (
    course_id TEXT PRIMARY KEY,
    url TEXT,
    checked_at TEXT NOT NULL
);
