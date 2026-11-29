-- Banner sends the grade as text and it can be a letter (`AP` for attendance),
-- so the text is kept next to the parsed number, with the component's short code.
ALTER TABLE grade_components ADD COLUMN code TEXT NOT NULL DEFAULT '';
ALTER TABLE grade_components ADD COLUMN grade_text TEXT;
