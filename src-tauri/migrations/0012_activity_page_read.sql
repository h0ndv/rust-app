-- When the page of an activity was last read. Moodle serves one request at a
-- time per session, so pages that rarely change are not read on every sync.
ALTER TABLE activities ADD COLUMN page_read_at TEXT;
