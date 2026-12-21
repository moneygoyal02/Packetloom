-- Phase 7, subphase 7D (docs/roadmap.md, D125; docs/database.md, section 3.6): which browser a
-- captured download came from. `origin` has said since Phase 4C that a download was captured;
-- this says by which browser, as the extension names itself, for the row the lists show and
-- the detail. Nothing for a download the user added, and nothing for one captured before this
-- column was there.
ALTER TABLE downloads ADD COLUMN browser TEXT
  CHECK (browser IS NULL OR browser IN ('chrome', 'edge', 'brave', 'firefox', 'other'));
