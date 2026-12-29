# Database Design

| | |
|---|---|
| Phase | 2 — Architecture (`settings` in Phase 3; `downloads` and `segments` in Phase 4C; the rest in Phase 5A) |
| Status | Approved by the project owner on 2026-12-01. Amended on 2026-12-03 with the owner's decision on the plan of Phase 4C (`roadmap.md`, D36): what that phase changes in `downloads` (section 3.2), and which write has which durability (section 5). Built in Phase 4C as the second migration, `crates/storage/migrations/0002_downloads.sql`, with one column more than was decided (section 3.2). Amended on 2026-12-04 with the third migration, which Phase 4D needed for one word (section 3.3; `roadmap.md`, D48), and with what the plan of Phase 5A decided for the fourth (section 3.4; D50, D56), built in step 2 of that phase as `crates/storage/migrations/0004_history_and_secrets.sql`. Amended on 2026-12-11 with the sixth migration, which the plan of Phase 5B decided (section 3.5; `roadmap.md`, D85), built in step 1 of that phase as `crates/storage/migrations/0006_noted_events.sql`, and with the counts by state (section 6.5) |
| Crate | `storage` |
| Engine | SQLite, bundled with the application through `rusqlite` |

## 1. Approach

- **One writer.** A dedicated thread owns the only read-write connection and receives work over a channel. Writes are serialised without lock contention and pending writes are grouped into one transaction.
- **Few readers.** One or two read-only connections serve list queries. WAL mode lets them run while the writer works.
- **Why `rusqlite` and not SQLx.** The synchronous API fits a single writer thread, the bundled SQLite gives the same version on every platform, and there is no build-time database requirement. SQLx's compile-time query checks are the feature given up.
- **The database stores state, not telemetry.** Speed, ETA and individual progress updates are never written.
- **Local only, metadata only.** It holds application metadata, settings, queue information, download state and recovery information. It never holds the contents of downloaded files: the engine writes those directly from the source to the destination on the user's disk, and they never pass through the database. The application never copies, synchronises or sends the database anywhere.

## 2. Connection settings

```sql
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;          -- raised to FULL for structural transactions, see section 5
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
PRAGMA cache_size = -2048;            -- 2 MiB page cache per connection
PRAGMA journal_size_limit = 16777216; -- keep the WAL file from growing without bound
```

The database file lives in the per-user application data directory (never in a roaming or cloud-synchronised location) and is readable by the owning user only.

`temp_store = MEMORY` is on every connection the application opens: SQLite writes no temporary file, in the system's temporary folder or anywhere else, and what it copies for a snapshot goes into the folder of the snapshots and nowhere besides (section 8.1). Since step 10 of Phase 5A that includes the connection that checks a database which was not closed (section 8.2), which also waits as long for a file that is busy.

SQLite is compiled from its bundled source without the loader for extension libraries (`SQLITE_OMIT_LOAD_EXTENSION`, set in `.cargo/config.toml`). The SQL function `load_extension()` does not exist in this build. A test in `storage` checks both.

## 3. Schema

Columns marked `-- added` extend the tables recommended in the brief; each addition is explained in section 4. All timestamps are Unix milliseconds in UTC. All tables are `STRICT`.

```sql
CREATE TABLE categories (
  id                 INTEGER PRIMARY KEY,
  name               TEXT    NOT NULL UNIQUE,
  destination_folder TEXT,                              -- NULL = default download folder
  file_extensions    TEXT    NOT NULL DEFAULT '[]',     -- JSON array, lower case, no dot
  mime_prefixes      TEXT    NOT NULL DEFAULT '[]',     -- added: JSON array, e.g. ["video/"]
  is_builtin         INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),  -- added
  sort_order         INTEGER NOT NULL DEFAULT 0                                -- added
) STRICT;

CREATE TABLE downloads (
  id               INTEGER PRIMARY KEY,
  url              TEXT    NOT NULL,                    -- as added, with user:password removed
  filename         TEXT    NOT NULL,
  destination      TEXT    NOT NULL,                    -- absolute directory
  total_size       INTEGER CHECK (total_size IS NULL OR total_size >= 0),
  downloaded_size  INTEGER NOT NULL DEFAULT 0 CHECK (downloaded_size >= 0),  -- durable bytes at last checkpoint
  status           TEXT    NOT NULL CHECK (status IN (
                     'queued', 'connecting', 'downloading', 'paused', 'stopped',
                     'waiting_retry', 'needs_attention', 'verifying', 'processing',
                     'completed', 'failed')),
  category_id      INTEGER REFERENCES categories(id) ON DELETE SET NULL,
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  etag             TEXT,
  last_modified    TEXT,
  content_type     TEXT,
  error_code       TEXT,

  url_hash         INTEGER NOT NULL,                    -- added: 64-bit hash of the normalised URL
  final_url        TEXT,                                -- added
  referrer         TEXT,                                -- added
  part_path        TEXT,                                -- added: NULL once completed
  completed_at     INTEGER,                             -- added
  error_detail     TEXT,                                -- added
  attention_kind   TEXT,                                -- added: url_expired, credentials, file_exists,
                                                        --        disk_full, source_changed, private_target,
                                                        --        proxy_setting (section 3.3)
  source_kind      TEXT    NOT NULL DEFAULT 'http'
                     CHECK (source_kind IN ('http', 'media_native', 'media_delegated')),  -- added
  parent_id        INTEGER REFERENCES downloads(id) ON DELETE CASCADE,                    -- added
  priority         INTEGER NOT NULL DEFAULT 0,                                            -- added
  range_support    TEXT    NOT NULL DEFAULT 'unknown'
                     CHECK (range_support IN ('unknown', 'yes', 'no')),                   -- added
  identity         TEXT    NOT NULL DEFAULT 'none'
                     CHECK (identity IN ('strong', 'weak', 'none')),                      -- added
  generation       INTEGER NOT NULL DEFAULT 0,                                            -- added
  max_connections  INTEGER,                             -- added: NULL = mode default
  speed_limit_bps  INTEGER,                             -- added: NULL = unlimited
  conflict_policy  TEXT    NOT NULL DEFAULT 'ask'
                     CHECK (conflict_policy IN ('ask', 'rename', 'overwrite', 'skip')),   -- added
  expected_digest  TEXT,                                -- added: e.g. "sha-256:<hex>"
  actual_digest    TEXT,                                -- added
  integrity        TEXT    NOT NULL DEFAULT 'pending'
                     CHECK (integrity IN ('pending', 'hash_verified', 'size_verified',
                                          'unverified', 'mismatch')),                     -- added
  retry_count      INTEGER NOT NULL DEFAULT 0,          -- added
  next_retry_at    INTEGER,                             -- added
  clean_stop       INTEGER NOT NULL DEFAULT 1 CHECK (clean_stop IN (0, 1)),               -- added
  part_fingerprint TEXT                                 -- added: "<length>:<mtime_ns>" at a clean stop
) STRICT;

CREATE INDEX idx_downloads_status    ON downloads(status);                  -- these five are the indexes
CREATE INDEX idx_downloads_created   ON downloads(created_at, id, status);  -- of the lists, as built in
CREATE INDEX idx_downloads_name      ON downloads(name_folded, id, status); -- Phase 5A: sections 3.4 and 6
CREATE INDEX idx_downloads_size      ON downloads(total_size, id, status);
CREATE INDEX idx_downloads_completed ON downloads(completed_at, id, status);
CREATE INDEX idx_downloads_category  ON downloads(category_id, created_at DESC);
CREATE INDEX idx_downloads_urlhash   ON downloads(url_hash);
CREATE INDEX idx_downloads_parent    ON downloads(parent_id) WHERE parent_id IS NOT NULL;

CREATE TABLE segments (
  id              INTEGER PRIMARY KEY,
  download_id     INTEGER NOT NULL REFERENCES downloads(id) ON DELETE CASCADE,
  start_byte      INTEGER NOT NULL CHECK (start_byte >= 0),
  end_byte        INTEGER NOT NULL,                     -- inclusive
  completed_bytes INTEGER NOT NULL DEFAULT 0,           -- durable, contiguous from start_byte
  status          TEXT    NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'done', 'failed')),
  retry_count     INTEGER NOT NULL DEFAULT 0,
  CHECK (end_byte >= start_byte),
  CHECK (completed_bytes BETWEEN 0 AND end_byte - start_byte + 1),
  UNIQUE (download_id, start_byte)
) STRICT;

CREATE TABLE queues (
  id                   INTEGER PRIMARY KEY,
  name                 TEXT    NOT NULL UNIQUE,
  priority             INTEGER NOT NULL DEFAULT 0,
  max_active_downloads INTEGER NOT NULL DEFAULT 1 CHECK (max_active_downloads >= 1),
  enabled              INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  speed_limit_bps      INTEGER,                                                        -- added
  run_state            TEXT    NOT NULL DEFAULT 'idle'
                         CHECK (run_state IN ('idle', 'running')),                     -- added
  is_default           INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),        -- added
  on_complete          TEXT    NOT NULL DEFAULT 'none'
                         CHECK (on_complete IN ('none', 'quit_app', 'sleep', 'shutdown'))  -- added
) STRICT;

CREATE TABLE queue_items (
  id          INTEGER PRIMARY KEY,
  queue_id    INTEGER NOT NULL REFERENCES queues(id)    ON DELETE CASCADE,
  download_id INTEGER NOT NULL UNIQUE REFERENCES downloads(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL
) STRICT;

CREATE INDEX idx_queue_items_order ON queue_items(queue_id, position);

CREATE TABLE media_metadata (
  id             INTEGER PRIMARY KEY,
  download_id    INTEGER NOT NULL UNIQUE REFERENCES downloads(id) ON DELETE CASCADE,
  title          TEXT,
  creator        TEXT,
  duration       REAL,                                  -- seconds
  format         TEXT,                                  -- container: mp4, webm, mkv, m4a, ...
  resolution     TEXT,                                  -- e.g. 1920x1080; NULL for audio
  thumbnail_path TEXT,                                  -- since 8D the address of the picture, never a path of a file (section 3.8)
  media_kind     TEXT    NOT NULL DEFAULT 'video' CHECK (media_kind IN ('video', 'audio')),  -- added
  source_page    TEXT,                                  -- added
  extractor      TEXT,                                  -- added
  extractor_id   TEXT,                                  -- added
  format_id      TEXT,                                  -- added
  video_codec    TEXT,                                  -- added
  audio_codec    TEXT,                                  -- added
  chapters       TEXT                                   -- added: JSON array, for long mixes
) STRICT;

CREATE TABLE schedules (
  id          INTEGER PRIMARY KEY,
  name        TEXT    NOT NULL,
  start_time  TEXT    NOT NULL,       -- local wall clock "HH:MM"; for 'once': "YYYY-MM-DDTHH:MM"
  stop_time   TEXT,                   -- same format; NULL = until the queues are empty
  recurrence  TEXT    NOT NULL DEFAULT 'daily',  -- 'once', 'daily', or 'weekly:1,2,3,4,5' (ISO days, Monday = 1)
  enabled     INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  start_actions       TEXT NOT NULL DEFAULT '{}',   -- added: JSON, e.g. {"speed_limit_bps": 500000, "mode": "economy"}
  stop_actions        TEXT NOT NULL DEFAULT '{}',   -- added
  on_complete         TEXT NOT NULL DEFAULT 'none'
                        CHECK (on_complete IN ('none', 'quit_app', 'sleep', 'shutdown')),  -- added
  last_start_fired_at INTEGER,                      -- added
  last_stop_fired_at  INTEGER                       -- added
) STRICT;

CREATE TABLE settings (
  key        TEXT PRIMARY KEY CHECK (octet_length(key) <= 128),
  value      TEXT    NOT NULL CHECK (octet_length(value) <= 65536),  -- JSON
  updated_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE events (
  id          INTEGER PRIMARY KEY,
  download_id INTEGER REFERENCES downloads(id) ON DELETE CASCADE,
  event_type  TEXT    NOT NULL,
  timestamp   INTEGER NOT NULL,
  details     TEXT                    -- JSON; URLs stored without query strings
) STRICT;

CREATE INDEX idx_events_download ON events(download_id, id);
CREATE INDEX idx_events_time     ON events(timestamp);
```

### Tables added to the recommended set

```sql
-- Which queues a schedule controls.
CREATE TABLE schedule_queues (
  schedule_id INTEGER NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  queue_id    INTEGER NOT NULL REFERENCES queues(id)    ON DELETE CASCADE,
  PRIMARY KEY (schedule_id, queue_id)
) STRICT, WITHOUT ROWID;

-- Cookies, authorisation headers and URL credentials, encrypted (see security.md).
CREATE TABLE download_secrets (
  download_id INTEGER PRIMARY KEY REFERENCES downloads(id) ON DELETE CASCADE,
  nonce       BLOB NOT NULL CHECK (octet_length(nonce) <= 32),
  ciphertext  BLOB NOT NULL CHECK (octet_length(ciphertext) <= 65536)
) STRICT;

CREATE TABLE playlists (
  id             INTEGER PRIMARY KEY,
  source_url     TEXT    NOT NULL,
  extractor      TEXT,
  title          TEXT,
  creator        TEXT,
  item_count     INTEGER NOT NULL DEFAULT 0,
  thumbnail_path TEXT,                                  -- since 8D the address of the picture, never a path of a file (section 3.8)
  imported_at    INTEGER NOT NULL,
  refreshed_at   INTEGER
) STRICT;

CREATE TABLE playlist_items (
  id          INTEGER PRIMARY KEY,
  playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  position    INTEGER NOT NULL,       -- original order from the source
  source_url  TEXT    NOT NULL,
  title       TEXT,
  creator     TEXT,
  duration    REAL,
  selected    INTEGER NOT NULL DEFAULT 1 CHECK (selected IN (0, 1)),
  state       TEXT    NOT NULL DEFAULT 'new'
                CHECK (state IN ('new', 'queued', 'completed', 'failed', 'unavailable')),
  download_id INTEGER REFERENCES downloads(id) ON DELETE SET NULL,
  UNIQUE (playlist_id, position)
) STRICT;

CREATE TABLE media_jobs (
  id           INTEGER PRIMARY KEY,
  download_id  INTEGER REFERENCES downloads(id) ON DELETE SET NULL,
  kind         TEXT    NOT NULL CHECK (kind IN ('probe', 'merge', 'remux', 'convert', 'thumbnail')),
  input_paths  TEXT    NOT NULL,      -- JSON array
  output_path  TEXT,
  temp_path    TEXT,                  -- removed on failure, on cancel, and by the start-up sweep
  options      TEXT    NOT NULL DEFAULT '{}',
  status       TEXT    NOT NULL DEFAULT 'queued'
                 CHECK (status IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
  error_code   TEXT,
  error_detail TEXT,
  created_at   INTEGER NOT NULL,
  finished_at  INTEGER
) STRICT;
```

### 3.1 Size limits

Every column that receives outside input has a length limit in bytes, enforced by a constraint when its table is created and by the repository code before a write. The limits make the database structurally unable to hold file content. The definitions above show the constraints for `settings` and `download_secrets`; the others are written with their tables in the phases that create them.

| Columns | Limit |
|---|---|
| URLs (`url`, `final_url`, `referrer`, `source_url`, `source_page`) | 16 KiB |
| File name | 255 bytes |
| `name_folded`, what the lists know a download by, in the form they compare: the name of its file, and until the file has one, the name its address gives it (section 3.4) | 510 bytes |
| Folder and file paths | 32 KiB |
| Header-derived values (`etag`, `last_modified`, `content_type`), codes and digests | 1 KiB |
| Titles, names and other display text | 1 KiB |
| `error_detail` | 4 KiB |
| JSON fields (`events.details`, actions, options, extension lists) | 16 KiB |
| `settings.value`, `media_metadata.chapters`, `media_jobs.input_paths` | 64 KiB |
| `nonce` and `ciphertext` of `download_secrets` and of `engine_secrets` (section 3.4) | 32 bytes, 64 KiB |
| `engine_secrets.name`, `attention_kinds.word`, `event_kinds.word` (section 3.5) | 128 bytes, 64 bytes, 64 bytes |

No column is larger than 64 KiB, and the only binary columns are the nonce and the sealed bytes of the two tables of secrets.

Three tests hold this in place:

1. A schema test fails if any table but the two of secrets gains a binary column, if a binary column has no limit, or if a column that takes text has neither a limit nor a short list of words it takes. A column that refers to one of the two tables of words, `attention_kinds` and `event_kinds`, takes the words of that table, each of which has its limit there.
2. After each test download, byte sequences sampled from the downloaded file are searched for in the database file and its journal. None may be found.
3. Completing a 256 MiB test download may grow the database by no more than 64 KiB.

### 3.2 What Phase 4C changes in `downloads` and `segments`

As built in Phase 4C (`phase-4c-plan.md` §2.6, items 4 to 6; `roadmap.md`, D36), as the second migration. The tables `downloads` and `segments` exist since then; the others of section 3 arrive with the phases that use them.

```sql
-- Four columns more in `downloads`: three that were decided with the plan, and `base_name`.
origin        TEXT    NOT NULL DEFAULT 'typed'
                CHECK (origin IN ('typed', 'captured')),          -- who asked for the download
size_cap      INTEGER CHECK (size_cap IS NULL OR size_cap >= 0),  -- NULL = no cap
volume_syncs  INTEGER NOT NULL DEFAULT 1 CHECK (volume_syncs IN (0, 1)), -- 0: the volume could not
                                                                  -- put the file on the disk on request
base_name     TEXT    CHECK (base_name IS NULL OR octet_length(base_name) <= 255)  -- the name before a number
                                                                  -- was added to avoid another file
```

- `origin` decides which addresses a download may reach (`security.md` §4). Without it a download that was captured from a web page would be judged, after a restart, by the rules for an address the user typed.
- `size_cap` is part of what was asked for, like the conflict policy.
- `volume_syncs` is the mark of `download-engine.md` §8.5: on such a volume every resume compares an overlap with the disk before it continues.
- `base_name` was not in the plan. A download whose name was taken is given a number (`report (2).pdf`); when it is taken up again and that name is taken too, the next number is added to the name it had before the first one, not to the numbered name.
- A build of the desktop program from the sources of Phase 4C brings its database to this schema when it starts, and the build of Phase 3 then refuses that database, as it refuses every schema it does not know. The data of development builds is disposable (`roadmap.md`, section 2.2).
- `category_id` and its index are not created in Phase 4C. They join with the table they point to.
- A row of `segments` is a part of the file that is on the disk for sure, with the gap behind it: `start_byte` is where the part begins, `completed_bytes` how long it is, `end_byte` where the gap ends. `status` is `done` for a row without a gap and `pending` otherwise. `retry_count` and the status `failed` are created as designed and not used: since Phase 4B a failure belongs to a connection, not to a part of the file, and the download's own failures in a row are in `downloads.retry_count`.
- A file whose size no answer has stated has no rows in `segments`: `downloads.downloaded_size` is its cursor.

### 3.3 What Phase 4D changes: one word

As built in Phase 4D, step 8 (`roadmap.md`, D48), as the third migration, `crates/storage/migrations/0003_attention_proxy_setting.sql`. The plan of the phase had said that the database does not change; the owner approved the migration on 2026-12-04, with the report of the phase.

- **What changes:** `attention_kind` may hold one more word, `proxy_setting`: the download waits because the engine follows the system's proxy setting and that setting cannot be followed (`roadmap.md`, D42 and D47).
- **Why that needs a migration:** the column lists the words it takes in a `CHECK`, so that the database cannot hold a word no build understands. SQLite cannot change the `CHECK` of a table that exists.
- **How:** `downloads` and `segments` are made anew with the same columns in the same order, every row is copied, the old tables are dropped and the new ones take their names, and the four indexes are made again. All of it is one transaction. `segments` is made anew too because it refers to `downloads`.
- **What does not change:** no column is added, changed or removed, and no value of a row is touched. One test fills a database of version 2 with rows that use every column, migrates it, and compares every row with what was there before; it also checks that nothing refers to a row that is gone and that deleting a download still takes its parts with it. A second test compares the columns, the references and the indexes of a database of version 2 with those of one of version 3, and the words every other list takes.
- **No proxy is stored.** The setting for proxies belongs to the engine and not to a download: no row names a proxy, a proxy script or a proxy's credentials (`phase-4d-plan.md` §4.1). (Since step 8 of Phase 5A the engine's setting is stored, as a row of `settings`, and the proxy's user and password beside it, sealed: section 3.4. No row of a download names a proxy, then as now.)
- **A build of an earlier phase refuses the migrated database,** as it refuses every schema it does not know (section 7). The data of development builds is disposable (`roadmap.md`, section 2.2).

### 3.4 What Phase 5A changes

Decided on 2026-12-04 with the plan of Phase 5A (`phase-5a-plan.md`; `roadmap.md`, D50 to D56) and built in step 2 of that phase as the fourth migration, `crates/storage/migrations/0004_history_and_secrets.sql`. Step 3 added a column and the indexes of the lists to it (section 6). Until the phase is delivered the migration may still change; a database that a build between two steps made is disposable, like all data of development builds (`roadmap.md`, section 2.2).

```sql
-- The words `attention_kind` may hold, as rows.
CREATE TABLE attention_kinds (
  word TEXT PRIMARY KEY CHECK (octet_length(word) <= 64)
) STRICT, WITHOUT ROWID;
-- url_expired, credentials, file_exists, disk_full, source_changed, private_target, proxy_setting,
-- and new: cannot_continue, digest_mismatch

-- In `downloads`: the list of words gives way to a reference, and three columns are new.
attention_kind   TEXT    REFERENCES attention_kinds(word),
private_allowed  INTEGER NOT NULL DEFAULT 0 CHECK (private_allowed IN (0, 1)),
digest_origin    TEXT    CHECK (digest_origin IS NULL OR digest_origin IN ('user', 'server', 'checksum_text')),
name_folded      TEXT    NOT NULL DEFAULT '' CHECK (octet_length(name_folded) <= 510),
CHECK ((expected_digest IS NULL) = (digest_origin IS NULL))

-- The indexes of the lists: one for each key a list can be sorted by (section 6).
CREATE INDEX idx_downloads_status    ON downloads(status);
CREATE INDEX idx_downloads_created   ON downloads(created_at, id, status);
CREATE INDEX idx_downloads_name      ON downloads(name_folded, id, status);
CREATE INDEX idx_downloads_size      ON downloads(total_size, id, status);
CREATE INDEX idx_downloads_completed ON downloads(completed_at, id, status);

CREATE TABLE events (
  id          INTEGER PRIMARY KEY,
  download_id INTEGER REFERENCES downloads(id) ON DELETE CASCADE,
  event_type  TEXT    NOT NULL CHECK (event_type IN (
                'added', 'state', 'taken_up', 'started_over', 'answered', 'new_address', 'verified')),
  timestamp   INTEGER NOT NULL,
  details     TEXT    CHECK (details IS NULL OR octet_length(details) <= 16384)
) STRICT;
CREATE INDEX idx_events_download ON events(download_id, id);
CREATE INDEX idx_events_time     ON events(timestamp);

CREATE TABLE download_secrets (
  download_id INTEGER PRIMARY KEY REFERENCES downloads(id) ON DELETE CASCADE,
  nonce       BLOB NOT NULL CHECK (octet_length(nonce) <= 32),
  ciphertext  BLOB NOT NULL CHECK (octet_length(ciphertext) <= 65536)
) STRICT;

CREATE TABLE engine_secrets (
  name       TEXT PRIMARY KEY CHECK (octet_length(name) <= 128),
  nonce      BLOB NOT NULL CHECK (octet_length(nonce) <= 32),
  ciphertext BLOB NOT NULL CHECK (octet_length(ciphertext) <= 65536)
) STRICT, WITHOUT ROWID;
```

- **Tables.** `events` and `download_secrets` as section 3 has them, and two that it does not have: `engine_secrets`, of the form of `download_secrets` with a name in place of a download, for secrets that belong to no download (the first is the proxy's user and password); and `attention_kinds`. The other tables of section 3 still arrive with the phases that write them. The two tables of secrets are created by this migration and written since step 7 of the phase: `download_secrets` by the download service; what writes and reads `engine_secrets` is built and tested with it, and it is written since step 8, by the write that sets the proxy ("As built in step 8", below).
- **Words in a table.** `downloads` and `segments` are made anew once more, as in section 3.3, and every row is copied with every value it had. From now on `attention_kind` refers to `attention_kinds` instead of listing its words in a `CHECK`, and two words are new there, `cannot_continue` and `digest_mismatch`. The protocol has both since step 4 of the phase, with what a download that waits under them can be answered (`api.md` §1.9), and a test holds the table to the words of the protocol, all of them and no other; the engine writes the two from step 6, and until then no code does. A reference holds on a connection that enforces references, which the one connection that writes does; a test holds it to that. On such a connection the database still cannot hold a word no build understands, and a word that a download waits under cannot be taken out of the table.
- **Columns.** `private_allowed`: the user let this one download reach the local network although it was captured from a page (`private_target`). It is stored with the download, so that it holds after a restart and for no other download. `digest_origin`: where the reference digest came from, the user, a server, or a checksum text the user supplied. A digest and its origin are on record together or not at all, which the table checks; a digest that was on record before this migration was the user's, and is marked so.
- **The name, a second time.** `name_folded` holds `filename` in the form in which the lists compare names: every character in its lowercase form, taken by itself, and the Greek sigma that ends a word (`ς`) as the one inside a word (`σ`). A list is sorted by it, so that a letter is the same letter in either case, and a text is looked for in it, so that a name in capitals is found by the word as it is typed. Plain lowercase would not do for a search: the lowercase of `ΟΔΟΣ` is `οδος`, and of `ΟΔΟΣ.txt` it is `οδοσ.txt`, because what follows the sigma decides its form. `storage` writes the column with every write of the name and nothing else writes it; a property test compares the two after every kind of write. **Since step 6 of Phase 5B the column holds a name before the file has one** (`roadmap.md`, D89 and D91). A download that is added without a name of the user's is listed by the name its address gives it: whoever adds it hands that name over (`NewDownload::name_from_address`; the service takes it from the engine's own naming), and it is written into this column alone. `filename` stays empty: a name there is the user's choice to the engine that takes the download up, and no server could name the file any more. The same write of this column alone is made when the user's name is taken away, and when the address of a download without a name is replaced (`DownloadPatch::listed_as`). When the file gets its name, both columns are written, as before. Downloads that were added before that step keep an empty form until they start: no migration writes one for them. SQLite's own `lower()` knows the letters A to Z only, so the migration fills the column for those in SQL and then goes over every name in code. The column takes 510 bytes, twice the longest name: of today's characters three are longer in lowercase, each by half, so the form of a name of 255 bytes has 382 bytes at the most, and a form that would be longer is cut at the end of a character and not refused.
- **The indexes of the lists.** `idx_downloads_created` was an index of `created_at` alone, in descending order; it and three new ones now each hold the key, the number of the download and the state. What they are for, what the state in them costs and what it saves is in section 6.
- **A state and its event.** A change of state writes the new state and a row of `events` in one transaction (section 5). `storage` does that for every patch that names a state, so no caller can write a state without it, and the start of an engine, which puts interrupted downloads back to `queued`, writes their events in its transaction. A download is put on record together with the event that says it was added. A patch that changes no row, because the download is gone or in another generation, writes no event.
- **What an event holds.** Its kind, the moment, and for a change of state three words at the most: the state, the error code and the kind of decision that is waited for, where the same write named them. The text of a failure stays in `downloads.error_detail` and is not copied into the history, so no address and no query can reach it that way. The details of the other kinds are defined with the steps that write them: taken up, started over, answered, a new address, verified. (All five in step 6: the table at the end of this section.) The list of kinds is a `CHECK`; a further kind would mean making `events` anew, which nothing refers to. Since step 4 the kinds, and the three origins of a digest, are words of the protocol's vocabulary, defined there once like every word that is both stored and sent: `downloads.get` gives the history of a download and the origin of its digest in these words.
- **Secrets.** A row of `download_secrets` or `engine_secrets` is a nonce and at most 64 KiB of sealed bytes. They are sealed and opened in `storage` with AES-256-GCM under a key that is handed in when the database is opened; the table and the row are part of what is authenticated. The key is never in the database (`security.md`, section 8). Built in step 7, as follows.
  - *The cipher* is AES-256-GCM as `ring` provides it, under a key of 256 bits from the system's generator. Whoever keeps the key hands it to the database (`Database::use_key`). A database that was handed none seals nothing and opens nothing, and refuses a write that names a secret, whole: nothing is ever stored as it was given.
  - *The nonce* is 96 bits from the system's generator, a new one for every sealing, and is stored beside the sealed bytes.
  - *What is authenticated with the sealed bytes* is the row they belong to: the name of the table, a zero byte, and the key of the row, which is the number of the download in decimal digits or the name of the secret (`download_secrets`, `0x00`, `17`; `engine_secrets`, `0x00`, `proxy`). A sealed value that is copied into another row, of the same table or of the other, does not open there.
  - *What is sealed* is one byte that names the form (`0x01`), then the user and the password, each with its length in front of it as two bytes, the higher first. The tag of sixteen bytes stands behind the sealed bytes. A user and a password are at most 16,384 bytes long each, which is what an address can hold of them (given by themselves, the protocol takes 4,096 of each); the two longest take 32,789 bytes sealed, half of what a row takes.
  - *The second form, since Phase 8, subphase 8B* (`roadmap.md`, D145; `security.md`, section 7): the form byte `0x02` for a row that holds the browser's session beside a user and a password, either or both of which may be empty. After the user and the password as above come one byte that says whether a user agent follows and, where it does, the user agent with its length as two bytes; then the count of the cookie records as two bytes, and each record as one byte of flags (bit 0 `host_only`, bit 1 `secure`) and its name, value, domain and path, each with its length as two bytes. A download has one row, which holds whatever it has of the two: a write of a user and a password keeps the session that was stored, a write of the session keeps the user and the password, and the write that takes the secret away takes the whole row. A sealed value is at most 65,520 bytes before its tag, so that the row's limit of 64 KiB holds; a session that would be longer, which the limits of the protocol allow (two hundred records of a long path), is refused as too long for the row, and the engine refuses the capture before anything is on record. A record of the first form opens as a user and a password without a session; a session sealed into a row of `engine_secrets`, which no build writes, opens as nothing there. What the record says of it: `DownloadRecord::session_stored`, beside `credentials_stored`, under a key that opens the row; without one, that a row is there is said as a user and a password.
  - *A row is written* with its download, in the transaction that puts the download on record, and by a patch that names a user and a password, in the transaction of that patch: an answer, a new address. *It goes* in the transaction that writes the state `completed`, whoever makes that write; with its download when that is removed; and by a patch that takes it away, which a new address at another party does.
  - *What does not open* under the key the database was handed, because it was sealed under another key or for another row, or was changed, or has another form, is removed when the engine opens what is stored, at its start, in the same transaction. Where the engine has no key at its start, it has every sealed row removed: nobody can read one. The downloads stay as they are.
  - *A record says that a secret is stored for its download,* and nothing of it (`DownloadRecord::credentials_stored`).
  - *Shown by test:* each of these through the front door of `storage`, against a file; the form, against the same bytes sealed with `ring` directly; and that no file of the database's folder holds the user, the password or the key, while the database is open with its log beside it and after it was closed.
  - *A feature of the crate, until step 11.* From step 7 to step 10 `storage` was built with its cipher, and with `ring` and `zeroize`, by a feature `secrets`, which the service host asked for together with the download engine. The desktop program was built without it for as long as it was built without the engine, so that what it was built from stayed what had been reviewed for it; without the feature the two tables were there and nothing could be sealed into them. Since step 11 every program has the engine, the feature is gone and the cipher is part of the crate. A database that has been given no key still seals nothing, and says so.
- **Retention** as section 8 has it: `events` is cut to an age and a count at the start of an engine: since step 8 those the settings hold (`engine.history`), thirty days and ten thousand rows unless they were changed. Of the rows that are young enough, the ones that were written last stay. **Snapshots** are step 10 ("As built in step 10", at the end of this section, and section 8).

As built in step 5 of Phase 5A, for the download service (`api.md` §1.9). No table and no column was added:

- **`priority`** has been a column since migration 2 and is written and read from this step on: −1, 0 and 1 for `low`, `normal` and `high`. Places are given by it, and then in the order of asking.
- **A download that starts paused** is put on record as `paused`, with the event that says it was added and the event of that state, in one transaction.
- **Many at once.** A batch of downloads is put on record in one transaction, all of it or none; so are the states one command writes for many downloads, and the records one command removes. A record goes with the parts of its file, its history and its sealed secret. No file is touched by `storage`: what a download left on the disk is for whoever removes the download to deal with first.
- **What was written is told.** `Database::watch_downloads` gives one listener every download that is put on record, every change to a record and every download that is taken off, in the order in which they were written: the thread that writes sends each when its transaction is on record, before it writes anything else. Two things are not told: a checkpoint, which happens to every download at work every few seconds and says how far a file has come, and what the start of an engine does to the records of the run before, before anybody could have seen what it changes. The download service is the listener, and its events are these (`download-engine.md` §2).
- **An address is found by its hash.** Whether an address is on record is asked with `url_hash` and the address itself, every byte of it, as a record holds it: without the user and the password that were written into it.
- **The number of a download** is `id`, an `INTEGER PRIMARY KEY` without `AUTOINCREMENT`: SQLite gives a new row the number after the highest in the table, so the number of the newest download would be given again once that download is removed. A client that still holds the old number would then name another download with it. What is built, without a change to the schema: the database remembers the highest number it has seen a download have since it was opened, and gives every new download a number above it. While the engine runs, no number is given twice. **What is not covered:** after a restart the database knows only the rows it holds, so a download that was the newest on record when it was removed can have its number given again by the next run. Proposed in step 5, and not built then, because a migration needs the owner's approval: migration 5, which makes `downloads` anew with `AUTOINCREMENT`, as migrations 3 and 4 made it anew for other reasons; SQLite then keeps the highest number it ever gave in a table of its own (`sqlite_sequence`). Approved on 2026-12-07 (D61) and built in step 6, in another form that does the same, which the owner accepted as built the same day: below.
- **Moments.** `created_at` and `updated_at` are milliseconds, taken when the row is written. `completed_at` and `next_retry_at` come from the engine, which counts in seconds, and are whole seconds written as milliseconds. (Until step 6: below.)

As built in step 6 of Phase 5A, for the answers to a download that waits and for a new address (`api.md` §1.9). One table is new, with the fifth migration, `crates/storage/migrations/0005_numbers_given_once.sql`; no other table changes, and no row of any is touched.

```sql
CREATE TABLE numbers_given (
  of_what TEXT    PRIMARY KEY CHECK (of_what IN ('downloads')),
  highest INTEGER NOT NULL CHECK (highest >= 0)
) STRICT, WITHOUT ROWID;

INSERT INTO numbers_given (of_what, highest)
  SELECT 'downloads', coalesce(max(id), 0) FROM downloads;
```

- **The number of a download is given once** (`roadmap.md`, D61). The table has one row: the highest number a download was ever given. A download that is put on record gets the number after it, and the transaction that gives the number writes the new count, so the two are on the disk together or not at all. Removing a download changes nothing of the count, so its number is not given again, by this run or by a later one. The count is never read as less than the highest number on record: a database whose row said less, however that came about, still gives a number nobody has. A migrated database starts at the highest number it holds; a number that was given and removed before the migration is not known to anybody, and can be given once more.
- **Why not `AUTOINCREMENT`,** which is the word the approval of D61 used, and SQLite's own means to the same end. With it SQLite makes a table of its own, `sqlite_sequence`, whose two columns have no type and no limit and take whatever they are given, and it would have been the one table of this database of which the rules of section 3.1 cannot be shown: every table is `STRICT`, and every column that takes text has a limit or a short list of words. I built it that way first, with `downloads` and the tables that refer to it made anew, and two tests of earlier phases that hold every table to those rules failed on that table; they would have needed an exception for it. The table above does what `AUTOINCREMENT` does, is held to the rules like every other, and leaves `downloads` as it is. The owner accepted it as built on 2026-12-07 (`roadmap.md`, D61).
- **What the history holds beside changes of state.** The five other kinds of `events.event_type` are written from this step on. Each row says its kind and the moment, and in `details` what the kind has to say, as a small JSON value of words of the vocabulary and whole numbers; where the kind says it all, `details` is `NULL`.

| `event_type` | `details` | Written by |
|---|---|---|
| `taken_up` | `{"bytes":41943040}`: how much of its file the download held | The engine, when a download is taken up again with what it holds; with ordinary durability |
| `started_over` | `{"error":"source_changed"}`: the failure that led to it; `NULL` where the user said so | The engine, in the write that gives up what was fetched |
| `answered` | `{"attention":"file_exists","answer":"rename"}`: what the download waited under, and the kind of the answer | The service, in the transaction that does what the answer says |
| `new_address` | `NULL` | The service, in the transaction that writes the address |
| `verified` | `{"integrity":"size_verified"}`: what the check of the whole file came to | The engine, with the record that says so |

- **No text reaches the history.** `storage` takes each of these as a typed value, a word of the vocabulary of `ipc-protocol` or a number, and makes the JSON itself: no function of it takes a text for `details` from outside. An answer is on record as its kind; the user and the password of an answer are in no table. A new address is in `downloads.url`, and the history says only that there is one.
- **Written with what it belongs to.** A patch of a record can carry what happened, and the rows of `events` are written in the transaction of the patch, before the row of a change of state that the same patch names: the answer stands before the state it led to. A patch that changes no row, because the download is gone or in another generation, writes none of them.
- **A new address** replaces `url` and `url_hash` in one write, so that the download is found by the address it has, and no longer by the one it had (`idx_downloads_urlhash`). `final_url` is cleared with it.
- **`private_allowed`,** a column since the fourth migration, is written from this step on: by the answer `allow_private`, for the one download that was answered.
- **Moments.** `completed_at` and `next_retry_at` are milliseconds since 1970 like every other moment of a row, taken by the engine when it writes them (`roadmap.md`, D62). A row that a build of step 5 wrote holds whole seconds in those two columns, as milliseconds; nothing reads them as anything else, and development data is disposable (`roadmap.md`, section 2.2).

As built in step 8 of Phase 5A, for the settings of the engine (`api.md` §1.9; `phase-5a-plan.md` §4.8). No table and no column was added, and there is no migration: a setting is a row of `settings`, which exists since Phase 3, and the sign-in of the proxy is a row of `engine_secrets`, which exists since the fourth migration.

| `key` | `value` |
|---|---|
| `engine.mode` | `"economy"`, `"balanced"` or `"performance"` |
| `engine.download_folder` | A text: the folder, as a record of a download names one |
| `engine.proxy` | `{"kind":"system"}`, `{"kind":"none"}`, or `{"kind":"named","address":"http://proxy.example:3128","exceptions":"localhost, .example.org"}` |
| `engine.changed_source` | `"start_over"` or `"ask"` |
| `engine.max_active_downloads` | A number, 1 to 5 |
| `engine.max_connections_per_download` | A number, 1 to 16 |
| `engine.history` | `{"days":30,"entries":10000}` |
| `engine.snapshots` (since step 10) | `true` or `false` |

- **A setting that was never set has no row.** What holds for it is what the engine does when it is told nothing, and only whoever runs the engine knows that: the system's setting for proxies is followed on one system and not on another. So the defaults are handed in with the question (`Database::load_settings_over`), and the database answers with what is stored over them. A setting that is taken away (`clear`) has its row removed, and is what holds by default again. Whoever asks without defaults for the engine is given the settings of the window alone, as since Phase 3.
- **A row that cannot be read counts as none,** and so does one that holds a value outside its range: a word no build knows, a ceiling of nought, a proxy without an address. The default holds, and the log says which key it was. A key this build does not know is left as it is, for the build that wrote it.
- **A value is at most 64 KiB as it is written** (section 3.1). One that would be longer is refused before anything is written, with the key and the two lengths, and nothing of its request is stored.
- **No setting holds a secret.** The user and the password of a proxy arrive in the request that names the proxy, and are no setting. The row of the proxy is written from a type that has a kind, an address and a list, and no field for anything else; the two are sealed into `engine_secrets` under the name `proxy`, in the same transaction, as step 7 built it for the secret of a download. What is read back says that they are stored, by whether that row is there, and nothing of what they are.
- **When that row goes** (`phase-5a-plan.md` §4.6: "the proxy's, when the proxy is changed or removed"), always in the transaction that writes the settings: when the request names a proxy at another address than the row of the proxy had; when it names the system's setting, or no proxy; and when it takes the sign-in away by name. A request that names the proxy at the same address and gives no user and no password leaves the row, and so does a request that says nothing of the proxy. A request that gives a user and a password replaces it. Without a key nothing is sealed: such a request is refused whole by `storage`, and the service does not send it one (it keeps them in memory, `api.md` §1.9).
- **One transaction, synced.** The settings of the window and of the engine that one request names, and what it does to the sign-in of the proxy, are written together with `synchronous = FULL`, or not at all (section 5).
- **Who waits for one answer.** `Database::downloads_waiting_for` gives the downloads that wait for the user under one kind because of one error, in the order of their numbers. The service asks it for those that wait for the sign-in of a proxy, when the settings give one. It is asked seldom and reads no index of its own.
- **Shown by test** (`crates/storage/src/settings_tests.rs`): each row as it is written, to the character; what holds by two different sets of defaults; rows that cannot be read and values at the ends of their ranges; that a request is written whole or not at all; and, with the cipher, each of the rules for the sign-in of the proxy, and that no file of the database's folder holds the user, the password or the key while the database is open and after it was closed.

As built in step 9 of Phase 5A, for the digests (`api.md` §1.9; `download-engine.md` §11). No table and no column was added, and there is no migration: the three columns exist since the second and the fourth.

| Column | Holds | Written by |
|---|---|---|
| `expected_digest` | The digest the file must have, as every digest is written: the name of its algorithm, a colon and its bytes in hexadecimal. `sha-512:` and 128 digits is the longest, 136 bytes of the 1 KiB the column takes | The write that puts the download on record, for a digest the user gave or one that was found in the text of a checksum file; the engine, with the first answer of the file, for one the server states; `downloads.update` |
| `digest_origin` | `user`, `checksum_text` or `server`: all three are written from this step on | With `expected_digest`, always: the table holds the two to being there together |
| `actual_digest` | The digest that was computed of the file, in the same form | The engine, when it has read the whole file, in the algorithm of `expected_digest`; `downloads.compute_digest`, as a SHA-256, for a download that has no `expected_digest` |

- **Six algorithms, one form.** Until this step both columns held a SHA-256 and nothing else. A row holds what the engine reads: a text that is no digest of the six algorithms, or an origin without a digest, makes the record unreadable to the engine, which says which column it was, and the download is not taken up with it. `storage` holds the two columns to their length and to going together, and does not look into the text.
- **A digest of the server's is of one file.** It is written with the first answer, and removed by the write that gives the file up (`events`: `started_over`), so that a record never names a digest of a file the download no longer holds. The next first answer writes what the new file is compared with.
- **A digest that is given later is the user's.** `downloads.update` writes it with the origin `user` whatever the row held, and removes both columns where the digest is taken away. For a download that waits under `digest_mismatch` the same transaction writes the state `queued`, with its event, and clears the error and the question (`roadmap.md`, D63).
- **The text of a checksum file is in no table.** It is read when the download is added, and what is written is the one digest that was found, with its origin.
- **What a digest on request writes.** `actual_digest`, and only for a download that was compared with nothing: the row of one that was compared keeps the digest it was compared with. `integrity` is not touched. The write is told like every other, so a `download.updated` with an unchanged row follows it.
- **Who waits for a way.** `Database::downloads_waiting_for`, which step 8 built for the downloads that wait for the sign-in of a proxy, is asked for those that wait under `proxy_setting` too, when the settings name another way (`roadmap.md`, D69).

As built in step 10 of Phase 5A, for the snapshots (`phase-5a-plan.md` §4.3 and §4.8; section 8 has what a snapshot is). No table and no column was added, and there is no migration.

- **One row more of `settings`:** `engine.snapshots`, `true` or `false`, written and read like the rows of step 8. Without a row an engine makes snapshots.
- **A snapshot is no table and no row.** It is a file beside the database, and what it holds is what the tables hold: nothing says in the database that a snapshot was made, when, or where. Which snapshots there are is read from their folder, and how old one is from its name.
- **What a snapshot holds of the secrets** is the rows of `download_secrets` and `engine_secrets` as they are: a nonce and sealed bytes. The key is in no table, so it is in no snapshot. A database that is made of a snapshot opens them under the key they were sealed with and under no other, and removes what does not open, as every database does (step 7, above).

### 3.5 What Phase 5B changes

Decided on 2026-12-11 with the plan of Phase 5B (`phase-5b-plan.md` §2.7 and §4.9; `roadmap.md`, D85) and built in step 1 of that phase as the sixth migration, `crates/storage/migrations/0006_noted_events.sql`.

```sql
-- The words `event_type` may hold, as rows.
CREATE TABLE event_kinds (
  word TEXT PRIMARY KEY CHECK (octet_length(word) <= 64)
) STRICT, WITHOUT ROWID;
-- added, state, taken_up, started_over, answered, new_address, verified, and new: noted

-- In `events`: the list of words gives way to a reference. No column is new.
event_type  TEXT    NOT NULL REFERENCES event_kinds(word),
```

- **Words in a table, a second time.** `events` is made anew once, as `downloads` was by the fourth migration, and every row is copied with every value it had, under the number it had. Its two indexes go with the old table and are made again as they were written. No other table is touched. From now on `event_type` refers to `event_kinds` instead of listing its words in a `CHECK`, so the next kind of entry is a row and not a table made anew (section 7). The reference holds where foreign keys are enforced, which they are on the one connection that writes (section 2); a test writes an entry of a kind that is no row through that connection, and it is refused. Another test holds the table to the kinds the code names, all of them and no other.
- **One word is new: `noted`.** The engine noted something about the download, which changes nothing of its state (`download-engine.md` §21). What was noted is a word of the vocabulary of `ipc-protocol` as well (`NoteKind`), and stands in `details`, where every kind says what it has to say:

| `event_type` | `details` | Written by |
|---|---|---|
| `noted` | `{"note":"proxy_search_not_followed"}`: one of eight words since Phase 8, subphase 8E (`handed_to_tool`) | The engine, with the next write its download makes for another reason, in the transaction of that write, before the row of a change of state that the same write names |

- **No text reaches the history,** as before (section 3.4): `storage` takes a note as a typed value and makes the JSON itself. A row that names a note this build does not know, as a later build may write one, is read as an entry of the kind `noted` that says no more than that: nothing is made up for it.
- **What a note costs.** Measured in this step by the size of the file, with nothing left in its log, for a history of 20,000 downloads and 117,196 entries (`reports/data/phase-5b/notes-in-the-history.txt`): the database is 881 bytes for each download; a note in the history of each adds 95 bytes for each note where it is written among the entries of its run, and 89 where it is written later, with its two entries in the indexes of `events`. A note is an entry like any other where the history is cut to a count (section 8). That is why the one note every download would otherwise get with every run, the proxy's, is written once for a download (`roadmap.md`, D86; `download-engine.md` §21).
- **Whether a download has been at work before** is read from its history, for the run that has that note to make (`Database::download_has_been_at_work`): the entries of the download that are changes of state are read in their order, through `idx_events_download`, until one names a state that only a run enters (`connecting`, `downloading`, `waiting_retry`, `verifying`, `processing`). A download that has run has such an entry among its first. An entry that cannot be read says nothing either way. The history is cut (section 8), so the answer is what the entries say that are left, and the engine looks at the record of the download before it asks. Nothing is written for the question, and no column was added for it.
- **The counts by state** are read without a change to the schema: section 6.5.
- **Three rows more of `settings`,** for what the interface remembers of its list (`api.md` §1.11). No table and no column is added for them.

| `key` | `value` |
|---|---|
| `interface.columns` | `[{"id":"name","width":320,"shown":true},{"id":"size","width":96,"shown":false}]`: the columns in their order, at most 16, none of them twice, each 40 to 2,000 wide |
| `interface.sort` | `"added"`, `"name"`, `"size"`, `"state"` or `"completed"` |
| `interface.order` | `"ascending"` or `"descending"` |

  They are written and read like the rows of the engine's settings (section 3.4, step 8), in the one transaction of their request, synced. The engine does nothing with what they hold. **There is no default:** without a row nothing is said of that part, and the interface shows its own. A request that names no columns takes the row away. A row that cannot be read, or holds what no request could have set, counts as none: more columns than sixteen, a column twice, a width outside its range, a list of none.
- **Shown by test** (`crates/storage/src/migrations.rs`, `event_tests.rs`, `events.rs`, `connection.rs`, `settings_tests.rs`, `download_tests.rs`): the migration from a database of each earlier version, with every table it had filled and with an entry of every kind where it had a history, compared row by row, with the numbers of the entries as they were; that it changes no other table, no column of `events` and no index, and what `events` refers to afterwards; the new table by its form, by its eight words and by what it refuses; each note as it is stored and read back; the rows of the interface to the character, and each way in which a row counts as none.

### 3.6 What Phase 6 changes

Decided on 2026-12-15 with the plan of Phase 6 (`phase-6-plan.md` §4.7; `roadmap.md`, D97 to D103) and built in subphase 6A as the seventh migration, `crates/storage/migrations/0007_queues_schedules_categories.sql`.

```sql
-- The lines the downloads wait in. One is the default; a partial index holds the table to one.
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
CREATE UNIQUE INDEX idx_queues_default ON queues(is_default) WHERE is_default = 1;

-- What a download is sorted into when it is added, with the folder and the rule for the name.
CREATE TABLE categories (
  id              INTEGER PRIMARY KEY,
  name            TEXT    NOT NULL UNIQUE CHECK (octet_length(name) BETWEEN 1 AND 256),
  folder          TEXT    CHECK (folder IS NULL OR octet_length(folder) <= 32768),
  extensions      TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(extensions) <= 4096),   -- JSON, lowercase, no dot
  mime_prefixes   TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(mime_prefixes) <= 4096), -- JSON
  name_rule       TEXT    CHECK (name_rule IS NULL OR octet_length(name_rule) <= 255),      -- {name} {stem} {ext} {host} {date}
  conflict_policy TEXT    CHECK (conflict_policy IS NULL OR conflict_policy IN ('ask', 'rename', 'overwrite', 'skip')),
  is_builtin      INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  sort_order      INTEGER NOT NULL DEFAULT 0
) STRICT;

-- In `downloads`, made anew: the queue, the place in it, and the category.
queue_id       INTEGER NOT NULL REFERENCES queues(id),
queue_position INTEGER NOT NULL DEFAULT 0 CHECK (queue_position >= 0),
category_id    INTEGER REFERENCES categories(id) ON DELETE SET NULL,
CREATE INDEX idx_downloads_queue    ON downloads(queue_id, queue_position, status);
CREATE INDEX idx_downloads_category ON downloads(category_id, created_at DESC);

-- When the queues of a schedule start and stop, and what the start holds in force.
CREATE TABLE schedules (
  id                  INTEGER PRIMARY KEY,
  name                TEXT    NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 256),
  start_time          TEXT    NOT NULL CHECK (octet_length(start_time) <= 16),  -- "HH:MM", or "YYYY-MM-DDTHH:MM" once
  stop_time           TEXT    CHECK (stop_time IS NULL OR octet_length(stop_time) <= 16),
  recurrence          TEXT    NOT NULL CHECK (octet_length(recurrence) <= 32),  -- once, daily, weekly:1,2,3,4,5
  enabled             INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  start_speed_limit   INTEGER CHECK (start_speed_limit IS NULL OR start_speed_limit >= 8192),
  start_mode          TEXT    CHECK (start_mode IS NULL OR start_mode IN ('economy', 'balanced', 'performance')),
  on_complete         TEXT    NOT NULL DEFAULT 'none'
                        CHECK (on_complete IN ('none', 'quit_app', 'sleep', 'shutdown')),
  last_start_fired_at INTEGER,
  last_stop_fired_at  INTEGER
) STRICT;
CREATE TABLE schedule_queues (
  schedule_id INTEGER NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  queue_id    INTEGER NOT NULL REFERENCES queues(id)    ON DELETE CASCADE,
  PRIMARY KEY (schedule_id, queue_id)
) STRICT, WITHOUT ROWID;
```

- **Four tables are new, and `downloads` is made anew** for its three columns: SQLite adds no column to a table that both refers to another table and is NOT NULL. Dropping a table deletes its rows, and rows of `downloads` that go take with them the rows of whatever refers to them, so `segments`, `events` and `download_secrets` are made anew beside it, as the fourth migration made `segments`; every row of the four is copied with every value it had, under the number it had, and the indexes are made again as they were written. No column of the three changes.
- **The default queue** is a row of `queues`, number 1, named "Downloads", enabled and running, with the ceiling of the mode (5) and no limit of its own. It is the queue a download goes into that names none, and there is one: the partial index refuses a second. It cannot be removed while anything refers to it, which the code refuses in any case, and it cannot be disabled (`StorageError::DefaultQueue`).
- **Every download is in one queue, at a place in it.** The places of a queue are dense from 0. A download that is added goes to the end of its queue, at the place its count gives: in the statement that writes it, so that downloads added together stand in the order of their numbers. One that is removed takes its place with it, and the others of its queue close up behind it in one pass over the queue, in the order of `idx_downloads_queue`, writing only the rows behind the first gap (`storage::queues::close_the_gaps`). The migration puts every download on record into the default queue at the place its number gives it among all, in the statement that copies the rows: the numbers were given in the order of adding. The plan foresaw a part in code for that; `row_number()` does it in one pass, and the migration has no code step.
- **A queue that holds downloads** goes only with a queue for them to go to (`Database::remove_queue`, `move_to`): they stand behind what is there, in the order they had, by one write of their rows, and the places of both queues stay dense. Without one it is refused (`StorageError::QueueHoldsDownloads`); an empty queue goes without a word.
- **The order of a queue is written in one transaction** (subphase 6B; `storage::queues::reorder`, `move_within`, `move_to_queue`): the downloads named to the head in their order and the rest behind them, one download to a place with those between closing ranks, or downloads to the end of another queue with the queues they leave closing up; only a row whose place or queue changes is written. What such a write changed is read back as far as a thousand rows (`ROWS_READ_BACK`) and told to the listener of section 3.4 as every change is, with how many changed in all (`Moved`); a queue that goes with `move_to` tells the rows that went likewise (`RemovedQueue`). The waiting downloads of one queue in the order of their places are one read in `idx_downloads_queue` (`Database::queued_in_queue`), which the service makes after each reorder so that its line follows the record. **What dense places cost** is measured in M4 of subphase 6B (`roadmap.md`, D104): a move to the top or to the end of a queue of a hundred thousand writes every other row, and takes one to two seconds on the development machine; of ten thousand, fifty to a hundred milliseconds; a list of the queue meanwhile, on the reading connection, waits for nothing.
- **A category that goes** leaves its downloads without one, by the table's own doing (`ON DELETE SET NULL`); a schedule that goes takes its rows of `schedule_queues` with it, and so does a queue. **The six categories that come with the program** are rows the service writes at the first start that finds no row with `is_builtin` (subphase 6E; `api.md` §1.16), and not the migration: a database made before that subphase gets them at its next start, numbered after whatever the user made. A row with `is_builtin` is refused removal by the storage layer (`StorageError::BuiltinCategory`). **`category_id` of `downloads`** is written when a download is added, by the service's decision, and changed by a patch (`DownloadPatch::category`), which writes the folder beside it only where the service says so: nothing on the disk is moved by a category. The endings and the kinds a category sorts by are lists of short texts, kept as JSON in a column with a limit in bytes, as the columns of the interface's list are (section 3.5); `storage` takes them as lists and makes the JSON itself.
- **What a schedule does when it starts is two typed columns** and no JSON (`phase-6-plan.md` §4.7): the limit it holds and the mode it holds, so that the table refuses a word no build knows. The recurrence is one word, `once` or `daily`, or `weekly:` with the days as numbers, Monday 1 to Sunday 7, in the order of the week and each once, which `storage` writes and reads back as the vocabulary of `ipc-protocol`. The words `sleep` and `shutdown` are in the `CHECK` of `on_complete` and are refused by the service until Phase 12 builds them (`roadmap.md`, D98). The times are kept as the clock shows them; which instant each is, the service decides with the machine's zone when the time comes (D102). **When a start or a stop fired** is written by the service, in milliseconds since 1970 as its own clock has it (`Database::schedule_fired`, subphase 6D), and read back as the record of the firing that the judgement of a schedule rests on (`api.md` §1.15): a start is on record as fired for an occurrence when `last_start_fired_at` is at or after the occurrence's start, and a window as ended when `last_stop_fired_at` is; the end of a window without a stop, when its queues had nothing left, is written as the stop's firing. A schedule that fires once is written as disabled when its window has ended or its one occurrence passed unfired. Nothing of what a schedule holds is written into `settings` (`phase-6-plan.md` §4.10).
- **The limits the code names are the ones of the tables** (`QUEUE_NAME_LIMIT`, `CATEGORY_TEXT_LIMITS`, `SCHEDULE_TEXT_LIMITS`), as `TEXT_LIMITS` are for `downloads`; the test of section 3.1 holds every text column of the four tables to a limit or a list of words, and the limits of the code to those of the tables.
- **Two rows more of `settings`, for the interface** (subphase 6F; `phase-6-plan.md` §4.9; `api.md` §1.11): `interface.limit_last`, the last limit on bytes a second the user turned on, as a number between 8,192 and 1,099,511,627,776, so that the button of the status bar and the entry of the tray can turn it on again; and `interface.groups`, `true` or `false`, whether the groups of the queues are shown beside those of the states. Written and read as the three rows of section 3.5 are, with no default: a last limit outside the range of a limit, as another build may have written it, counts as none, and the groups are shown while no row says otherwise.
- **`speed_limit_bps` of `downloads`** (a column of the first schema, written by nobody until Phase 6) is read and written since subphase 6C: the download's own limit on bytes a second, `NULL` for none, which the row says (`DownloadRow::speed_limit`), a new download brings (`NewDownload::speed_limit`) and a patch changes or takes away (`DownloadPatch::speed_limit`). The table allows any number from 0; the service writes none below 8 KiB, and a 0 that something else wrote reads as no limit.
- **Shown by test** (`crates/storage/src/migrations.rs`, `queue_tests.rs`, `download_tests.rs`, `tests.rs`): the migration from a database of each of the six earlier versions, with every table it had filled, compared row by row, every download in the default queue at the place its number gives it, dense from 0, and of no category; that it changes no other table and writes `segments`, `events` and `download_secrets` with the columns, references and indexes they had; the columns, references and indexes of `downloads` and the form of the four new tables; what the tables refuse: a second default, a name taken or empty or too long, a number outside its range, a word outside its list, a download in no queue or in one that is not there, a queue that holds downloads, a pair of a schedule and a queue twice; and each kind of row written, changed, read back and removed through the storage layer, with the places of the downloads as they must be after each adding, removal and move.

### 3.7 What Phase 7 changes

Built in subphase 7D as the eighth migration, `crates/storage/migrations/0008_browser.sql` (`phase-7-plan.md` §4.7; `roadmap.md`, D125): one column, and no table made anew.

```sql
-- In `downloads`: which browser a captured download came from.
ALTER TABLE downloads ADD COLUMN browser TEXT
  CHECK (browser IS NULL OR browser IN ('chrome', 'edge', 'brave', 'firefox', 'other'));
```

- **`browser`** is written when a download is captured through the bridge (`bridge.capture`; `api.md` §1.19), as the extension names the browser it runs in, and never changed; `NULL` for a download the user added, and for one captured before the column was there. With `requested_by`, which has said since Phase 4C by which role a download was added, it makes the `origin` of a row (`DownloadSummary::origin`): `{"kind": "browser", "browser": "edge"}` for one of the role `browser`, with the browser where the column says one. The words are the five of `ipc-protocol`'s `BrowserName`; a further word is a migration, so that a build that does not know it refuses the database instead of reading a word it cannot name.
- **Two rows more of `settings`** (`api.md` §1.19): `browser.enabled`, `true` or `false`, and `browser.rules`, the rules of capture as JSON (`BrowserRules`: the kinds, the least size, the sites left out, the private windows). Written and read as the rows of section 3.5 are, with the defaults where no row is: capture on, and rules that take everything but a private window. Rules a row holds that are outside their limits, as another build may have written them, are not taken, and the switch beside them is read as it is.
- **Shown by test** (`crates/storage/src/migrations.rs`, `download_tests.rs`, `settings_tests.rs`): the migration from a database of each of the seven earlier versions, with every table it had filled, compared row by row, every download with its column new and empty and no other table or index written differently; the column refusing a word outside its five; a download written with its browser and read back with it; and the two rows of the settings written and read where the defaults ask for them.

### 3.8 What Phase 8 changes

Built in subphase 8A as the ninth migration, `crates/storage/migrations/0009_media.sql` (`phase-8-plan.md` §4.6; `roadmap.md`, D131 to D143): the three tables of the media manager this document wrote down in Phase 2 (`media_metadata`, `playlists`, `playlist_items`), each with the limits of section 3.1 on every column that takes text from outside, and the index of the item a download was made of. `downloads` changes nothing: its `source_kind` has named `media_native` and `media_delegated` since the third migration. `media_jobs` waits for Phase 9, with the worker that would fill it. No row of any table changes; the migration from a database of each of the eight earlier versions is tested row by row, and the tables are tested for what they refuse (`crates/storage/src/migrations.rs`).

- **Two deviations from the schema as it was written down.** `duration` is `INTEGER`, whole seconds, where the schema said `REAL`: the protocol says a duration in whole seconds, and no table of this database holds a column of any type but `TEXT`, `INTEGER` and `BLOB`, which a test of the schema holds it to (`download_tests.rs`). And the texts the source states have limits the schema had not named: titles and creators 1 KiB, the container and the codecs 64 bytes, the resolution 32, an extractor 128 and its id 256, the name of a format 64, a page or a source 16 KiB, a path of a thumbnail 32 KiB, the chapters 64 KiB as section 3.1 has them (`storage::MEDIA_TEXT_LIMITS`, held to the tables by the same test).
- **The queries** (`crates/storage/src/media.rs`; `media_tests.rs`): the metadata of a download written in place of what it had and read back, for one download and for the rows of a window; a playlist recorded with its items in the order of its source, every item selected and new; a window of items by offset and length, held to a window of a list; the items selected or deselected by their positions, or all; the next selected item that is new, for the line that queues them; the state of an item with the download made of it; the counts of a playlist; a refresh that keeps the selection, the state and the download of every item the source still lists, at its new place, adds what is new, and keeps what the source no longer lists behind the others as `unavailable`; the removal of a playlist with its items, which leaves the downloads made of them. A download that goes takes its metadata with it and leaves its item without a download; a playlist that goes takes its items.
- **Three rows more of `settings`** (`api.md` §1.21): `media.acknowledged`, the moment the user acknowledged the Media page's words, in milliseconds since 1970, written by the clock of the update that recorded it and removed by the patch that takes it back; `media.js_runtime` and `media.playlist_policy`, words of the vocabulary. Read where whoever runs the engine serves the media manager, as the rows of the browser are; a row that holds a word this build does not know is not taken, and the rows beside it are read.
- **The address of a thumbnail in `thumbnail_path`, since subphase 8D** (`api.md` §1.23; `roadmap.md`, D147): the column of `media_metadata` and of `playlists` holds the address of the source's thumbnail (`https`, at most 32 KiB as the column has it), which names its file in the cache by its digest (`<data folder>/thumbnails/<SHA-256 of the address>`); the file is fetched on the first `media.thumbnail` for the row and again if the cache dropped it. The schema of Phase 2 had named the column for the path of the file; the address is what the file is found and fetched by, and no second column was added for it. `MediaRowRecord` and `Database::media_rows` read, of every row, the five fields the lists show (`title`, `creator`, `media_kind`, `duration`, `resolution`), once at a start.
- **`source_kind` written and read, since subphase 8E** (`api.md` §1.24; `roadmap.md`, D148): the column `downloads` has carried since the third migration is read into every row (`DownloadRow::source_kind`, `storage::SourceKind`: `http`, `media_native`, `media_delegated`) and written when the media manager adds a download (`NewDownload::source_kind`), or changed by a patch where a native transfer is handed to the tool (`DownloadPatch::source_kind`); every other download is `http`, as before. `Database::media_rows` reads beside the five fields whether the download's transfer is the tool's (`MediaRowRecord::delegated`), by a join on `downloads`. For a delegated transfer, `part_path` names the tool's part file, `<folder>/<name>.part` beside the file the tool writes, which the service removes with the record and with a stop (the engine's own partial files end in `.dlmpart`); `downloaded_size` and `total_size` follow the tool's progress, checkpointed at most every two seconds with the ordinary durability, and `segments` stays empty: the tool's part file is one piece from the first byte, which `--continue` takes up by its length. The history of such a download has the kinds of any other, with the note `handed_to_tool` (one of eight words, section 3.4) where the engine's own transfer could not be made.
- **The playlists written and read, since subphase 8F** (`api.md` §1.25; `roadmap.md`, D149): a playlist is recorded by `media.playlist.import` with `source_url` the address as the engine read it, `extractor`, `title`, `creator`, `thumbnail_path` the address of the source's picture where one qualifies, `item_count` the entries recorded and `imported_at`; `refreshed_at` is written by a refresh, which rewrites the items as section 3.8 says above. The state of an item is written by the service as the line goes: `queued` with `download_id` empty from the moment the line takes the item, `queued` with its download once the download is on record, `failed` with none where the item's address, its probe or its queuing was refused; `completed` and `failed` with the download once the download ends so; and `new` again, deselected, when the download is removed, which the foreign key sets `download_id` empty for (the service finds the item by the download before the removal). At a start, an item `queued` with a download that completed or failed meanwhile is written so, one whose download is gone is new again and deselected, and one `queued` without a download is new again for the line to take. `PlaylistCounts.failed` counts the items `failed` and `unavailable` together, as the protocol's `failed` does; `queued` counts the items `queued` with and without a download. No column holds why an item failed: the log says, and the row of a download that failed says its own reason.
- **The user's own copies of the tools, since subphase 8C** (`api.md` §1.22): one row `tools.own.<tool>` of `settings` for each tool the user named a copy of (`tools.own.yt_dlp`, `tools.own.js_runtime`, `tools.own.ffmpeg`, `tools.own.ffprobe`), the value the path as JSON text, written and removed on their own beside the settings (`Database::own_tools`, `Database::set_own_tool`; synced before the write is acknowledged, as a settings change is) and read at a start by the service that serves the tools. A row whose tool this build does not know is left alone. No path of the user's is copied, and none stands in any record of a download; the versions the program fetched are folders of the tools folder and no row at all.

### 3.9 What Phase 9 changes

Built in subphase 9A as the tenth migration, `crates/storage/migrations/0010_media_jobs.sql` (`phase-9-plan.md` §4.3; `roadmap.md`, D153): `media_jobs`, the one table of section 2 that waited for the worker that fills it, with the limits of section 3.1 on every column that takes text, and no change to any other table or row.

- **Two deviations from the schema as it was written down.** `kind` takes the five kinds of Phase 9's jobs, `merge`, `remux`, `convert`, `split` and `thumbnail`, and not `probe`: Phase 8 made the probe a word that keeps no row (`media.probe`, `api.md` §1.23). And two indexes are added that section 2 did not name: `idx_media_jobs_status` on `(status, created_at)`, for the line's reads and the sweep at a start, and `idx_media_jobs_download` on `download_id`, for the job on a download's row.
- **The columns as held.** `input_paths` is a JSON list of the paths the job reads (2 to 65,536 bytes; the code checks that it parses as a list of texts before it writes); `output_path` the name the output is given at the end and `temp_path` the file the job writes meanwhile (each 1 to 32,768 bytes where present); `options` the job's own as a JSON object (2 to 16,384 bytes; checked to parse as an object); `status` one of `queued`, `running`, `completed`, `failed`, `cancelled`; `error_code` at most 1 KiB and `error_detail` at most 4 KiB, as the columns of `downloads` have them; `created_at` and `finished_at` in milliseconds since 1970. A download that goes leaves its jobs without one (`ON DELETE SET NULL`), so that the list of the jobs stays honest about what was done; a job's `temp_path` is removed on failure, on cancel, and by the sweep at a start for what the run before left `running` (9B).
- **The queries** (`crates/storage/src/jobs.rs`; `job_tests.rs`): a job recorded queued (a download that is named must be on record); read back by its number; marked running, with the file it writes named then where it was not before; ended once, as completed (with the name the output was given where the next free number was taken), failed (with its reason) or cancelled, by one of those three words and no other; the active job of a download (queued or running, never a thumbnail: the one that refuses a second with `job_active`) and its latest; the latest job of every download that has one, for the rows at a start; every job that is queued or running, in the order they were made; the listing (the unfinished oldest first, then the last hundred that ended, newest first); the sweep at a start, which marks every job left queued or running as failed with the reason given and returns them as they were; and the pruning of the jobs that ended beyond the newest thousand.
- **Shown by test** (`crates/storage/src/migrations.rs`): the migration from a database of each of the nine earlier versions, with every table it had filled (for the ninth, the metadata of a download and a playlist with an item made into it), compared row by row, with one table and two indexes new and nothing else written differently; the table refusing a kind or a status outside its words, an input list that is empty or beyond 64 KiB, a path beyond 32 KiB, options beyond 16 KiB, a reason beyond 4 KiB, and a download that is not on record; and a download that goes leaving its jobs without one.

### 3.10 What Phase 11 changes

Built in subphase 11D as the eleventh migration, `crates/storage/migrations/0011_reliability.sql` (`phase-11-plan.md` §4.7; `roadmap.md`, D161 (I), Decision G, and D165): three columns, no new table, no row changed. The migration from a database of each of the ten earlier versions is tested row by row (`crates/storage/src/migrations.rs`), with the three columns empty in every row that was there.

- **`playlist_items.failure_code` and `failure_detail`** (`TEXT`, at most 64 and 1,024 bytes; `storage::MEDIA_TEXT_LIMITS`): why an item of a playlist failed, which until 11D the log alone said (section 3.8). Written by the service with the state `failed` alone (`Database::set_playlist_item_state` takes the reason beside the state, `storage::ItemFailure`): the code of the refusal (`api.md` §1.8) and the words that went with it, cut on a character; a download that fails writes its own `error_code` and `error_detail` to its item, in the run and at a start that finds the download failed meanwhile. Any other state empties both. Read into `PlaylistItemRow::failure` and said as `PlaylistItem.failure_code` and `failure_detail` (`api.md` §1.25).
- **`downloads.waiting_answer`** (`TEXT`, one of `start_over`, `keep`, `ask_first`, held to those by a `CHECK`): the answer a download waits in its queue with for its place, so that it survives the engine's end (`roadmap.md` §2.1 row 7). Until 11D the answer was held in memory alone: a download answered "start over" or "keep anyway" whose turn came after a restart was taken up as if nothing had been said, and a new address given to a download in the line was looked at as every address is. Written by `downloads.resolve` (`start_over` for the answer `start_over`; `keep` for `keep_anyway`) and by `downloads.refresh_url` (`ask_first`: the new address is to be checked against the file before the transfer goes on) with the status `queued`; cleared by the patch that gives the download any other status, so that a download which starts, is paused or stopped, or fails, carries no stale answer into its next turn (`DownloadPatch::status`). Read with the queue's line (`storage::Queued::waiting_answer`) and handed to the engine when the download is taken up (`service-host`, `downloads/mod.rs`).
- **Shown by test** (`crates/storage/src/migrations.rs`, `media_tests.rs`, `download_tests.rs`; `crates/service-host/src/downloads/tests.rs`): the migration from each of the ten earlier versions, with every table it had filled, compared row by row; a reason written with `failed` and gone with any other state, cut to the columns' limits; the `CHECK` on the answer; the answer kept by the patch of a queued download and cleared by every other status; and the line of a start that hands each download its answer.

## 4. Why the additions exist

| Addition | Reason |
|---|---|
| `final_url`, `referrer` | Resume starts from the original URL because redirect targets expire; the referrer supports the refresh-address flow |
| `url_hash` | Duplicate detection without indexing long URLs |
| `part_path`, `clean_stop`, `part_fingerprint` | Locate the partial file and detect outside modification after a clean stop |
| `range_support`, `identity`, `generation` | Honest resumability reporting, resume validation strength, and fencing of stale writes after a restart from zero |
| `expected_digest`, `actual_digest`, `integrity` | Record what was verified and how |
| `attention_kind`, `error_detail`, `retry_count`, `next_retry_at` | Recovery options and automatic retry survive a restart |
| `source_kind`, `parent_id` | Media jobs made of several streams appear as one item |
| `priority`, `max_connections`, `speed_limit_bps`, `conflict_policy` | Per-download options from the Add dialog |
| `segments.status` without an "active" value | Which worker owns a segment is runtime state and would be wrong after a crash |
| `queue_items` index instead of a unique constraint on position | Reordering renumbers positions inside one transaction; a unique constraint would be violated mid-statement |
| `schedule_queues`, `start_actions`, `stop_actions`, `on_complete` | A schedule needs targets and actions, not just times |
| `download_secrets` | Credentials must not be stored in plaintext |
| `playlists`, `playlist_items` | Playlist import, selection, original order, and resumable playlist queues |
| `media_jobs` | Interrupted conversions are detected and their temporary files removed |
| `playlist_items.failure_code`, `failure_detail`; `downloads.waiting_answer` | Why an item failed is shown and not only logged; the answer a download waits with survives a restart (Phase 11, subphase 11D) |
| Size limits on every input column (section 3.1) | The database is structurally unable to hold file content, and the only binary columns are bounded |

## 5. What is written, and when

| Occasion | Transaction | Durability |
|---|---|---|
| Add, remove or edit a download, queue, schedule, category or setting | One per user action | `synchronous = FULL` |
| State transition | Status update plus one `events` row | `FULL` |
| Checkpoint | One transaction for all active downloads per interval: segment cursors, merged segments, `downloaded_size` | `NORMAL` |
| Progress, speed, ETA | Never written | — |
| Segment split | Not written on its own; captured by the next checkpoint | — |

`NORMAL` is safe for checkpoints because of the ordering rule in `download-engine.md` §9: file data is synced before the cursor is recorded, so a lost commit only makes the record more conservative.

As built in Phase 4C (`phase-4c-plan.md` §4.1; `roadmap.md`, D36):

- Until the `events` table existed, a change of state wrote the status alone. Since step 2 of Phase 5A it writes the status and a row of `events` in one transaction, as the table above says (section 3.4).
- What a download announces before it changes its file is written with `FULL`, and the file is touched only when that write has returned: the path of a partial file that is about to be created, a fresh start in a new generation, and the fallback to one connection. Each of them makes the record say less than before, and a record may never say more than the disk holds.

**Measured in Phase 10, subphase 10C** (`reports/data/phase-10/records-writes-profile.json`; `roadmap.md`, D159): what the four writes of a download that goes from its adding to its completion without a hitch put into the write-ahead log, by a replay of the service's own patches through this crate with the automatic checkpoint off, a thousand downloads of 64 KiB three at a time, every page of every frame named by SQLite's `dbstat` table.

| Write | Frames of the log (4,120 bytes each) | Of which |
|---|---|---|
| `connecting` (the state, `clean_stop`, the error and the wait cleared) | 10.4 | the row 1.0; the six indexes that hold the state 6.1 (`idx_downloads_status` and the five of the lists, section 6.4, one page each); the row of `events` 1.0 and its two indexes 2.2 |
| `downloading` (the state, the names, the partial path, the size, the validators, the media type, the final address) | 12.1 | the row 1.7; the indexes 6.9 (`idx_downloads_size` 1.9, since its entry moves); `events` 1.0 and its indexes 2.4 |
| `verifying` (the state, the parts, the integrity, the note that the size was checked) | 13.4 | the row 1.1; the indexes 6.6 (`idx_downloads_status` 1.8); `segments` and its index 2.0; `events` 1.0 and its indexes 2.6 |
| `completed` (the state, the end, the names without the partial path, the validators again) | 12.2 | the row 1.1; the indexes 7.5 (`idx_downloads_completed` 1.9, `idx_downloads_status` 1.8); `events` 1.2 and its indexes 2.4 |
| The adding, a thousand in one transaction | 0.24 a download | |

48.1 frames a download for the four writes, 198.2 KB in the log, and 0.24 more for the adding (1.0 KB); the checkpoints of the log into the file copy 7.7 KB more a download at the `wal_autocheckpoint` of 1,000 pages (simulated from the same log; 5.1 KB at 2,000, 2.3 KB at 10,000), the log file of the service 0.4 KB and its first snapshot 0.2: 198.2 + 1.0 + 7.7 = 207.0 KB by the exact frames (48,374 of them for the thousand) and 207.6 with the log file and the snapshot, against the 207.8 that 10B measured beside each file of 64 KiB. Of the 48 frames, the six indexes that carry the state take 27 (56 per cent), the rows of `events` with their two indexes 14 (29 per cent), the row of the download 5, the parts 2. The settings of section 2 do not move it: a page is written once a frame whatever the durability, and a larger `wal_autocheckpoint` saves 3.7 per cent at the most. What would, replayed the same way and not built: `verifying` and `completed` as one write, 36.3 frames (−25 per cent); the five indexes of the lists without their `status` column, 32.9 (−32 per cent); both, 26.0 (−46 per cent). One checkpoint of a download at work writes 3 frames (12.5 KB): the row, the row of `segments` and its index.

## 6. Queries for large lists

- The UI asks for a window of rows with a sort key, filter and search term (`downloads.list`); the engine answers from indexed queries. Active downloads are always pushed through events.
- Search is a substring match on file name and URL. At the expected scale (up to roughly 100,000 rows) this needs no full-text index; that assumption is checked in Phase 10 with a generated history.

As built in step 3 of Phase 5A (`crates/storage/src/lists.rs`, `Database::list_downloads`), and checked there with a generated history and not in Phase 10 (`phase-5a-plan.md`, section 4.4). Every number below is from `reports/data/phase-5a/lists-100k.md`: the development machine, in use while it was measured, with the database in the system's memory.

### 6.1 What a list is

| Asked for | |
|---|---|
| The window | How many of the downloads that match lie in front of it, and how many rows it holds: 500 at the most. A window of no rows gives the count alone |
| States | Any state, or a group of states |
| A text | At most 1 KiB, in the name of the file or in the address. In the name a letter matches in either case, in every alphabet: the text is looked for in `name_folded` (section 3.4). In the address the letters A to Z match in either case and every other character matches itself. `%`, `_` and `\` are characters like any other |
| A sort key | When the download was added, its name, its size, its state, or when it was completed |
| A direction | Ascending or descending |

The answer is the rows of the window, each the whole record of its download without the parts of its file, and how many downloads match in all.

- **A list has one order.** Downloads that are alike in the sort key follow each other by their numbers, so that a download is in one window and no other. A descending list is the ascending one read from its end, the downloads that are alike too.
- **What is not known comes first** in ascending order: a size that is not known before every size, a download that is not complete before every moment of completion. A file that has no name yet has the name of no characters. States are in the order of their words.
- **One moment.** The count and the rows are read in one transaction, on the connection that cannot write. They belong to the same moment of the database, and a write that is open meanwhile is neither waited for nor seen.

### 6.2 How it is answered

Two ways lead to a window. Tests ask for the same window by each and compare.

- **Walking.** Each sort key has an index that holds the downloads in its order (section 3.4). The list is read in that index, forwards or backwards, from the end of the list that is nearer to the window, so nothing is ever sorted. The downloads in front of the window are passed in the index; only the records of the window itself are read. Each index holds the state as well, so a list of some states passes the downloads of the other states in the index too, without reading their records.
- **Gathering.** The numbers of all downloads that match are found first and put in order, and the rows of the window are read after that. This is the way of every list that is searched for a text, because a text can only be looked for in the records: the records of the states that are asked for, found through the index of the states, or the whole table from end to end where every state is asked for or the complete downloads are among them, which are nearly all of a long history. It is also the way of a group of states that holds few downloads of a long history, one in a hundred or fewer: those are found through the index of the states sooner than by walking past everything else on record.

The count comes from an index and reads no record, except where a text is looked for: then it is the number of downloads that were found. A group that holds the complete downloads is counted by what it leaves out, since every download is in one state.

### 6.3 What it costs

A window of 500 rows, in milliseconds, the middle one of five readings:

| | 10,000 downloads on record | 100,000 downloads on record |
|---|---:|---:|
| Any list without a text, at most | 3.1 | 28.6 |
| Every state, by the moment of adding: the first window | 0.9 to 1.4 | 1.5 to 1.8 |
| The same, in the middle of the list | 0.9 to 1.7 | 7.9 to 9.7 |
| The complete downloads, by any key: the first window | 0.9 to 1.6 | 1.7 to 10.6 |
| The downloads at work, by any key, any window | 0.1 to 0.5 | 1.2 to 2.4 |
| The count alone, of a group of states | under 0.3 | 0.1 to 0.6 |
| A text, in every state or in the complete downloads | 4 to 17 | 68 to 188 |
| A text, in another group of states | under 3.5 | 0.2 to 52 |

- **The first window of a list costs the same in a long history as in a short one.** A test holds that in place without a clock: it counts the steps SQLite takes for the first window in a history of 2,000 and in one of 20,000, and they are the same number.
- **A window costs more the farther it lies from both ends of its list:** about 0.15 ms for each thousand downloads between it and the nearer end, which is 6 to 8 ms in the middle of 100,000. The plan said the cost of a window would not grow with what lies in front of it (`phase-5a-plan.md`, section 4.4). It grows by that much. A window is asked for by a count of rows, and the only way SQLite has to a row by its count is to pass the rows before it.
- **A list of some states passes the others**, at 0.2 to 0.3 ms for each thousand, and at worst all of them once: 18 to 29 ms with 100,000 on record. That is the slowest list there is without a text.
- **A text is looked for without an index.** With 100,000 downloads on record a search of every state took between 68 and 188 ms, on a machine that was doing other things; the longest single reading was 258 ms. With 10,000 it took 4 to 17 ms. It is the one list whose cost grows with the history wherever the window lies. That is slower than every other list and was judged to hold for what a search is, something a user asks for and waits a moment for; the interface of Phase 5B should not start one with every letter that is typed.

### 6.4 What the numbers decided

- **The state is in the index of every sort key.** Without it, a list of some states has to read the record of every download it passes to learn its state, and by name or by size those records lie all over the table: such lists took up to 953 ms with 100,000 downloads on record, where they take up to 29 ms now. The price is paid when a download changes its state: its entry in each of the four indexes is written again. A download writes 271,205 bytes to the write-ahead log from its adding to its completion, with four changes of state; without the state in the indexes it wrote 220,488. That is 50,717 bytes more, 23 in a hundred, and the database is 72 bytes larger for each download. A list that stalls for half a second was judged the worse of the two. What a thousand small downloads write in all is measured with S5 of this phase (`phase-5a-plan.md`, section 9), and whether the indexes should hold a word that changes less often than the state is an open item for Phase 10 (`roadmap.md`, section 2.1).
- **No index for the text.** The search stays what the design said.
- **`name_folded`.** A list by name is read in an index, and an index is in the order of what it holds; and a name has to be found whatever the case of its letters. Both need the name in one form, on record. Since step 6 of Phase 5B that form is there from the moment a download is added, made of the name its address gives it (section 3.4): a list by name has a download nobody has named among the names, where until then it stood in front of them all, and a text finds it by that name.
- **Two smaller things** came from readings of the same day that were made before they were changed and are not in the file. A row is read by the places of its columns and not by their names: looking each name up among the names of 37 columns took most of the time of a window, about 6 ms for 500 rows where it is 1.5 now. And a group with the complete downloads is counted by what it leaves out: 0.4 ms where counting it entry by entry took about 5.

### 6.5 The counts by state, as built in step 1 of Phase 5B

`Database::count_downloads` says how many downloads are on record in each state, and how many there are (`downloads.counts`, `api.md` §1.11): what the groups beside a list show. It reads no record.

- **How.** All downloads are counted as SQLite counts a table, a page of an index at a time. Those of each state but one are counted in the index of the states (`idx_downloads_status`), where the downloads of a state lie together, an entry at a time. The one is `completed`: nearly all of a long history is complete, so it is what the others leave of all, as a group that holds the complete downloads is counted for a list (section 6.2). That rests on every download being in one state of the vocabulary, which the table holds its rows to.
- **One moment.** One transaction of reading, on the connection that cannot write: the numbers add up, whatever is written meanwhile.
- **What it costs** with 100,000 downloads on record, in milliseconds: the middle one of 41 readings, and the longest in brackets (`reports/data/phase-5b/counts-100k.txt`; a release build on the development machine, which was in use, with the database in the system's memory).

| The history | As built | One statement that groups the index of the states |
|---|---:|---:|
| As most are: 95,018 complete, 4,982 in the nine other states that have any | 0.29 (2.5) | 7.4 (11.4) |
| Every download complete | 0.07 (2.0) | 10.6 (16.7) |
| Every download paused | 9.7 (15.4) | 9.1 (15.8) |

  The right column is the way this one was chosen over: `SELECT status, count(*) … GROUP BY status`, which passes every entry of the index whatever the history holds. As built, the cost follows the downloads that are not complete. In a history in which none is complete it is what the plain way costs, and in the history the design expects it is a twenty-fifth of that.
- **Shown by test** (`crates/storage/src/list_tests.rs`): the counts against a count that reads every record, for an empty database, for one with downloads in every state, for one in which nothing is complete and one in which everything is, and for histories that are generated; that they follow every write that goes through the crate; and the measurement above, which compares each of its three histories with such a count before it times it.

## 7. Migrations

- Numbered, forward-only SQL files embedded in the binary; the version is tracked in `PRAGMA user_version`; each migration runs in a transaction.
- A database with a version newer than the binary supports is not opened. The user is told to update instead.
- Every migration has a test that upgrades a fixture database created by the previous version.
- A column that lists the words it takes needs a migration for every word the protocol adds. A test writes each kind of decision a download can wait for through the storage layer and reads it back, so a word that was added to `ipc-protocol` without its migration fails there and not in a user's database.
- Since the fourth migration the words of `attention_kind` are rows of `attention_kinds` (section 3.4). A further word is still a migration, of one row: the version has to move, so that a build that does not know the word refuses the database instead of reading a word it cannot name. It is no longer two tables made anew.
- The fourth migration has a test for each earlier version: a database as a build of versions 1, 2 and 3 left it, with every table it had filled and every column in use, is migrated and compared row by row.
- A migration can have a part that is code, for what SQL cannot say. It runs after the SQL, in the same transaction. The fourth has one: it writes `name_folded` for the letters SQLite's `lower()` does not know (section 3.4).
- The fifth migration (step 6 of Phase 5A; section 3.4) adds one table and changes no other. Its tests: a database as a build of each earlier version left it, filled in every column, is migrated, and every row of every table it had is compared and found as it was; the new table starts at the highest number on record, and at nothing where no download is; it has the two columns it is to have and takes no other word and no number below nothing; and a download that is added after its number's neighbour was removed, in the same run or after the database was closed and opened again, gets a number nobody had.
- The sixth migration (step 1 of Phase 5B; section 3.5) makes `events` anew and adds one table of words. Since it, the kinds of an entry of the history are rows of `event_kinds`, as the words of `attention_kind` are rows since the fourth: a further kind is a migration of one row, and the version still has to move, for the reason given above. Its tests: a database as a build of each of the five earlier versions left it, with every table it had filled, and that of the fifth with an entry of every kind it knew, is migrated, and every row of every table it had is compared and found as it was, the entries under the numbers they had; no other table, no column of `events` and no index is written differently afterwards; `events` refers to the downloads as before and to the kinds, and takes no kind that is no row; and the new table holds the eight words the code names, each once, and takes no longer word and no bytes.
- The seventh migration (subphase 6A of Phase 6; section 3.6) adds `queues`, `categories`, `schedules` and `schedule_queues`, and makes `downloads` anew with the queue, the place and the category of a download, and `segments`, `events` and `download_secrets` beside it, every row as it was. It has no code step: the places of the default queue are numbered in the statement that copies the rows. Its tests: a database as a build of each of the six earlier versions left it, filled in every column, is migrated, and every row of every table it had is compared and found as it was, every download in the default queue at the place its number gives it; no other table is written differently afterwards, and the three tables made anew have the columns, references and indexes they had; `downloads` has its columns and three more, refers to the queues and the categories as it must, and has its indexes and two more; and the new tables refuse what they must.
- The eighth migration (subphase 7D of Phase 7; section 3.7) adds one column to `downloads`, `browser`, with the words it takes, and changes no other table. Its tests: a database as a build of each of the seven earlier versions left it, filled in every column, is migrated, and every row of every table it had is compared and found as it was, each download with one column more that says no browser; no other table and no index is written differently afterwards; and the column takes none of the words it does not list.
- The ninth migration (subphase 8A of Phase 8; section 3.8) adds the three tables of the media manager and one index, and changes no table that was there. Its tests: a database as a build of each of the eight earlier versions left it, filled in every column, is migrated, and every table it had is found as it was in every row and in what was written to make it; the three tables are empty; and each refuses what it must: a second row of metadata for a download, a download that is not on record, a kind or a state that is no word, a text beyond its limit, a negative duration, a place taken twice in a playlist; a download that goes takes its metadata and leaves its item without a download, and a playlist that goes takes its items.

## 8. Recovery and maintenance

- **Start-up**: downloads left in `connecting`, `downloading`, `waiting_retry` or, since Phase 9, subphase 9B, `processing` (the merge of its two streams was under way) are returned to `queued` with `clean_stop = 0`. A download left in `verifying` is first reconciled as described in `download-engine.md` §18. Queues that were `running` resume. Media jobs that were queued or running are marked failed and have their temporary files removed (`Database::fail_every_unfinished_job`, §3.9); a merge needed to finish a download is asked for again by the download's transfer, which the queue takes up and which finds its streams whole, and a user-requested conversion stays failed for the user to retry.
- **Unclean shutdown**: `PRAGMA quick_check` runs before use. On failure the database is moved aside with a timestamp, a new one is created, and the user is told. Partial files stay on disk, but without their records they cannot be resumed. As built: section 8.2.
- **Backups**: at most once a day, at start-up, a snapshot is written with `VACUUM INTO` and the three most recent are kept. As built: section 8.1.
- **Retention**: `events` is trimmed at start-up to a configurable age and count (default 30 days, 10,000 rows). Download records are removed only by the user or by a cleanup rule the user enabled. As built in step 8 of Phase 5A, the age and the count are the setting `engine.history`: 1 to 3,650 days, and at most 1,000,000 rows, of which none is kept for a count of none. A change holds from the next start, and nothing is cut while the engine runs.
- **Shutdown**: the WAL is checkpointed and truncated.
- **What these cost with a long history,** measured in step 13 of Phase 5A with 100,000 downloads and 585,638 entries of their history on record, a database of 90 MB (`reports/phase-5a.md` §6.3): a start after an end in order opens the database in 14 ms; the check after a forced end reads every page and every row and takes about a second, and half a second once the history is cut; the cut of 575,638 entries takes 0.7 s in its one transaction, and 0.75 ms when there is nothing to cut; a snapshot takes 0.2 s and is 41 MB. After a cut the file keeps its size, with the room of what went left in it for what comes; the snapshot is the database without that room. While that one large cut and the snapshot after it were made, the service's own memory stood at 34.5 MiB for a moment, where it is 11 MiB at rest (`roadmap.md`, section 2.1).

### 8.1 Snapshots, as built in step 10 of Phase 5A

`crates/storage/src/snapshots.rs`; the download service asks for one at its start (`crates/service-host/src/downloads`).

- **What it is.** A copy of the whole database as it is at one moment, made by SQLite itself with `VACUUM INTO` on the connection that writes. No second connection that could write is opened for it. What is to be written waits until the copy is made; what is read goes on, on the connection that reads. The copy is one file, without a log beside it, packed: it holds the tables and the indexes and none of the pages the database has free.
- **Where.** In the folder `snapshots` beside the database, in the application's data folder, as `snapshot-<seconds since 1970>.sqlite3`. The folder is made with the first snapshot. Nothing of a snapshot is written anywhere else: the copy goes straight into that folder, and the connection keeps what it has to hold for a moment in memory (`temp_store`, section 2), as it does for everything else. A test lists everything a run of the service created (`phase-5a-plan.md` §8, check 7).
- **When.** At a start of the download service, after the records of the run before were sorted and the history was cut, so that it holds the records as the run begins with them; beside the task that owns the downloads, so that nobody waits for it. **At most one a day:** none is made while there is a snapshot whose name says a moment within the last 24 hours. How old a snapshot is, its name says, and nothing else does: not the time on its file, which a copy or a restore changes. A name that says a moment that has not come, as a clock that was wrong leaves one, does not count as young.
- **How many.** When one has been made, all but the **three newest** are removed, the oldest first; a name that says a moment that has not come goes before any other. Only a file that has the name of a snapshot is counted or removed: a folder of that name, a link, and every other file in the folder are left as they are.
- **Whole, or not there.** The copy is written under its name with `.tmp` behind it, handed to the disk, and given its name then. A file under the name of a snapshot is a whole one. What an attempt left that did not end is removed by the next attempt. An attempt that fails removes nothing: no snapshot that was there, and nothing of the database.
- **A database that cannot be read to its end is not copied.** SQLite copies by reading every row of every table, and builds the indexes of the copy anew. It stops at a page it cannot read: the attempt fails, the log says so, and the snapshots that are there stay. Shown by test with damaged pages of a table. A snapshot is not checked again after it was written, and what SQLite cannot see, a wrong byte inside a row, is copied as it is.
- **The setting.** `engine.snapshots`, on unless it was set otherwise (`api.md` §1.9). It is read by a start. Off, no snapshot is made, and those that are there stay: nothing removes them. On again, the next start makes one.
- **What it costs** is one read of the whole database and one write of the copy, once a day. The time for a database of 100,000 records is measured in step 13 of the phase (S12).
- **Put back, since Phase 11, subphase 11D** (section 8.3). Until 11D nothing put a snapshot in the place of a database: a snapshot is older than the database it would replace, and which of the two is wanted is the user's to say (`roadmap.md` §2.1, D85). Since 11D the user says it, through `snapshots.restore`, and the next start does it; by hand it is done as before, with the program closed, a copy of the snapshot put where the database is and given its name. Until step 11 the desktop program was a host without the download engine, which made none; since then it makes its snapshot at its start like every host. Where the path of the data folder is not text the copy can be named by, no snapshot is made and the log says so at each start.

### 8.2 A database that was not closed, as built in step 10 of Phase 5A

`crates/storage/src/health.rs`. The check and the moving aside are Phase 4C's; this step tells the client, takes the snapshots along, and narrows what counts as damage.

- **When a database is checked.** When the run before did not close it, which its write-ahead log shows: a database that was closed in order leaves none. SQLite takes the log in and runs `PRAGMA quick_check`, on a connection of its own that is closed before the application opens the database for use.
- **A file without a log is asked one thing: whether it is a database at all** (the owner's decision of 2026-12-08; `roadmap.md`, D72). SQLite reads its beginning, on a connection of its own that makes nothing where no file is. A file it says is no database (`SQLITE_NOTADB`) is moved aside exactly as a database that failed its check, with its snapshots, and the engine starts on a new one and says so. Until then such a file was refused, and no start could go on until somebody removed it. A file that holds nothing is a database that holds nothing, and is used as it is. Whatever else SQLite says of a file without a log, that it is malformed further in, in use, or cannot be opened or read, is left to whoever opens the file for use, as before.
- **What fails the check.** Findings of the check; or SQLite answering that the file is no database (`SQLITE_NOTADB`) or is malformed (`SQLITE_CORRUPT`). **Nothing else does.** A check that could not be made, because the file is in use, cannot be opened or cannot be read, says nothing of what the file holds: the start fails with that error, and nothing is renamed. Until this step every such case counted as damage. A database that a newer build wrote passes the check, is refused where it is opened, and is never moved.
- **What happens then.** The file is renamed to `<name>.damaged-<seconds since 1970>` in its folder, with what is left of its log; its snapshots are renamed with it, to `snapshots.damaged-<the same number>`; and a new, empty database is made in its place, which begins with snapshots of its own. A mark that either name already has is not used: the two get the same mark, with `-2`, `-3` and so on behind it. Nothing is deleted, then or later: what was moved aside stays until the user removes it. If the snapshots cannot be renamed they stay where they are, and the log says so.
- **Who is told.** The log, as a warning with the new name. The client: `engine.info` says the new name for as long as that engine runs, and `engine.database_moved_aside` is sent to every session when it begins to follow the downloads (`api.md` §1.9). The start after that one finds a database that was closed in order and says nothing. That it happened is in no table: the new database knows nothing of the old one.
- **What is lost, and what is not.** The records, the history and the settings that were in the file are not in use any more. The files are untouched: completed files, and partial files, which no record names any more and which cannot be taken up again. Sealed users and passwords stay sealed in the file that was moved aside, and the key stays where it is kept. The snapshots that went along are what is left of the records: where snapshots were made, the newest is at most a day older than the last start of that database.
- **What is looked for in a database that was closed in order, since Phase 11, subphase 11D** (until then: nothing beyond whether the file is a database at all, since the check reads every page and that was not paid at every start; `roadmap.md` §2.1 row 10). Every start reads the beginning and the schema of such a database on a connection of its own (a count of `sqlite_master`, which SQLite cannot give for a file whose first page, and what hangs off it, is wrong): `SQLITE_NOTADB` and `SQLITE_CORRUPT` there are damage, and the file is moved aside with its snapshots as one that was not closed is. On the **first start of a day**, the start that is due a snapshot (section 8.1), `PRAGMA quick_check` reads the whole file before the snapshot is made, so that damage behind the first pages is found at the latest a day after it happened and no snapshot is made of a damaged database (a damaged file is not copied in any case: section 8.1). The cost of the whole check is paid once a day, with the snapshot's. A check that could not be made says nothing of the file, as before: the start goes on with the database it has. A file that opens and whose records cannot be sorted still leaves the service answering every request about downloads with `internal`; that case is tried by no test. Shown by test (`snapshot_tests.rs`): a database closed in order and damaged behind its first page is used as it is until the first start of the next day, which moves it aside with its snapshots; one damaged in its first pages is moved aside at the very next start.
- **Shown by test** (`crates/storage/src/snapshot_tests.rs`, `crates/storage/src/download_tests.rs`, `crates/service-host/tests/downloads.rs` and `tests/host.rs`): a snapshot against the database, table by table and row by row, and opened as a database; one a day by the name alone; three kept, and everything else in the folder untouched; a name from a clock that was wrong; what an attempt left; a place that cannot be written to; a database that cannot be read to its end; a damaged database with its snapshots, three times within one second; a file that is no database, with a log and without, which is moved aside either way since D72; a database that begins as one and is damaged behind its beginning, without a log, which is not; a folder in the place of the database; a database of a newer build; and the same through the service, with what a client is told. Two mistakes were made on purpose for D72 and each was found: a file without a log moved aside whatever SQLite says against it, and a file without a log asked nothing. Twenty-six mistakes were made on purpose in step 10 and each was found: no snapshot ever young; one that is young for a day and a second; a snapshot that is as old as its file says; four kept; whatever begins and ends as a snapshot counted as one; a folder of that name counted; a copy written under its name from the first byte; what an attempt left, left; a name that says a moment that has not come counted as young, and kept as the newest; a database that could not be looked at moved aside; the snapshots left behind; a mark that only the snapshots had, taken; a file that is no database not called damaged; a secret stored as it was given, which the search of the snapshots finds; a snapshot made whatever the settings say, none made at a start, and one made as soon as the settings say so; `engine.info` saying nothing; the event sent at every asking, for every topic, and to nobody; the snapshots kept one folder further up; and a setting that is not looked at, not written, and not read.

### 8.3 A snapshot put in the database's place, as built in Phase 11, subphase 11D

`crates/storage/src/snapshots.rs` (`restore_if_asked`, `ask_restore`, `restore_asked`, `withdraw_restore`, `list_in`) and `health.rs`; the words are the download service's (`crates/service-host/src/downloads/snapshots.rs`; `api.md` §1.31; `phase-11-plan.md` §4.6; `roadmap.md`, D85 and D165).

- **The user's to say.** A snapshot is an earlier moment of the records; nothing puts one back by itself. `snapshots.list` says which there are, the newest first: those of the database in use, and after them those that went aside with a damaged database at this start (`snapshots.damaged-<mark>`, section 8.2), each by its name, the moment its name says, and its size. `snapshots.restore` with a name is the word that this one is to be put in the database's place at the next start; without a name it takes the word back. The word is refused for a name the list does not have (`not_found`, judged first) and, for a name of the list, while a download has a place in the engine or a job of the media manager is queued or running (`conflict`; D165, point 1): what either writes would go aside with the database, and a download keeps its place for a moment after its row says it is at rest. Taking the word back is never refused. The desktop asks the question first, on the Storage page.
- **The word is a file:** `<database>.restore` beside the database, holding the path of the snapshot, written with the word and removed by the word that takes it back and by the start that reads it. Nothing of the database is touched while the engine runs. The listing says which snapshot is to be put back, where the file names one of the list.
- **At the next start,** before the database is opened for use and before anything else is looked at, in an order that makes a start which ends anywhere in it safe. A snapshot is put back only if its name is a snapshot's and it lies in the folder `snapshots` beside the database, or in a folder of snapshots that went aside with a damaged one, beside the database too; whatever else the file names is refused. (1) The snapshot is copied to `<database>.restoring`, with a read and a write at a time, and handed to the disk. (2) The copy is looked at as a database is looked at before it is used, its schema and then every page (`health.rs`, `soundness_of`): a copy that is damaged, or is no database at all, is removed, and the database is as it was (the audit of 11D, M-2). (3) The word is taken away, and a note `<database>.restoring-from` is written with the path of the snapshot and the name the database of now is to be given, so that the word is never acted on twice and what is being done is known to the next start. (4) The database of now is renamed to `<database>.replaced-<seconds since 1970>` with its log and its shared memory, if they are there (`-2`, `-3` behind the mark where the name is taken); where no database is there, nothing is moved. (5) The copy is given the database's name, and the note is removed. The snapshots stay where they are: they are earlier moments of the same records, and the one put back is among them. A start that cannot copy, finds the copy unsound, cannot write the note, cannot move the database aside or cannot give the copy its name leaves the database it found (the copy and the note are removed, and a database moved aside is put back) and says why.
- **A start that ends in the middle** (the audit of 11D, M-1) is finished or cleared away by the next, before it reads any word: a copy without a note is one a start left before it took the word, and is removed (a word that is still there has that start copy anew); a note with the copy still there has the database of now moved aside, under the name the note says or a fresh one where that name was taken meanwhile, or found aside already, and the copy given the database's name; a note without the copy, beside a database, is the one thing that start did not get to, and is removed. Each is said as the restore it finishes. A word given beside a note waits for the start after, so that one start does one thing.
- **Who is told.** The log, as a warning, with the snapshot and where the database of before is, or why nothing was done. `engine.info` says the same in `database_restored` (`snapshot`; `replaced`, or `problem`) for as long as that engine runs; the start after it says nothing. The desktop shows it on the Storage page and in its diagnostics. No event is sent: nobody is connected at a start.
- **What is lost, and what is not.** The records, the history and the settings are those of the snapshot's moment: what was added, answered or changed since is in the database moved aside, which nothing deletes. The files are untouched: a file completed since the snapshot is where it was and no record names it; a partial file of a download the snapshot does not know stays, and is not taken up again. Sealed users and passwords in the snapshot are sealed under the key the engine keeps, as the snapshot was written with it (section 8.1); the snapshot holds nothing in the clear.
- **Shown by test** (`crates/storage/src/snapshot_tests.rs`; `crates/service-host/tests/downloads.rs` and `tests/jobs.rs`): a snapshot asked for and put in the database's place at the next start, with the database of now beside it with its log, the records those of the snapshot, the marker gone and the snapshots as they were; a snapshot that is gone, or that lies elsewhere than a snapshots folder, not put back and the database as it was, with the reason said; a snapshot damaged behind its first page, in its schema, and one that is no database, each not put back, nothing moved and nothing left beside the database; the five states a start that ends in the middle can leave, each finished or cleared away by the next and said, a name the note says taken meanwhile among them, and a word given beside a note read by the start after; the two words through the service, the listing with its moments and sizes, the refusal while a download is at work and while a job of the media manager merges (nothing kept of the word; the word taken back never refused), `not_found` for a name the list does not have and for a name of the other list, `bad_request` for a path, the word given, said by the list, taken back and given again, and the start after the restore saying nothing.
