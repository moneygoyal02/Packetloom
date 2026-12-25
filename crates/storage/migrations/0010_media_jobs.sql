-- Phase 9, subphase 9A: the jobs of the media manager (docs/phase-9-plan.md, section 4.3;
-- docs/database.md, section 3; docs/roadmap.md, D153). One table, as database.md wrote it down in
-- Phase 2, with the limits of its section 3.1 and two changes:
--
-- 1. `kind` takes the five kinds of Phase 9's jobs: `merge` (the two streams of a pair joined),
--    `remux` (another container, or the sound alone, by stream copy), `convert` (the sound or the
--    picture encoded anew), `split` (one file a chapter) and `thumbnail` (a picture for the cache).
--    Not `probe`: Phase 8 made the probe a word that keeps no row (`media.probe`).
-- 2. Two indexes: the status with the moment, for the line's reads and the sweep at a start, and
--    the download, for the job on its row.
--
-- `input_paths` is a JSON array of the paths the job reads, `temp_path` the file it writes and
-- `output_path` the name that file is given at the end; `temp_path` is removed on failure, on
-- cancel, and by the sweep at a start for a job the run before left `running`. `options` is the
-- job's own, as JSON. A download that goes leaves its jobs without one (`ON DELETE SET NULL`), so
-- that the list of the jobs stays honest about what was done. As before, no column can hold the
-- content of a file: every text has a limit in bytes, and the two words are held to their lists.

CREATE TABLE media_jobs (
  id           INTEGER PRIMARY KEY,
  download_id  INTEGER REFERENCES downloads(id) ON DELETE SET NULL,
  kind         TEXT    NOT NULL CHECK (kind IN ('merge', 'remux', 'convert', 'split', 'thumbnail')),
  input_paths  TEXT    NOT NULL CHECK (octet_length(input_paths) BETWEEN 2 AND 65536),    -- JSON array
  output_path  TEXT    CHECK (output_path IS NULL OR octet_length(output_path) BETWEEN 1 AND 32768),
  temp_path    TEXT    CHECK (temp_path IS NULL OR octet_length(temp_path) BETWEEN 1 AND 32768),
  options      TEXT    NOT NULL DEFAULT '{}' CHECK (octet_length(options) BETWEEN 2 AND 16384),  -- JSON object
  status       TEXT    NOT NULL DEFAULT 'queued'
                 CHECK (status IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
  error_code   TEXT    CHECK (error_code IS NULL OR octet_length(error_code) <= 1024),
  error_detail TEXT    CHECK (error_detail IS NULL OR octet_length(error_detail) <= 4096),
  created_at   INTEGER NOT NULL,
  finished_at  INTEGER
) STRICT;

CREATE INDEX idx_media_jobs_status ON media_jobs(status, created_at);
CREATE INDEX idx_media_jobs_download ON media_jobs(download_id);
