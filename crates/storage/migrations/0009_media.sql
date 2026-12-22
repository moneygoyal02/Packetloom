-- Phase 8, subphase 8A: the media manager (docs/phase-8-plan.md, section 4.6; docs/database.md,
-- section 3; docs/roadmap.md, D131 to D143). Three tables, each as database.md wrote them down in
-- Phase 2, with the limits of its section 3.1; `media_jobs` waits for Phase 9, with the worker
-- that would fill it. `downloads` changes nothing: its `source_kind` has named `media_native` and
-- `media_delegated` since the third migration.
--
-- 1. `media_metadata`: what a probe found of a download that is media, one row for each such
--    download, gone with the download. Texts the source states are held to a limit in bytes;
--    the kind is a word; the chapters of a long mix are JSON, held to 64 KiB. A duration is
--    whole seconds, as the protocol says it, where database.md wrote REAL: no table of this
--    database holds a column of any other type than TEXT, INTEGER and BLOB.
-- 2. `playlists`: a playlist as it was imported, with its source, its name, its creator and the
--    count the source gave.
-- 3. `playlist_items`: every entry of a playlist in the order of the source, with whether the
--    user selected it, where it stands, and the download that was made of it, which a download
--    that goes leaves empty.
--
-- As before, no table can hold the content of a file: every column that takes text from
-- outside has a limit in bytes, and every other text column takes one of a few words.

CREATE TABLE media_metadata (
  id             INTEGER PRIMARY KEY,
  download_id    INTEGER NOT NULL UNIQUE REFERENCES downloads(id) ON DELETE CASCADE,
  title          TEXT    CHECK (title IS NULL OR octet_length(title) <= 1024),
  creator        TEXT    CHECK (creator IS NULL OR octet_length(creator) <= 1024),
  duration       INTEGER CHECK (duration IS NULL OR duration >= 0),        -- whole seconds
  format         TEXT    CHECK (format IS NULL OR octet_length(format) <= 64),  -- container: mp4, webm, m4a, ...
  resolution     TEXT    CHECK (resolution IS NULL OR octet_length(resolution) <= 32),  -- e.g. 1920x1080
  thumbnail_path TEXT    CHECK (thumbnail_path IS NULL OR octet_length(thumbnail_path) <= 32768),
  media_kind     TEXT    NOT NULL DEFAULT 'video' CHECK (media_kind IN ('video', 'audio')),
  source_page    TEXT    CHECK (source_page IS NULL OR octet_length(source_page) <= 16384),
  extractor      TEXT    CHECK (extractor IS NULL OR octet_length(extractor) <= 128),
  extractor_id   TEXT    CHECK (extractor_id IS NULL OR octet_length(extractor_id) <= 256),
  format_id      TEXT    CHECK (format_id IS NULL OR octet_length(format_id) <= 64),
  video_codec    TEXT    CHECK (video_codec IS NULL OR octet_length(video_codec) <= 64),
  audio_codec    TEXT    CHECK (audio_codec IS NULL OR octet_length(audio_codec) <= 64),
  chapters       TEXT    CHECK (chapters IS NULL OR octet_length(chapters) <= 65536)  -- JSON array
) STRICT;

CREATE TABLE playlists (
  id             INTEGER PRIMARY KEY,
  source_url     TEXT    NOT NULL CHECK (octet_length(source_url) BETWEEN 1 AND 16384),
  extractor      TEXT    CHECK (extractor IS NULL OR octet_length(extractor) <= 128),
  title          TEXT    CHECK (title IS NULL OR octet_length(title) <= 1024),
  creator        TEXT    CHECK (creator IS NULL OR octet_length(creator) <= 1024),
  item_count     INTEGER NOT NULL DEFAULT 0 CHECK (item_count >= 0),
  thumbnail_path TEXT    CHECK (thumbnail_path IS NULL OR octet_length(thumbnail_path) <= 32768),
  imported_at    INTEGER NOT NULL,
  refreshed_at   INTEGER
) STRICT;

CREATE TABLE playlist_items (
  id          INTEGER PRIMARY KEY,
  playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL CHECK (position >= 0),       -- the order of the source, from 0
  source_url  TEXT    NOT NULL CHECK (octet_length(source_url) BETWEEN 1 AND 16384),
  title       TEXT    CHECK (title IS NULL OR octet_length(title) <= 1024),
  creator     TEXT    CHECK (creator IS NULL OR octet_length(creator) <= 1024),
  duration    INTEGER CHECK (duration IS NULL OR duration >= 0),       -- whole seconds
  selected    INTEGER NOT NULL DEFAULT 1 CHECK (selected IN (0, 1)),
  state       TEXT    NOT NULL DEFAULT 'new'
                CHECK (state IN ('new', 'queued', 'completed', 'failed', 'unavailable')),
  download_id INTEGER REFERENCES downloads(id) ON DELETE SET NULL,
  UNIQUE (playlist_id, position)
) STRICT;

-- The item a download was made of, found from the download.
CREATE INDEX idx_playlist_items_download ON playlist_items(download_id);
