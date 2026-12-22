# Phase 7 Plan — Browser integration: the engine as its own process, the bridge, the extensions, and the name

| | |
|---|---|
| Status | **Approved by the owner on 2026-12-19**, decisions A to H, with the answers and three additions recorded in section 14 (decisions D114 to D121 of `roadmap.md`). Subphase 7A was begun the same day |
| Revision | 2 (2026-12-19): the owner's answers recorded in section 14, and the three additions they asked for folded into §2.8, §4.1, §4.2, §4.6 and §11. Sections 1 to 13 are otherwise the plan as presented. Revision 1 (2026-12-19): the plan as presented, with the owner's D2 and D9 of 2026-12-19 taken as given |
| Builds on | `roadmap.md` §3 and §4 (row 7), D2, D3, D8, D9, D11, D18, D33, D52, D75 (point 6), D85, D93 (points 5 and 11); `architecture.md` §3, §4 (rules 4, 7, 9 and 10), §9, §14, §18; `api.md` §1.1 to §1.5, §1.10, §2 and §3; `security.md` §6, §7, §10 and §11; `feature-spec.md` §4.7 and §4.9; `performance.md` §1 and §4; `reports/phase-6.md` |

## 1. Scope, conditions and order

### 1.1 What Phase 7 builds

1. **The name and the licence** (D2, D9). Packetloom wherever a user sees the program: the window, the tray, the pages, the built program's name and identifier, the icons. `LICENSE-MIT`, `LICENSE-APACHE` and `THIRD-PARTY-NOTICES.md` at the root, the licence declared in every package, the notices generated from the real dependency graphs and held current by a check, and the audit of what the project ships and will ship (section 2.3).
2. **Stage B** (`architecture.md` §3.2). The engine runs as its own process, `packetloom-engine`, and owns the local endpoint: a named pipe on Windows, a Unix domain socket where the code is built for Linux and macOS. The shell starts it, connects to it as `ui`, and is a client like the others; the in-memory channel of Stage A stays as the fixture of the tests. The engine's lifetime, the quit that keeps downloading, and the end of a session (section 4.3).
3. **The command-line client** `packetloom-cli` (D52): a thin client of the endpoint, for scripts, tests and the owner.
4. **The bridge** `packetloom-bridge` (`architecture.md` §9.1): the native-messaging host the browser starts for one message, and the three words it may say to the engine, `bridge.capture`, `bridge.add_urls` and `bridge.status`.
5. **The extension**: one TypeScript code base built into three packages, Chrome, Edge and Firefox, Manifest V3; the capture of a download the browser starts, the context-menu actions, the popup with its switch.
6. **Registration per user, from the program**: a Browsers page of the settings that writes and removes the host manifests for Chrome, Edge, Brave and Firefox, and shows what is registered.
7. **The investigation of D18**: with the engine out of the shell's process, whether that process holds any connection at all, and the record of it.
8. **Verification**: capture, fail-open and limit tests through real browsers; the security tests of the endpoint; the kill loop with the engine process behind a shell; the measurements of section 9; the report.

### 1.2 What it does not build

- Start at login, the engine started at login in the background, notifications, installers, signing, sleep and shutdown at the end of a window: Phase 12 (D82, D85, D98).
- Media detection in a tab, a button on video pages, playlists: Phases 8 and 9.
- "Use my browser session" (the `cookies` permission and host access; `architecture.md` §9.4): deferred to Phase 8, where downloads behind a sign-in are the subject (Decision H).
- The submission of any package to a store, the registration of any identifier outside this machine, the website, a release: nothing leaves the machine without the owner's word (the owner's rule of 2026-12-19). The repository stays where it is; renaming it on GitHub is the owner's action, if and when they want it.
- End-to-end tests of the endpoint on Linux and macOS: the Unix socket is built and unit-tested in the Linux job; neither system is supported (D39, section 5 of the roadmap).
- Gapped places, profiling, the open items of Phase 10.

### 1.3 Conditions and order

- Phase 6 is closed (2026-12-19). D2 and D9 are given. The checks the owner asked for before anything irreversible are made (section 2.1); nothing in this plan is irreversible.
- Seven subphases, each closed by its own checks and pushed when no run of the workflow is in progress; the heavy runs (the full workspace, the kill loop, the browser runs with 100,000 records, the measurements) belong to the closing subphase, as in Phase 6.
- Order: 7A the name and the licence; 7B the endpoint, the engine process and the shell as a client; 7C the command-line client; 7D the bridge and its words; 7E the extension; 7F registration, the Browsers page and the browser tests; 7G the investigation of D18, the measurements, the closing run and the report.

## 2. Decisions for the owner

### 2.1 What was checked before anything is applied (the condition of D2)

Checked on 2026-12-19, read-only, nothing changed:

| What | Found |
|---|---|
| The package registries | No `packetloom` on npm, crates.io or PyPI (each answers 404) |
| GitHub | A user account `packetloom` exists (joined 2025-09-09, no repositories), so an organisation of that name is not to be had; a repository `packetloom` under the owner's account is unaffected |
| Domains | `packetloom.com` and `packetloom.io` are registered by others (neither served a page; `.io` answers an error from a server). The owner's `packetloom.moneygoyal.in` is under the owner's own domain |
| The name elsewhere | An academic framework named PacketLoom (INFOCOM 2026, pre-processing of network traffic for analysis): a paper, not a product. One trade-press roundup names a "PacketLoom" among Zscaler's acquisitions of January 2026; it is a single source, its list could not be confirmed anywhere else, and it is noted here and not relied on |
| Trademark registers | Not queried directly by me (USPTO, EUIPO and IP India take interactive searches); the search results found no mark. **Searched by the owner on 2026-12-19:** USPTO, IP India, EUIPO eSearch plus and WIPO's Global Brand Database, the exact name, zero matches each. The brand is provisional: similar-name and commercial-use checks are the owner's before any public release (`roadmap.md` §2.1) |
| Native-messaging hosts on this machine | No host named `in.moneygoyal.packetloom` or with `moneygoyal` in its name, in any hive of Chrome, Edge, Brave, Chromium or Firefox. A stale key `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.tonec.idm` points to a manifest file that does not exist, under a program folder that does not exist; IDM is not installed (the roadmap's inventory stands). Not touched |
| The identifier's folders | `in.moneygoyal.packetloom` has no folder under the user's application data; `dev.dlm.placeholder` has one under the local application data, left by development runs (disposable, `roadmap.md` §2.2) |

Everything 7A applies is in the repository and reversible by a commit. The registrations 7F makes are per user, under the user's own hive or folders, made by the program on the user's word and removed by it, and made and removed by the tests around each run.

### 2.2 Decision A — the names derived from D2, and where each lives

| Thing | Name | Where it is defined |
|---|---|---|
| Product and display name, window title, tray | `Packetloom` | `tauri.conf.json` `productName`; the page reads it from the shell once (`shell_subscribe` answers it) |
| Identifier | `in.moneygoyal.packetloom` | `tauri.conf.json` `identifier`, and the one constant `ipc_protocol::IDENTIFIER`, which `cargo xtask check-architecture` holds equal |
| The shell's program | `packetloom` (`packetloom.exe`) | `tauri.conf.json` `mainBinaryName`; the crate stays `dlm-desktop` |
| The engine's program | `packetloom-engine` | `[[bin]]` of the crate `dlm-engine`, which keeps its name and its harness commands |
| The bridge | `packetloom-bridge` | `crates/browser-bridge`, crate `dlm-bridge` |
| The command-line client | `packetloom-cli` | `apps/cli`, crate `dlm-cli` |
| The endpoint | `\\.\pipe\in.moneygoyal.packetloom.<SID>` for the shell and the client; `\\.\pipe\in.moneygoyal.packetloom.browser.<SID>` for the bridge. A run with `--folders` adds a short hash of its folder to both names, so a test's engine and the user's never meet | derived from `IDENTIFIER` in `platform-services` |
| Native-messaging host | `in.moneygoyal.packetloom` | one constant, used by the manifests the program writes and compiled into the extension |
| Extension | `Packetloom Download Manager`; Firefox add-on id `packetloom@moneygoyal.in`; Chromium id fixed in development by a `key` in the manifest (its private key is kept out of the repository; the store's id, when there is one, is added to the list the bridge accepts) | `apps/browser-extension` |
| npm packages | `@dlm/desktop`, `@dlm/protocol` stay: private, never published | unchanged |
| Repository | `Packetloom` on GitHub since 2026-12-20 (the owner renamed it from `download-manager`; the old address redirects) | — |

Two things to confirm. **One name for every build:** the "(dev)" of the placeholder goes, and a development build is told apart by its version and its diagnostics, not its name; the scripts then expect one window title. **The identifier's data folder** moves from `dev.dlm.placeholder` to `in.moneygoyal.packetloom` on this machine at the first start of a 7A build; the old folder is disposable (`roadmap.md` §2.2) and is left for the owner to delete.

### 2.3 Decision B — how the licence is applied (D9)

- `LICENSE-MIT` and `LICENSE-APACHE` (the full Apache License 2.0 text) at the root, each with `Copyright (c) 2026 Money Goyal`; `license = "MIT OR Apache-2.0"` in every `Cargo.toml` of the workspace and `"license": "MIT OR Apache-2.0"` in every `package.json`, which stay `"private": true` until the owner says otherwise (nothing is published by this plan). A "Licence" section of `README.md` names both, says that the documentation is under the same terms, and carries the usual sentence for contributions: unless stated otherwise, a contribution intentionally submitted for inclusion is dual licensed as above, without additional terms.
- **No licence header in source files** (option 1): the files carry none today, and the metadata and the two files are what the Rust and npm ecosystems read. Option 2 is one SPDX line, `MIT OR Apache-2.0`, at the head of every source file, held there by an architecture rule: about 470 files touched once.
- `THIRD-PARTY-NOTICES.md` generated by `cargo xtask licenses --notices` from the resolved graphs of both ecosystems, with the licence text of every shipped package and the source of each MPL-2.0 one (D16); a new option `--check-notices` fails the check when the file is behind the lock files, and the workflow runs it.
- **The audit of what is shipped and what will be.** Every shipped package is on the accepted list of `xtask/baselines/licences.txt` (MIT, Apache-2.0, BSD, ISC, Zlib, Unlicense, CC0, MPL-2.0 unmodified by D16, CDLA-Permissive-2.0 by D19); none is GPL or AGPL, and the check refuses a new one. FFmpeg and yt-dlp are in no graph and no folder today: the audit's result for them is the rule written into `security.md` §9 and `architecture.md` §14 now, re-audited with the plans of Phases 8 and 9 when they say how each is obtained: **FFmpeg only as an LGPL-2.1-or-later build** (no `--enable-gpl` build, no GPL component), run as a separate program and never linked, with its licence and the offer of its source in the notices when it ships; **yt-dlp** (Unlicense) as a separate program. Nothing of IDM, by code, artwork, wording or name, is in the repository (`feature-spec.md` §1; checked again on 2026-12-19 for the owner's question).

### 2.4 Decision C — the endpoint, and the calls to Windows it needs (rule 10)

The endpoint of `security.md` §6: a named pipe whose name holds the user's SID, with an explicit security descriptor that grants the user and nobody else (`D:P(A;;GA;;;<SID>)`), created as the first instance and with remote clients rejected; the server checks that the process at the other end belongs to the user before it reads a byte, and a client checks that the server's process belongs to the user before it speaks, and connects with identification-level impersonation only. Two pipes: one for the shell and the client (roles `ui` and `cli`, as asked for in the handshake), one for the bridge, which gives the role `browser` and no other; the role comes by the way in, as `api.md` §1.5 promises (D75). The framing is `api.md` §1.2; the sessions, the topics and the limits are the router's as built.

Tokio's named pipes do the creating, the accepting and the connecting (`tokio::net::windows::named_pipe`, safe but for one call); what Tokio does not do is the descriptor and the two checks. Those are calls to Windows, and rule 10 allows ten, by name, in `crates/platform-services/src/windows.rs`.

- **Option 1 (recommended): ten more named calls in that file**, each behind a safe function: `ConvertStringSecurityDescriptorToSecurityDescriptorW` (the descriptor from its text; released with `LocalFree`, already allowed), `GetCurrentProcess`, `OpenProcessToken`, `GetTokenInformation` (the user of a process), `ConvertSidToStringSidW` (the SID for the pipe's name), `EqualSid`, `GetNamedPipeClientProcessId`, `GetNamedPipeServerProcessId`, `OpenProcess` (with the right to query, and nothing more) and `CloseHandle`. Beside them one block of a third fixed form, `ServerOptions::create_with_security_attributes_raw`, Tokio's one unsafe entry, and one read of D65's form for the bytes of a SID. The check names each, in one place each, as it does the ten.
- **Option 2: a crate for the pipe** (`interprocess`, MIT or Apache-2.0, with Tokio support) for the descriptor and the creation, which leaves the two checks: still six of the calls above. One dependency more, with its own `unsafe`, for four calls fewer.

On Linux and macOS: `tokio::net::UnixListener` in a directory of mode 0700 with the socket at 0600, the peer's credentials from Tokio, no unsafe code. Built and unit-tested in the Linux job of the workflow; nothing more, since neither system is supported.

### 2.5 Decision D — the engine process: who starts it, when it ends, and the quit

- `packetloom-engine run --data-dir <folder>` holds the lock of the folder, owns the two pipes, and serves. The shell starts it when no endpoint answers, from beside its own executable (`target\release` and `target\debug` hold both in development; the bundle of Phase 12 puts them side by side), hands it `--folders` where it was given one (so the end-to-end script's runs stay under their folder, as since step 2 of Phase 5B), waits for the endpoint, and connects. `dlm-engine serve` on lines stays for scripts and the kill loop.
- **The engine ends** when a client with the role `ui` or `cli` asks it to (`engine.shutdown`, a new word), when the session ends (Ctrl+C, logoff and shutdown through Tokio's signals, which closes the open item of `roadmap.md` §2.1 on `serve` and Ctrl+C), and by itself when it has nobody and nothing: no client connected, nothing at work, no download waiting for a place in a running queue, no schedule enabled; a grace of ten seconds after the last client leaves, so that a page loaded again finds its engine.
- **The quit of the shell** (`architecture.md` §3.3). A new setting of the engine, `engine.background` ("keep downloading after the program is quit"), off by default. Off: the shell's quit asks as it does today and ends the engine with it (checkpoint; the downloads go on at the next start). On: the question has a third answer, "Quit and keep downloading", and the engine stays until it has nothing to do; the tray's "Stop engine" is explicit (recommended: the tray entry only while `engine.background` is on, since without it the quit is the stop).
- **Version skew**: the handshake says the protocol; a running engine that cannot serve this shell is asked to shut down and the shell starts its own.

### 2.6 Decision E — what the bridge answers when nothing is running, and what `add_urls` does

- **The bridge starts nothing** (recommended). With no engine, it answers `accepted: false, reason: "app_not_running"` and the browser keeps its download; the popup says that Packetloom is not running. Option 2, the bridge starting the engine when `engine.background` is on, belongs with start-at-login in Phase 12.
- **`add_urls` with a window**: the engine tells the shell (`browser.urls_offered`, a new event for the role `ui`), the shell shows the window and the page opens the "Add many" dialog over the links, checked and added by what is left ticked, as in step 6 of Phase 5B. **Without a window** (recommended): `accepted: false, reason: "no_window"`; links are not downloads, nothing is lost, and the browser keeps them. Option 2 puts them on record paused, which makes downloads of links the user has not looked at.

### 2.7 Decision F — the browsers, and how the tests load the extension

Facts, checked on 2026-12-19: Google Chrome ignores `--load-extension` since version 137 (branded builds; Chromium and Chrome for Testing keep it); Microsoft Edge and Brave honour it; Firefox loads a temporary add-on through its remote protocol, which `web-ext run` (MPL-2.0, a development tool) drives. On this machine: Chrome 139, Edge 159, Brave 158, no Firefox (D11: nothing is installed). The runners of the workflow have Chrome, Edge and Firefox.

- **Edge and Brave** by `--load-extension` with a profile under the run's folder, on this machine and (Edge) on the runners: the capture, the fail-open and the limits, end to end, through the real browser.
- **Firefox** by `web-ext run` on the runners only, in the Windows job, from the same end-to-end script.
- **Chrome**: (1, recommended for Phase 7) the owner's manual check on the branded Chrome with the Chromium package loaded unpacked through the extensions page's developer mode, recorded in the report as the manual checks of Phase 5B were; the package is the one Edge and Brave run end to end, byte for byte. (2) Chrome for Testing, a portable build, downloaded into `target\tmp` by the test script with the owner's approval under D11 (about 150 MB a version, no installer), which honours `--load-extension`. (3) The DevTools protocol's `Extensions.loadUnpacked` over the debugging pipe, which needs the handles inherited from a Rust test program: the most work, and the only way for branded Chrome.
- **Brave is registered** by the Browsers page (one more registry path, the Chrome package), since it is the browser of this machine; `architecture.md` §9.3 had it after v1.

### 2.8 Decision G — disk writes: how much, and how they are counted

Counted as in Phase 6, in `docs/reports/data/phase-7/written.csv`, every run by the same script, the line held against the job's count. **About 50 GiB are expected; at 58 GiB I check in with the owner, and 65 GiB is the hard stop**, by what Phase 6 cost (`reports/phase-6.md` §6): a subphase's checks and targeted tests 5 to 8 GiB, the workspace's tests 2.3 GiB a run, a build of the program 0.15, the kill loop in full 9.6 (not run again in full here; its round for the engine process is short), a browser profile 0.1 to 0.3 a launch.

| What | GiB |
|---|---:|
| 7A, the name and the licence: builds of the program for the smoke test and the end-to-end script, the notices, the icons | 3 |
| 7B, the endpoint and the engine process: the crates built and tested while they are written; the end-to-end script against the shell with the engine beside it | 9 |
| 7C, the command-line client | 3 |
| 7D, the bridge and its words: the service's tests, the bridge's tests | 6 |
| 7E, the extension: the interface's checks, the extension's unit tests, its three builds | 5 |
| 7F, registration and the browser tests: profiles of Edge and Brave, the end-to-end script's sixth run | 8 |
| 7G, the closing run: the workspace's tests, the kill loop's rounds A to H short and the new round I, the measurements, the audits, the end-to-end script three times | 12 |
| Room for a run that has to be made again | 4 |
| **Together** | **50** |

### 2.9 Decision H — the optional permission waits for Phase 8

"Use my browser session" (`cookies` and host access; `security.md` §7) is not built: a download behind a sign-in is Phase 8's subject, with the authorised sources of the media manager, and the extension of Phase 7 asks for no optional permission. Captures from private windows are off by default, a switch of the popup.

### 2.10 Where this plan differs from the approved documents, or settles what they left open

- `architecture.md` §4 names `apps/cli` and `crates/browser-bridge`, both with a `main` (rule 4 allows them); this plan names the crates `dlm-cli` and `dlm-bridge` and the programs by Decision A. `queue-manager` and `scheduler` of that tree were never made (Phase 6 put both into `service-host`); the tree is brought into line.
- `api.md` §1.5: the role by the way in needs two endpoints, not one; recorded in §1.2 and §1.5.
- `security.md` §6: the text of the descriptor, the two pipes, Tokio's identification-level flag on the client, and the hash of a run's folder in a test's pipe name.
- `architecture.md` §3.3: "Quit and keep downloading" needs the setting `engine.background` (Decision D); "Stop engine" in the tray.
- `architecture.md` §9.3: Brave registered in Phase 7 (Decision F).
- `architecture.md` §9.4 and `security.md` §7: the optional permission deferred (Decision H).
- `roadmap.md` §2.2 and §2.3 end: the placeholders and the licence handling are replaced by what 7A applies.

## 3. Installations, downloads and what is written

Nothing is installed and no system setting changes (D11). Firefox is not installed here; its tests are the runners'. Chrome for Testing is downloaded only if the owner chooses option 2 of Decision F. New packages: `@types/chrome` and `@types/firefox-webext-browser` (MIT, development), `web-ext` (MPL-2.0, a development tool, if Firefox runs on the runners from the script) and the Vite build of the extension with what the desktop already has; in Rust, the features of `windows-sys` for the ten calls, `tokio` with `signal`, and no new runtime crate under option 1 of Decision C. Everything a run writes goes under `target\tmp`; browser profiles under `target\tmp\desktop-runs\<run>\browsers\<browser>`; registrations under the user's hive are made and removed by each run, and the end-to-end script's last check says that none of ours is left.

## 4. Design

### 4.1 The name, in one place each

`tauri.conf.json` holds `productName`, `identifier` and `mainBinaryName`; `ipc-protocol` holds `IDENTIFIER`, `HOST_NAME` (the native-messaging host) and `PRODUCT_NAME`; the extension's build reads the same three from `packages/protocol`. `cargo xtask check-architecture` holds the configuration and the constants equal, lists every other occurrence of the old names (the task `placeholders` becomes `names`, which fails on `dlm.placeholder` and `Download Manager (dev)` anywhere but the reports of earlier phases), and keeps the rule that no name of the development machine's user is in a tracked file. The page says "Packetloom" where it said "Download Manager" (the title of the window, the about line of the Advanced page, the quit question, the tray's tooltip and menu); the strings stay in `strings.ts` and `tray.rs`. The icons: a master mark at 1024 pixels in `apps/desktop/src-tauri/icons/` and `brand/` (the mark, the tray forms, the extension sizes 16, 32, 48 and 128), generated by `pnpm tauri icon` from the master into every platform file Tauri bundles, and the tray's two forms, white for a dark taskbar and midnight navy for a light one, chosen by the system's theme (read with the one registry call rule 10 allows, `RegGetValueW`, on Windows; the template form on macOS), each checked for legibility at 16 by 16 (the owner's addition of 2026-12-19). The mark is the one previewed with this plan, approved on 2026-12-19: a weave of threads in electric blue (`#2F6BFF`) on midnight navy (`#0A1B3D`), the mint thread (`#5FF2D6`) running through it and down into the arrow.

### 4.2 The endpoint

As Decision C. In `platform-services`: the two pipes' names from the identifier, the SID and the run's folder; the descriptor; the creation through Tokio with the first-instance and reject-remote flags; the check of the client's process after each accept and of the server's process before each connect; on Unix the listener, the directory and the peer's credentials. In `service-host`: the acceptor that gives every connection a session of the router, with the role the pipe fixes for the bridge's and the role asked for on the other; the framing of `api.md` §1.2 (4 bytes little-endian length, 4 MiB at most, a longer length closes the connection); the limit of 64 requests in flight per session, as `serve` has; for the browser pipe the rate of `api.md` §2.3 (20 a second burst, 300 a minute) held by the acceptor **across every connection of that pipe together**, not per session, since the bridge exits after one message and a per-session count would be passed by starting it again (the owner's addition of 2026-12-19); a message beyond the rate is refused as `bad_request` and its connection closed. The engine's events reach every session that follows a topic, as inside the shell today; a session that reads too slowly is told what it lost (`events.lost`), as since step 1 of Phase 5B.

### 4.3 The engine process

`packetloom-engine run --data-dir <folder> [--folders]`: the host of the desktop program on that folder, as `serve` starts it, with the endpoint instead of the lines; its log in `logs/` of the data folder beside the shell's, by the same rules; the lock of the folder for as long as it lives. *As built in 7B (D123, points 3 and 4, accepted by the owner on 2026-12-20 as deviations from this paragraph):* the command is `run [--folders <folder>]` and takes no `--data-dir`, since the engine's folders are the shell's, laid out by the same rule from the same inputs, and the endpoint's names follow from the same; the log is `logs/engine.log` beside the shell's `logs/dlm.log`; and the engine inherits the shell's environment, which is the user's session, rather than a list kept by hand of what Windows needs, with the folder of the run as its only argument. The lifetime of Decision D: the count of connected clients and the state of the downloads, the queues and the schedules decide, with the grace of ten seconds; `engine.shutdown` from `ui` or `cli` ends it in order (checkpoint, the WAL truncated, exit), the signals of the session end it the same way, and a forced end is safe by the checkpoint ordering, as the kill loop shows. The shell's start of it: `platform-services` starts programs (rule 9) with `std::process::Command`, detached from the shell's console, the environment and the arguments it needs and nothing else; the shell waits up to five seconds for the pipe, then says "Engine: not running" with a button that tries again, as the page says it today when the handshake fails.

### 4.4 The shell as a client

The shell keeps its ten commands to the page (`api.md` §1.1) and its own sessions (the tray's counts, the shell's checks before it opens a file, the question before a quit); what changes is the transport behind `EngineClient`: the pipe instead of the in-memory channel, with the same envelopes. The page's handshake, its subscriptions and its re-reads are unchanged, which the interface's tests hold; the shell's reconnection when the engine goes (a restart of the engine by the shell, the page told through `engine.status` as today) is new and tested. The question before a quit gains its third answer under Decision D; the tray gains "Stop engine" under the same condition.

### 4.5 The command-line client

`packetloom-cli` with the commands scripts and tests need: `status` (the handshake's answer and `engine.info`), `list [--state] [--queue] [--json]`, `add <url> [--folder] [--name] [--queue] [--paused]`, `pause|resume|stop|remove <id>`, `settings get|set <json>`, `queues list|start|stop`, `shutdown`, and `request <method> [params-json]` for everything else, which the tests use. Output as text for a person and as JSON with `--json`; exit codes 0, 1 (refused), 2 (no engine). The role `cli`. It reads nothing but its arguments and its standard input (`add -` takes addresses a line), and it starts no engine.

### 4.6 The bridge

Started by the browser for one message (`api.md` §2.1): it reads one message of the native-messaging framing (a 32-bit length in the machine's byte order, then UTF-8 JSON) from its standard input, refuses anything above 1 MiB, parses it as the one of the four types, and validates every field by `api.md` §2.3 (an address of `http` or `https` and at most 16 KiB, a name of at most 255 bytes, a size that is a number, at most 1,000 addresses in `add_urls`; unknown fields and types refused); it checks the caller the browser names on its command line (the extension origin for Chromium, the add-on id for Firefox) against the ids compiled into it; it connects to the browser pipe, shakes hands as `browser`, sends the one request it builds from the validated fields (never the message as it came), writes the one answer, and exits. Every refusal is an answer with `ok: false` and a reason of the vocabulary; nothing is logged to its output, and a line of its own log goes into the data folder's `logs/` when it cannot connect. In a test run the bridge's own folder holds a small file that names the run's pipe suffix; the installed bridge has none and uses the user's pipe. **That file is for test runs alone** (the owner's addition of 2026-12-19): it may hold nothing but a suffix of the hash form of §2.2 (twelve hexadecimal digits), so it can select no pipe but one of our identifier with a run's hash, never a pipe of another name; a bridge that finds the shell's own program beside its executable, as an installed bridge always does, ignores the file and says so in its log, so that a file put beside the user's bridge redirects nothing; and the pipe it then opens is held to the same checks as every other, so a redirect could only ever reach a pipe the user's own process created. `security.md` §6 records the rule, and tests show a bridge with the shell beside it connecting to the user's pipe with the file there, a file with anything but a suffix in it refused, and a test-run bridge reaching its run's pipe. *As built in 7D (D125, accepted or to be confirmed by the owner):* the crate is `browser-bridge` under `crates/`, the program `packetloom-bridge`, made as the client of 7C is (its own frame client at the browser's door, nothing of `service-host`); the file is `packetloom-bridge.test-run`, and a file that holds anything but a suffix is answered `test_run_invalid`; the caller is checked before a byte of the input is read, against `brand::EXTENSION_ID_FIREFOX` and a list of Chromium origins that is empty until 7E gives the extension its key, so that every Chromium caller is refused until then; the message's `id` is a string of at most 64 bytes echoed in the answer; the bridge's own refusals are `message_invalid`, `message_too_large`, `url_invalid`, `name_invalid`, `too_many_urls`, `caller_refused` and `test_run_invalid`, and the answers without the engine's say `app_not_running`, `engine_refused` or `no_answer`, the last after a patience of five seconds for the whole exchange; `ping` carries the engine's version; the log of the installed bridge is `logs/bridge.log`, started over beyond 1 MiB, and holds nothing for an application that is merely not running (`api.md` §2).

### 4.7 The words added to the protocol

Protocol version 1 stays (`api.md` §3): new methods, events and optional fields only.

| Word | Role | What |
|---|---|---|
| `bridge.capture` | `browser` | `item` as `api.md` §2.2: the engine applies the rules it holds (`browser.rules`), refuses when `browser.enabled` is off, when the address is one it would refuse to add, when the download of the same address is already on record and at work or complete; else adds the download as `downloads.add` would (the folder, the category and the name by the rules of Phase 6; the referrer kept; a name hint and a size hint kept for the list until the probe knows better) and answers `accepted: true, download_id`. Since subphase 7F the answer waits for the engine's own first request, and a download the engine is not given as the browser was is taken off the record again and left to the browser (section 15). The record says where a download came from: `origin: "browser"` with the browser's name, an optional field of the row and the detail |
| `bridge.add_urls` | `browser` | the links, to the window's dialog by Decision E |
| `bridge.status` | `browser` | whether capture is enabled, and the rules the extension applies before it asks: file types, minimum size, excluded sites, capture in private windows |
| `engine.shutdown` | `ui`, `cli` | the end in order |
| `browser.urls_offered` | event, `ui` | the links of `add_urls`, for the dialog |
| `browser.rules` and `browser.enabled` | settings | the rules, with their limits (at most 64 types, 256 sites, each a name of at most 253 bytes) |
| `browser.registered` | `engine.info` and `settings.get` | which browsers have a host manifest of ours, read by the page. As built in 7F: three words of their own, `browsers.list`, `browsers.register` and `browsers.unregister` (section 16) |

### 4.8 The extension

`apps/browser-extension`: `src/` shared, `chrome/`, `edge/` and `firefox/` with their manifests, built by Vite into `dist/<browser>/`. Manifest V3; a service worker in Chrome and Edge, an event page in Firefox; permissions at install `downloads`, `contextMenus`, `nativeMessaging`, `storage`, `activeTab`, `scripting`, no host permission, no content script by default, no remote code (`security.md` §7). The capture: `downloads.onDeterminingFilename` in Chromium (name, type and size known), `downloads.onCreated` in Firefox; the rules read from the app through `status` once a minute and after the popup's switch; a one-shot `sendNativeMessage` with a wait of 1,500 ms, after which the browser keeps its download (fail open), and the browser's download is cancelled and erased only after `accepted: true`. Context-menu entries for a link, a selection and all links on the page (`scripting` at the click, with `activeTab`), which send `add_urls`. The popup: reachable or not, the switch (kept in `storage.local`), the last answer's reason in plain words. The extension keeps no history and sends nothing anywhere but the bridge, which its code shows and its tests hold: every call of the browser's APIs goes through one module, and no other module may name `fetch`, `XMLHttpRequest` or `WebSocket` (a rule of the interface's lint, as `fetch` is forbidden in the page today). *As built in 7E (D126, put to the owner):* the manifests are `chrome/`, `edge/` and `firefox/manifest.json`, with the version put in at the build; no package is added, not the two of section 3 for the browsers' types either, since the one module that calls the browser declares what it calls; the Chromium id is the hash of a public key in the manifests, whose private half is the owner's and outside the repository; the status is read at most once a minute and without a timer, beside the capture of the first download that finds it older, since a timer would take the permission `alarms`; an offer of links waits six seconds; a download the browser has finished by the time the application answers is left as it is, file and entry; and the network names are forbidden in every module, the one that calls the browser among them, by the lint, by `check-architecture`, by the build and by a test (`architecture.md` §9.6).

### 4.9 Registration and the Browsers page

A page of the settings, "Browsers", with one row for each of Chrome, Edge, Brave and Firefox: whether the browser is installed (its registry key or folder, read only), whether our host is registered for it, and a button that registers or removes. Registration writes the host manifest as a JSON file into the data folder (`browsers/<browser>.json`: the host name, the path of the bridge beside the shell's executable, the type `stdio`, and `allowed_origins` or `allowed_extensions` with the ids the bridge accepts) and the key under the user's hive that names it (`HKCU\Software\Google\Chrome\NativeMessagingHosts\in.moneygoyal.packetloom`, and the same under `Microsoft\Edge`, `BraveSoftware\Brave-Browser` and `Mozilla`); removal deletes both. Never under `HKLM`, never for another user (`security.md` §7). The registry write is `RegSetValueExW` and the key's creation `RegCreateKeyExW`, two more named calls for the one file, or the `winreg` crate (MIT) that wraps them: the owner's choice goes with Decision C. On Linux and macOS the manifest files go into the browsers' documented per-user folders; built, not tested end to end. The page also shows where the unpacked packages are, until there is a store listing.

### 4.10 The investigation of D18

With the engine in its own process, the shell's process should hold no socket at all: its WebView's connection to Microsoft is the WebView's process's (D18), and the engine's connections are the engine's. Measured as section 9's M3: the sockets of every process of the program at rest and during three transfers, by the system's list, 1,000 readings; the shell's process with none, the engine's with the downloads' and the two pipes, the WebView's as D18 records. A socket of the shell's own is a defect to be found; the record goes into `architecture.md` §18.2 and the report.

### 4.11 Edge cases this plan holds to, and tests

- The engine dies behind a running shell: the page says "Engine: not running", the shell starts it again on the user's click and on the next request, and the page re-reads everything after the new handshake (the restart case of Phase 5B's D96 again, now with the process).
- A second shell: the single-instance plugin focuses the first (unchanged); a second engine on the folder exits at once (the lock, unchanged).
- A stale pipe of another user's process, or a server whose process is not the user's: the client refuses to speak and says so.
- A frame above 4 MiB, a message above 1 MiB, an address above 16 KiB, a name with a separator, a scheme that is not `http` or `https`, an unknown type or field: refused where the limit says, with nothing kept.
- A capture of a download the browser has already finished, or of one that is on record and complete: refused; the browser keeps what it has.
- The bridge answers after the browser has given up (the wait of 1,500 ms passes; since 7F the engine answers a capture within 1,050 ms of its reaching the engine or leaves it, section 15, so that what passes the wait is the starting of the bridge and the way back): the download is already the browser's; the engine's record of an accepted capture that nobody cancelled in the browser is a duplicate the user sees once, and the extension erases the browser's download only on `accepted: true` received in time; `bridge.capture` after the wait is answered and not acted on by the extension. Measured in section 9 (M2), so that the wait is rarely passed.
- The rules change while the browser runs: `status` is read again within a minute and after the switch.
- A private window: off by default; the switch.
- A quit with `engine.background` on and a download at work: the engine stays, the shell goes, and the next start of the shell finds its engine and the download further along; shown by test and in the end-to-end script.
- The session ends (logoff) with a download at work: the engine checkpoints and exits in order within the bound of `architecture.md` §3.6; shown with Tokio's signal in a test, and by the kill loop for the forced case.

## 5. Work breakdown

| Subphase | Builds | Verified by |
|---|---|---|
| **7A** The name and the licence | Decision A applied: the configuration, the constants, the check (`names`), the strings, the icons, the scripts' one title; Decision B applied: the two licence files, the metadata, the notices with `--check-notices`, the README section, the audit written into `security.md` §9 and `architecture.md` §14 | The interface's checks and tests, `check-architecture`, `licenses`, the smoke test, the end-to-end script (the runners); the audits of the built programs (the names in the import baselines) |
| **7B** The endpoint, the engine process, the shell as a client | Decision C and D: `platform-services` (the pipe, the descriptor, the checks; the Unix socket), `service-host` (the acceptor, the sessions, the rate for the browser pipe), `dlm-engine run`, `engine.shutdown`, `engine.background`, the shell's client, start and reconnection, the quit's third answer, the tray's entry; `serve` and the kill loop unchanged | The endpoint's tests (the two checks, the first instance, the frame limit, the roles by the way in, 64 in flight, the rate), the engine's lifetime on a clock of the tests', the shell's reconnection, the kill loop's new round I (the engine process behind a shell, ended by force, the shell's next start finding every download where it may be), the end-to-end script's runs 1 to 5 against the shell with its engine beside it |
| **7C** The command-line client | `apps/cli`, the commands of §4.5 | Its tests through the endpoint; the scripts of the harness use it where they spoke lines |
| **7D** The bridge and its words | `crates/browser-bridge`; `bridge.*`, `browser.rules`, `browser.enabled`, `origin`; the service's rules of capture; the Unix framing | The bridge's tests with messages on its standard input (every limit, every refusal, the caller check, a disconnected engine), the service's front-door tests of the three words, the mistakes of section 7 |
| **7E** The extension | `apps/browser-extension`, the three packages, the popup, the menus, the rules, the lint rule | Vitest with a fake of the browser's APIs (the flow, the fail-open wait, the switch, the menus, the limits before sending), `typecheck`, `lint`, `format:check`, the three builds |
| **7F** Registration, the Browsers page, the browser tests | The page, the manifests, the registry keys (Decision C's two calls or `winreg`), `browser.registered`; the sixth run of the end-to-end script: Edge and Brave here, Edge and Firefox on the runners, by Decision F | The page's tests; the sixth run: a download started in the browser captured, the browser's own download cancelled, the file completed by the engine with its digest; a capture refused with integration off and the browser finishing it; a bridge that answers nothing; links from the context menu into the dialog; the registration made and removed, nothing of ours left in the hive |
| **7G** Verification and closing | The investigation of D18, M1 to M5, the mistakes of section 7, the documents of section 13, the closing run, the report | Section 10 |

## 6. Dependencies and licences

Rust: no new runtime crate under option 1 of Decision C (`windows-sys` features for the named calls; Tokio's `signal`); `winreg` (MIT) only if the owner chooses it in §4.9; option 2 adds `interprocess` (MIT or Apache-2.0). The CLI takes its argument parsing from the harness's own, which is `std` today. JavaScript: `@types/chrome`, `@types/firefox-webext-browser` (MIT, development); `web-ext` (MPL-2.0, development, used unmodified; accepted for tools by the policy's `[accepted-for-tools]`, where the owner's word of D16 covers MPL-2.0 for packages used as published) if the runners run Firefox from the script. Every addition goes through `cargo xtask licenses`, the review of `shell-network-libraries.txt` where the shell's graph changes (the pipe is Tokio's, in the graph already), and the audits of the four programs, which gain two: the bridge and the client, each with its baseline recorded and reviewed, and the bridge held to importing nothing of the network (it opens the pipe and nothing else).

## 7. Tests

| Layer | Tests |
|---|---|
| `ipc-protocol` | The new words pinned to the character on the wire; every limit refused with the field named; `check-types` |
| `platform-services` | The pipe's name from the identifier, the SID and a folder; the descriptor's text; the checks against a process of the same user and a different one (a test program started under the same user passes, a mismatch built into the test is refused); the Unix socket's modes and credentials in the Linux job |
| `service-host` | The acceptor and the sessions over the pipe: the handshake, the roles by the way in, 64 in flight, the frame limit, the rate on the browser pipe, events to several sessions, `events.lost` for a slow reader; the engine's lifetime on the tests' clock; `engine.shutdown`; the rules of capture and the three words through the front door; `origin` on the row |
| The engine process | Started by a test, found by the pipe, ended by `shutdown`, by a signal and by force; a second one exits at once; the kill loop's round I |
| The shell | The client over the pipe, the start of the engine, the reconnection, the question's third answer; the ten commands unchanged |
| The bridge | Messages on its standard input, every type, every limit, the caller check, no engine, a slow engine; nothing of the input in its request but the validated fields |
| The client | Every command against an engine of the tests; the exit codes |
| The extension | Vitest with a fake of the browser's APIs: the capture flow, fail open at 1,500 ms, the erase only after acceptance, the rules, the switch, the menus, `status` once a minute, nothing sent anywhere but the bridge |
| The page | The Browsers page against the fake engine; `browser.registered`; the dialog opened by `browser.urls_offered` |
| End to end | The end-to-end script's six runs on Windows: the first five against the shell with its engine beside it, the sixth through Edge and Brave here and Edge and Firefox on the runners (Decision F); the smoke test and the isolation self-tests on the new program; the kill loop's rounds A to H short and round I |
| Mistakes made on purpose, each found by a test that exists before the mistake | The pipe created with the default descriptor; the server's check of the client skipped; the client speaking to a server of another user; a frame above 4 MiB accepted; the browser pipe granting `ui`; the bridge forwarding the message as it came; the caller check skipped; a capture accepted with `browser.enabled` off; the browser's download erased before acceptance; the engine exiting with a download at work; a registration written under `HKLM`; a placeholder name left in the program; a package with an unlisted licence passing the check; the notices behind the lock file passing |

## 8. Privacy and resource checks

1. The shell's process holds no socket (§4.10, M3); the engine's are the downloads' and the two pipes; no listener on any port, as before (`scripts\engine-network.ps1` asks Windows).
2. The endpoint is the user's alone: the descriptor, the first instance, remote clients rejected, both checks; a process of another user is refused, shown by test.
3. The bridge opens the pipe and nothing else, imports nothing of the network (its audit), and sends the engine the validated fields and not the message.
4. The extension reads no page unless the user acts, keeps no history, sends nothing but to the bridge (the lint rule and the tests), and asks for no optional permission (Decision H).
5. The registrations are per user and reversible; the end-to-end script's last check says that none of ours is left in the hive after its runs.
6. The engine with nobody connected costs what the engine at rest costs (M4), and exits by itself when it has nothing to do.
7. Nothing of IDM in the repository, and no name of the development machine's user in a tracked file (the architecture check, as before).

## 9. Measurements

| | Scenario | Answers | Target |
|---|---|---|---|
| M1 | A request and its answer over the pipe, 1,000 times, and the first list of 100,000 downloads after a start, through the pipe and through the in-memory channel of the tests | What the endpoint costs | Median under 1 ms a round trip; the first list within 20 ms of Stage A's (D95's 36 ms held) |
| M2 | A download started in Edge, 50 times: from the browser's event to the bridge's answer, and to the engine's first request | How fast a capture is | Median under 300 ms to the answer, so that the browser's own download is cancelled early; the wait of 1,500 ms passed in none of 50 |
| M3 | S1 at rest with the three processes (the shell with the window open, minimised and in the tray; the engine alone after a quit with `engine.background` on), ten minutes each; the sockets of each process | What Stage B costs at rest, and D18 | The shell's process at the idle target of `performance.md` §1 and with no socket; the engine at rest within 1 MiB of memory and 0.1 % of a core of the Phase 6 tray figures; one pending timer with a schedule, none without |
| M4 | S9 as in Phase 6's M6, with the engine in its own process | That the split did not cost the page or the engine | Within the spread of Phase 6's M6 (`reports/phase-6.md` §6) |
| M5 | 1,000 files of 1 MiB through the pipe (S5), and the progress messages at 4 a second to a page over the pipe | That the pipe carries the engine's rates without loss | S5 within 10 % of Phase 5A's; no `events.lost` at the page's rate |

Every measurement with its date, commit, build, machine, runs, median and range, as `performance.md` §7 asks; a target missed is reported with its cause.

## 10. Exit criteria

1. The subphases of section 5 are done and committed, each closed by its checks.
2. The format check, the lints, all Rust tests, the interface's checks, the architecture check (with the new rules of §4.1 and §4.8) and the licence check with `--check-notices` pass on Windows, on the final tree, in one closing run; the audits of the six programs pass against lists reviewed with what this phase adds; the smoke test and the isolation self-tests pass on that program.
3. Every test of Phases 3 to 6 passes, unchanged in what it asserts; a test that had to change is listed with the reason.
4. The roadmap's criteria for the row: capture, fail-open and limit tests pass in Edge and Brave here and in Edge and Firefox on the runners, and Chrome by Decision F; the IPC security tests pass (each rule of `security.md` §6 with its test); the engine keeps downloading with the shell closed, and after the shell has quit with `engine.background` on.
5. The end-to-end script passes on Windows with its six runs, with 2,000 and with 100,000 records.
6. M1 to M5 are recorded with their conditions, and their targets hold or are reported as missed with their cause.
7. Every privacy check of section 8 passes, and each mistake of section 7 is found.
8. The disk writes are counted run by run, with both counts, and the report holds the list.
9. The protocol is still version 1; the page of Phase 6 works against the engine of this phase, and the name and the licence are applied with no placeholder left (`cargo xtask check-architecture`).
10. Nothing was registered, published or submitted outside this machine.
11. The phase report is delivered, in its eight points.

## 11. Risks and stop conditions

- **Rule 10 grows by ten calls** (Decision C). If the owner refuses both options, the endpoint waits and the phase stops after 7A.
- **Chrome cannot be driven** without a download or a manual check (Decision F); a store listing is the only way to a signed Chrome extension, and is not this phase's.
- **The runners' browsers** change with the image; a capture test that fails there for a browser's version is reported with the version, as the WebView2 differences were (D96, D110).
- **The WebView of a window told that the engine is gone** may hold stale state: the re-read after a handshake of Phase 5B's D96 is the remedy, and it is tested.
- **Two processes where there was one**: the smoke test's "no process left behind" and the kill loop's checks gain the engine; a leak of either process fails them.
- **Disk writes**: the line of Decision G: a check-in with the owner at 58 GiB, the hard stop at 65 GiB.
- **The name**: the owner's register searches (section 2.1) before anything leaves the machine; nothing in this phase does.

## 12. Commitments

- Nothing is registered, published, submitted or deployed outside this machine; the repository stays where and what it is until the owner says otherwise (D8, D33).
- Every function, every optimisation and every test of Phases 3 to 6 stays; the in-memory client stays as the fixture of the tests; Linux and macOS keep building in the workflow.
- Every run is counted; the report holds the ledger.
- Each subphase's report says what it settled on the way, for the owner's confirmation, as D104 to D113 did.

## 13. Documents brought into line after approval

`roadmap.md` (D2, D9, the decisions of this plan, §2.2 and §2.3 replaced, row 7); `architecture.md` §3, §4 (the tree, rules 4, 7, 9 and 10), §9, §14, §18.2; `api.md` §1.1, §1.2, §1.5, §1.10, §2, and a new §1.18 for the words as built; `security.md` §6, §7, §9, §11, §12; `performance.md` §1 and §4 (M1 to M5); `feature-spec.md` §4.7 and §4.9; `database.md` (the settings and the `origin` field; a migration only if the record needs a column, which `origin` and the browser's name do: the eighth migration); `README.md` (the name, the licence, the extension); `THIRD-PARTY-NOTICES.md`.

## 14. The owner's answers (2026-12-19)

The plan was approved with these answers, in the owner's words, and the three additions below them.

- **A — Names:** "Approved as proposed (Packetloom, in.moneygoyal.packetloom, packetloom / packetloom-engine / packetloom-bridge / packetloom-cli, packetloom@moneygoyal.in, internal crates unchanged, single name with no "(dev)"). Confirm one detail: keep a single engine binary named packetloom-engine (carrying both run and the harness serve subcommand) rather than building two engine binaries from dlm-engine, so we stay at the six audited programs." Confirmed: one program, `packetloom-engine`, with `run` beside `serve` and the harness's other commands; six audited programs (D114).
- **B — Licence:** "Approved — Option 1 (LICENSE-MIT, LICENSE-APACHE, Copyright (c) 2026 Money Goyal, package metadata, README section covering docs + contribution clause, generated THIRD-PARTY-NOTICES.md with --check-notices in CI, no per-file SPDX headers; FFmpeg LGPL-only / separate program and yt-dlp Unlicense / separate program rules written now and re-audited in Phases 8/9). Keep dev-only tools like web-ext (MPL-2.0) clearly out of the shipped notices section, and include the source URL/offer for any shipped MPL-2.0 package." (D115)
- **C — Endpoint & registry calls (rule 10):** "Approved — Option 1 (the ten named pipe calls in crates/platform-services/src/windows.rs, no interprocess crate; OpenProcess with PROCESS_QUERY_LIMITED_INFORMATION only, and first_pipe_instance(true) on the initial instance). For §4.9 registry access, list the full minimal Reg* call set upfront (create, open, query, set, delete, close — rather than just RegCreateKeyExW and RegSetValueExW) or use winreg (MIT) if that keeps windows.rs cleaner; note which you pick in 7F's plan note." (D116)
- **D — Engine lifetime:** "Approved as proposed (shell starts it beside itself; self-exit when idle + unconnected + no enabled schedule after 10 s grace; engine.background setting off by default; third quit choice "Quit and keep downloading" and tray "Stop engine" only when engine.background is on). For version skew, do not silently shut down a running engine that has active downloads—warn or hold if work is in flight." (D117)
- **E — Bridge fail-open & add_urls:** "Approved as proposed (bridge never starts the engine → app_not_running; add_urls without a window → no_window)." (D118)
- **F — Browsers:** "Approved — Option 1 (Edge + Brave locally via --load-extension, Edge + Firefox via web-ext run on CI runners, manual unpacked check on branded Chrome; Brave registered on the Browsers page). No Chrome for Testing download needed under D11." (D119)
- **G — Disk-write budget:** "Approved — ~50 GiB expected, reconciling §2.8 and §11 explicitly as 58 GiB check-in gate, 65 GiB hard stop (docs/reports/data/phase-7/written.csv)." (D120)
- **H — Optional session/cookies permission:** "Approved — deferred to Phase 8. Private-window capture stays off by default." (D121)

Three additions, each folded into the plan above:

1. **The browser pipe's rate limit** (§4.2): "Since packetloom-bridge exits after one message, enforce the 20/s burst, 300/min limit across the browser pipe (shared across connections/sessions), not only per session—otherwise repeated spawns bypass it."
2. **The test pipe-suffix file** (§4.6): "Note explicitly in security.md §6 and verify in tests that any sidecar file selecting a test pipe suffix is strictly for test runs (and cannot cause an installed bridge beside the user's shell to redirect silently)."
3. **The mark and the tray icons** (§4.1): "The palette (#0A1B3D, #2F6BFF, #5FF2D6) and weave-plus-arrow concept are approved for 7A—just include a dark/midnight-navy tray form alongside the white form (or switch by taskbar theme) so it stays legible on Windows light-theme taskbars, and check readability at 16×16."

And: the stale `com.tonec.idm` key and the `dev.dlm.placeholder` folder stay untouched; the searches of the trademark registers are the owner's, before anything leaves the machine.

## 15. What `accepted` promises: the owner's decision of 2026-12-21, built at the head of 7F

Subphase 7E put one point to the owner (`roadmap.md`, D126, point 11): `bridge.capture` answered as soon as the download was on record, and the browser cancelled its own on that word, also where the engine could not fetch the file. The owner chose the first of three ways, in these words: "The engine answers a capture accepted: true only once its own first request shows the same file — otherwise it removes the record cleanly and the browser keeps the download (no protocol change; keeping the existing first response/transfer rather than making a separate preflight)." With three safeguards:

1. **A deadline below 1,500 ms.** "Bound the wait for the first response inside bridge.capture to around 1,000–1,100 ms (leaving headroom for IPC/bridge startup under the extension's 1,500 ms fail-open). If headers aren't back in time, abort, remove the pending record, and answer accepted: false so the browser keeps the download without both sides fetching it."
2. **Matching rules.** "Accept 200 and 206 (comparing total length from Content-Range, not the slice), reject non-2xx (401/403/405/etc.), only fail on size mismatch when both report a positive known size (accounting for Content-Encoding if compressed responses differ), reject text/html when the browser names another MIME/kind (SSO/login redirects), and follow redirects only under the engine's existing address rules."
3. **Clean rollback.** "On refusal, leave no orphan database row, no leftover .part/empty file on disk, and avoid flashing a disappearing download.added row in the UI (delay UI notification until accepted, or skip it cleanly on rejection)."

And a note for the documents: for an address that answers once, the browser and the engine both ask; the way chosen is better than a question before the transfer because it makes no third request.

**As built** (`crates/service-host/src/downloads/bridge.rs`; `api.md` §1.19; `security.md` §7; `roadmap.md`, D127 for what was settled on the way and what is put to the owner): the wait is 1,050 ms; the first valid answer of the transfer is judged, which the engine gives after it has followed redirects under its rules and before it reads the body; the download of a capture is withheld from every subscriber and from every list until it is taken, and stopped and removed with its partial file where it is not. The tests are the service's against a server (`tests/downloads.rs`), the front door's and the bridge's.

**What follows for the rest of 7F:** the sixth run of the end-to-end script shows a capture that is taken and three that are left (a login, a page, a slow server) through a real browser; its server is on the machine itself, which a download that was handed over reaches only on the user's word, so the run needs the rule that lets the user's captures through to the local network (D127, put to the owner).

## 16. Subphase 7F: the plan's note, as the owner asked for it (2026-12-21)

The owner's Decision C asked that the registry calls of §4.9 be listed whole before they are built, or that `winreg` be used, and that the choice be recorded here; and the owner's reminder of 2026-12-21 that every write be below `HKEY_CURRENT_USER` and never the machine's hive.

**The registry: three calls, of which two are new, and no handle.** The set the owner named was the creating, the opening, the querying, the setting, the deleting and the closing of a key. Windows has each of the three things a registration needs as one call that takes a root and the path of a key from it:

| What | Call | Was it there |
|---|---|---|
| Read the value that tells a browser where the manifest is | `RegGetValueW` | Yes: the sixth call of `windows.rs`, since Phase 4D (D41) |
| Write that value, and make its key | `RegSetKeyValueW` | New, the eighteenth |
| Remove that key | `RegDeleteKeyExW` | New, the nineteenth |

Each is given `HKEY_CURRENT_USER`, which is a constant and no handle, and a path: no key is created, opened or closed as a step of its own, so the three calls the owner's list had for that (`RegCreateKeyExW`, `RegOpenKeyExW`, `RegCloseKey`) are not needed, and there is no handle to lose or to hold. `RegSetKeyValueW` makes the key with the keys above it, as the creating would have; `RegDeleteKeyExW` removes no key that has keys below it, which is wanted. `winreg` was weighed and not taken: it would have been a new package for what two calls do, with `unsafe` code of its own outside the one file, and it opens keys by handle. The root is in the file and nowhere else: the functions that write take a path, not a root, so that no caller can name the machine's hive.

**Where a registration is made.** In the engine, by three words of the protocol for the roles `ui` and `cli` (`browsers.list`, `browsers.register`, `browsers.unregister`; `api.md` §1.20), and not by the shell: the page asks the engine as it asks for everything else, the command-line client can do the same, and the shell's own program stays without a function that writes the registry. This is in place of the `browser.registered` of §4.7, which had the page read the registrations from `engine.info` and `settings.get`: a registration is the state of the system and no setting. The bridge that is registered is the one beside the engine's own program.

**Detection without the registry.** Whether a browser is there is read from the folders: its program in one of the folders for programs, or its folder of the user's data. Nothing of the machine's hive is read, and nothing is registered for a browser that is not found, so that removing a registration can leave the hive as it was.

**The local network** (D127, point 7): a rule of the user's, `browser.rules.local_network`, off unless turned on, on the Browsers page. Built under the recommendation, for the owner to confirm or to take out again.

**The sixth run of the end-to-end script.** The registration is made and removed through the page, with the keys of the four browsers read before and after, and put back as they were if the user of the machine had any. The captures through a real browser use a host manifest of the run's own, written by the script, which names a copy of the bridge in the folder of the run with the file of a test run beside it and no shell (the owner's note on D125), so that the bridge reaches the engine of the run and `target\release` stays as it is built; the script turns the rule for the local network on, since its server is on the machine itself. Edge and Brave here, Edge and Firefox on the runners (Decision F). The runs that open a browser wait for the owner's word.

**As built (2026-12-21; `roadmap.md`, D129).** The owner gave the word the same day. The sixth run is a script of its own, `scripts/desktop-e2e-browsers.ps1`, so that it can run without the five runs before it; the workflow runs it after them. It passed locally with 41 checks, Edge 159 and Brave 158 both driven, and the user's hive as it was at its end. On the way it found two things in what 7F had built in the engine: a removal took the key `NativeMessagingHosts` with it when it was empty, which on this machine Edge's was before anything of ours was there; and Brave reads Google Chrome's key on Windows, not its own, so that a registration with Brave reached nothing. Both are mended. Firefox is not driven yet: the runners have it, and the way to load an unsigned add-on into it without a new package is the owner's to choose (D129).

## 17. Subphase 7G: what the verification found, as built (2026-12-22)

**Firefox** is driven as the owner chose in D129: by the script, through Firefox's remote debugging protocol, in about fifty lines of PowerShell, with no package added. The runners have Firefox; this machine has not, so the loader was tried here against a stand-in that speaks the protocol and for real on the runners, where it worked at the first run. What the first run showed instead was the extension's minute (D126): the silent-host case followed the capture-off case within that minute, and the extension left the download to the browser without a word to the bridge, because the status it had read during the capture-off case said capture was off. The case comes before capture is switched off since. A download Firefox is to give up comes to it slowly (`dribble`), since Firefox begins its download before its extension is asked, and a file of two mebibytes over the loopback interface would be complete before the engine had answered.

**The mistakes of §7.** Fourteen were made; nine were found by the tests that stood; five were not, because the tests this plan's §7 names for them, in the rows of `platform-services`, `service-host` and the tools, had not been written in 7B and 7A: the descriptor of the pipe read back, the two checks against a mismatch, the engine's lifetime with a download at work, and the notices behind the lock files. They were written in 7G, each mistake made again and found by one test. The plan's rule, that each mistake be found by a test that exists before it, is kept in the letter for nine and in the spirit for five: those five tests exist before the mistakes they were then shown to find, and before the next phase.

**The measurements** are made with the engine as the desktop program runs it, `packetloom-engine run`, which the measuring scripts reach through the main door of its endpoint as the shell does (`scripts/engine-common.ps1`, `Start-EngineProcess`), behind the same functions that speak to `serve`: so M1 and M5 are the measurements of Phase 5A and 6 made again through the pipe, and `serve` stands beside them the same hour. M1, M2 and M3 hold; M4 is partly above Phase 6's spread for the shell and the engine together in the hidden states; M5 is missed against Phase 5A, and the same hour's `serve` shows the pipe to cost about a tenth of it and the rest to lie elsewhere (`reports/phase-7.md` §6; `roadmap.md` §2.1). D18 is investigated: the shell's process holds no socket at rest or during transfers.

**What the plan asked for and this subphase did not make:** the five runs of the end-to-end script with 2,000 records, which no run of Phase 7 made on this machine (the runners run 100,000 on every push); and the check by hand on Google Chrome, which is the owner's. The closing run's `clippy`, doc-tests, smoke test and isolation self-tests are the seventy-seventh run's, on the same program code, as the owner allowed for Phase 6's closing.
