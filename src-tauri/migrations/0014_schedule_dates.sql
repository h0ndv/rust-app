-- First and last local day of a weekly block, as YYYY-MM-DD. Without them a
-- class repeats forever; a null is a block stored before they were read.
ALTER TABLE schedule_events ADD COLUMN starts_on TEXT;
ALTER TABLE schedule_events ADD COLUMN ends_on TEXT;
