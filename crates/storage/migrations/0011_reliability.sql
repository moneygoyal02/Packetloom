-- Phase 11, subphase 11D (docs/phase-11-plan.md, section 4.7; docs/database.md, section 3.10;
-- docs/roadmap.md, D165): two things that were kept in memory or in the log alone go on record.
--
-- Why an item of a playlist failed (docs/roadmap.md, section 2.1, the row of Phase 8, subphase
-- 8F): the code and the words of the refusal or the failure, as the line wrote them to the log,
-- beside the state `failed`; empty for an item that did not fail, and for one that failed
-- before this column was there.
ALTER TABLE playlist_items ADD COLUMN failure_code TEXT
  CHECK (failure_code IS NULL OR octet_length(failure_code) <= 64);
ALTER TABLE playlist_items ADD COLUMN failure_detail TEXT
  CHECK (failure_detail IS NULL OR octet_length(failure_detail) <= 1024);

-- The answer a download was given while it waits for a place (the row of Phase 6): that its
-- file is to start over, that it is to be kept although its digest does not match, or that the
-- download is to ask before it starts over, since it was given a new address. Read when the
-- download is taken up after a start, and cleared with every change of state but to `queued`,
-- so that an answer survives the engine's end and no other. Empty for every download that
-- is there.
ALTER TABLE downloads ADD COLUMN waiting_answer TEXT
  CHECK (waiting_answer IS NULL OR waiting_answer IN ('start_over', 'keep', 'ask_first'));
