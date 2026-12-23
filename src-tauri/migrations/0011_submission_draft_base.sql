-- Moodle's text when the draft was written. It tells a text the student cleared
-- from an untouched one, and a draft that Moodle has since moved past.
ALTER TABLE submission_drafts ADD COLUMN base_text TEXT;
