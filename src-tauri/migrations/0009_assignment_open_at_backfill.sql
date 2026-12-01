-- Activities synced before assignment dates were parsed keep a content hash and
-- are skipped by the sync. Clear it once for assign rows without an opening
-- date; the next run re-reads the page and stores the hash again, so a page
-- that genuinely has no opening date is not fetched forever.
UPDATE activities
   SET content_hash = NULL
 WHERE modtype = 'assign'
   AND open_at IS NULL;
