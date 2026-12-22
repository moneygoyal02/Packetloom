# Engine API and IPC Protocol

| | |
|---|---|
| Phase | 2 — Architecture (types in Phase 3, in-process use from Phase 4, IPC transport in Phase 7) |
| Status | Approved by the project owner on 2026-12-01 |
| Crates | `ipc-protocol` (types), `service-host` (router, server, and since step 12 of Phase 5A the protocol over lines), `browser-bridge` (native messaging) |

There are two protocols:

1. **Engine protocol** — between the engine and its clients (desktop shell, CLI, browser bridge).
2. **Native-messaging protocol** — between the browser extension and the bridge executable.

The engine exposes no TCP or HTTP listener of any kind. Both protocols connect processes on the same machine; neither carries anything to a remote service.

## 1. Engine protocol

### 1.1 One message format, two transports

| Stage | Transport | Used by |
|---|---|---|
| A (Phases 3–6) | In-memory channel inside the shell process | Desktop UI, through one Tauri command and one Tauri channel |
| B (Phase 7 on) | Windows named pipe / Unix domain socket | Desktop shell, CLI, browser bridge |

Both carry the same envelopes, defined once as Rust types in `ipc-protocol`. TypeScript types for the UI and the extension are generated from those Rust types, and CI fails if the generated files are stale.

Since step 12 of Phase 5A the envelopes have a third carrier, which belongs to neither stage: two streams of lines, the standard input and output of `packetloom-engine serve` (section 1.10). It is for the program that starts the engine, a test or a script, and for nobody else: it has no endpoint, and nothing can connect to it.

**Stage B as built (Phase 7, subphase 7B; `roadmap.md`, D116, D117 and D123).** The engine is a process of its own, `packetloom-engine run`, and serves the protocol at the local endpoint of section 1.2; the desktop shell is one of its clients, and the in-memory channel of Stage A is gone from the built program. The shell starts the engine from beside its own executable when nothing answers at the endpoint, waits up to five seconds for it, and connects; every session of the shell's own and of each window is a connection to the endpoint. When the engine goes without being asked to, the shell reaches for it again, starting it anew where nothing serves, and loads the page of the window again, which begins from a clean handshake (section 1.1, the sessions of the windows). The engine ends when a client with the role `ui` or `cli` asks it to (`engine.shutdown`), when a signal of the session ends it, and by itself when nobody is connected and it has nothing to do (no download at work, none waiting for a place in a line that gives one, no schedule enabled) for ten seconds without a break; a client counts as connected from the handshake that went through to the end of its session, so that one the engine refused, which asks again every few seconds, holds nothing (`roadmap.md`, D123). The shell's quit asks it to shut down with `pause_all` and waits for the process to end, unless the setting `engine.background` is on and the user chose to leave it at work (section 1.9, the settings; `architecture.md` §3.3).

Stage A as built. The window may call ten commands of the shell, and none of Tauri's own: the five of Phase 3, since step 2 of Phase 5B one that loads its page again, since step 6 of that phase one that has the user choose a folder, and since step 8 three more, which open the file of a download or its folder, carry the shell's question before a quit, and take the answer to it. These are the ten the plan of Phase 5B names (`phase-5b-plan.md` §4.7). The capability file grants exactly these, and `cargo xtask check-architecture` compares it with the list in the shell's build script; a test of the shell holds the commands that are handed to Tauri to the same list.

| Command | Purpose |
|---|---|
| `engine_request` | Carries one request envelope to the engine and returns the response envelope, unchanged in both directions |
| `engine_subscribe` | Opens the channel on which the engine's event envelopes for this window arrive |
| `shell_frontend_ready` | The interface reports that it shows its first real state; used for the start-up timings |
| `shell_diagnostics` | Says whether this run is an isolation self-test, and on which loopback port. In an ordinary run: no |
| `shell_report_isolation` | Hands over the results of the isolation self-test. Refused in an ordinary run |
| `shell_reload` | Has the shell load the page of this window again. It takes no argument. The engine is not told, and what it is doing goes on |
| `shell_pick_folder` | Has the user choose a folder in the system's own dialog, above this window. It takes `title`, what the dialog is called, in the page's words, and may take `start_in`, the folder the page has in its field: where that is a folder that is there, the dialog opens in it. It answers with the path of the folder that was chosen, or with nothing where the dialog was closed without a choice. It names no file, opens nothing and writes nothing, and whether a download may go into the folder is the engine's to say. One such dialog is open at a time: a second call while one is open is refused |
| `shell_open` | Has the system open the completed file of a download, or the folder a download is in, on Windows. It takes `download_id`, the number of the download, and `target`, which is `file` or `folder`. It takes no path and no name: the shell reads the record itself, in a session of its own with the engine, and holds the folder and the name on record to its checks (`architecture.md` §8.5). A file whose name is one that runs when it is opened, or hides such a name, is opened only after the user's yes to a question of the system's own. It answers with nothing where the item was handed to the system, and also where the user said no to that question. It is refused, with a sentence that says why and names no path, where a check failed, where the file of a download that is not completed was asked for, while another dialog of the system is open, and on a system other than Windows |
| `shell_subscribe` | Opens the channel on which the shell asks the page of this window its one question: whether the program is to quit while downloads are at work. A question is `ticket`, its number; `active`, how many downloads are at work, or nothing where the engine could not say; `tray`, whether there is a tray icon to stay in; and, since Phase 7, `background`, whether the engine can be left at work (the setting `engine.background`). One that waits for its answer is sent at once, so a page that was loaded again shows it too. The command answers with whether the shell opens files and folders on this system |
| `shell_quit` | The page's answer to that question: `ticket`, the number of the question, and `answer`, one of `quit`, `tray`, `cancel` and, since Phase 7, `keep`. With `tray` the window is closed and the program goes on; with `keep` the program quits and leaves the engine at work (`roadmap.md`, D117). It is refused where the question is no longer the one that waits, each being answered once, where the answer is `tray` and there is no tray icon, and where it is `keep` and the setting does not allow it |

Each window has its own session with the engine. The session ends when the page reloads or the window closes, so a reloaded page starts from a clean handshake: it shakes hands, subscribes and reads everything anew, and holds no subscription the page before it made. A page that kept the session would be refused its handshake, since a session shakes hands once; the end-to-end script loads the page again in the built program and holds both (`scripts\desktop-e2e.ps1`).

### 1.2 Framing (Stage B)

- A frame is a 4-byte little-endian length followed by that many bytes of UTF-8 JSON.
- Maximum frame size: 4 MiB. A larger length closes the connection.
- JSON is chosen for debuggability and schema evolution. Message rates are low by design (section 1.7), so encoding cost is not a concern; this is re-checked in Phase 10.

As built in subphase 7B (`crates/platform-services/src/endpoint.rs`, `crates/service-host/src/endpoint/`):

- **Two doors.** The endpoint is two names: the main door, for the shell and the command-line client, and the browser's door, for the bridge. On Windows they are the named pipes `\\.\pipe\<identifier>.<SID>` and `\\.\pipe\<identifier>.browser.<SID>`, where `<identifier>` is `in.moneygoyal.packetloom` and `<SID>` the SID of the user who runs the engine; on Linux and macOS the sockets `main.sock` and `browser.sock` in a directory of the endpoint's own, under `$XDG_RUNTIME_DIR` where there is one and otherwise under `/tmp`, named for the user's number. A run that keeps to a folder of its own (`--folders`, the diagnostic argument of the shell, handed on to the engine) has its own names: the identifier is followed by twelve hexadecimal digits of a hash of the folder's path, so that a test's engine and the user's never meet. What belongs to the user alone, and the checks of the process at each end, are in `security.md` §6.
- **A session is a connection.** Every connection is a session of the engine, with its own handshake and subscriptions; at most 64 requests of a session wait for their answers at once, and until one of them is answered no further frame is read. A frame that is no request (not UTF-8, not JSON, not an envelope) is answered with `bad_request`, with the `id` it carries where one can be read and 0 otherwise, and the session goes on. A client that does not read what it is sent is not read from either, and loses events as every client that does not keep up does (`events.lost`, section 1.7). When the connection ends, the session ends: a client that comes back shakes hands anew. A client counts as connected, for the engine's lifetime (section 1.1), from the handshake that went through; one that has not shaken hands within ten seconds of its connection is let go of, so that a client that says nothing, or one the engine refused and that stays, holds no socket and no task of the engine beyond that (`service_host::endpoint::HANDSHAKE`; `roadmap.md`, D124).
- **The browser's door has a rate**, 20 messages at once and 300 a minute sustained (section 2.3), held across every connection of the door together and not per session, since the bridge exits after one message. The handshake is not a message. A message beyond the rate is answered with `bad_request` and its connection is closed.
- **The engine's lifetime** is in section 1.1 (Stage B as built), and the words `engine.shutdown` in section 1.9: `pause_all` ends every download at work in order and queues it again, the records are brought up to date, the database is closed and the process ends with 0.

### 1.3 Envelopes

```json
{ "v": 1, "id": 42, "method": "downloads.add", "params": { "url": "https://example.org/file.iso" } }
```

```json
{ "v": 1, "id": 42, "ok": true, "result": { "id": 17 } }
```

```json
{ "v": 1, "id": 42, "ok": false,
  "error": { "code": "url_invalid", "message": "Only http and https URLs are accepted", "retryable": false } }
```

```json
{ "v": 1, "event": "download.updated", "data": { "id": 17, "status": "downloading" } }
```

- `id` is chosen by the client and echoed in the response. Events have no `id`.
- Unknown fields in requests are rejected. Unknown fields in responses and events are ignored by clients, so the engine can add fields without a version bump.
- The order of keys inside a JSON object carries no meaning. Neither side may depend on it.
- Integers (ids, sizes, offsets, timestamps) are always below $2^{53}$, so they are exact as JavaScript numbers. The engine refuses a file size at or above that bound.

### 1.4 Handshake and versioning

The first request on a connection must be `engine.hello`:

```json
{ "v": 1, "id": 1, "method": "engine.hello",
  "params": { "protocols": [1], "client": { "role": "ui", "name": "dlm-desktop", "version": "0.1.0" } } }
```

```json
{ "v": 1, "id": 1, "ok": true,
  "result": { "protocol": 1, "engine_version": "0.1.0", "role": "ui",
              "capabilities": ["segmented", "queues", "scheduler", "media"] } }
```

- The engine picks the highest protocol version both sides support, or refuses with `protocol_unsupported`.
- Any other request that arrives before the handshake is refused with `handshake_required`.
- `capabilities` lists what this engine build actually implements on this platform. The UI disables anything missing and says why; it never simulates a missing feature.
- A breaking change increments the protocol number. The shell replaces an engine it cannot talk to (see `architecture.md` §3.5).

### 1.5 Roles

| Role | Granted to | Allowed methods |
|---|---|---|
| `ui` | Desktop shell | All |
| `cli` | Command-line tool | All |
| `browser` | Bridge executable | `engine.hello`, `bridge.capture`, `bridge.add_urls`, `bridge.status` |

A client can only request a role; the engine enforces the method list for it. The bridge always requests `browser` and builds its own requests from validated fields, so extension input is never forwarded verbatim. Operating-system access control on the endpoint is the primary boundary (see `security.md` §6).

A way to the engine that says who is at its other end gives one role and no other (built in step 12 of Phase 5A; docs/roadmap.md, D75). The session of such a way asks for that role in its `engine.hello`, as every client says which role it takes itself for, and one that asks for another is refused with `bad_request`; it has no role then and may ask again. The lines of `packetloom-engine serve` are such a way: whoever speaks there is the program that started the engine, and has the role `cli` (section 1.10). Since subphase 7B the endpoint says it by the same means (section 1.2): the browser's door gives the role `browser` and no other, and the main door gives `ui` or `cli` as the session asks, and refuses `browser`, which is not had by asking at that door. The channel inside the desktop program, which gave the role that was asked for, is gone with the engine process.

### 1.6 Methods

| Method | Purpose | Phase |
|---|---|---|
| `engine.hello` | Handshake | 3 |
| `engine.info` | Version, mode, capabilities, paths | 3 |
| `engine.set_mode` | Economy, Balanced, Performance | 4 |
| `engine.shutdown` | Checkpoint and exit; `mode`: `pause_all` or `when_idle` | 5 |
| `settings.get`, `settings.set` | Typed, validated settings | 3; those of the engine, 5 |
| `downloads.probe` | Preflight for the Add dialog (advisory) | 4 |
| `downloads.add`, `downloads.add_batch` | Create downloads; options: file name, folder, category, queue, connections, limit, digest, start paused | 4 |
| `downloads.list` | Window of rows by filter, sort and search | 5 |
| `downloads.counts` | How many downloads are on record in each state, and in all (added with Phase 5B; section 1.11) | 5 |
| `downloads.get` | One download with segments, integrity and recent events | 4 |
| `downloads.start`, `.pause`, `.resume`, `.stop` | Lifecycle, for one or many ids | 4 |
| `downloads.remove` | Remove records; `delete_file` must be explicit | 5 |
| `downloads.update` | Change options, category, queue | 5 |
| `downloads.resolve` | Answer a `needs_attention` prompt | 5 |
| `downloads.refresh_url` | Supply a new address for an existing partial download | 5 |
| `downloads.compute_digest` | On-demand hash of a completed file | 5 |
| `queues.list`, `.create`, `.update`, `.delete`, `.reorder`, `.start`, `.stop` | Queue management | 6 |
| `schedules.list`, `.create`, `.update`, `.delete` | Scheduler | 6 |
| `categories.list`, `.create`, `.update`, `.delete` | Categories | 6 |
| `limits.set` | Global, queue and download speed limits | 6 |
| `stats.get` | One sample of the resource monitor | 10 |
| `events.subscribe`, `events.unsubscribe` | Topics: `downloads`, `progress`, `queues`, `stats`, `media`, `browser`, `tools` | 4 |
| `media.probe`, `media.enqueue`, `media.thumbnail` | Metadata and the formats of a media source, as the source reports them; one of them queued; its thumbnail. Declared in subphase 8A (section 1.21), served from 8D and 8E (this row read "`media.probe`, `media.playlist`" and "`media.enqueue`" until 8A) | 8 |
| `media.playlist.import`, `.list`, `.items`, `.select`, `.enqueue`, `.refresh`, `.delete` | A playlist imported in its order, its items selected and queued, the playlist refreshed. Declared in 8A, served from 8F | 8 |
| `media.convert`, `media.jobs.list`, `media.jobs.cancel` | User-requested processing | 9 |
| `tools.list`, `tools.install`, `tools.remove`, `tools.use_own`, `tools.check` | External tools (yt-dlp, the JavaScript runtime, FFmpeg, FFprobe): found, fetched on request, removed, the user's own copy named, a newer release asked about. Declared in 8A, served from 8C (this row read "`tools.status`, `tools.install`, `tools.update`" until 8A) | 8 |
| `bridge.capture`, `bridge.add_urls`, `bridge.status` | Browser hand-off; served since subphase 7D (section 1.19). Since subphase 8A a capture may carry the browser's session, sealed with the download from 8B (section 2.2) | 7 |
| `bridge.offer_media` | The media of a page a browser offers for the window's Media dialog, for the role `browser`; declared in 8A, served from 8G (section 1.21) | 8 |
| `browsers.list`, `browsers.register`, `browsers.unregister` | How the browsers of the user stand to the bridge, and the registration of the bridge with one of them; served since subphase 7F (section 1.20) | 7 |

Parameters and results are specified as Rust types when each method is implemented; this table fixes the surface and its order of delivery. Phase numbers follow `roadmap.md` §4; a bare 4 or 5 means the first part of that phase in which the method is needed.

Decided on 2026-12-03 (`roadmap.md`, D31): the methods marked 4 above, `engine.set_mode`, `downloads.probe`, `downloads.add` and `.add_batch`, `downloads.get`, `downloads.start`, `.pause`, `.resume` and `.stop`, and the events that go with them, arrive in 5A, when the engine moves into `service-host`. Until then the harness `dlm-engine` calls the engine directly; from Phase 4C on with stored records.

Decided on 2026-12-04 with the plan of Phase 5A (`phase-5a-plan.md`; `roadmap.md`, D50 to D56), and built as types in step 4 of that phase (section 1.9); the service that answers them is step 5: Phase 5A builds every method marked 4 or 5 above but `downloads.open`, which arrives in 5B with the list that has something to open, as does the event `notify`. `downloads.add_batch` can check a batch without adding it. A download can wait under two more kinds, `cannot_continue` (what is on the disk cannot be continued; the answer is to start over) and `digest_mismatch` (download again, or keep anyway). The envelopes get a third carrier beside the two of section 1.1: `dlm-engine serve` reads requests from its standard input and writes answers and events to its standard output, one envelope a line, for the program that started it and for nobody else (D52). The `dlm` command-line client is built in Phase 7, with the endpoint it needs.

Decided on 2026-12-11 with the plan of Phase 5B (`phase-5b-plan.md`; `roadmap.md`, D79 to D85), which changes the paragraph above in two points. **`downloads.open` is no method of the engine** (D81). Opening a file or its folder is a command of the desktop shell, which takes the number of a download and never a path, reads the record from the engine, and asks before it opens a file that runs (`security.md` §10). It is built in step 8 of that phase, and its row is gone from the table above: the engine's programs go on importing nothing that starts a program. **The event `notify` waits for Phase 12** (D82), with the notifications of the system and the installer they need. One method joins the table, `downloads.counts`, and with it come an event, a kind of entry of the history, two fields of the detail of a download, one of `engine.info` and a part of the settings. Step 1 of the phase built them: section 1.11.

### 1.7 Events

| Event | Sent when | Rate |
|---|---|---|
| `download.added`, `download.updated`, `download.removed` | State or metadata changes | Per change |
| `download.progress` | Bytes arrived on subscribed, active downloads | At most 4 per second (2 in Economy), all downloads in one message |
| `attention.required` | A download needs a decision | Per occurrence |
| `queue.updated`, `schedule.fired` | Queue or scheduler changes | Per change |
| `browser.urls_offered` | A browser offers links for the window's dialog, through the bridge (subphase 7D; section 1.19); under the topic `browser`, for the role `ui` | Per offer |
| `browser.media_offered` | A browser offers the media of a page for the window's Media dialog (declared in subphase 8A, sent from 8G; section 1.21); under `browser` | Per offer |
| `tools.progress`, `tools.changed` | A fetch of a tool came further; the tools changed (declared in 8A, sent from 8C); under the topic `tools` | At most 2 per second; per change |
| `media.playlist.updated` | A playlist was imported, selected, queued, refreshed or removed (declared in 8A, sent from 8F); under the topic `media` | At most 2 per second |
| `media.job.updated` | Media job stage or progress | At most 2 per second |
| `engine.stats` | Resource monitor is open | 1 per second |
| `engine.mode_changed` | Mode switched | Per change |
| `engine.database_moved_aside` | A session begins to follow `downloads`, in a run of the engine whose start moved its database aside (step 10 of Phase 5A; section 1.9) | Once for each time it begins |
| `events.lost` | A session did not read as fast as its events came, and the engine dropped some of them: sent to that session, under no topic, when its queue has room again (step 1 of Phase 5B; section 1.11) | Once for each time it fell behind |
| `notify` | Something worth an OS notification. Not built: it waits for Phase 12, with the notifications of the system (`roadmap.md`, D82) | Per occurrence |

Progress is sent as compact rows of `[id, bytes_done, bytes_per_second, connections]`, only for downloads that changed:

```json
{ "v": 1, "event": "download.progress",
  "data": { "t": 1796124537000, "rows": [[17, 104857600, 5242880, 4], [18, 2097152, 0, 1]] } }
```

- The values are the engine's own counters. The UI displays them as received and does not interpolate.
- With no `progress` subscriber the engine does no progress serialisation at all. The UI unsubscribes when its window is hidden or minimised.

As built in step 4 of Phase 5A, the topics are three: `settings` (since Phase 3), `downloads` and `progress`. `download.added`, `.updated` and `.removed` and `attention.required` are sent under `downloads`, `download.progress` under `progress`, and `engine.mode_changed` under `settings`, beside `settings.changed`: the mode is a setting of the engine. Since step 10 there is a sixth event of the engine with downloads, `engine.database_moved_aside`, under `downloads`: what went with a database that was moved aside is the list of the downloads. What each event carries is in section 1.9.

Since step 1 of Phase 5B one event is sent under no topic at all: `events.lost`. A session whose queue was full is told how many events were dropped for it, in the place in the order where they would have stood, whatever it follows; what it shows may be out of date from there on, so it reads again. What it carries and how its place is kept is in section 1.11.

### 1.8 Errors

`error.code` is a stable string; `message` is English text for logs, and the UI maps codes to its own wording.

| Group | Codes |
|---|---|
| Protocol | `protocol_unsupported`, `handshake_required`, `bad_request`, `unknown_method`, `forbidden_for_role`, `rate_limited`, `too_large` |
| Engine state | `engine_unavailable`: the engine is not running or is shutting down. Marked retryable |
| Input | `url_invalid`, `url_blocked`, `path_invalid`, `not_found`, `conflict` |
| Capability | `unsupported`, `unsupported_on_platform`, `tool_missing` |
| Transfer | The codes in `download-engine.md` §15, including the ones added there for Phase 4A: `redirect_limit`, `redirect_invalid`, `encoding_unsupported`, `http_error`, `size_limit`; and the one added for Phase 4D: `proxy_setting` |
| Internal | `internal` (with a correlation id that appears in the log) |

Phase 3 implements `protocol_unsupported`, `handshake_required`, `bad_request`, `unknown_method`, `forbidden_for_role`, `engine_unavailable` and `internal`. The others arrive with the features that need them. Phase 4A adds the transfer codes and `url_invalid`, `url_blocked` and `path_invalid` as types; no method uses them on the wire before Phase 5A (this read "Phase 4C" until decision D31 of 2026-12-03). As built, Phase 4A also defines the vocabulary those methods will carry, in `crates/ipc-protocol/src/downloads.rs` and generated into `packages/protocol`: the download states of `download-engine.md` §3, what a download in `needs_attention` is waiting for (`url_expired`, `credentials`, `file_exists`, `disk_full`, `source_changed`, `private_target`), range support, identity strength, the conflict policies and the integrity levels. The harness prints these same names. Phase 4D adds a seventh thing a download can wait for, `proxy_setting`: the engine follows the system's proxy setting, and that setting cannot be followed (`roadmap.md`, D42, D47 and D48). It adds a transfer code of the same name, which the owner confirmed with the report of the phase.

Step 4 of Phase 5A adds three codes of the table above, with the methods that need them: `not_found` (no download of that number is on record), `conflict` (what was asked for does not go with what is on record: the address is one a download already has, or the download is not in a state in which that can be done to it) and `unsupported` (the method is one of the protocol, and this engine build does not serve it). An error body can now point to a download, in a field `download` that is left out everywhere else: an address that is on record already is refused as a `conflict` that names the download which has it. `rate_limited`, `too_large`, `unsupported_on_platform` and `tool_missing` still wait for what needs them.

### 1.9 The messages of Phase 5A, as built

Built in step 4 of Phase 5A as types of `crates/ipc-protocol` (`downloads.rs`, `records.rs`, `adding.rs`, `commands.rs`, `events.rs`, `limits.rs`), with their TypeScript generated into `packages/protocol`. What each message is on the wire is pinned to the character by the tests of that crate (`tests/download_messages.rs`, `tests/wire_format.rs`), and `packages/protocol/src/wire-samples.ts` holds the same messages against the generated types, so that the type checker fails if the two disagree.

**Words first, service second.** Step 4 defined what is said; the service that does it is step 5 (`crates/service-host/src/downloads`), and what it does with each message is at the end of this section ("The service, as built in step 5"). It is part of every host since step 11, when the desktop program got the download engine. Until then a host could be built without it, as the desktop program was: such a host answered each of the sixteen methods of this section with `unsupported`, after it had judged the handshake, the parameters and the role as for every method; it refused a subscription to `downloads` and to `progress` in the same word; and it listed none of this among its capabilities. That build is gone, and no engine built from this repository answers in that way any more. The protocol keeps what made it possible: the capability list, by which a client learns what an engine serves, the code `unsupported`, and the fields that an engine which runs no downloads leaves out (`mode` and `credentials_kept` in `engine.info`, `engine` in the settings), so a client has to take an engine that says less than this one. What every method is held to before the service is asked is tested for all sixteen: refused before the handshake, refused to a role that may not call it, and its parameters judged before anything is done. Every method of this section is served: `downloads.resolve` and `downloads.refresh_url` since step 6 ("Answers and new addresses, as built in step 6"), and `downloads.compute_digest` since step 9 ("Digests, as built in step 9"), both at the end of this section. Until step 9 that last one was refused as `unsupported`.

**What holds for every message**

- Unknown fields in a request are rejected, at every depth: in the options of a download, in credentials, in an answer, in a change to the settings and in the proxy it names.
- What may be absent is left out. Neither side sends `null`, and to the engine a field of a request that is `null` says what a field that is left out says: nothing. What a request takes away from a download it names (`clear`, below).
- Every whole number is at most $2^{53}-1$, and a request with a larger one is refused. The generated declarations say `number` throughout; generating them fails if one would say `bigint`, or would declare a field as `null`.
- A request is held to the limits of the table below before anything is done with it. One beyond a limit is a `bad_request` whose text names the field and the limit.
- **A refusal repeats nothing of the request it refuses.** A request can be wrong by having a secret in the wrong place, and a refusal goes back to a client that may write it to a log. Of what the decoder says about parameters it does not take, the kind of the mistake and what was expected are passed on, which are names of the protocol; the value, the word or the field that was sent is not. This holds for the methods of Phase 3 too, from this step on.
- A decoded request does not print what it carries of addresses and secrets: its debug form shows no address, no referrer, no text of a checksum file, no user and no password. An address can hold a user, a password and the secret of a signed link.

| Limit | Value |
|---|---|
| Rows in one window of a list | 500 |
| Text a list is searched for | 1 KiB |
| Downloads named by one request; addresses in one batch | 1,000 |
| Entries of its history a download is asked for | 200; 20 where the request does not say |
| Text of a checksum file | 64 KiB |
| File name; folder; referrer; digest as written | 255 bytes; 32 KiB; 16 KiB; 1 KiB: what the record of a download takes (`database.md` §3.1) |
| User name; password | 4 KiB each |
| Settings: downloads at work at once; connections of one download | 1 to 5; 1 to 16: what the mode that allows the most allows |
| Settings: address of a proxy; its list of exceptions | 2,048 bytes; 16 KiB: what the engine reads of each |
| Settings: history kept | 1 to 3,650 days; at most 1,000,000 entries |
| Address | Not held to a length here: the engine reads it by its own rules and refuses it as `url_invalid`, one address at a time, so that one bad address does not refuse the batch it came in |

The limits are constants of `ipc_protocol::limits`, and the generated `LIMITS` of `packages/protocol` for the interface.

**Methods**

| Method | Parameters | Result |
|---|---|---|
| `downloads.probe` | `url` | `file_name`, `hides_an_executable`, `total_size`, `content_type`, `claims_ranges`, `range_support`, `final_url` (without its query), `redirects` |
| `downloads.add` | `url`, `options` | The row of the download |
| `downloads.add_batch` | `urls`, `options`, `check_only` | `items`, one for each address in the order given: `{ "outcome": "added", "download": row }`, `{ "outcome": "accepted" }` for a batch that was only checked, or `{ "outcome": "refused", "error": … }` |
| `downloads.list` | `states`, `text`, `sort` (`added`, `name`, `size`, `state`, `completed`), `order` (`ascending`, `descending`), `offset`, `length` | `rows`, and `matching`: how many match in all |
| `downloads.get` | `id`, `history` | The detail of the download |
| `downloads.start`, `.pause`, `.resume`, `.stop` | `ids` | `accepted`: the downloads the command was taken for; `refused`: the others, each as `{ "id", "error" }` |
| `downloads.remove` | `ids`, `delete_file` | As above |
| `downloads.update` | `id`, `priority`, `max_connections`, `conflict_policy`, `digest`, `file_name`, `folder`, `clear` | The row |
| `downloads.resolve` | `id`, `answer` | The row |
| `downloads.refresh_url` | `id`, `url` | The row |
| `downloads.compute_digest` | `id` | `id`, `digest` |
| `engine.set_mode` | `mode` (`economy`, `balanced`, `performance`) | `mode` |
| `settings.get` | None | The settings: `general`, and `engine` from an engine that runs downloads (step 8, at the end of this section). Since Phase 5B also `interface`, once the interface has something remembered (section 1.11) |
| `settings.set` | `general`, `engine`, and since Phase 5B `interface`: what is to change of each | The settings as they are afterwards |
| `engine.shutdown` | `mode` (`pause_all`, `when_idle`) | `mode`: the engine has taken the request and ends as it says |

- Of the parameters only these have to be given: `url`, `urls`, `ids`, `id`, `answer`, the `mode` of the two engine methods, the `length` of a list, and `delete_file`. A list that is asked for without `sort` is sorted by when the downloads were added, and without `order` ascending.
- **`delete_file` has to be said either way.** No file a download completed is deleted because a field was left out, and nothing stands in for the word: a request without it is refused.
- **A command for many** does what it can: a download that is not on record, or not in a state for the command, is in `refused` with its reason, and the others are in `accepted`. What becomes of each accepted download follows as an event.
- **`clear`** names what a download is to have none of its own of any more: `max_connections` (as many as the mode allows), `digest`, `file_name` (the server's proposal, or the address, decides). A request that gives one of them a value and clears it is refused.
- **`check_only`** asks no server anything: a batch is checked against the rules for addresses and against what is on record.

**The options of a download** (`options` of `downloads.add` and `.add_batch`; every one may be left out)

| Option | Meaning |
|---|---|
| `folder` | Where the file goes, as an absolute path. Left out: the folder the settings name (`engine.download_folder`, since step 8). Where neither names one the request is refused as `path_invalid`: nothing is guessed, and no folder of the system is taken for the user's choice |
| `file_name` | The name the file is to have. For one file: refused for a batch of several addresses |
| `digest` | The digest the finished file must have: the name of its algorithm, a colon and the digest in hexadecimal, as `sha-256:` and 64 digits are. The algorithms are `sha-512`, `sha-256`, `sha-1`, `md5`, `crc32c` and `crc32` (since step 9; SHA-256 alone before). For one file, like the name |
| `checksum_text` | The text of a checksum file, in which the engine finds the line for the file. In place of a digest, never beside one; for a batch as for one address, where each address finds its own line. Read since step 9 ("Digests, as built in step 9", at the end of this section); until then a request with it was refused as `unsupported` |
| `conflict_policy` | `ask`, `rename`, `overwrite`, `skip`. Left out: `ask` |
| `referrer` | The page the address was found on (`download-engine.md` §4.4) |
| `size_cap` | The download stops when it grows beyond this many bytes |
| `max_connections` | At least 1. It lowers what the mode allows and never raises it |
| `priority` | `low`, `normal`, `high`. Left out: `normal`. Places are given by priority, then in the order of asking (D51) |
| `credentials` | `user` and `password` for the server. One of the two may be empty |
| `start_paused` | The download is put on record as paused and waits to be resumed |
| `again` | The address is added although a download on record already has it. Without it such an address is refused as a `conflict` that names that download |

**The row** is what `downloads.list` gives for each download, what four methods answer with, and what `download.added`, `.updated` and `.removed` carry: `id`, `url` (as given, without a user and a password), `file_name` (what the download is called: the name of its file, and since step 6 of Phase 5B the name its address gives it until the file has one; section 1.11. Until that step it was left out until the user or a server had named the file), `folder`, `state`, `total_size`, `downloaded_size` (what is on the disk for sure), `content_type`, `priority`, `error`, `attention`, `range_support`, `integrity`, `added_at`, `completed_at`, `next_retry_at`. Times are milliseconds since 1970. The example of section 1.3 is older than the types: the field is `state`, as the vocabulary calls it, and not `status`.

**The detail** (`downloads.get`) is the row as `download`, and with it: `parts` (what of the file is on the disk for sure, each as `start` and `length`), `history` (the newest entries, the oldest of them first: `at`, `kind`, and what the kind has to say, in the table below), `error_detail`, `final_url`, `referrer`, `partial_path`, `identity`, `generation`, `retry_count`, `max_connections`, `conflict_policy`, `size_cap`, `reference_digest` (`digest` and `origin`: `user`, `server` or `checksum_text`), `computed_digest`, `private_allowed`, `credentials_stored`. It has no field for a credential: `credentials_stored` says that a user and a password are stored for the download, sealed (below), and nothing says what they are. Since step 1 of Phase 5B the detail also says `runs_when_opened` and `hides_an_executable`, what the name of the file says about opening it (section 1.11).

**An entry of the history** says when (`at`) and what kind, and beside that what its kind has to say. A field a kind has nothing to say for is left out. The history holds words of the vocabulary and numbers: no address, no text of a failure, no user and no password (`database.md` §3.4).

| `kind` | Says | Since |
|---|---|---|
| `added` | Nothing more | Step 5 |
| `state` | `state`: the state the download entered; `error` and `attention` where the same write named a reason and a decision that is waited for | Step 5 |
| `taken_up` | `bytes`: how much of its file the download held when it was taken up again | Step 6 |
| `started_over` | `error`: the failure that led to it. Left out where the file was begun again because the user said so | Step 6 |
| `answered` | `attention`: what the download waited under; `answer`: the kind of the answer, and nothing of what an answer carried | Step 6 |
| `new_address` | Nothing more: the address is in the row | Step 6 |
| `verified` | `integrity`: what the check of the whole file came to | Step 6 |
| `noted` | `note`: what the engine noted about the download, one of seven words (section 1.11) | Phase 5B, step 1 |

What is written in one transaction has one moment. Of such entries the one that says what happened stands before the change of state it led to: `answered` before `queued`, `started_over` before `connecting`. A file without a reference digest is `verified` as `size_verified` or `unverified` in the write that enters `verifying`, where the size is all there is to check; one with a reference digest is `verified` after it was read, between `verifying` and `completed`, or between `verifying` and `needs_attention` where the digest is not the one it was to have.

**Answers** (`answer` of `downloads.resolve`; `phase-5a-plan.md` §4.5)

| The download waits under | It can be answered with |
|---|---|
| `url_expired`, `disk_full`, `proxy_setting` | `{ "kind": "try_again" }` |
| `credentials` | `{ "kind": "credentials", "user": …, "password": … }` |
| `file_exists` | `{ "kind": "rename" }`, `{ "kind": "overwrite" }`, `{ "kind": "skip" }` |
| `source_changed`, `cannot_continue` | `{ "kind": "start_over" }` |
| `private_target` | `{ "kind": "allow_private" }` |
| `digest_mismatch` | `{ "kind": "start_over" }` (download again), `{ "kind": "keep_anyway" }` |

The table is a function of the vocabulary (`AttentionKind::answers`), which the service checks an answer against (since step 6) and which fills the event. An answer says its kind and nothing beside it; only `credentials` carries more. A new address is not an answer: it is given with `downloads.refresh_url`, to a download that waits under `url_expired` as to any other that is not complete.

**Events**

| Event | Topic | Carries |
|---|---|---|
| `download.added`, `download.updated`, `download.removed` | `downloads` | The row; of a removed download, the row as it was |
| `download.progress` | `progress` | `t`, and `rows` of `[id, bytes_done, bytes_per_second, connections]`, as in section 1.7. `bytes_done` is what has arrived and been handed to the writer, which is ahead of the `downloaded_size` of the row |
| `attention.required` | `downloads` | `id`, `kind`, and `answers`: the kinds of answer the download takes |
| `engine.mode_changed` | `settings` | `mode` |
| `engine.database_moved_aside` | `downloads` | `path`: where the database of the run before is now (since step 10; "Snapshots and a damaged database, as built in step 10", at the end of this section) |
| `settings.changed` | `settings` | The settings as `settings.get` answers them, after every request that changed one (since Phase 3; with the settings of the engine since step 8) |

**What step 4 leaves to the steps that make it true.** A field is added when the engine has something to put in it. Since step 5 `engine.info` says the mode, in a field `mode` that an engine which runs no downloads leaves out, and the capability `downloads` is listed by an engine that serves them. Since step 7 `engine.info` says whether the user and the password of a download are kept for the engine's next run, in a field `credentials_kept` that an engine which runs no downloads leaves out as well. Since step 10 it says where a database that failed its check was moved to, in a field `database_moved_aside` that an engine whose database was in order leaves out ("Snapshots and a damaged database, as built in step 10", at the end of this section). The settings of the engine are there since step 8 (`phase-5a-plan.md` §4.8; "The settings of the engine, as built in step 8", at the end of this section). `downloads.open` and the event `notify` were to be Phase 5B; the plan of that phase decided otherwise for both (section 1.6).

**The service, as built in step 5**

One task of the host owns the downloads that are at work, gives the places, takes the commands and says what happened (`phase-5a-plan.md` §4.1). Everything that happens to a download happens in the order in which that task comes to it. What waits for something else is answered beside it: `downloads.probe`, which waits for a server, and `downloads.list` and `downloads.get`, which read from the connection of the database that cannot write. Their answers carry the number of their request, and can arrive after the answer to a request that was sent later.

- **Places** (D51). As many downloads are at work as the mode allows: one, three or five; or fewer, where the settings say so (`engine.max_active_downloads`, since step 8). The others are `queued` and wait in a line, by priority and then in the order of asking. A download that waits for its next attempt keeps its place; one that is paused, stopped, failed, complete or waiting for the user has none. A priority that is changed while a download waits moves it among those of its new priority to where its asking puts it. After a start, a download whose file was only being finished goes first; then by priority, and among downloads of one priority those that were at work when the run before ended go before those that only waited.
- **A change of mode** (`phase-5a-plan.md` §2.7, item 10) holds at once for everything that is given from then on: a mode with more places gives them at once. **A mode with fewer places takes none away:** the downloads at work stay at work, and no further one starts until fewer are at work than the mode allows. A download that were sent back to the line could lose what it has fetched, where its server sends no ranges.
- **What the four commands do.** A command is taken for a download that is where the command leads already, and nothing is done to it. Every other case of the table is refused as a `conflict` whose text says where the download is ("download 7 is complete"); a number that is not on record as `not_found`.

| The download | `start` | `resume` | `pause` | `stop` |
|---|---|---|---|---|
| is at work (`connecting`, `downloading`, `waiting_retry`, `verifying`) | nothing | nothing | told to pause: `paused` when it has come to rest | told to stop: `stopped` when it has come to rest |
| waits for a place (`queued`) | nothing; when its turn comes it asks at once | the same | `paused` | `stopped` |
| is `paused` | `queued` | `queued` | nothing | `stopped` |
| is `stopped` | `queued` | refused | refused | nothing |
| has `failed` | `queued` | refused | refused | refused |
| waits for the user (`needs_attention`) | `queued`, where "try again" is an answer to what it waits for (`url_expired`, `disk_full`, `proxy_setting`); otherwise refused | refused | refused | refused |
| is `completed` | refused | refused | refused | refused |

- **A command that follows the end of a download at once** finds it ended. A download is on record as paused, stopped, failed, complete or waiting a moment before its place is free: its task writes the state, closes its file and lets go of its connections, and reports then. A client that hears of the state can ask for the next thing in that moment. What it asks waits for the report, five seconds at the most, so that a download that was just paused is resumed and not taken for one at work, to which the command would do nothing.
- **Resuming is for what was paused, starting for everything that can run again.** A download that was stopped, or has failed, is started by name; "resume all" leaves it alone. A download that waits under a kind which "try again" does not answer is answered with `downloads.resolve` (below), or removed.
- **`downloads.add`** checks what was asked as a download checks it before its first request, and asks no server anything: the address is one the engine takes, the folder is absolute and there, and a name that was given names a file. The role decides what the address is taken for: what the desktop shell or the command line hands over is an address the user typed, what the browser bridge hands over was found on a page. An address is on record as the engine reads it, without the user and the password that were written into it, and is compared in that form: an address that a download on record has is refused as a `conflict` that names the oldest such download, unless the request says `again`. An address that is in one request twice is refused the second time, whatever the request says. A referrer that is no `http` or `https` address is left out: it is not put on record and is sent to nobody.
- **A user and a password**, given with the request or written into the address, go to the engine, which sends them to the server, and nowhere else: no record, no event, no answer and no log holds them. What the request gives goes before what the address says. The engine holds them in memory for as long as it runs. **Since step 7 they are also stored for its next run, where a key is kept for that:** sealed, in a table of their own beside the record, by the write that puts the download on record (`database.md` §3.4, `security.md` §8). The detail of the download then says `credentials_stored`, and the next engine takes the download up with them, without asking. What is stored goes with its download: in the write that says it is complete, and when it is removed. **Where no key is kept, nothing is stored,** and `engine.info` says `credentials_kept: false`: after a restart a download whose server asks for a user and a password waits under `credentials`. Who keeps the key is named by whoever hosts the engine, and a host that names nobody has the system keep it: on Windows the key is sealed by the system for the user and kept as a file in the application's data folder (`roadmap.md`, D50; `security.md` §8), so an engine there says `credentials_kept: true`; macOS and Linux have no store in this phase, and an engine there says `false`. A key that is kept and cannot be opened, or that is gone, counts as none: what was stored under it is removed at the start of the engine, the downloads stay, and the next user and password are sealed under a new key. The same holds for a user and a password that are given as an answer, or written into a new address (below). Given by themselves, each is at most 4,096 bytes long; written into an address, they are as long as an address can be, and are stored all the same.
- **`downloads.remove`** takes the record away, and with it the partial file of a download that is not complete, by the path on record, if that path is absolute and has the ending the engine gives its partial files. The file a download completed is deleted only where `delete_file` says so, by the folder and the name on record and no other, never through a link, and only if what has that name is a file of the length the download completed with: a file of another length is somebody else's by now. Then the download is refused as a `conflict`, and stays on record. A file the system does not let go of is `fs_permission`. A download at work is stopped first, and removed when it has come to rest: the request is answered at once, and `download.removed` follows. If its files cannot be removed then, it stays on record as `stopped`, and the log says why. The number of a download that was removed is never given to another one, in this run of the engine or in a later one (since step 6; `database.md` §3.4).
- **`downloads.update`.** The priority and the number of connections change at any time, and hold at once: for a download that waits, its place in the line; for one at work, the connections it has too many of are given up one by one, each when it has finished what it is doing. The conflict policy, the digest, the name and the folder are refused as a `conflict` for a download that is at work, which has read them, and for one that is complete. The name and the folder change only while nothing of the file is on the disk. A request that changes nothing is answered with the row, and nobody is told. Since step 9 a digest that is given to a download which waits under `digest_mismatch` is the answer to that wait (`roadmap.md`, D63; "Digests, as built in step 9", below).
- **`engine.shutdown`** is answered first, and then done. `pause_all`: every download at work hands its bytes to the disk, takes a last checkpoint and is `queued` again, which is told; then the database is closed. `when_idle`: the same, once nothing is at work and nothing waits for a place; until then the engine goes on as before. A download that is paused, stopped or waiting for the user does not hold it up; nor does a session that is connected, or a schedule that is enabled: the end is decided by the work alone, and the sessions that are still connected hear `engine_unavailable` from then on. In both modes the answer, `ShutdownResult`, is written at once, when the request is taken, and not when the engine has ended (D124: `packetloom-cli shutdown --when-idle` returns as soon as the engine has taken the request). From the moment the engine has ended, every request is answered with `engine_unavailable`, the handshake of a new client too; whoever hosts the engine is told that it has ended (`ServiceHost::ended`), and ends with it.
- **Events** come from what was written, in the order in which it was written: the database tells the service of every write to a record, and a state is never told before it is on the disk. `download.added` is the row as it was put on record; `download.updated` follows each change of the row. Of a download at work only what changes its row is told: its checkpoints are not. `attention.required` follows the `download.updated` that says the download waits. An answer and the events of the same request travel separately: `download.added` may arrive before or after the answer to `downloads.add`.
- **Numbers.** `download.progress` is read from the engine four times a second, twice in Economy, and holds the downloads whose numbers changed. The first message comes one such interval after the numbers begin to be wanted. While no session is subscribed to `progress`, nothing is read and nothing is made. When the first session subscribes, the next message holds every download at work; a session that joins later is told of each download when its numbers next change, and has what is on the disk from the rows. The last changed numbers of a download (its count, no speed and no connection) share the next tick, even after the last active slot is freed. The change of state itself is immediate. Removing or queuing the download, or starting it again, cancels an obsolete sample. Losing the last subscriber clears all pending samples. At most 1,024 different final counts are buffered between ticks; under overload further final samples are omitted, not the authoritative state changes. A late tick never triggers a catch-up burst. Immediate shutdown need not send a final progress sample.
- **A client that does not read its events loses events, and nothing else.** The engine keeps 4,096 events for a client that is behind, the oldest first, and drops what arrives beyond that. One request can cause a thousand events, so a client that reads loses none to a burst. Until Phase 5B a client that had lost events was not told so. Since step 1 of that phase it is, with `events.lost`, in the place where the events would have stood (section 1.11). Its requests are answered as ever, and it is told what happens from then on.
- **What the rows say that the types do not.** `final_url` is the address without its query, and where it had one, `?…` stands in its place. Since step 6 `completed_at` and `next_retry_at` are noted in milliseconds, like every other moment of a row (D62); in step 5 they were whole seconds written as milliseconds, and a download that completed within the second in which it was added could say a `completed_at` that was up to 999 ms before its `added_at`. The history held the entries `added` and `state` in step 5, and holds every kind of the vocabulary since step 6 (the table of entries, above).

**Answers and new addresses, as built in step 6**

`downloads.resolve` and `downloads.refresh_url` are taken by the task that owns the downloads, like the four commands, and each is one transaction: what it changes of the record and the entry of the history that says it happened are written together, or neither is.

- **Who can be answered.** A download that is `needs_attention`, with an answer its kind of wait takes (the table of answers, above). Everything else is refused and changes nothing: a number that is not on record as `not_found`; a download that waits for nothing as a `conflict` ("download 7 waits for no answer"); an answer that does not belong as a `conflict` that names both ("download 7 waits under `file_exists`, which does not take the answer `try_again`"); and an answer the protocol does not know, or one that says more than its kind takes, as a `bad_request`, before anybody looks at the download. No refusal repeats a user or a password. Shown by test for every answer against every kind of wait: sixty of the seventy-two are refused, and twelve belong.
- **What an answer does.** Seven of the eight put the download back in the line as `queued`, with its `error` and `attention` gone. There it waits for a place like any other, and when its turn comes it asks at once, whatever wait before its next attempt was on record.

| Answer | What it does beside that |
|---|---|
| `try_again` | Nothing: the download goes on from what it holds |
| `credentials` | The user and the password go to the engine, which keeps them for this download and sends them to the server of its address, as it does with those of `downloads.add`. They take the place of what was kept for the download before, in memory and in what is stored, in the write that records the answer. If the server turns them away, the download waits under `credentials` again, and is asked again |
| `rename`, `overwrite` | The policy is on record for the download from here on (`conflict_policy`) |
| `skip` | The policy `skip` is on record, and the download is `stopped` at once: it gets no place and asks nothing, and the file that is there is left as it is. That is where a download ends that meets such a file under the policy `skip` |
| `start_over` | What was fetched is given up when the download's turn comes: the file begins again from its first byte, in a new generation, and the history says `started_over` without a failure. Under `digest_mismatch` this is "download again" |
| `allow_private` | The download may reach the local network although its address was found on a page: `private_allowed` is on record, for this download and for no other (`security.md` §3) |
| `keep_anyway` | The file is kept as it is. It needs no connection, so the download goes before those that wait for one; it is finished without being read again, and is `completed` with the integrity `mismatch`. The row and the detail say so for good, with the digest the file has (`computed_digest`) beside the one it was to have (`reference_digest`). A digest that is given with `downloads.update` while the download waits is an answer of its own since step 9: the file is read again and compared with that one, and nothing is left to keep the file against ("Digests, as built in step 9", below) |

- **A proxy that asks for a sign-in** (`proxy_auth_required`) leaves a download waiting under `credentials` as well, for another party. What a proxy is told holds for every download that goes through it, so it is no answer to one download: `credentials` for such a download is refused as a `conflict` that says so. Since step 8 the sign-in is given with the proxy, through `settings.set`, and every download that waits for it goes back in the line ("The settings of the engine", below).
- **`downloads.refresh_url`** gives a download a new address. It is for a download that is not complete and not at work: one at work is refused as a `conflict`, and is paused or stopped first. The address is read as `downloads.add` reads one, and a refusal repeats nothing of it. The row has the new address from then on, without a user and a password that were written into it; `final_url` is left out until the download has asked again; and the history says `new_address`, without the address. Whether another download has the same address is not looked at: the download keeps its number, its file and its history, and is found by the address it has now.
- **Where a download goes with its new address.** One that waits because its address expired (`url_expired`), and one that has failed, go back in the line as `queued`: the address was what stopped them, or may have been. Every other download stays where the user or the engine put it, paused, stopped, in the line, or waiting for another answer, and asks the new address when it next runs.
- **What the download holds is kept.** The first time it asks its new address it finds out, as every download does that is taken up again (`download-engine.md` §10), whether the file there is the one it holds part of. If it is, the download goes on with what is missing. If that is not shown, it does not begin again by itself, as a download does whose file changed under the address it had: it waits under `source_changed` with what it holds, and the user says whether to start over.
- **A sign-in and a new address.** A user and a password that are written into the new address are kept for the download, as those of `downloads.add` are, and take the place of what was stored for it. If the new address leads to another party (another scheme, host or port) and names none, what was kept for the download is let go of, and what was stored for it is removed by the write that records the address: it was given for the other party, and is sent to nobody else. An address at the same party that names none leaves both as they are.
- **What is not on record.** A user and a password are no part of a record: they are stored beside it, sealed, where a key is kept for that, and are in memory only where none is (above). Two things are kept in memory and nowhere else: that the file is to start over, or to be kept as it is, until the download's turn comes; and that a download has an address it has not asked yet, until it asks. If the engine ends before the download has had its turn, or the download is paused or stopped while it waits in the line, nothing is lost but the answer: the download meets what it met before and asks again, or, where its file has changed on the server, begins again by itself as section 10 of `download-engine.md` has it. A policy for a file of the same name and the word for the local network are on record, and outlast the engine. Shown by test across a restart of the engine, for an answer the record holds and for one it does not.
- **Events.** The row follows each write as `download.updated`. `attention.required` is sent every time a download begins to wait, so a download that is answered and then waits again, for the same thing or another, is announced again.

**The settings of the engine, as built in step 8**

`settings.get` and `settings.set` are answered by the task that owns the downloads, like the commands: it knows which settings are in force, and a change is put in force in the order in which that task comes to it (`phase-5a-plan.md` §4.8). Until step 11 a host could be built without the engine, and answered them itself, as since Phase 3: its `settings.get` had no `engine` at all, and a `settings.set` that named one was refused as `unsupported`, as a whole.

- **What `settings.get` says.** `general`, the settings of the window (`theme`, `close_button`), and `engine`:

| Setting | Values | An engine that is told nothing | When a change holds |
|---|---|---|---|
| `mode` | `economy`, `balanced`, `performance` | `balanced` | At once, as with `engine.set_mode`, which sets the same setting |
| `download_folder` | The absolute path of a folder that is there. Left out where there is none | None | For every download that is added from then on without a folder of its own |
| `proxy` | `{ "kind": "system" }`, `{ "kind": "none" }`, or `{ "kind": "named", "address", "exceptions", "credentials_stored" }` | `system` where the engine reads the system's setting (Windows, Linux); `none` where it does not (macOS) | For every download that starts or is taken up from then on. One that is at work goes on the way it went |
| `changed_source` | `start_over`, `ask` | `start_over` | For every download that is given a place from then on |
| `max_active_downloads` | 1 to 5. Left out where the user has none | None | At once. It holds where it is lower than what the mode allows, and raises nothing. One that falls takes no place away; one that rises gives the free places at once |
| `max_connections_per_download` | 1 to 16. Left out likewise | None | At once, as with a mode: a download at work gives up the connections it has too many of, one by one. A number of its own that a download was given holds below it |
| `history` | `days`, 1 to 3,650, and `entries`, 0 to 1,000,000 | 30 days, 10,000 entries | At the next start of the engine, which cuts the history to it (`database.md` §8). Nothing is cut while the engine runs |
| `snapshots` (since step 10) | `true`, `false` | `true` | At the next start of the engine, which makes a snapshot of the database where one is due (`database.md` §8). Nothing is made and nothing is removed while the engine runs |
| `background` (since Phase 7, subphase 7B; `roadmap.md`, D117) | `true`, `false` | `false` | At once, for the next quit of the desktop program: with it on, the question before a quit with downloads at work offers to leave the engine at work, the tray's menu offers to stop the engine, and an engine that was left at work ends by itself when it has nothing more to do. The engine stores and says it, and does nothing else with it: it is the shell's to act on |

- **What `settings.set` takes.** `general` and `engine`, each with the fields that are to change; what is left out stays as it is. `engine.clear` names what the engine is to have none of any more: `download_folder`, `max_active_downloads`, `max_connections_per_download`, `proxy_credentials`. A request that gives one of them a value and clears it is refused. A request that names nothing changes nothing, and nobody is told.
- **A request is taken as a whole, or not at all.** Its limits are checked first (the table of limits, above). Then the engine reads what only it can judge: a folder has to be absolute and there (`path_invalid`); the address of a proxy is `http://`, `https://` or `socks5://`, a host and a port, and nothing behind them, and its list is one of hosts as the engine reads one (`download-engine.md` §12) (`bad_request`, in words that repeat nothing which could be part of a password); `system` is refused as `unsupported` by an engine on a system whose setting it does not read. Then all of it is written in one transaction, synced, and put in force. A request that is refused has changed nothing, of the engine or of the window.
- **The answer** is the settings as they are afterwards, in the form the engine reads them in: a folder as a record names it, a proxy as its kind, host and port, a list as the engine writes one.
- **`proxy` names the way as a whole**, and takes the place of the way that was in force. A proxy that is named says its `address`, and may say `exceptions` (left out: every host is reached through the proxy) and `credentials`. `system` and `none` take nothing beside their word.
- **The list of exceptions** is one text of entries, separated by commas, semicolons or spaces: a host (`intranet.example`), a domain with every host below it (`.example.com`), a pattern in which `*` stands for any run of characters (`*.example.com`, `192.168.*`), an address (`192.0.2.7`, `::1`), a range of addresses (`10.0.0.0/8`), `<local>` for every name without a dot, and `*` for every host. An entry that is none of these refuses the request, and the refusal names the entry and what is wrong with it. A host is compared as the download names it, and nothing is looked up to decide.
- **The user and the password of a proxy** come with it: as `credentials`, or written into its address as into the address of a download; what the request gives goes before what the address says. They are no setting, and are never read back. The engine asks the proxy with them, and they are stored for its next run where a key is kept for that: sealed, beside the settings and never in them, in the transaction that writes the settings (`database.md` §3.4, `security.md` §8). `settings.get` then says `credentials_stored: true` and nothing else of them. Where no key is kept it says `false`: the engine has them until it ends, as `engine.info` says with `credentials_kept`, and the next engine asks the proxy without.
- **They stay with their proxy, and go with it.** A request that names the proxy at the same address and says nothing of them leaves them, in what is stored and in what the engine asks with; so does a request that says nothing of the proxy. They go when a proxy at another address is named, when the way becomes `system` or `none`, and when `clear` names `proxy_credentials`, in which case the proxy stays the way. Naming the first proxy again does not bring them back.
- **A download that waits for the sign-in of a proxy** (`credentials`, with the error `proxy_auth_required`) is answered here and by nothing else. When a sign-in is given, or another way is taken, every such download goes back in the line as `queued`, its history says `answered`, and it asks again when its turn comes. A download that waits for the sign-in of its server is not touched.
- **A download that waits because its way could not be gone** (`proxy_setting`) goes back in the line when a request names another way, since step 9 (`roadmap.md`, D69): no proxy where there was one, the system's setting in place of a proxy, a proxy at another address or of another kind, or other hosts that are reached without it. Its history says `answered`, with `try_again`, and it asks again when its turn comes; if the way still cannot be gone, it waits again. A request that names the way that is in force already answers nobody, and neither does the same proxy with another sign-in: who signs in is no part of where the connections go. "Try again" answers such a download as before, one by one.
- **`changed_source`.** A download that holds part of a file and finds another one at its source begins again by itself, three times at the most (`download-engine.md` §10); told to ask first, it waits under `source_changed` with what it holds until it is answered with `start_over`. A download that waits already is not answered by a change of the setting.
- **The mode is a setting.** `engine.set_mode` writes it as `settings.set` does, and the engine starts in it the next time. `engine.info` says the mode the engine is in from its first answer on: a client that asks in the moment of a start is answered when the engine has read its settings.
- **`snapshots`** was not among them in step 8: a setting is added when it has an effect, and this one has had one since step 10 built the snapshots ("Snapshots and a damaged database, as built in step 10", below). With it every setting the plan lists is there.
- **Events.** A request that changed something is followed by `settings.changed` with the settings as they are, once. Where the mode is another, `engine.mode_changed` goes before it. Neither carries anything of a sign-in.
- **Shown by test** (`crates/service-host/tests/downloads.rs`, `crates/storage/src/settings_tests.rs`, `crates/ipc-protocol/tests/settings_messages.rs`): each setting by its effect, in the run it is set in and in the run after it, and by its refusal; and that no setting, no answer, no event, no line of the log and no file of the application holds the user or the password of a proxy, while the proxy is given them with every request it lets through.

**Digests, as built in step 9**

A download has at most one digest its file must have, its *reference digest*, and the record says where it came from (`reference_digest`: `digest` and `origin`). When the file is whole it is read once more, on a thread that may block, and the digest of that algorithm is computed (`computed_digest`). Equal, the download is complete as `hash_verified`. Not equal, it waits under `digest_mismatch` with every byte of its file, as a partial file, and its `error_detail` names both digests (`download-engine.md` §11). A download without a reference digest is not read a second time.

- **How a digest is written,** in a request, on record and in an answer: the name of its algorithm, a colon, and its bytes in hexadecimal. The digits are taken in either letter case and answered in small letters; the name is written one way. Anything else is a `bad_request` that names the field and lists the algorithms, and repeats nothing of what was sent. `DigestAlgorithm` of the generated types lists the names, the strongest first:

| Algorithm | Name | Digits | What a file that agrees with it is shown to be |
|---|---|---|---|
| SHA-512 | `sha-512` | 128 | The file the digest was made of |
| SHA-256 | `sha-256` | 64 | The same |
| SHA-1 | `sha-1` | 40 | Unharmed. Two files with one digest can be made on purpose |
| MD5 | `md5` | 32 | Unharmed. Two such files can be made cheaply |
| CRC-32C | `crc32c` | 8 | Unharmed by accident, and nothing against somebody who means to deceive |
| CRC-32 | `crc32` | 8 | The same |

- **Where a reference digest comes from.** What a digest is worth depends on who stated it as much as on its algorithm, so the detail says both, and so should whatever shows it to the user.

| `origin` | From | What it shows when the file agrees |
|---|---|---|
| `user` | `options.digest` of `downloads.add`, or `digest` of `downloads.update` | The file is the one the user asked for, as far as the algorithm reaches |
| `checksum_text` | The line for the file in `options.checksum_text` | The same, for a list the user got from the publisher |
| `server` | A header of the answer the file arrived with | The file arrived and was stored as that server holds it. It does not show that the server is honest, or that the file is the one its publisher made |

- **The user's digest decides.** A download that was given a digest, or found one in a list, is compared with that one, and what its server states is not looked at. Every other download takes the strongest digest the first answer of its file states. A digest that is given later with `downloads.update` is the user's from then on, whatever the download had before; one that is taken away with `clear` leaves the download with none.
- **What a server states** is read from these headers, by `network-manager`, with the first answer that carries the file or a part of it:

| Header | Algorithms | Read from an answer that carries |
|---|---|---|
| `Repr-Digest` (RFC 9530) | SHA-512, SHA-256, SHA-1 (`sha`), MD5 | The whole file (200, 203) or a part of it (206) |
| `Digest` (RFC 3230) | The same four | The whole file or a part |
| `x-goog-hash` | CRC-32C, MD5 | The whole file or a part |
| `x-ms-blob-content-md5` | MD5 | The whole file or a part |
| `Content-MD5` | MD5 | The whole file only: with a part, servers disagree on whether it covers the part or the file |
| `x-amz-checksum-sha256`, `-sha1`, `-crc32c`, `-crc32` | Each its own | The whole file only |

- **What is stated badly is left out,** and the download is as it would be without it: a value that is not base64, read strictly, or not of the length of its algorithm; an algorithm the engine does not compute; two values of one algorithm that differ, of which neither is believed; a checksum of S3 that is made of the parts of an upload (a value that ends in a hyphen and a number, or `x-amz-checksum-type: COMPOSITE`); and a hash of Google's storage for an object that is kept in another coding than the answer is sent in (`x-goog-stored-content-encoding`). Nothing is taken either from an answer whose body the engine decodes before it stores it: such a digest is of the bytes that were sent, which are not the bytes of the file. The engine says each of these in a note of the download, without repeating a value. The harness prints the notes; the protocol has no word for them yet.
- **It belongs to the file it was stated of.** A digest of the server's is on record from the first answer on, and a download that is taken up with part of its file is compared with it when the file is whole, whatever the server states by then. When the file is given up, because it changed at its source or the user said to download again, what was stated of it is given up with it, and the first answer of the new file says what that one is compared with. A digest of the user's stays through all of it.
- **The text of a checksum file** (`options.checksum_text`, at most 64 KiB) is read when the download is added, and what its line states goes on record at once as the reference digest, with the origin `checksum_text`. **The text itself is kept nowhere:** not on record, not in the log, and no answer or event repeats it. Read are the lists the usual tools write:
  - `<digest>  <name>` and `<digest> *<name>`, as `sha256sum`, `sha512sum`, `sha1sum` and `md5sum` write them. The algorithm is the one whose digests have that many digits: 128, 64, 40 or 32;
  - `SHA256 (<name>) = <digest>`, as the tools of the BSDs and `shasum --tag` write, and `SHA2-256(<name>)= <digest>`, as `openssl dgst` does; likewise for SHA-512, SHA-1 and MD5;
  - a digest by itself: its digits alone, or written as the protocol writes one.

  Every other line is passed over: headings, comments, a signature. A list of another kind, of CRCs with the name first or of sizes, is not read.
- **Which line is the file's.** The one that names the file as its address ends, with what is escaped in the address written out; failing that, the one that names it as the request does (`options.file_name`). A name in a list counts without the folders in front of it, letter for letter. A text that states digests without any name, or one digest and no more, is for the one file of its request whatever the name beside it; in a request for several addresses each address needs a line of its own. Of several digests for the file the strongest is taken. Two that differ, of the algorithm that would decide, refuse the address (`bad_request`): which of them the file is to have is not guessed.
- **A download that was to be compared is not quietly taken without.** A text in which no digest can be read refuses the request (`bad_request`). A text that holds no line for the file refuses that address (`bad_request`), by itself in a batch, and nothing of it is put on record. A refusal repeats neither a name nor a digest.
- **`downloads.compute_digest`** reads the file a download completed and answers its SHA-256 (`id`, `digest`). It reads a whole file, so it is answered beside the task that owns the downloads, and other requests are answered meanwhile.
  - Only for a download that is `completed`: any other is a `conflict` that says where the download is, and a number that is not on record is `not_found`.
  - The file is the one the record names, this name in this folder. It is read only if what has that name is a file of its own, of the length the download left, and never through a link. Anything else is a `conflict` that says what is the matter (nothing is there, a folder, a link, a file of another length) and names no path. A file the system does not let be read is `fs_permission`.
  - The size is all that is compared. A file that was changed since and has kept its length is read as it is, and what is answered is the digest it has now.
  - **It is a computed value, and verifies nothing:** the integrity on record stays what the download reached. For a download that was compared with no digest the value is kept as its `computed_digest`; a download that was compared with one keeps the digest it was compared with, and the SHA-256 is answered and not stored.
- **A digest that is given to a download that waits** (`roadmap.md`, D63). `downloads.update` with a `digest`, for a download that waits under `digest_mismatch`, is the answer to that wait: the download is `queued` with its error and its question gone, goes before those that need a connection, and its file is read again and compared with the digest it has now, in that digest's algorithm. No server is asked anything. A file that agrees is complete as `hash_verified`; one that does not waits again, is announced again, and says what it has beside what it was to have. Taking the digest away (`clear`) answers nothing: the download goes on waiting for `start_over` or `keep_anyway` (D66). The history holds each check as `verified`; a digest that is given is no answer of the vocabulary, and the history holds no `answered` for it.
- **Events.** Nothing new is sent. A row says nothing of a digest, so a write that changes only a digest is followed by a `download.updated` whose row is the one before: `downloads.compute_digest` for a download without a reference digest, and `downloads.update` that gives or clears one.
- **Not built,** and each a possible addition: asking a server for a digest (`Want-Repr-Digest`); digests that a redirect states of its target (RFC 6249) or that a metalink lists; `Content-Digest`, which is of the bytes of one answer and not of the file; lists in the forms of SFV and `cksum`; and a digest on request in another algorithm than SHA-256.
- **Shown by test** (`crates/ipc-protocol/src/digest.rs`, `crates/network-manager/src/headers/digests.rs`, `crates/segment-manager/src/hash.rs`, `crates/download-engine/tests/engine/digests.rs` and `tests/resumption/digests.rs`, `crates/service-host/src/downloads/checksums.rs`, `crates/service-host/tests/downloads.rs`): every algorithm against the answers its standard gives; each header, well and badly formed, with the whole file and with a part; the user's digest against the server's, both ways round; a file that agrees and one that does not, through the service, with the answers `start_over` and `keep_anyway` and with a digest given afterwards; every form of a list; a batch in which one address has no line; that a word which only the text of a list holds is in no file of the application, in no line of the log and in nothing a session was answered or told; and the digest on request, for a file that is the download's and for what is under its name when it is not.

**Snapshots and a damaged database, as built in step 10**

Two things a start of the engine does with its database, and how a client hears of them (`phase-5a-plan.md` §4.2, §4.3 and §4.8; `database.md` §8). Neither adds a method.

- **The setting.** `engine.snapshots` says whether a start of the engine makes a snapshot of its database: `true` or `false`, and no other word (`bad_request`). An engine that is told nothing makes them. The setting is read by a start: a change is written and said at once, by `settings.get`, the answer of `settings.set` and `settings.changed`, and holds from the next start on. Told to make none, the engine makes none and leaves those that are there where they are; told to make them again, it makes the next one at its next start. No method makes a snapshot, lists them, or puts one back.
- **What a snapshot is** is in `database.md` §8: a copy of the whole database, made by SQLite itself, in the folder `snapshots` beside the database; at most one a day, the three newest kept. It is made beside the task that owns the downloads, a moment after the start, and a client does not wait for it: what is to be written meanwhile is written when it is made, and lists are read all the while. Nothing is sent when one is made; the log says so.
- **`engine.info` says a database that was moved aside.** An engine that finds at its start that its database was not closed by the run before checks it before it uses it, and one that fails the check is moved aside under a name with the time, with its snapshots; the engine then runs on a new, empty database (`database.md` §8). The same is done with a file that is no database at all, whether a run left a log beside it or not (since 2026-12-08; `roadmap.md`, D72): until then such a file without a log kept the engine from starting. It says so in `database_moved_aside`: the path of the file as it is now, in the data folder. The field is there for as long as that engine runs and is left out by the next one, and by every engine whose database was in order. Since step 11 the desktop program shows it in its diagnostics view, with a sentence that says what it means; the window does not follow the downloads yet, so the event below does not reach it.
- **`engine.database_moved_aside`** carries the same `path`, under the topic `downloads`. At the start itself nobody is connected, so the event is not sent then: it is sent to a session when it begins to follow `downloads`, in a run that began that way, and to that session alone. A session that asks for the topic again while it follows it is not told again; one that leaves the topic and comes back is. The answer to `events.subscribe` and the event travel separately, and either may arrive first.
- **What a client finds then.** No download is on record, numbers begin at 1 again, and the settings are those of an engine that was told nothing, of the window too: they were in the database. Nothing of the files was touched: what the downloads had completed is where it was, and so are their partial files, which no record names any more. Users and passwords that were stored stay sealed in the file that was moved aside. The snapshots that went with it are databases of the application as they were at their moments; nothing in this phase reads one back (below).
- **Not built,** and each a possible addition: putting a snapshot in the place of a damaged database, by itself or on request, which is a decision of the user's and has no words in the protocol yet; a list of the snapshots; a snapshot on request; and looking for damage in a database that was closed in order, which is not checked at a start beyond whether its file is a database at all. Such a database is met where it is read: an engine that cannot open it does not start (shown by test), and one that cannot sort its records at a start starts nothing and answers every request about downloads with `internal` (tried by no test). Both are Phase 11's (`roadmap.md` §2.1).
- **Shown by test** (`crates/storage/src/snapshot_tests.rs`, `crates/service-host/src/router.rs`, `crates/service-host/tests/downloads.rs` and `tests/host.rs`, `crates/ipc-protocol/tests`): a snapshot that a start made, opened as a database and compared with the database that start found; none on a second start of the same day, one a day later, and three kept; the setting in the run it is set in and in the run after it; a database with a damaged file through the service, with `engine.info`, the event for each of two clients, an empty list, the files where they were, the snapshots beside the file that was moved, and a start after it that says nothing; a listing of everything a run of the service created; and that a snapshot holds a stored user and password as the database holds them, sealed.

### 1.10 The protocol over lines: `packetloom-engine serve`, as built

(The program was `dlm-engine` until subphase 7A of Phase 7 renamed it, D114; its crate is still `dlm-engine`, and the text below names the command as it was built.)

Built in step 12 of Phase 5A (`crates/service-host/src/lines.rs`, `apps/engine/src/serve.rs`; docs/phase-5a-plan.md, section 4.10; docs/roadmap.md, D52 and D75). `dlm-engine serve --data-dir <folder>` starts what the desktop program starts, the service host with its router, its download service, its database and its log, on a data folder of its own, and carries the envelopes of this document over its standard input and output. The kill loop, the scripts and the measurements drive the service through it, so that what they try is what the desktop program contains. It is the beginning of the engine process of Phase 7, which adds the endpoint.

| | |
|---|---|
| In | One request envelope a line, as UTF-8, on standard input. A line ends with a line feed; a carriage return in front of it is white space. A byte-order mark in front of the first line is passed over: Windows PowerShell sends one to a program it starts |
| Out | Answers and events, one envelope a line, on standard output. An envelope is written without a line feed inside it, whatever it holds |
| Who | The program that started it, and nobody else: it has no endpoint and listens on nothing. The two streams are one session, with the role `cli` (section 1.5). It shakes hands as every client does |
| Order | Requests are taken in the order of their lines: each is handed to the engine before the next line is read. Answers are written as they come, so that one that takes long holds up no other; a client tells them apart by `id`. Nothing is promised about the order of an answer and an event |
| The longest line | 4 MiB without its end, as much as a frame of Stage B holds (section 1.2). Of a longer line nothing is kept; it is answered and the next line is read |
| At once | At most 64 requests wait for their answers. Until one of them is answered, no further line is read |

**A line that is no request is answered, and the next one is read.** Bytes that are not UTF-8, text that is not JSON and a line that is too long are answered with `bad_request` and the `id` 0, since none can be read. JSON that is not a request envelope is answered with `bad_request` and the `id` it carries, as the desktop program answers it. A line that holds nothing is passed over. What the engine refuses, a method it does not have, a version it does not speak, a request before the handshake, it refuses in the words of section 1.8, as on every way to it.

**A client that does not read is not read from.** Lines that wait to be written are few. When the reader of the output takes nothing, the engine goes on with its downloads, no further request is read, and the events of the session are dropped beyond the 4,096 the engine keeps for a client that is behind, as for every client that does not read its events (section 1.9). When it reads again it is told how many were dropped, like every client (`events.lost`, section 1.11).

**How it ends.** The end of its input is `engine.shutdown` with `pause_all`: every download at work is ended in order and queued again, what that does to them is said in events to a client that follows them, the database is closed, and the program ends with exit code 0. A client that sends `engine.shutdown` itself ends it in the same way with its input still open; a request that is read after the engine has ended is answered with `engine_unavailable`, and one that is not read by then is not answered. If what it writes cannot be delivered any more, the engine is ended in order as well, and the exit code is 1. So is it when the program cannot start: another engine holds the data folder (one engine has a folder at a time), the folder is inside one that a cloud client synchronises, or the folder or its database cannot be used. Ended by force, it leaves what an engine leaves that is ended by force: the next start sorts the records and takes up what was at work (docs/download-engine.md, section 9).

**Its settings are those on record in the folder,** read at its start and changed with `settings.set`. It has no option for them, and none of the options of the harness's other commands: what a service is to do it is told in the protocol. Its log is `logs/dlm.log` in the data folder, written as the desktop program writes its own; the snapshots of its database are in `snapshots` there. Where the system keeps a key for the user, the user and the password of a download are stored sealed as in the desktop program, with the key in the data folder (section 1.9, "A user and a password").

**What was tried.** The tests of `service-host` speak to a real engine over two streams of their own (`tests/lines.rs`): the role, lines that are no requests, 384 requests in one write that must be taken in their order, events, the two ways it ends, a download that is queued again when the input ends and taken up by the next engine, a user and a password that are in no line, and an output that nobody reads. The harness's tests run `serve` on a folder (`apps/engine/src/serve.rs`), `scripts\engine-harness-test.ps1` and `scripts\engine-network.ps1` run the built program, and round H of the kill loop ends it by force forty times with four downloads on record (`cargo xtask kill-loop --rounds H`).

### 1.11 The words of Phase 5B, as built

Built in step 1 of Phase 5B (`phase-5b-plan.md` §4.9; `roadmap.md`, D85) as types of `crates/ipc-protocol`, with their TypeScript generated into `packages/protocol`. Like the messages of section 1.9 they are pinned to the character by the tests of that crate, and `packages/protocol/src/wire-samples.ts` holds the same messages against the generated types. They are what the interface of that phase needs and the protocol did not have. **All of them are additions,** so the protocol stays at version 1 (section 3, rule 1): nothing a client sends or reads changes its meaning, and a client that does not know a method, an event or a field leaves it alone.

| Word | What it is |
|---|---|
| `downloads.counts` | A method: how many downloads are on record in each state, and in all |
| `events.lost` | An event, under no topic: the engine dropped events that were meant for this session |
| `noted` | A kind of entry of the history, with a field `note`: what the engine noted about the download |
| `runs_when_opened`, `hides_an_executable` | Two fields of the detail of a download: what the name of the file says about opening it |
| `downloads_dir` | A field of the paths in `engine.info`: the folder the system names for the user's downloads |
| `interface` | A part of the settings: what the interface remembers of its list |
| `file_name`, of a row | Since step 6: what a download is called before its file has a name, too. No new word: the field says more than it did |

| Limit | Value |
|---|---|
| Settings: columns of the list that are remembered; the width of one | 16; 40 to 2,000 |

**`downloads.counts`**

- It takes no parameters, and whoever may ask for a list may ask for it: the roles `ui` and `cli`. The answer names `all` and every state of the vocabulary, each with a number, as `{ "all": 100000, "queued": 508, "connecting": 54, …, "completed": 95018, "failed": 2474 }`. A state no download is in says 0, and is not left out.
- **One moment of the record:** the numbers of the states add up to `all`. They are read beside the task that owns the downloads, like a list (section 1.9), on the connection of the database that cannot write, and no record is read for them (`database.md` §6.5).
- It is for the groups beside a list and for the summary of the tray. What a list answers as `matching` is the count of one group; this is all of them in one request. With 100,000 downloads on record, of which 95,018 are complete, the database counts them in 0.3 ms (the middle one of 41 readings; `database.md` §6.5).
- No event carries counts. They change with the downloads, and a client that follows `downloads` hears of every download that is added, removed or enters another state.

**`events.lost`**

- **What it is for.** The engine keeps 4,096 events for a session that is behind, and drops what arrives beyond that (section 1.9). Until this step such a session was not told, and showed what it had as if nothing were missing.
- **What is sent:** `{ "v": 1, "event": "events.lost", "data": { "count": 904 } }`, where `count` is how many events were dropped, of whatever topic. It goes to the session that lost them and to no other, **under no topic**: there is nothing to subscribe to, and a session is told whatever it follows. The generated `EVENT_TOPICS` says `null` for it.
- **It stands where the dropped events would have stood.** Every event before it was delivered; `count` events after those were not; and what follows it happened later. To keep that order, everything that is meant for the session is counted and dropped from the first event that found no room, also when a place has become free in between: an event that slipped into such a place would arrive in front of the word about the events before it. When the queue has room again the word goes into that room, and the session is sent what follows as before. A session that falls behind again is told again.
- **What a client does with it.** What it shows of the downloads, of the settings or of the numbers may be out of date from that place on, so it reads again what it shows. The event does not say which events were dropped, or of which downloads. The desktop shell, which follows the settings for what its close button does, reads the settings again when it hears it. The page of the desktop program forgets the numbers it holds and reads its window of the list, the counts and the settings again, the list and the counts no more than twice a second however often the word comes, and not while nobody can see the page (`architecture.md` §8.3, as built in step 3 of the phase).
- **Requests are not touched.** Every request of the session is answered as ever, and no answer is ever dropped.

**Notes in the history**

- An entry of the kind `noted` says `at`, `kind` and `note`, which is one of seven words. When the engine notes each of them, and with which write it goes on record, is in `download-engine.md` §21.

| `note` | The engine noted that |
|---|---|
| `server_digest_invalid` | the server stated a digest that is none the file can be compared with: a value that cannot be read, one of another length than its algorithm has, or two of one algorithm that differ. It was not used |
| `server_digest_algorithm` | the server stated a digest of an algorithm the engine does not compute. It was not used |
| `server_digest_of_a_part` | the server stated a digest with a part of the file, in a header of which it is not known whether it covers the part or the file. It was not used |
| `server_digest_of_other_bytes` | the server stated a digest of other bytes than the file holds: of the file in another coding than it is stored in, or of the parts of an upload. It was not used |
| `not_marked_as_downloaded` | the finished file could not be marked as one that was downloaded. It is complete all the same |
| `volume_cannot_sync` | the volume cannot put a file on the disk on request: what is on record of the download may not be there after a power cut |
| `proxy_search_not_followed` | the system is set to search for a proxy by itself, which the engine does not do: it went the way the rest of the system's setting says. Said when the download first starts |

- **A note changes nothing of the download** and asks nothing of the user: no state, no error and no question goes with it, and no event of its own. It is read with the history, through `downloads.get`.
- **Once in a run of the download,** and in the write the download makes next for another reason: the notes of a first answer stand in front of the state `downloading`, and a file that could not be marked in front of `completed`. One word is said **once for a download:** `proxy_search_not_followed`, by the run that begins it, in front of its first `connecting`, and by no run that takes the download up again (`roadmap.md`, D86).
- **A word, like everything in the history:** no header, no value and no address is in it. An interface says it in its own words.
- An entry whose note is a word this build does not know, as a later build may have written one, says its kind and no `note`.

**Two fields of the detail**

- `runs_when_opened`: opening the file runs it, or runs what it holds, as with a program, a script, an installer or a shortcut. `hides_an_executable`: the name shows another kind of file than it is, one that runs behind an ending that looks like a document's, as in `invoice.pdf.exe`. `downloads.probe` has said the second of a name since step 4 of Phase 5A.
- The engine says both from the name on record, by the one list of endings it keeps (`download_engine::naming`), so that whoever opens files for the user has one place to ask and keeps no list of its own (D81; `security.md` §10). Both are always written. Until step 6 they were `false` while the file had no name; since then they are said of the name the download is called by, which until the file has one is the name its address gives it (below).
- They say what the name says, and nothing about what the file holds.

**`downloads_dir`**

- `engine.info` says in `paths.downloads_dir` the folder the system names for what its user downloads, where whoever hosts the engine has asked the system for it. The field is left out where the system names none, or was not asked.
- **It is a proposal for an interface to show, and nothing else.** No download goes there because of it: a download goes to the folder its request names, or to the one the settings name (`engine.download_folder`), and where neither names one the request is refused as `path_invalid`, as before (section 1.9).
- The desktop program asks the system (`platform_services::user_downloads_dir`). `dlm-engine serve` does not, and leaves the field out: it serves no interface, and asks the system for nothing of the user's.

**`interface` in the settings**

- `settings.get` says `interface` once something is remembered, and leaves it out until then. Its parts are `columns`, `sort` (what a list is sorted by: `added`, `name`, `size`, `state`, `completed`) and `order` (`ascending`, `descending`), each left out until it was set; and since subphase 6F of Phase 6 (`phase-6-plan.md` §4.9) `limit_last`, the last limit on bytes a second the user turned on, between 8,192 and 2⁴⁰ as every limit is, which the button of the status bar and the entry of the tray put back when the limit is turned on again, and `groups`, whether the groups of the queues are shown beside those of the states. There is no default: an interface that is told nothing shows its own, the groups of the queues among it.
- `columns` is the columns of the list in their order, each as `{ "id", "width", "shown" }`. A column is one of `name`, `size`, `progress`, `speed`, `time_left`, `state`, `added`, `completed`, `connections`, `address` and, since 6F, `queue`. A column that is hidden keeps its place and its width, and one that is not named is placed by the interface.
- `settings.set` takes `interface` beside `general` and `engine`, with the parts that are to change. `columns` is given as a whole and takes the place of what was remembered; **a list of no columns remembers none any more.** A request that names more than 16 columns, one of them twice, a width outside 40 to 2,000, a column that is none of the eleven or a last limit outside the range of a limit is refused as `bad_request` and changes nothing, like every request for the settings (section 1.9).
- **The engine keeps them and does nothing with them.** They are settings, and not something the interface keeps for itself, because the page has no place of its own that lasts: the files of its WebView are a cache (`phase-5b-plan.md` §2.7, item 13). They are stored as every setting is (`database.md` §3.5), told to whoever follows `settings` with `settings.changed`, and there after a restart.
- Every such request is one synced transaction (`database.md` §5), so an interface writes a width when a drag has ended, and not with every pixel of it.

**What a download is called before its file has a name** (step 6 of the phase; `roadmap.md`, D89 and D91)

- **A row says a name from the moment its download is added.** Once the user or a server has named the file, `file_name` is that name, as before. Until then it is the name the address gives the download: the last part of its path, with its percent-encoding undone and made a name a file can have, or `download` where the path has none. The engine makes it by the rule that names the file when nobody else does (`download_engine::name_from_address`), so a download whose server proposes nothing keeps that name for its file.
- **The lists sort and find a download by it.** A list by `name` has the download where that name puts it, and a `text` finds it in that name, from the moment it is added. Until this step a download without a name stood in front of every name and was found by its address alone (`roadmap.md`, D89).
- **It is nobody's choice, and is not on record as the name of the file.** The record of the file's name stays empty until the user names the file or the first answer does. A name the user gives goes before everything; without one, what the server proposes in its first answer decides, and the name of the address only where the server proposes nothing. So `file_name` can change once, when the download first starts. Were the name of the address on record as the file's, the engine would take it for the user's choice, and no server could name the file any more.
- **It follows what it is made of.** Where the user's name is taken away (`clear: ["file_name"]`), the download is called by its address again. Where its address is replaced (`downloads.refresh_url`) while the file has no name, it is called by the new address.
- **The two fields of the detail** say what that name says about opening the file, so a download that was added a moment ago and whose address ends in `invoice.pdf.exe` says so before anything was fetched.
- **Downloads that were on record before this step** are called in the same way when a row of them is made. What the lists sort and find them by was written when they were added, and is as it was until they start: a download of that kind which never started stands in front of every name, and is found by its address.
- **Nothing is added to the protocol for it,** and its version stays 1. A client that took a missing `file_name` for "not known yet" reads a name now where it read none; `dlm-engine serve` answers the same.

**Shown by test** (`crates/ipc-protocol/tests`, `crates/storage/src`, `crates/service-host/src/router.rs` and `src/downloads/rows.rs`, `crates/service-host/tests/downloads.rs` and `tests/host.rs`, `crates/download-engine/tests/resumption/notes.rs`, `apps/desktop/src/bridge/engine.test.ts`): each word in its good and its refused forms; the counts through the service against the lists, state by state, and in the database against a count that reads every record; a session that is held back while 5,000 events are made for it, which reads 4,096 of them, then the word that 904 were lost, then what happened afterwards, and whose requests are answered throughout; in the router, that nothing overtakes that word, that the count is the one of the moment it is sent, and that a session which has gone is told nothing; the notes of a download in its history, also after the engine was started again; the two fields of the detail by the engine's own list; a host that was told the folder says it and puts nothing there, and one that was not says nothing; what the interface remembers through a restart, with each refusal; and in the interface, that `events.lost` is listened for without a subscription. For the name of step 6 (`crates/download-engine/src/asking.rs`, `crates/storage/src/list_tests.rs`, `crates/service-host/src/downloads/rows.rs` and `tests/downloads.rs`): what an address is called, for addresses with and without a path, with a query and with percent-encoding; downloads nobody named, which a list has in the order of those names and finds by them in either case; the name of the user taken away again; a server that names the file otherwise in its first answer, whose name the file and the row then have; and a new address for a download without a name.

### 1.12 The words of Phase 6, as built in subphases 6A to 6G

Built in subphase 6A of Phase 6 (`phase-6-plan.md` §4.7 and §5; `roadmap.md`, D97 to D103) as types of `crates/ipc-protocol`, with their TypeScript generated into `packages/protocol/src/generated`. **An engine knows every word below and serves them subphase by subphase:** a method that is not served yet is refused with `unsupported` ("this engine build does not serve …"), after the handshake and the check of its role, and the handshake lists no capability for it. A page built against the words finds the engine honest, and the subphase that serves a word lists its capability with it: `queues` since 6B (§1.13), `limits` since 6C (§1.14), `scheduler` since 6D (§1.15), `categories` since 6E (§1.16); the one word left, `downloads.fetch_checksum`, is served since 6G under the capability `downloads` (§1.17), and since then every word below is served.

| Word | What it is |
|---|---|
| `queues`, `scheduler`, `categories`, `limits` | Four capabilities; `queues` is listed since 6B, `limits` since 6C, `scheduler` since 6D and `categories` since 6E |
| `queues.list`, `queues.create`, `queues.update`, `queues.delete`, `queues.reorder`, `queues.start`, `queues.stop` | The methods of the queues: the lines the downloads wait in, each with a priority, a ceiling of 1 to 5 places and a limit of its own; a default queue is always there. Served since 6B (§1.13) |
| `schedules.list`, `schedules.create`, `schedules.update`, `schedules.delete` | The methods of the schedules: when queues start and stop, as the clock on the wall shows it, and what a start holds in force. Served since 6D (§1.15) |
| `categories.list`, `categories.create`, `categories.update`, `categories.delete` | The methods of the categories: what a download is sorted into when it is added, with a folder and a rule for the name of the file. Served since 6E (§1.16) |
| `downloads.fetch_checksum` | A method: the text a server answers for the address of a checksum file, at most 64 KiB, for a dialog that adds a download with it (`roadmap.md`, D85). Served since 6G (§1.17) |
| `queue.added`, `queue.updated`, `queue.removed`, `schedule.added`, `schedule.updated`, `schedule.removed`, `schedule.fired`, `category.added`, `category.updated`, `category.removed` | Events, under the topic `queues`. The three of the queues are sent since 6B (§1.13), the four of the schedules since 6D (§1.15), the three of the categories since 6E (§1.16) |
| `queue`, `queue_position`, `held_by_queue`, `category`, `speed_limit`, of a row | Five fields of the row of a download. `queue` and `queue_position` are said since 6A, from the record (`database.md` §3.6); `held_by_queue` since 6B (§1.13); `speed_limit`, the download's own, since 6C (§1.14), where it has one; `category` since 6E (§1.16), where it has one |
| `queue`, `category`, of a list | Two parameters of `downloads.list` beside its states and its text, both optional. `queue` is served since 6B (§1.13), `category` since 6E (§1.16) |
| `queue`, `category`, `speed_limit`, of the options that add | Three options of `downloads.add` and `downloads.add_batch`. `queue` is served since 6B, `speed_limit` since 6C and `category` since 6E |
| `queue`, `category`, `speed_limit`, of `downloads.update` | Likewise, with `category` and `speed_limit` among what `clear` can take away: `queue` served since 6B, `speed_limit` since 6C, `category` since 6E |
| `engine.speed_limit` | A setting of the engine: the most bytes a second for everything, at least 8 KiB; `clear` takes it away. Stored and said back since 6A, in force since 6C (§1.14) |
| `speed_limit`, of `engine.info` | The limit on bytes a second in force for everything, where one is: the setting, or since 6D what a schedule holds in its place. Said since 6C |
| `in_force`, of the settings | What a schedule holds in force while its window lasts: the schedule, and the limit and the mode it holds. Left out while the settings alone hold. Said since 6D (§1.15) |
| `on_complete`, of `schedule.fired` | What a schedule does now that its window has ended with nothing left: said with `completed`, left out of `start` and `stop`. Added in 6D for the shell, which quits on `quit_app` (§1.15) |
| `category`, of `downloads.probe` | The category the file would be sorted into, by the ending of the name it would get, else by the kind the server states; left out where neither names one. Added in 6E for the dialog, which shows it with the category's folder (§1.16) |
| `limit_last`, `groups`, of `interface` in the settings; `queue`, a column | Two parts more of what the interface remembers, and a column of its list (§1.11). Added in 6F for the status bar, the tray and the groups beside the list (`phase-6-plan.md` §4.8 and §4.9) |

| Limit | Value |
|---|---|
| The name of a queue, a schedule or a category | 1 to 64 characters, none of them a control character |
| A limit on bytes a second: of the engine, a queue, a schedule's start or a download | 8,192 to 2⁴⁰ |
| The ceiling of a queue, `max_active` | 1 to 5 |
| The queues a schedule names | 1 to 64, none twice |
| The endings a category sorts by; one ending | 64; 32 bytes, lowercase, without the dot |
| The kinds a category sorts by; one kind | 32; 128 bytes |
| The rule for a name | 255 bytes, with the fields `{name}`, `{stem}`, `{ext}`, `{host}` and `{date}` and no other |
| The text of a checksum file | 64 KiB |

- **The form of a time** is `HH:MM`, and for a schedule that fires once `YYYY-MM-DDTHH:MM`, checked by the protocol for its form and its numbers; which instant it is, the engine decides with the machine's zone when the time comes (D102). The recurrence is `{ "kind": "once" }`, `{ "kind": "daily" }` or `{ "kind": "weekly", "days": [...] }` with at least one day of the week.
- **What a start holds** (`on_start`) is a limit and a mode, both optional. **What happens when the window ends** with nothing left (`on_complete`) is `none` or `quit_app`; `sleep` and `shutdown` are words of the vocabulary that no engine serves before Phase 12 (D98), and a schedule that names one is refused as `unsupported`. **A window is a window:** a stop that is the same time as its start is refused, and so is a stop before the start of a schedule that fires once (`bad_request`); a stop before the start of one that fires again spans midnight.
- **A value is taken away by name,** as everywhere in this protocol: `clear` of `queues.update` takes `speed_limit`; of `schedules.update` `stop`, `speed_limit` and `mode`; of `categories.update` `folder`, `name_rule` and `conflict_policy`. A field that is left out, or `null`, says nothing.
- **`limits.set` is not a word** (D99): the three limits are set where what they belong to is set.
- **Shown by test** (`crates/ipc-protocol/tests/wire_format.rs`, `download_messages.rs`, `settings_messages.rs`; `crates/service-host/tests/host.rs`, `src/downloads/rows.rs`; `apps/desktop/src/bridge/engine.test.ts`): every word above pinned to the character in both directions; the limits by what is refused one beyond each; every method judged for its parameters before anything else, and the handshake listing the capabilities it serves (until 6G, the one method not served yet refused as `unsupported` by a host of this build, after the handshake); the row of a download saying its queue, its place and its category; and the page's fake engine serving the queues, the schedules, the categories and the checksum file as the engine does, and refusing a word as an engine of an earlier build does where a test says so.

### 1.13 The queues, as served since subphase 6B

Served by the download service since subphase 6B (`phase-6-plan.md` §4.2 and §4.5; `roadmap.md`, D103 and D104; `crates/service-host/src/downloads/queue_commands.rs`, `queues.rs`, `chooser.rs`, `waiting.rs`). The capability `queues` is listed.

| Method | What it does |
|---|---|
| `queues.list` | Every queue, the default first and then in the order they were made, each with its record and its counts (`waiting`: `queued`; `active`: at work; `all`), counted in the record as one moment |
| `queues.create` | A queue with a name no other has (`conflict` otherwise); priority `normal`, `max_active` 5, enabled and running unless the request says otherwise. Answers with the queue, and `queue.added` follows |
| `queues.update` | The name, the priority, the ceiling, the limit (`clear` takes it away) and `enabled` of one queue; the default queue cannot be disabled (`conflict`). A ceiling that rises gives free places at once; a queue that is disabled holds its downloads back from then on, and those at work give their places back as a stop does. `queue.updated` follows |
| `queues.delete` | The queue goes; `move_to` says where its downloads go, to the end of that queue in their order, and without it a queue that holds downloads is refused (`conflict`, with the count); the default queue is never removed. `queue.removed` follows, a `download.updated` for each row moved (as far as they are read back, see below), and `queue.updated` for the queue they went to |
| `queues.reorder` | `ids`: the downloads named stand at the head in that order, the rest behind them in the order they had, each of them in the queue (`bad_request` otherwise); or `move`: one download to a place, counted from 0 and no further than the last, the others closing ranks. `download.updated` for each row whose place changed, as far as they are read back |
| `queues.start`, `queues.stop` | The one word of each queue named; a queue that is where the command leads already is taken. A stop takes the queue's downloads at work out of their places: each is `queued` again with what it holds, first in the queue's line, and a start takes them up first. `queue.updated` for each queue whose word changed |

- **A free place** goes by D103: a queue whose next download has a file that is only to be finished first; then, where the whole allows two or more, every running queue that waits gets one place before any gets a second; then the higher priority; among one priority the queue that got a place the longest ago. A queue's own ceiling holds beside the mode's and the user's. Within a queue, by the download's priority and then by position (`crates/service-host/src/downloads/chooser.rs`, a pure function under a property test).
- **A queue that is idle** (`running` false, or disabled) keeps its waiting downloads: they stay `queued`, and their rows say `held_by_queue: true`. A download the user starts by hand, with `downloads.start` or `downloads.resume`, runs all the same, before the rest of its queue whatever its priority and within the ceilings; its row says nothing of being held. **A stop of the queue, or disabling it, takes that word back** (D110, since 6G): the downloads the user had started by hand and that still wait stand among those of their priority again and are held with the rest, so that the place a stop frees goes to nobody of the queue; the user who wants one of them to run anyway starts it by hand once more. A download that is added into an idle queue, answered with `downloads.resolve`, or given a new address, waits for the queue like any other (D104).
- **`downloads.update` with `queue`** moves one download to the end of the queue named, at any time: a download that waits goes to the other queue's line, one at work keeps its place, which is counted for the other queue from then on. The row answered says the new queue and place; `queue.updated` follows for both queues, since their counts changed.
- **What a write of the places tells.** A move to the top of a long queue changes the place of every download behind it; the rows of the first 1,000 that changed are read back and told as `download.updated`, and the rest are on record as they are. Where more changed than were told, `queue.updated` for the queue follows, so that whoever shows it reads the list again (`storage::ROWS_READ_BACK`).
- **After a start** the queues are as they were: queues that were running run, idle ones hold what they held, and what was at work asks first within its queue (`line_of_a_start`).
- **Shown by test** (`crates/service-host/tests/downloads.rs`, the four tests of the queues; `src/downloads/queues.rs`, `chooser.rs`, `waiting.rs`): places by the queues' priority before the downloads' own; turns and the floor among queues of one priority, each within its ceiling; a stop with a download at work, which stands first when the queue is started again and finishes its file without fetching the saved part again, and with one started by hand waiting, which the stop holds back; a start by hand in an idle queue; removal with `move_to`; a reorder told row by row; and the queues after a restart.

### 1.14 The limits, as served since subphase 6C

Served since subphase 6C (`phase-6-plan.md` §4.4; `download-engine.md` §14; `roadmap.md`, D105). The capability `limits` is listed. Three limits on bytes a second, each between 8 KiB and 2⁴⁰ a second, and the lowest that applies to a download holds for it:

| Limit | Set by | Said by |
|---|---|---|
| For everything | `settings.set` with `engine.speed_limit`, taken away by `clear`; read at a start | `settings.get` and `settings.changed` as the setting; `engine.info` as `speed_limit`, the one in force |
| Of a queue | `queues.create` and `queues.update` with `speed_limit`, taken away by `clear` | The queue's row |
| Of a download | `downloads.add` and `downloads.add_batch` with `speed_limit` among the options; `downloads.update` with `speed_limit`, taken away by `clear` | The download's row, where it has one |

- **Each holds from the next piece its connections read,** whether the download is at work or not: the engine's for every download at once, a queue's for every download of the queue, a download's for itself. A download that moves to another queue is under the other queue's limit from then on; one whose queue goes with `move_to` likewise.
- **Nothing is reserved and nothing waits while no limit is set:** a transfer under none costs what it cost before this subphase, and the engine holds no task and no timer for a limit (`download-engine.md` §14).
- **Under a limit that is the slow side,** a download comes down to as few connections as serve the limit: the controller sheds what the limit does not use.
- **Shown by test** (`crates/download-engine/src/limiter.rs`, a property test of the bucket; `tests/engine/limits.rs`, six transfers; `crates/service-host/tests/downloads.rs`, two tests of the limits; `tests/host.rs`): the bucket never passes more than the rate plus a burst in any window; a download under a limit of its own on one and on eight connections, within a burst of the limit at its fastest; the engine's limit for two downloads together, and none for a third after it is taken away; the lowest of the three holding; a limit changed in the middle holding from the next piece; a transfer under no limit waiting for nothing; the controller shedding under a limit; the setting in force at a start and said by `engine.info`; a queue's and a download's limit, set and taken away while the download is at work. Measured as M1 and M2 (D105).

### 1.15 The schedules, as served since subphase 6D

Served since subphase 6D (`phase-6-plan.md` §4.3; `roadmap.md`, D102 and D106; `crates/service-host/src/schedules/`, which alone names `jiff`, and `src/downloads/schedule_commands.rs`). The capability `scheduler` is listed.

| Method | What it does |
|---|---|
| `schedules.list` | Every schedule, in the order they were made, each with its record, when its start and its stop last fired, and `next_start` and `next_stop`: the next moments of its start and its stop as instants (milliseconds since 1970), computed with the zone the machine is in now; left out of a schedule that is disabled, and of one that fires once and has |
| `schedules.create` | A schedule as the request says it, enabled unless it says not; `on_complete` `none` unless it says `quit_app`. What is due of it is judged at once: a start inside its window fires before the answer. Refused: a queue that is not there (`not_found`), a schedule that fires once at a moment that has passed (`bad_request`), `sleep` and `shutdown` (`unsupported`). `schedule.added` follows, and `schedule.fired` where it fired |
| `schedules.update` | What is to change of one schedule; `clear` takes the stop, the limit or the mode away; a time is held against the other on record as at creation. What is due after the change is judged at once; a hold the change takes away (the schedule disabled, its window moved) goes at once. `schedule.updated` follows |
| `schedules.delete` | The schedule goes, with its hold if its window was open. `schedule.removed` follows |

**The judgement.** A schedule is judged by its record and the clock on the wall whenever something changes and at the end of every slice of its timer: the occurrence that began last is the one that counts. Its **start is due** while the window of that occurrence is open and `last_start_fired_at` is before the occurrence's start: at the moment, a minute late, two hours late after a sleep or a restart, all the same. Its **stop is due** when the window has ended, the start had fired for it and the stop has not: at the moment, or at the next start of the engine if the window ended while it was not running, so that no hold outlives its window. An occurrence whose window passed with its start unfired is **skipped**, once, with a line in the log; not so an occurrence whose window had ended before the schedule was made, or before its times were last changed, in this run of the engine: that one was never the schedule's, and nothing is said of it (since 6G, D112; the record holds no moment of writing, so a schedule made and left before its first occurrence, with the engine started again in between, may have the occurrence before its making called skipped once at that start). A **window without a stop** is open from its start until the queues it names have nothing left to do (nobody in their lines, held back or not, and none of their downloads at work), and ends then; the end is written as the stop's firing (`last_stop_fired_at`).

**What fires does** (`schedule.fired`, under the topic `queues`):

| `what` | What happened | `in_force` | `on_complete` |
|---|---|---|---|
| `start` | The queues of the schedule run, as `queues.start` runs them (`queue.updated` for each whose word changed); what the start holds is in force from here on | What holds now | Left out |
| `stop` | The queues are idle, as `queues.stop` makes them (their downloads at work give their places back); the hold of the schedule goes | What holds now, or left out where the settings alone hold | Left out |
| `completed` | The window ended with nothing left for the queues to do: a window without a stop, when its queues emptied; a window with a stop, at its stop if nothing was left then (it follows the `stop` event). The hold goes | As for `stop` | The schedule's: `none` or `quit_app` |

- **The holds.** What a start holds, a limit on bytes a second for everything and a mode, is in force beside the settings and written into none of them: `settings.get` and `settings.changed` say what the user set and, as `in_force`, what holds in its place and which schedule holds it; `engine.info` says the mode and the limit in force; `engine.mode_changed` is sent when the mode in force changes, by a schedule as by a setting, and `engine.set_mode` answers with the mode in force. A setting the user changes while a schedule holds its counterpart is written and said as the user's, and holds when the window ends. Two open windows: the one that started last holds its limit and its mode where it holds them, and the other's for what it does not; when a window ends the windows before it hold again, and when the last ends the settings hold alone. The holds are read from the record whenever anything of the schedules changes, so that a start of the engine inside a window puts the hold in force again, and a schedule disabled, changed or removed in the middle of its window lets its hold go.
- **The clock** is the wall clock in the zone the machine is in, read from the system (D102; `jiff` keeps it for five minutes, so a machine whose zone changes is evaluated in the new zone within five minutes and a slice). A time the clock skips, because it was put forward over it, fires at the first instant after the skipped hour (02:30 on the day the clock goes from 02:00 to 03:00 fires at 03:00, and at 02:30 the next day); a time the clock shows twice fires once, at the first, and a stop between the two is the first too; a day the calendar skipped as a whole (Samoa, 2011-12-30) has no occurrence. A stop before its start, on the clock, is on the next day.
- **The timer** is one sleep towards the earliest moment of interest of any enabled schedule, in slices of at most sixty seconds, after each of which the wall clock is read again (`download-engine.md` §17): a machine that slept across a start wakes to find the start due, and fires it if the window is still open. With no schedule enabled there is no timer at all; with one there is one (`crates/service-host/src/downloads/schedule_tests.rs`, the timer inventory of the service: M3).
- **A schedule that fires once** is disabled when its window has ended, or when its one occurrence passed unfired; `next_start` is left out from then on.
- **A queue that goes** goes out of every schedule that named it; a schedule left with no queue is disabled and says so (`schedule.updated`), and a line in the log says why.
- **`quit_app`** is the shell's to do (D106): on `completed` with `on_complete` `quit_app` the desktop program quits as `--quit` quits with nothing at work, and asks nobody; the question of D93 is for the user's hand on the window. Downloads at work in other queues are ended in order by the engine's shutdown, as by any quit, and go on at the next start; the engine's log counts them (`at_work_in_other_queues`). The harness `dlm-engine serve` says the event and quits nothing.
- **Shown by test** (`crates/service-host/src/schedules/day.rs` and `mod.rs`, on the zones of Decision F: Europe/Berlin, America/New_York, Asia/Kolkata, Pacific/Apia; `src/downloads/schedule_tests.rs`, on a clock of the tests' own; `tests/downloads.rs`, by the clock of the machine; `tests/host.rs`; `xtask/src/killloop/service.rs`, round H): the skipped hour, the doubled hour, the window across midnight, the skipped day; a start found inside its window at creation, after a restart and two hours late, fired once; a stop found due after a restart; a start whose window passed, skipped, and one whose window had passed before the schedule was made or changed, not; two holds at once and the order they let go in; a setting changed under a hold; a window without a stop ending when its queue emptied, and `completed` with `quit_app`; a schedule that fires once disabled when done, and when skipped; the timer waking in a slice of two seconds, and absent without a schedule; the refusals; a queue removed from under a schedule; and the kill loop with a schedule on record through four kills.

### 1.16 The categories, as served since subphase 6E

Served since subphase 6E (`phase-6-plan.md` §4.6; `roadmap.md`, D100 and D107; `crates/service-host/src/downloads/categories.rs`, the decision in `adding.rs` and `commands.rs`). The capability `categories` is listed.

| Method | What it does |
|---|---|
| `categories.list` | Every category, in their order (`sort_order`, then the order they were made), each with its record |
| `categories.create` | A category with a name no other has (`conflict` otherwise), its endings, its kinds, a folder (absolute and there, as a folder of the settings is held: `path_invalid` otherwise), a rule for the name and a policy for a file of the same name, each where the request gives one; after every category there is unless `sort_order` says where. An ending another category names is refused (`conflict`, naming that category): an ending belongs to one. Answers with the category; `category.added` follows |
| `categories.update` | What is to change of one category; a list of endings or of kinds replaces the list; `clear` takes the folder, the rule or the policy away. A category that came with the program can be changed like any other. `category.updated` follows |
| `categories.delete` | The category goes, and its downloads are of none from then on, their folders and files as they are (`category.removed`). One that came with the program stays (`conflict`) |

- **Six categories come with the program:** Documents, Video, Audio, Images, Archives and Programs, with the endings and the kinds of `phase-6-plan.md` §4.6, none with a folder, a rule or a policy, so that a fresh program puts every file where it put them before. They are put on record by the first start of an engine that finds none of them, numbered 1 to 6 in that order on a fresh database, and are `is_builtin`.
- **A download is sorted into its category when it is added,** and nothing is moved after the first byte (D100). The category is the one the options name (`category`; `not_found` where there is none); else the one the ending of the name the download will have belongs to, the request's `file_name` before the name its address ends with, the ending read in lowercase after the last dot; else none. A download added without the dialog asking its server is sorted by its ending alone: the kind the server states is read by the probe, for the dialog. **With the category come three things the request may leave to it:** its folder, where the request names none (the order is the request's own folder, the category's, the settings'; a download that has none of the three is refused as `path_invalid`, the whole request where none of its downloads could have one); the name its rule makes, where the request names none; and its policy for a file of the same name, where the request names none (`ask` where the category names none either). The row says `category`, where the download has one.
- **The rule for a name** is a text with `{name}` (the name the download would have had: the one its address ends with, as a file can be called), `{stem}` and `{ext}` (its two parts, by its last dot), `{host}` (the host of the address) and `{date}` (the day the download is added, `YYYY-MM-DD`, by the clock and the zone of the machine). What it makes goes through the engine's rules for a name as a user's name does (`download-engine.md` §4.3): a separator of paths in it becomes `_`, and so on. A rule that makes nothing a file can be called, and a rule for an address whose path ends in a slash, leave the name as it would have been: the download's first answer names the file. The rule applies at the moment of adding, and never to a file that is on the disk.
- **`downloads.probe` says the category** the file would be sorted into: by the ending of the name the download would get, else by the kind the server states (a whole kind, or its beginning up to the slash, as the category's `mime_prefixes` have it), else none. The dialog shows it with the category's folder, and the user may choose another; what the dialog chooses goes into the request as `category`.
- **`downloads.update` with `category`** gives a download another category, or `clear` takes it away, at any time, at work or at rest. The folder of the new category follows only while nothing of the file is on the disk (no partial file, nothing downloaded), the download is not at work and not complete, and the request names no folder of its own; otherwise the category changes and the folder stays. A category taken away leaves the folder as it is.
- **`downloads.list` with `category`** lists the downloads of that category, beside its states, its text and its queue.
- **Shown by test** (`crates/service-host/src/downloads/categories.rs` and `adding.rs`, the decision and the rule; `tests/downloads.rs`, one test through the front door; `tests/host.rs`; `crates/storage/src/queue_tests.rs`; `apps/desktop/src/bridge/engine.test.ts`): the six on record, each ending once among them, and still six after a restart; a category of the user's with a folder, a rule and a policy; a download sorted by the ending of its address, by the name the request gives it, by the category the request names, and by nothing; the folder and the name the category gives, and the file landing under them; the probe's category; a list by category; a change of category with the folder following and with it staying, and a category taken away; a category changed and removed, its downloads of none and their files where they were; the refusals: a category that is not there, an ending another has, one that came with the program removed.

### 1.17 The checksum file, as served since subphase 6G

Served since subphase 6G (`phase-6-plan.md` §4.7; `roadmap.md`, D85 and D108, point 2; `crates/download-engine/src/inspect.rs`, `fetch_text`; `crates/service-host/src/downloads/adding.rs`, `fetch_checksum`). No capability is listed for it: it is a method of `downloads`, for the role `ui`, as `downloads.probe` is.

| Method | What it does |
|---|---|
| `downloads.fetch_checksum` | The text of the checksum file at `url`, whole, as `text`: one `GET` by the rules of a download's first request (`download-engine.md` §4.2), through the way in force, the proxy and its sign-in included, redirects followed, a user and a password in the address sent to the server and recorded nowhere. Answered beside everything else, as the preflight is: a request that comes after it is not kept waiting for a server |

- **The text is held to 64 KiB** (`limits::CHECKSUM_TEXT_BYTES`, the length `checksum_text` of a download may have): a length the server states beyond it is refused before a byte of the body is read, and a body that goes on beyond it is refused where it does, the connection let go of with the rest (`size_limit`, "the checksum file is longer than the text of one may be: … bytes were seen"). The body is read in pieces of 8 KiB and is held in memory and nowhere else.
- **What is no text is refused as what arrived** (`http_error`): an answer that is not UTF-8 ("the answer is no text: it is not UTF-8, and a checksum file is"), and one with a NUL byte in it ("… it holds a NUL byte, and a checksum file does not"). A text that holds no digest is no refusal of the fetch: that is for the download added with it to say (§1.9, `checksum_text`).
- **What the server refuses is said in the code a download would stop with** (`http_404`, `http_403`, `auth_required` and the rest of `download-engine.md` §4.2), and an address the engine does not take is refused as `url_invalid` before anything is connected to; the proxy's refusals as for a preflight.
- **Nothing is put on record, nothing is written to the disk, and the text is kept nowhere** but in the answer: the dialog puts it into its field, and the download it adds carries it as `checksum_text`, from which the engine keeps the digest of the file's line alone (§1.9).
- **Shown by test** (`crates/service-host/tests/downloads.rs`, `a_checksum_file_is_fetched_for_the_dialog_whole_or_refused_and_nothing_is_put_on_record` and the test of the proxy named in the settings; `tests/host.rs`; `apps/desktop/src/bridge/engine.test.ts`, `src/add/sorting.test.tsx`): the text fetched whole from where a redirect led, and a download added with it verified against it; a text of 65,536 bytes taken and one of 65,537 refused, stated and unstated (in chunks); an answer that is not UTF-8 and one with a NUL byte refused; a file the server has not; an address of another scheme; every fetch one `GET` without a range; nothing on record, no file, nobody told; the fetch passing through the proxy the settings name; a comment of the text in no file of the application and in no line of the log afterwards; and the dialog putting the text into its field with its length said, and saying the engine's words where it has no file or does not serve the word.

### 1.18 The command-line client: `packetloom-cli`, as built in subphase 7C

Built in subphase 7C of Phase 7 (`apps/cli`; `phase-7-plan.md` §4.5; `roadmap.md`, D52 and D124). `packetloom-cli` is a client of the main door of the endpoint (section 1.2) with the role `cli` (section 1.5), as the desktop shell is one with the role `ui`: one command is one session, in which it shakes hands, sends the one request the command stands for (two for `status`), writes the answer and ends. It starts no engine: where nothing serves the endpoint it says so and ends with `2`. It reads nothing but its arguments and, for `add -`, its standard input, which is read before the session is opened. The events the engine sends a session are passed over; nothing is subscribed to.

| Command | Request | What is written |
|---|---|---|
| `status` | `engine.info`, with what the handshake answered | The engine's version and protocol, its mode and the limit in force, its capabilities and its folders; `--json`: `{"hello": HelloResult, "info": EngineInfo}` |
| `list [--state <state>]... [--queue <id>] [--text <text>] [--offset <n>] [--length <n>]` | `downloads.list` (`length` 100 unless told, at most 500) | A table of the rows, number, state, bytes on the disk, size and name, and `<shown> of <matching> matching`; `--json`: `ListResult` |
| `add <url>... [--folder <folder>] [--name <file name>] [--queue <id>] [--paused]`, or `add -` for the addresses on the standard input, one a line | `downloads.add` for one address, `downloads.add_batch` for several (at most 1,000) | One line an address: `added`, `accepted` or `refused` with the reason; `--json`: `DownloadSummary` or `AddBatchResult` |
| `start`, `pause`, `resume`, `stop <id>...`; `remove <id>... [--delete-file]` | `downloads.start`, `.pause`, `.resume`, `.stop`; `downloads.remove` with `delete_file` as said or `false` | What was accepted, by number, and each refusal with its reason; `--json`: `IdsResult` |
| `settings get`; `settings set <json>` | `settings.get`; `settings.set` with the object as the patch | The settings, as JSON laid out for a person; `--json`: in one line |
| `queues list`; `queues start`, `queues stop <id>...` | `queues.list`; `queues.start`, `queues.stop` | A table of the queues with their counts; what was accepted and refused; `--json`: `QueuesResult`, `IdsResult` |
| `shutdown [--when-idle]` | `engine.shutdown` with `pause_all`, or `when_idle` | A sentence; `--json`: `ShutdownResult`. Either way the command returns as soon as the engine has taken the request: with `--when-idle` the engine goes on until nothing is at work and nothing waits for a place, and ends then whatever sessions are connected and whatever schedules are enabled (section 1.9) |
| `request <method> [<json>]` | That request, with the JSON as its parameters | The result as JSON laid out for a person; `--json`: in one line |

`--folders <folder>` names the endpoint by the folder of a run that keeps to one, as the shell was given it, so that a script reaches the engine of its run and never the user's (section 1.2); `--json` writes the engine's answer in one line, and a refusal as `{"error": ErrorBody}` on the standard output. Without `--json` a refusal goes to the standard error as `packetloom-cli: <message> (<code>)`. The exit code is `0` when the engine answered, `1` when the request was refused, by the engine or by the client before it was sent (a mistake in the command line is said with the usage; a command for many downloads or queues of which every one was refused counts as refused, and a batch in which every address was), and `2` when no engine serves the endpoint or the engine went before it answered.

**What was tried.** The client's tests (`apps/cli/tests/cli.rs`) run it as the program runs it, against an engine served at the doors the client names for the test's folder: `status` as text and as JSON; one address added and three from the input, with the one on record refused by itself; the exit codes of a batch and of a command for many where every one is refused; the list with its filters and its window; `stop`, `pause`, `remove`; the settings read and changed and a change refused; the queues listed, stopped and started; `request` with a method of the protocol and with none; a run against doors nothing serves; `shutdown`, after which the engine has ended in order; and the mistakes of the command line, `--help` and `--version`, which reach for no engine. The first run of the end-to-end script asks the built client, against the engine the shell started beside itself, for `status` and for the count of the paused downloads.

### 1.19 The words of the bridge, as served since subphase 7D

Built in subphase 7D of Phase 7 (`phase-7-plan.md` §4.7; `roadmap.md`, D118, D121 and D125); since subphase 7F a capture is answered by the engine's own first request (D126, point 11, and D127). Protocol version 1 stays: three methods for the role `browser` alone, one event, two settings, one optional field of a row, and the capability `browser`, which the handshake lists since this subphase. The role `browser` can shake hands and speak these three words, and nothing else of the protocol (section 1.5); the main door refuses the role, and the browser's door gives it and no other (section 1.2).

| Word | Role | Parameters | Answer |
|---|---|---|---|
| `bridge.capture` | `browser` | `browser`: `chrome`, `edge`, `brave`, `firefox` or `other`; `item`: `url` (http or https, at most 16 KiB), `final_url`, `referrer`, `filename` (1 to 255 bytes, no separator of a path, not `.` or `..`), `mime` (at most 255 bytes), `size`, `incognito` (required); since Phase 8 `cookies` and `user_agent`, the browser's session (section 2.2). No other field | `CaptureResult`: `accepted`, and `download_id` of the download on record, said once the engine's own first request has shown the file; or `reason` and, for `address_refused`, `message` |
| `bridge.add_urls` | `browser` | `browser`; `urls`: 1 to 1,000 addresses of http or https; `page`, an address | `AddUrlsResult`: `accepted`, or `reason: "no_window"` |
| `bridge.status` | `browser` | none | `BridgeStatus`: `enabled`, and `rules` as `browser.rules` |

**A capture** is a download the browser hands over, put on record as `downloads.add` puts one for the role `browser` (section 1.16: the folder, the category and the name by the rules of Phase 6, with the name the browser determined as a name the user typed and the page the download was started from as the referrer), in the default queue and not paused. The engine judges it by the rules it holds, in this order, and refuses with the first reason that applies: `capture_disabled` when `browser.enabled` is off; `private_window` when `item.incognito` is true and `browser.rules.private_windows` is off; `excluded_by_rules` when the host of the address is one of `excluded_sites` or below one, when `file_types` names kinds and the ending of the name (the browser's name, or else the last segment of the path) is not among them, or when `min_size` is set and the size the browser states is below it; `address_refused`, with the engine's words in `message`, when the engine would not add the address (section 1.9: no folder for downloads, an address the rules refuse) or when its own first request does not show the file (below). An address that is on record already is answered `already_on_record` with `download_id` naming the download, unless that download has failed: a failed one is added again, as the user tries again in the browser (`again`, section 1.16). The size and the kind the browser states serve the rules and the judgement of the first answer, and are not kept: the engine's first request determines them. The extension reads the same rules with `bridge.status` and applies them before it asks, so that a refusal is the exception; the engine applies them again, since nothing the bridge brings is taken as judged.

**A capture is answered by the engine's own first request** (since subphase 7F; `roadmap.md`, D126, point 11, and D127). The browser lets go of its download on the word `accepted`, so the word is not said for a download the engine may not be able to fetch: one behind a login the engine has no session for, one a form's POST began, an address that worked once. A capture that is past the rules is put on record and given a place as any download, and its answer waits for what its server says to the engine's first request, which is the first request of the transfer itself: no request is made beside it, and none is made twice.

- **Taken** (`accepted: true`, `download_id`): the first valid answer is one of success (`200`, or `206` for the first piece of a file asked for in pieces) and shows the file the browser described. Two things are held against what the browser stated. *The size*, where both state one above nothing and the two differ, refuses; for a piece, the engine's size is the whole the server states (`Content-Range`), never the piece. A kind that servers compress on the way to a browser (`text/*`, `+xml`, `+json`, JSON, XML, JavaScript, WebAssembly, RTF, the uncompressed fonts and images) is not held to its size, since the browser's size is then that of what travelled; where the engine's own answer is compressed it states no size, and nothing is compared. *The kind*: a page (`text/html`, `application/xhtml+xml`) where the browser was not itself downloading a page (it named another kind, or named none and the name does not end in `.html`, `.htm` or `.xhtml`) is the page of a login or of an error sent with a status of success, and refuses. A redirect is followed under the engine's rules for addresses and for credentials, as for any download (`security.md` §4), and what is judged is the answer at its end.
- **Left to the browser** (`accepted: false`, `reason: "address_refused"`, the engine's words in `message`, no `download_id`): the first answer shows something else; the server refuses (`401`, `403`, `404`, `405` and every other status that is no success); the first attempt fails; the download comes to rest before an answer, with a question for the user among the reasons (an address of the machine itself or of the local network, which a download that was handed over reaches only on the user's word, unless the user's rule `browser.rules.local_network` has given it for every capture); or no answer has come within **1,050 ms** of the capture reaching the engine, a server that is slow and a place that is not free among the reasons (the ceiling of downloads at work is reached, the queue is stopped, a schedule holds it). The extension waits 1,500 ms for the bridge (section 2.2); the 450 ms between are for the browser to start the bridge and for the answer to travel, so that a capture that is answered is answered in time for the browser to act on it, and a download is not fetched by both.
- **Nothing stays of a capture that is left.** The download is stopped under its request and taken off the record with what it left on the disk: no row, no partial file, no empty file. And nobody was told that it came: `download.added` is published when the capture is taken and not before, with the row as it is by then (at work, past its place in the line), and every event and every number of the download is withheld until then. While a capture waits, `downloads.list` leaves its download out and `downloads.get` answers `not_found` for it, so that no window shows a row that may be gone a moment later; `downloads.counts` and the counts of its queue, which are counted in the indexes, hold it for that moment. Of a capture that is left one event is published, `download.removed`, when its record is gone: whoever follows the downloads reads the counts again on it, and a client that read nothing meanwhile is shown nothing by it.
- **A file of the same name.** Where neither the request nor the category says what becomes of one, a capture takes the next free name (`rename`), as the browser would have: `ask`, the default of a download the user adds, would halt the download before its first request and leave every capture of a name that is taken to the browser. A category that says `skip` leaves it to the browser.
- **An engine that ends** while a capture waits answers it as left, and takes the download off the record as it ends. One that is killed in that second leaves a queued record nobody was told of, which the next start takes up as any download; the browser, unanswered, has kept its own. Of the cases in which a download is fetched by both, this is the one that is left.

For an address that serves its file once (a single-use token in a `GET`), the browser and the engine both ask: the browser has asked by the time it hands the download over, and the engine asks to find out whether it is given the file. The engine's question is the transfer itself; where it is refused, the browser's download is the one that stays, and it began before. A separate question before the transfer would have been a third request, and was not built.

**The links** of `bridge.add_urls` are no downloads: nothing is put on record. The router hands them to the shell as the event `browser.urls_offered` where a session of the role `ui` follows the topic `browser`, for the window's dialog of many addresses, and answers `accepted: true`; with nobody following it answers `accepted: false, reason: "no_window"`, and the browser keeps them (D118). Until subphase 7F the shell follows the topic in no run of the product, and every offer is answered `no_window`.

**Where a download came from** is on its record: `origin`, an optional field of `DownloadSummary` (and so of the detail), `{"kind": "browser", "browser": "edge"}` for one captured through the bridge, absent for one the user added. The storage keeps it in the column `browser` of `downloads`, which migration 8 adds (`database.md` §3.6).

**The settings** are `browser`, an optional object of `Settings` and of `SettingsPatch` (section 1.11): `enabled` (default `true`) and `rules`, which is `file_types` (endings without their dot, lower case, letters and digits, at most 32 bytes each, at most 64; a list of none captures every kind), `min_size` (bytes, optional), `excluded_sites` (host names of at most 253 bytes, at most 256), `private_windows` (default `false`, D121) and `local_network` (default `false`, since subphase 7F; D127). The last is no rule the extension applies: it says whether a capture reaches the machine itself and the local network without the question a download that was handed over is otherwise asked (`security.md` §4). Off, such a capture is left to the browser, since nobody can answer a question in the second a capture has; on, the user has answered it for every download the browser itself began, and the record of such a download says so as it does after the answer (`allow_private`). A patch is judged whole: a rule beyond its limit refuses the patch with `bad_request` naming the field. The storage keeps the two rows `browser.enabled` and `browser.rules`.

**The event** `browser.urls_offered`, of the topic `browser`, for the role `ui`: `UrlsOffered` is `browser`, `urls` and `page`, as the bridge sent them after its own validation (section 2.3).

**What was tried.** The front-door tests of `service-host` (`tests/host.rs`) hold the three words to the handshake, the role and their parameters, read the status as the rules, and take a capture through every refusal of the rules, and through the engine's own for an address of the machine itself; and the links offered to a session that follows and kept from one that does not. The tests of the service against a server (`tests/downloads.rs`, since 7F) take a capture through its first answer: one that is taken, heard of first as `download.added` with its name, its folder, its referrer and its origin, fetched in its pieces with each asked for once, and the second capture of the address answered with the first's number; seven that are left (`401`, `403`, `404`, `405`, the page of a sign-on, a redirect to it, a file of another size), each asked once, with no record, no file, no partial file and no count after it, nor after a restart, and with `download.removed` as the one event; a server whose answer takes three seconds, left at 1,050 ms and before 1,450 ms, whose download a list and a look leave out while the capture waits; a place that is not free, with the server never asked; a name that is taken, with the next free one; and an engine that ends while a capture waits. The judgement of the first answer has tests of its own beside it (`downloads/bridge.rs`). The endpoint's tests hold the browser's door to its role, its rate across connections (section 2.3) and its count of clients without a handshake (`security.md` §6).

### 1.20 The registration with the browsers, as served since subphase 7F

Built in subphase 7F of Phase 7 (`phase-7-plan.md` §4.9 and §16; `roadmap.md`, D128). Protocol version 1 stays: three methods for the roles `ui` and `cli`, under the capability `browser`. The plan had placed what the page reads in `engine.info` and `settings.get` (`browser.registered`); as built it is a method of its own, since it is the state of the system and no setting, and another program can change it.

| Word | Parameters | Answer |
|---|---|---|
| `browsers.list` | none | `BrowsersResult` |
| `browsers.register` | `browser`: `chrome`, `edge`, `brave` or `firefox` | `BrowsersResult`, as the browsers stand after it |
| `browsers.unregister` | the same | the same |

`BrowsersResult` is `browsers`, one `BrowserRegistration` for each of the four in that order; `bridge`, the path of the program a browser is told to start, which is `packetloom-bridge` beside the engine's own program; `bridge_found`, whether that program is there; and `extensions`, the folder of the extension's unpacked packages where this copy of the application has one beside it. `BrowserRegistration` is `browser`; `installed`, whether a sign of the browser was found for the user who runs the engine (its program in one of the folders for programs, or its folder of the user's data; on Linux and macOS its own folder below the user's configuration); `registered`, whether the browser is told of this copy's bridge; and `other`, the path the browser is told of where that is not this copy's, as after another copy of the application registered itself or this one was moved.

**A registration** is a manifest and the place where the browser looks for it (`security.md` §7). The manifest is a file of JSON that names the host (`in.moneygoyal.packetloom`), the bridge by its whole path, the type `stdio`, and who may start it: `allowed_origins` with the origin of the extension for Chrome, Edge and Brave, `allowed_extensions` with the id of the add-on for Firefox, the same the bridge itself was built for (section 2.4). On Windows it is written to `browsers/<browser>.json` in the application's data folder, and its path is the unnamed value of `HKEY_CURRENT_USER\Software\<vendor>\NativeMessagingHosts\in.moneygoyal.packetloom`, with `Google\Chrome`, `Microsoft\Edge` or `Mozilla` for the vendor. Brave reads Google Chrome's key on Windows and not its own (Brave 158 finds no host under `BraveSoftware\Brave-Browser`; `roadmap.md`, D129): the two share the key and the manifest `chrome.json`, so that registering or removing one registers or removes both, and the list says the same of both. On Linux and macOS the manifest itself is written into the browser's folder for the manifests of the user's hosts. Everything is the user's own: nothing is written to the machine's hive or to a folder of the system, and nothing for another user.

`browsers.register` is refused with `conflict`, and writes nothing, where the bridge is not beside the application, where no sign of the browser is found (so that no key and no folder of a vendor is made that was not there), and by an engine that was started without a bridge to register (the harness; such an engine lists no browser). Registering twice is registering once, and registering over another copy's registration takes it over. `browsers.unregister` removes the key, whoever wrote it, and this copy's manifest, and the folder `browsers` when it holds nothing else; removing what is not there is no failure. The key `NativeMessagingHosts` above the host's own stays, empty or not: other programs register their hosts below it, and it may have been there before (on this machine Edge's was, empty). `other` as a browser is refused with `bad_request`. No event tells of a registration: the page reads the list when it is opened and after each of its own requests.

**What was tried.** The sixth run of the end-to-end tests (`scripts/desktop-e2e-browsers.ps1`) registers the bridge from the Browsers page with each browser of the machine and removes it, with the keys of the hive read before and after, and drives Edge and Brave through the extension (`architecture.md` §9.7). The front-door tests of `service-host` take the three words through the roles, an engine without a bridge, the four browsers with none there, a registration refused for a browser that is not there and for a bridge that is not there, one made twice and removed, against places of the test's own. The tests of `platform-services` hold the manifest to its fields for each browser, each system to its places, a name of a host that could lead elsewhere to its refusal, and on Windows the registry itself: a registration made, read, taken over from another copy, and removed, with the keys counted before and after, below a key of the tests' own in the user's hive that is removed with them.

### 1.21 The words of Phase 8, as declared in subphase 8A

Declared in subphase 8A of Phase 8 (`phase-8-plan.md` §4.6; `roadmap.md`, D131 to D143), every one pinned to the character by the wire tests and generated into `packages/protocol`, so that the protocol changes once and the rebuilds it costs are paid once. Protocol version 1 stays. **Until the subphase that serves a word, every host answers it with `unsupported`, after its parameters and the role were judged, and lists no capability for it**, as the words of Phase 6 were answered before their subphases (section 1.12): the tools from 8C, under the capability `tools`; the media manager from 8D to 8F, under `media`; the media a browser offers from 8G. The desktop's fake engine refuses them the same way (`apps/desktop/src/test/fakeEngine.ts`, `NOT_SERVED_YET`), so that the pages built against the words find the engine honest.

| Word | Role | Parameters | Answer |
|---|---|---|---|
| `tools.list` | `ui`, `cli` | none | `ToolsResult`: a `ToolState` for each of `yt_dlp`, `js_runtime`, `ffmpeg` and `ffprobe` (found, its path, its version, where it came from, which runtime it is, whether it is older than the floor, the pinned release), the tools folder and its size |
| `tools.install` | the same | `tool`; `version` for a newer release `tools.check` named, else the pin | `ToolsResult`, once the fetch is done; `tools.progress` meanwhile |
| `tools.remove` | the same | `tool`, `version`: a version the program fetched | `ToolsResult` |
| `tools.use_own` | the same | `tool`, `path`: the user's own copy, absolute | `ToolsResult` |
| `tools.check` | the same | `tool` | `ToolCheck`: the latest release the project names, whether it is newer, what is installed |
| `media.probe` | the same | `url` | `MediaProbeResult`: `kind` `single` with a `MediaItem` (title, creator, duration in whole seconds, kind, whether a thumbnail is named, how many chapters, and its `MediaFormat`s: the source's name, the shape `file`, `video_only`, `audio_only` or `pair`, container, resolution, codecs, size and whether it is an estimate, bitrate, whether it would be transferred `native` or `delegated`, a note), or `playlist` with a `PlaylistPreview` |
| `media.enqueue` | the same | `url`; `format` by the source's name, or none for the best file; `audio_only`; and what the Add dialog gives a download: `folder`, `file_name`, `queue`, `category`, `priority`, `speed_limit`, `start_paused` | `DownloadSummary` |
| `media.thumbnail` | the same | `download` or `playlist`, one of the two | `Thumbnail`: `kind` (`jpeg`, `png`, `webp`) and `bytes` as base64 |
| `media.playlist.import` | the same | `url` | `Playlist` |
| `media.playlist.list` | the same | none | `PlaylistsResult` |
| `media.playlist.items` | the same | `id`, `offset`, `length` (at most 500, a window of a list) | `PlaylistItemsResult`: `id`, `total`, the `PlaylistItem`s of the window in the playlist's order, each with its position, address, title, creator, duration, whether selected, its state (`new`, `queued`, `completed`, `failed`, `unavailable`) and its download |
| `media.playlist.select` | the same | `id`, `positions` (at most 5,000; left out for every item), `selected` | `Playlist` |
| `media.playlist.enqueue`, `.refresh` | the same | `id` | `Playlist` |
| `media.playlist.delete` | the same | `id` | `Nothing` |
| `bridge.offer_media` | `browser` | `browser`, `page`, `title` (at most 255 bytes), `urls` (at most 100, each of `http` or `https`) | `AddUrlsResult`: offered to the window, or `no_window` |

`Playlist` is `id`, `url`, `extractor`, `title`, `creator`, the counts `count`, `selected`, `completed`, `failed` and `queued`, `has_thumbnail`, `imported_at` and `refreshed_at`. The events: `tools.progress` (`ToolProgress`: `tool`, `version`, `bytes`, `total`) and `tools.changed` (`ToolsResult`) under the topic `tools`; `media.playlist.updated` (`Playlist`) under `media`; `browser.media_offered` (`MediaOffered`: `browser`, `page`, `title`, `urls`) under `browser`, for the role `ui`. Every limit is held by `ipc-protocol` before anything is done, and a refusal names the field and never its value: a version is 1 to 64 bytes of letters, digits, dots, dashes and underscores; the name of a format 1 to 64 bytes of letters, digits, `_`, `.`, `+`, `/` and `-`, never a dash first, so that no name reaches the tool as an option; a path is held to the length of a folder and holds no control character; an address is one of `http` or `https`.

**Three more things the words of 8A declare.** The row of a download (`DownloadSummary`) gains an optional `media`, a `MediaRow` of at most four fields (`title`, `kind`, `duration`, `resolution`) for a download with metadata, for the Videos and Music views; the origin of a captured download gains an optional `session: true` (section 2.2); and the settings gain a part `media` (`MediaSettings`: `acknowledged`, the moment in milliseconds since 1970 when the user acknowledged the Media page's words, left out until they have; `js_runtime`: `auto`, `deno`, `node` or `quickjs`; `playlist_policy`: `best_file` or `audio_only`), with its patch (`acknowledged: true` records the moment by the engine's clock, `false` takes it back). An engine without the media manager leaves the part out and refuses a patch for it as `unsupported`; an empty patch for it changes nothing. The capabilities `session`, `tools` and `media` are in the vocabulary, and no host lists one before the subphase that earns it. One type of Phase 5A changed its form in Rust and not on the wire: `BatchItem::Added` boxes its row, since the row grew.

**The storage of 8A** is the ninth migration (`database.md` §3.8): `media_metadata`, `playlists` and `playlist_items`, with the queries the subphases to come build on, and three rows of `settings` for the part `media`.

## 2. Native-messaging protocol

As built in subphase 7D of Phase 7 (`crates/browser-bridge`, the program `packetloom-bridge`; `phase-7-plan.md` §4.6; `roadmap.md`, D118 and D125). The extension of subphase 7E speaks it (`apps/browser-extension`; `architecture.md` §9.6): `status`, `capture` and `add_urls`, each as one message with a wait of its own, 1,500 ms for the first two and six seconds for the third; `ping` is the bridge's and is asked by nobody yet.

### 2.1 Transport

Defined by the browsers: the extension calls the native-messaging API; the browser starts the bridge executable and exchanges messages over its standard input and output. Each message is a 32-bit length in the machine's byte order followed by that many bytes of UTF-8 JSON.

The extension uses one-shot messages: the browser starts the bridge for one message, the bridge reads that message, writes one answer and ends. No bridge process stays running between captures. The bridge reads nothing but its arguments, the one message, and the file of a test run beside its own program where there is one (section 2.5); it writes nothing to its output but the one answer. It starts no engine: where nothing serves the engine's browser door, the answer says so, and the browser keeps the download (D118).

The browsers' own limits at the time of writing are 1 MB a message from host to browser and 64 MiB (Chrome, Edge) or 4 GB (Firefox) from browser to host; the bridge applies its own, far lower (section 2.3).

### 2.2 Messages

Every message has `v` (`1`), `id` (a string of 1 to 64 bytes, echoed in the answer, used for nothing else) and `type`, one of four, and the fields of that type and no other: a field the type does not have, a field of another type than its own (a `size` that is a string, a list of links that is one link), an unknown type and an unknown version are refused as `message_invalid`.

| Type | Fields | Purpose |
|---|---|---|
| `ping` | none | Whether the application runs, for the popup |
| `status` | none | Whether capture is enabled in the application, and the rules the extension applies before it asks |
| `capture` | `browser`; `item` | Hand over one browser download |
| `add_urls` | `browser`; `urls`; `page` (optional) | Submit selected or collected links for the window's dialog of many addresses |

`browser` is the browser the extension runs in: `chrome`, `edge`, `brave`, `firefox` or `other`. `item` is the download as the browser knows it: `url`, `final_url`, `referrer`, `filename`, `mime`, `size` and `incognito` (required), as section 1.19 lists them.

```json
{ "v": 1, "id": "b0f1c2", "type": "capture", "browser": "edge",
  "item": { "url": "https://example.org/file.zip", "final_url": "https://cdn.example.org/f/abc",
            "referrer": "https://example.org/downloads", "filename": "file.zip",
            "mime": "application/zip", "size": 73400320, "incognito": false } }
```

Every answer has `v`, `id` (where the message's could be read and was one) and `ok`. `ok: true` means the message was one the bridge took, and the rest of the answer says what became of it; `ok: false` means the bridge refused the message itself, with `reason` and `message` (words that name the field and never its value). To the extension `accepted: false`, `running: false` and every `ok: false` mean the same: leave the download with the browser.

| Type | Answer when the engine answered | Answer without the engine's |
|---|---|---|
| `ping` | `{ "ok": true, "running": true, "version": "<the engine's version>" }` | `{ "ok": true, "running": false, "reason": "app_not_running", "message": … }` |
| `status` | `{ "ok": true, "running": true, "enabled": true, "rules": { … } }` (`BridgeStatus`, section 1.19) | the same as `ping` |
| `capture` | `{ "ok": true, "accepted": true, "download_id": 17 }` or `{ "ok": true, "accepted": false, "reason": "already_on_record", "download_id": 17 }` or with another reason of section 1.19 (`capture_disabled`, `private_window`, `excluded_by_rules`, `address_refused` with `message`) | `{ "ok": true, "accepted": false, "reason": "app_not_running", "message": … }` |
| `add_urls` | `{ "ok": true, "accepted": true }` or `{ "ok": true, "accepted": false, "reason": "no_window" }` | the same as `capture` |

An `accepted: true` of a capture is said once the engine's own first request has shown the file, at most 1,050 ms after the capture reached the engine; a capture that is past the rules and is not taken is answered `address_refused`, with the engine's words in `message` (section 1.19). The words are for a log or a console: the extension keeps the reason and shows that, and keeps neither the words nor an address.

The reasons without the engine's answer: `app_not_running` where nothing serves the browser's door, or the engine went before it answered (`running: false`); `engine_refused` where the engine answered the handshake or the request with a refusal, its words in `message` (an engine of another protocol version, which the bridge leaves as it is, D117); `no_answer` where the engine did not answer within the bridge's patience, five seconds from the connection to the answer (the extension's own wait is shorter, `phase-7-plan.md` §4.11: an answer that comes after it is the engine's all the same, and the extension does not act on it). The last two say `running: true`, since a door was served.

The reasons of the bridge's own refusals (`ok: false`): `message_invalid` (section 2.3: not JSON, no object, not one of the four types, a field the type does not have or of the wrong type, `v` not `1`, an `id` that is none, no link in `add_urls`, a kind or a size beyond its limit), `message_too_large`, `url_invalid`, `name_invalid`, `too_many_urls`, `caller_refused` (section 2.4) and `test_run_invalid` (section 2.5). Where the input ends before a message there is nothing to answer: the bridge writes nothing and ends with `1`; otherwise it ends with `0`, whatever the answer said.

**The browser's session** (Phase 8, subphases 8A and 8B; `phase-8-plan.md` §2.2, §4.1 and §4.2; `roadmap.md`, D132 and D145). Two optional fields of the `item` of a `capture` are in the protocol since 8A and are taken by the bridge program since 8B: `cookies`, a list of records (`name`, `value`, `domain`, `host_only`, `path`, `secure`), and `user_agent`, the browser's own. The extension sends them where the user granted the host of the download from its popup (`permissions.request` with `cookies` and the host's origin under the scheme of the address, in the handler of the click; the browser's own record of grants is the only record), read at the moment of the capture with `cookies.getAll` for the address, held to the rules of section 2.2 of the plan (`SameSite` as a download a link starts: `lax`, `none` and Chromium's `unspecified` always, `strict` only where the page and the download are of one site; the partition of the page's tab where the browser can name it, each cookie once; the store of private windows for a download of one; the first 200 by the browser's order; no session where their header would be beyond 16 KiB) and kept nowhere. An empty list is no session. The bridge holds every record to the limits of section 2.3, field by field, before the message is a request, and a message that could not be read is answered without the value that could not be read. The engine, under the capability `session` (listed since 8B), seals them into the sealed row of the download beside a user and a password (`database.md` §3.4, the second form), keeps them in memory for as long as it runs, asks with the `Cookie` header built from the records that match each request's address by the rules of RFC 6265 and with the browser's user agent in place of its own, sends neither to a host the session was not given for (the download's own, or a host a record's domain covers; a redirect elsewhere gets the engine's own user agent and no cookie, and a redirect from `https` to `http` is refused while the session is in use), keeps the session through `paused`, `failed` and `needs_attention` and through a restart, and lets go of it with the write that says the download is complete, and with the download. The row says `session: true` in its origin while the engine keeps the session for the download, and nothing more; a session larger than a sealed row holds (64 KiB) is refused as `address_refused` with the words "the browser's session is larger than can be kept with the download", before anything is on record, and the browser keeps the download. Nothing prints them: `{:?}` of the types that carry them says `<hidden>`, no log line holds a record, and no event or answer holds more than the flag.

### 2.3 Limits enforced by the bridge

| Limit | Value |
|---|---|
| Message size | 1 MiB. A length beyond it is refused as `message_too_large` with nothing of the message read |
| `id` | 1 to 64 bytes, without control characters |
| Address (`url`, `final_url`, `referrer`, `page`, each of `urls`) | `http` or `https`, at most 16 KiB, without control characters: `url_invalid` |
| `filename` | 1 to 255 bytes, without `/`, `\`, NUL or another control character, not `.` or `..`: `name_invalid` |
| `mime` | at most 255 bytes without control characters: `message_invalid` |
| `size` | a whole number up to 2^53 − 1: `message_invalid` |
| `urls` per `add_urls` | 1 to 1,000: `too_many_urls` beyond, `message_invalid` for none |
| `cookies` (since subphase 8A in `ipc-protocol`, held by the bridge since 8B) | at most 200 records; a name of 1 to 4 KiB of the characters of a cookie's name, a value of at most 4 KiB of those of a value, a domain that is a host name in lower case of at most 253 bytes without a dot first or last (an address of IPv6 without its brackets), a path of 1 KiB beginning with `/`; the `Cookie` header they make at most 16 KiB; written out at most 384 KiB: `message_invalid` naming the field and never a value. The engine holds the sealed row to 64 KiB beyond that (section 2.2) |
| `user_agent` (the same) | 1 KiB of printable ASCII |
| `offer_media` (declared in 8A, taken by the bridge from 8G) | `page` an address; `title` at most 255 bytes without a control character; `urls` at most 100, each an address |
| Rate | 20 messages at once, 300 a minute sustained, held by the engine at its browser door across every connection together (section 1.2), since the bridge is started afresh for every message |

The bridge holds the message to these before it opens a connection, with the same functions the engine judges the request by (`ipc-protocol`, `bridge.rs`); the engine judges the request again. The request the bridge sends is built from the validated fields and nothing else, in the shape of the protocol's own types (`CaptureParams`, `AddUrlsParams`): nothing of the message as it came reaches the engine.

### 2.4 Caller checks

- The host manifest restricts callers: `allowed_origins` for Chrome, Edge and Brave, `allowed_extensions` for Firefox (subphase 7F writes the manifests).
- The bridge also checks the caller the browser names on its command line against the ids compiled into it, before it reads a byte of the input: a Chromium browser passes the origin of the extension, `chrome-extension://<id>/`, as the first argument (and on Windows `--parent-window=<number>` after it); Firefox passes the path of the host's manifest first and the id of the add-on second. The add-on id is `packetloom@moneygoyal.in` (`brand::EXTENSION_ID_FIREFOX`, D114). The Chromium origin follows from the key the extension was given in subphase 7E: `chrome-extension://fgjcnmflifiimjdbalikfhmbafimdcbf/` (`brand::EXTENSION_ORIGIN_CHROMIUM`), the hash of the public key in the manifests of the Chrome and the Edge package, the same in Chrome, Edge and Brave; until that subphase the list was empty and every Chromium caller was refused. A store that signs the extension with a key of its own gives it another id, which is added to the list when the owner publishes there. A bridge started with no caller named, or with one it does not know, answers `caller_refused` and reads nothing.
- The bridge connects to the engine's browser door with the role `browser` only (section 1.5), and the door gives no other.

### 2.5 Test runs

The installed bridge reaches the user's engine at the door named for the user alone. A run of the end-to-end script keeps to a folder of its own, and its engine serves doors named with the hash of that folder (section 1.2); the bridge the browser starts in such a run learns the suffix from a file beside its own program, `packetloom-bridge.test-run`, which holds the suffix and nothing else. The file is for test runs alone (`security.md` §6): it may hold nothing but twelve hexadecimal digits, so it can select no door but one of our identifier with a run's hash; a bridge that finds the shell's program (`packetloom.exe`, or `packetloom` elsewhere) beside its executable, as an installed bridge always does, ignores the file and says so in its log; and a file that holds anything else is refused as `test_run_invalid`, with no door opened. A bridge of a test run writes its log lines to its standard error; the installed bridge writes them to `logs/bridge.log` of the user's folders, started over once it is longer than 1 MiB, and only where something is wrong that is not the ordinary case of an application that is not running.

### 2.6 What was tried

The bridge's tests (`crates/browser-bridge/tests/bridge.rs`, and the unit tests of its modules) run it as the program runs it, against an engine served at the doors of the test's run: `ping` and `status` with the rules as set and as changed; a capture put on record with its name, its referrer and its origin, the same address answered with the first's number, a private window, capture switched off, and links offered to a window that follows and kept from none; every refusal of section 2.3 answered with its reason and the id echoed, with no engine there to reach; a caller that is not the extension refused before the input is read; the request the engine sees holding the validated fields and nothing else, and a silent engine given up on after the patience; and the file of a test run ignored beside the shell's program, with the user's door reached and the line in the bridge's log, or refused when it holds anything but a suffix.

## 3. Compatibility rules

1. Adding optional request fields, response fields, events or methods does not change the protocol version.
2. Removing or changing the meaning of anything does.
3. The extension and the bridge negotiate with `v`; a bridge that receives a higher `v` answers `protocol_unsupported`, and the extension leaves downloads to the browser and shows that the desktop app needs an update.
