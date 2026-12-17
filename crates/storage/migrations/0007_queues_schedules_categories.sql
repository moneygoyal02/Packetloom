-- Phase 6, subphase 6A: the queues, the schedules and the categories (docs/phase-6-plan.md,
-- section 4.7; docs/database.md, section 3.5; docs/roadmap.md, D97 to D103).
--
-- 1. `queues` and `categories` are created first: `downloads` refers to both.
-- 2. The default queue is a row of `queues`, number 1, named "Downloads", enabled and running.
--    It is the queue a download goes into that names none, and there is one: a partial index
--    holds the table to a single default.
-- 3. `downloads` is made anew, as the third and the fourth migration made it, with three columns
--    more: the queue of a download, its place in the queue, and its category. SQLite adds no
--    column to a table that both refers to another table and is NOT NULL. Every row is copied
--    with every value it had, under the number it had, into the default queue, at the place its
--    number gives it: the numbers were given in the order of adding, and the places are dense
--    from 0. A download that goes out takes its place with it, and the code that removes it
--    closes the gap, so that a reordering is a write of the rows between two places.
-- 4. `segments`, `events` and `download_secrets` refer to `downloads`, and dropping a table
--    deletes its rows, which would take theirs with them. So each is made anew beside the new
--    `downloads`, every row copied, and the old ones go before the old `downloads` does. No
--    column of theirs changes.
-- 5. `schedules` and `schedule_queues` are created. What a schedule does when it starts is two
--    typed columns and no JSON, so that the table refuses a word no build knows, as every other
--    column of this database does. The words `sleep` and `shutdown` are in the CHECK and are
--    refused by the service until Phase 12 builds them (D98).
--
-- As before, no table can hold the content of a file: every column that takes text from
-- outside has a limit in bytes, every other text column takes one of a few words, and the only
-- binary columns are those of the two tables of secrets.

CREATE TABLE queues (
  id              INTEGER PRIMARY KEY,
  name            TEXT    NOT NULL UNIQUE CHECK (octet_length(name) BETWEEN 1 AND 256),
  priority        TEXT    NOT NULL DEFAULT 'normal' CHECK (priority IN ('low', 'normal', 'high')),
  max_active      INTEGER NOT NULL DEFAULT 5 CHECK (max_active BETWEEN 1 AND 5),
  speed_limit_bps INTEGER CHECK (speed_limit_bps IS NULL OR speed_limit_bps >= 8192),
  enabled         INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  running         INTEGER NOT NULL DEFAULT 1 CHECK (running IN (0, 1)),
  is_default      INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1))
) STRICT;

-- One queue is the default.
CREATE UNIQUE INDEX idx_queues_default ON queues(is_default) WHERE is_default = 1;

INSERT INTO queues (id, name, priority, max_active, enabled, running, is_default)
  VALUES (1, 'Downloads', 'normal', 5, 1, 1, 1);

CREATE TABLE categories (
  id              INTEGER PRIMARY KEY,
  name            TEXT    NOT NULL UNIQUE CHECK (octet_length(name) BETWEEN 1 AND 256),
  folder          TEXT    CHECK (folder IS NULL OR octet_length(folder) <= 32768),   -- absolute, or none
  extensions      TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(extensions) <= 4096),    -- JSON list of
                                                                                            -- lowercase endings,
                                                                                            -- without the dot
  mime_prefixes   TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(mime_prefixes) <= 4096), -- JSON list
  name_rule       TEXT    CHECK (name_rule IS NULL OR octet_length(name_rule) <= 255),      -- {name} {stem} {ext}
                                                                                            -- {host} {date}
  conflict_policy TEXT    CHECK (conflict_policy IS NULL OR conflict_policy IN ('ask', 'rename', 'overwrite', 'skip')),
  is_builtin      INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  sort_order      INTEGER NOT NULL DEFAULT 0
) STRICT;

-- The order matters while foreign keys are enforced, as they are for this connection. The new
-- tables are filled first; the old tables that refer to `downloads` go before the old
-- `downloads`, and `downloads` goes when no table refers to it any more.
CREATE TABLE downloads_next (
  id               INTEGER PRIMARY KEY,
  url              TEXT    NOT NULL CHECK (octet_length(url) <= 16384),          -- as given, without credentials
  filename         TEXT    NOT NULL CHECK (octet_length(filename) <= 255),       -- the name the user wants, until
                                                                                -- the partial file has its path
  destination      TEXT    NOT NULL CHECK (octet_length(destination) <= 32768),  -- absolute folder
  total_size       INTEGER CHECK (total_size IS NULL OR total_size >= 0),
  downloaded_size  INTEGER NOT NULL DEFAULT 0 CHECK (downloaded_size >= 0),      -- on the disk for sure
  status           TEXT    NOT NULL CHECK (status IN (
                     'queued', 'connecting', 'downloading', 'paused', 'stopped',
                     'waiting_retry', 'needs_attention', 'verifying', 'processing',
                     'completed', 'failed')),
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  etag             TEXT    CHECK (etag IS NULL OR octet_length(etag) <= 1024),
  last_modified    TEXT    CHECK (last_modified IS NULL OR octet_length(last_modified) <= 1024),
  content_type     TEXT    CHECK (content_type IS NULL OR octet_length(content_type) <= 1024),
  error_code       TEXT    CHECK (error_code IS NULL OR octet_length(error_code) <= 1024),

  url_hash         INTEGER NOT NULL,
  final_url        TEXT    CHECK (final_url IS NULL OR octet_length(final_url) <= 16384),
  referrer         TEXT    CHECK (referrer IS NULL OR octet_length(referrer) <= 16384),
  part_path        TEXT    CHECK (part_path IS NULL OR octet_length(part_path) <= 32768),
  completed_at     INTEGER,
  error_detail     TEXT    CHECK (error_detail IS NULL OR octet_length(error_detail) <= 4096),
  attention_kind   TEXT    REFERENCES attention_kinds(word),                     -- what the download waits for
  source_kind      TEXT    NOT NULL DEFAULT 'http'
                     CHECK (source_kind IN ('http', 'media_native', 'media_delegated')),
  parent_id        INTEGER REFERENCES downloads_next(id) ON DELETE CASCADE,
  priority         INTEGER NOT NULL DEFAULT 0,
  range_support    TEXT    NOT NULL DEFAULT 'unknown'
                     CHECK (range_support IN ('unknown', 'yes', 'no')),
  identity         TEXT    NOT NULL DEFAULT 'none'
                     CHECK (identity IN ('strong', 'weak', 'none')),
  generation       INTEGER NOT NULL DEFAULT 0 CHECK (generation >= 0),
  max_connections  INTEGER CHECK (max_connections IS NULL OR max_connections >= 1),
  speed_limit_bps  INTEGER CHECK (speed_limit_bps IS NULL OR speed_limit_bps >= 0),
  conflict_policy  TEXT    NOT NULL DEFAULT 'ask'
                     CHECK (conflict_policy IN ('ask', 'rename', 'overwrite', 'skip')),
  expected_digest  TEXT    CHECK (expected_digest IS NULL OR octet_length(expected_digest) <= 1024),
  actual_digest    TEXT    CHECK (actual_digest IS NULL OR octet_length(actual_digest) <= 1024),
  integrity        TEXT    NOT NULL DEFAULT 'pending'
                     CHECK (integrity IN ('pending', 'hash_verified', 'size_verified',
                                          'unverified', 'mismatch')),
  retry_count      INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
  next_retry_at    INTEGER,
  clean_stop       INTEGER NOT NULL DEFAULT 1 CHECK (clean_stop IN (0, 1)),
  part_fingerprint TEXT    CHECK (part_fingerprint IS NULL OR octet_length(part_fingerprint) <= 1024),

  -- Added with Phase 4C (docs/database.md, section 3.2).
  origin           TEXT    NOT NULL DEFAULT 'typed'
                     CHECK (origin IN ('typed', 'captured')),                    -- who asked for the download
  size_cap         INTEGER CHECK (size_cap IS NULL OR size_cap >= 0),            -- NULL = no cap
  volume_syncs     INTEGER NOT NULL DEFAULT 1 CHECK (volume_syncs IN (0, 1)),    -- 0: the volume could not put
                                                                                -- the file on the disk on request
  base_name        TEXT    CHECK (base_name IS NULL OR octet_length(base_name) <= 255), -- the name before a number
                                                                                -- was added to avoid another file

  -- Added with Phase 5A (docs/database.md, section 3.4).
  private_allowed  INTEGER NOT NULL DEFAULT 0 CHECK (private_allowed IN (0, 1)), -- 1: the user let this one download
                                                                                -- reach the local network
  digest_origin    TEXT    CHECK (digest_origin IS NULL OR digest_origin IN (
                     'user', 'server', 'checksum_text')),                        -- where `expected_digest` came from
  name_folded      TEXT    NOT NULL DEFAULT ''
                     CHECK (octet_length(name_folded) <= 510),                   -- `filename` with its letters in
                                                                                -- lowercase: what a list is sorted
                                                                                -- and searched by. Written by the
                                                                                -- code that writes `filename`

  -- Added with Phase 6 (docs/database.md, section 3.5).
  queue_id         INTEGER NOT NULL REFERENCES queues(id),                       -- the queue the download is in
  queue_position   INTEGER NOT NULL DEFAULT 0 CHECK (queue_position >= 0),       -- its place in the queue, from 0,
                                                                                -- dense within the queue
  category_id      INTEGER REFERENCES categories(id) ON DELETE SET NULL,         -- decided when it was added;
                                                                                -- none for a download of no category

  -- A reference digest is on record with its origin, and an origin with its digest.
  CHECK ((expected_digest IS NULL) = (digest_origin IS NULL))
) STRICT;

-- Every download goes into the default queue, at the place its number gives it among all:
-- the numbers were given in the order of adding, and the places are dense from 0.
INSERT INTO downloads_next
  SELECT *, 1, row_number() OVER (ORDER BY id) - 1, NULL FROM downloads;

CREATE TABLE segments_next (
  id              INTEGER PRIMARY KEY,
  download_id     INTEGER NOT NULL REFERENCES downloads_next(id) ON DELETE CASCADE,
  start_byte      INTEGER NOT NULL CHECK (start_byte >= 0),
  end_byte        INTEGER NOT NULL,                     -- inclusive
  completed_bytes INTEGER NOT NULL DEFAULT 0,           -- on the disk for sure, without a gap from start_byte
  status          TEXT    NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'done', 'failed')),
  retry_count     INTEGER NOT NULL DEFAULT 0,
  CHECK (end_byte >= start_byte),
  CHECK (completed_bytes BETWEEN 0 AND end_byte - start_byte + 1),
  UNIQUE (download_id, start_byte)
) STRICT;

INSERT INTO segments_next SELECT * FROM segments;

CREATE TABLE events_next (
  id          INTEGER PRIMARY KEY,
  download_id INTEGER REFERENCES downloads_next(id) ON DELETE CASCADE,
  event_type  TEXT    NOT NULL REFERENCES event_kinds(word),
  timestamp   INTEGER NOT NULL,                         -- milliseconds since 1970, UTC
  details     TEXT    CHECK (details IS NULL OR octet_length(details) <= 16384)
) STRICT;

INSERT INTO events_next (id, download_id, event_type, timestamp, details)
  SELECT id, download_id, event_type, timestamp, details FROM events;

CREATE TABLE download_secrets_next (
  download_id INTEGER PRIMARY KEY REFERENCES downloads_next(id) ON DELETE CASCADE,
  nonce       BLOB NOT NULL CHECK (octet_length(nonce) <= 32),
  ciphertext  BLOB NOT NULL CHECK (octet_length(ciphertext) <= 65536)
) STRICT;

INSERT INTO download_secrets_next SELECT * FROM download_secrets;

-- The indexes of a table go with it.
DROP TABLE download_secrets;
DROP TABLE events;
DROP TABLE segments;
DROP TABLE downloads;

-- Renaming a table carries the new name into every table that refers to it.
ALTER TABLE downloads_next RENAME TO downloads;
ALTER TABLE segments_next RENAME TO segments;
ALTER TABLE events_next RENAME TO events;
ALTER TABLE download_secrets_next RENAME TO download_secrets;

-- The indexes of `downloads` as the fourth migration made them (docs/database.md, section 6).
CREATE INDEX idx_downloads_urlhash ON downloads(url_hash);
CREATE INDEX idx_downloads_parent  ON downloads(parent_id) WHERE parent_id IS NOT NULL;
CREATE INDEX idx_downloads_status    ON downloads(status);
CREATE INDEX idx_downloads_created   ON downloads(created_at, id, status);
CREATE INDEX idx_downloads_name      ON downloads(name_folded, id, status);
CREATE INDEX idx_downloads_size      ON downloads(total_size, id, status);
CREATE INDEX idx_downloads_completed ON downloads(completed_at, id, status);
-- And two that are new: the downloads of a queue in their order, with the state behind the
-- place as in the indexes of the lists, so that the next in line is found without reading the
-- records in front of it; and the downloads of a category, the newest first.
CREATE INDEX idx_downloads_queue     ON downloads(queue_id, queue_position, status);
CREATE INDEX idx_downloads_category  ON downloads(category_id, created_at DESC);

CREATE INDEX idx_events_download ON events(download_id, id);
CREATE INDEX idx_events_time     ON events(timestamp);

-- When the queues of a schedule start and stop, and what the start puts in force. The times
-- are local, in the zone the schedule was made in (docs/roadmap.md, D102).
CREATE TABLE schedules (
  id                  INTEGER PRIMARY KEY,
  name                TEXT    NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 256),
  start_time          TEXT    NOT NULL CHECK (octet_length(start_time) <= 16),   -- "HH:MM", or "YYYY-MM-DDTHH:MM"
                                                                                 -- for a schedule that runs once
  stop_time           TEXT    CHECK (stop_time IS NULL OR octet_length(stop_time) <= 16),
  recurrence          TEXT    NOT NULL CHECK (octet_length(recurrence) <= 32),   -- once, daily, weekly:1,2,3,4,5
  enabled             INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  start_speed_limit   INTEGER CHECK (start_speed_limit IS NULL OR start_speed_limit >= 8192),
  start_mode          TEXT    CHECK (start_mode IS NULL OR start_mode IN ('economy', 'balanced', 'performance')),
  on_complete         TEXT    NOT NULL DEFAULT 'none'
                        CHECK (on_complete IN ('none', 'quit_app', 'sleep', 'shutdown')),
  last_start_fired_at INTEGER,                                                   -- milliseconds since 1970, UTC
  last_stop_fired_at  INTEGER
) STRICT;

-- The queues a schedule starts and stops. A queue that goes takes its rows here with it, and
-- so does a schedule.
CREATE TABLE schedule_queues (
  schedule_id INTEGER NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  queue_id    INTEGER NOT NULL REFERENCES queues(id)    ON DELETE CASCADE,
  PRIMARY KEY (schedule_id, queue_id)
) STRICT, WITHOUT ROWID;
