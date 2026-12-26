# Phase 10 Plan — resource optimisation and benchmarks: the monitor, the profiling, the tuning of the defaults, and the benchmark report

| | |
|---|---|
| Status | **Approved by the owner 2026-12-26** ("good draft"), with the owner's eight answers of the kickoff as decisions A to H and decision I answered (section 2), the five guardrails the owner asked to be spelled out (sections 3.2, 4.1, 4.2, 4.5 and 4.6), and the three clarifications of the approval folded in as revision 2. 10A was built the same day (section 15; D157) |
| Revision | 2 (2026-12-26): the owner's answers of the approval: decision I taken (the two calls, `PrivateUsage` read for the private memory); the budget's choice (a) and (b) with the lines raised to 55 GiB soft and 60 hard (sections 1.2, 2, 3.2, 5 and 11); the sampler's snapshot kept apart from a one-shot `stats.get` and what a one-shot read says of a rate (section 4.1); the shared folder of FFmpeg and FFprobe forgotten for both on either's install or removal (section 4.2); the ten-minute reload of the trust list guarded against reads at once and a failed read not kept (section 4.3). Revision 1 (2026-12-26): the draft |
| Builds on | `roadmap.md` §3 and §4 (row 10: "Profiling of CPU, memory and disk; tuning of every default in `download-engine.md`; Economy and background behaviour. Benchmark report for all scenarios; each target met or its miss explained"), §2.1 (the rows settled "in Phase 10, with the other numbers"), §8 ("Resource consumption is benchmarked", brief §19); `performance.md` §1 to §7; `download-engine.md` §13, §16 and §17; `architecture.md` §4 rule 10, §8.3 and §12; `feature-spec.md` §4.11; `api.md` §1.6 and §1.7 (the reserved `stats.get` and `engine.stats`); `reports/phase-4b.md` §6 (the scenarios' form), `reports/phase-7.md` §6, `reports/phase-8.md` §6 and §7, `reports/phase-9.md` §6 and §7; D30, D78, D93, D95, D113, D151 (point 6), D154 (point 2), D156 |

## 1. Scope, conditions and order

### 1.1 What the phase delivers

1. **The opening commit** (10A, before anything else): the five items of the owner's read-only audit of Phase 9 (`reports/phase-9.md` §5 and D156 point 8 say "unchanged in every section" where the engine's Windows baseline went from 32 to 35 names and `platform-tests` from 8 to 11 with the three calls of the job object; the living documents' pinned clause of FFmpeg brought from `LGPL-2.1-or-later` to "an LGPL build (2.1 or 3; never GPL)" in `architecture.md`, `security.md` and D146; `vaapi` (`libva-win32`, MIT) and `vapoursynth` (LGPL-2.1-or-later) added to the notices with the note that libraries absent from the `configuration:` line are outside that line's scope; the S10 wording of `reports/phase-9.md` and D156 point 4 with the raw per-round readings; D156's status cell flipped, with `target\` at 15.8 GiB before and 15.4 after the cleanup, and the two literal paths of `live-jobs-summary.json` made `<repo>`), and the two script items of the audit of 9D: a scrub step in `scripts/engine-live-jobs.ps1` that writes the summary as the repository takes it (the run's paths, the user's folder, a clip's title) and `ExecutablePath` in `Get-ToolProcesses`, so that the watch tells a fetched copy from one of the `PATH`.
2. **The resource monitor** (brief §19; `architecture.md` §12; `feature-spec.md` §4.11): `stats.get` and `engine.stats` served under a capability `stats` and the topic `stats` of the same name, exactly as `api.md` §1.6 and §1.7 reserved them in Phase 5A; a panel on the Resources page of the settings; `packetloom-cli stats`. Sampled once a second while a session follows the topic and the window can be seen, and not at all otherwise: no timer exists with nobody listening (section 4.1).
3. **The profiling** of what the three programs cost at rest, hidden and at work, against the backlog: the download service's cost a download (S5: 41 to 46 ms where Phase 5A had 12; §2.1 row 39), the shell and the engine minimised and in the tray (row 40), the WebView's active processor time (D95, D113; row 41), the tray's session for each look at the counts (D93 point 11; row 26), the events that cross the pipe while the window is hidden (row 40), the line of a playlist's 145 ms an item (D151 point 3), and the start of the official tool at each `tools.list` (D151 point 6).
4. **The tuning of the defaults** of `download-engine.md` §16 by paired measurements on a quiet machine (section 4.5): the buffer a connection is read into (D30: 64 KiB, or 128), the three modes' numbers where a reading says a number is wrong, the count of wrong answers a host is allowed (row 1), what the state in the four indexes of the lists writes (row 2), and the Economy and background behaviour of the brief (section 4.7).
5. **The small items whose cost is known**: the list of trusted authorities kept for ten minutes (D78, decided 2026-12-11, not built); the version of a tool asked once a run (section 4.2); the end-to-end script's limit check reading the engine's own intake instead of the server's writes (row 38); the covered-window spike (row 14), strictly time-boxed (section 4.6).
6. **The benchmark report** (`reports/phase-10.md`): every scenario of `performance.md` §4, S1 to S12, in the form of §7, each target of §1 met or its miss explained, S8 over the real link on the owner's word, S10 reused from Phase 9 with the caveat of section 4.4, and no comparison with IDM, said plainly (Decision D).

### 1.2 Conditions

- **The protocol stays version 1**; every change is an addition: `stats.get`, `engine.stats`, the topic and the capability `stats` on the pattern of Phase 9's `jobs` (Decision H). The TypeScript of `packages/protocol` is generated as before; `check-types` grows by the files of the new words.
- **No new import in `packetloom.exe`**: the GPU is reported as `unavailable` in this phase (Decision A; no `pdh.dll`). **The engine's Windows baseline stays at 35 names and 19 libraries**: the monitor reads the engine's own counters through calls of `kernel32.dll` that fall in none of the six watched sections (section 4.1; decision I, taken: `K32GetProcessMemoryInfo` and `GetProcessIoCounters`); `packetloom-bridge.exe`, `packetloom-cli.exe` and the two test programs stay as they are. The audits of 10D prove each.
- **Rule 10 of `architecture.md` §4 is untouched**: the Unix process group and `nice` are Phase 11's (Decision F); nothing of this phase adds `unsafe` outside the one file, and what it adds inside it is the two calls of decision I (22 to 24), listed in the file's own table, in `xtask`'s list, in `library-dependencies.txt` and in rule 10's note.
- **No `cargo clean`** before 10A (Decision B: 135.7 GiB free, `target\` warm at 15.4 GiB); `CARGO_INCREMENTAL=0` for every session; a fresh `docs/reports/data/phase-10/written.csv`; a soft line of **55 GiB** with a hard stop at **60** (section 3; raised by the owner from 45 and 55 with the approval, since the buckets as itemised sum to 53.5).
- **A measurement is made on a quiet machine or says it was not**: the system's busy share is recorded beside every reading, as Phase 4B's tables have it, and a default is changed only on the discipline of section 4.5.
- **Nothing is installed** (D11): IDM is not installed and is not asked for (Decision D); S8 reaches the hosts the owner names and no other.

### 1.3 Order

10A the opening commit, the words and the monitor; 10B the profiling and the small items; 10C the tuning; 10D the benchmarks, the report and the closing. Each subphase ends with its targeted checks and a run of the workflow, and is confirmed by the owner before the next (section 5). The order matters: the monitor (10A) is the instrument the profiling (10B) reads with, and the profiling says which defaults are worth a paired measurement (10C) before the benchmarks (10D) record the numbers the phase ends on.

## 2. Decisions for the owner (answered on 2026-12-26)

| | Decision | The owner's answer |
|---|---|---|
| A | **The monitor and the GPU** | **Build it**: `stats.get`, `engine.stats`, the panel of the Resources page, `packetloom-cli stats`, sampled only while subscribed. **GPU reported as `unavailable`** in this phase; no `pdh.dll` in `packetloom.exe` |
| B | **The ledger, S6 and `cargo clean`** | **No `cargo clean`** (135.7 GiB free, `target\` warm at 15.4 GiB, `CARGO_INCREMENTAL=0`); a fresh `reports/data/phase-10/written.csv`; **S6 once at 8 GiB and twice at 2 GiB**; the budget's choice **(a) and (b)** of section 3.2 (S2 written at 256 MiB, S6 at 8, 1 and 1 GiB, 10C's proxy tests once per change; 53.5 GiB planned, two small S6 runs and three-round S9 medians kept over choice (c)), and, since 53.5 would leave 1.5 GiB under a stop of 55 while 135.7 GiB are free on the disk, a **soft line of 55 GiB and a hard stop at 60**, with 10D's writes itemised (section 3.2) |
| C | **S8's sources over the real link** | Wikimedia Commons and the Internet Archive's `Countdow1960` again, and one large, freely distributable file served over HTTP or HTTPS with ranges (an official mirror of a Linux distribution's ISO; **the owner names the address and the size right before the S8 run**). The live audio-only probe for `Argument::BestPair` (the audit's N1) runs only if the owner names an audio-only source then; otherwise it is dropped and the unit tests stand |
| D | **IDM** | **Skipped**: the report says plainly that no comparison was run because IDM is not installed (`performance.md` §6) |
| E | **D30, the buffer a connection is read into** | **Decided by the numbers of 10C**: 64 KiB stays unless S2 at 8 to 16 connections over several rounds shows a clear and repeatable gain in throughput or processor time from 128 KiB |
| F | **The process group and `nice` on Linux and macOS** | **Deferred to Phase 11**, with the page isolation there; rule 10 untouched in this phase |
| G | **Migration 11 for the reason a playlist item failed** | **Deferred past Phase 10** |
| H | **The protocol** | **Version 1, additive only**: `stats.get`, `engine.stats`, and a topic and a capability on the pattern of Phase 9's `jobs` |
| I | **Two calls more in the one file with `unsafe`, for the monitor's memory and I/O counters** (this draft's own; section 4.1) | *Put to the owner.* The engine reads its own processor time and the system's memory already (`GetProcessTimes`, `GlobalMemoryStatusEx`, `platform-services/src/windows.rs`); its own private memory and the bytes it read and wrote need `K32GetProcessMemoryInfo` and `GetProcessIoCounters`, both of `kernel32.dll` (no `psapi.dll`, no new library, no watched section: the baseline stays at 35 names), which are two more calls in that file (22 to 24; `library-dependencies.txt` and rule 10's note updated). **Yes** (the owner, 2026-12-26): the two calls added (`K32GetProcessMemoryInfo` under the feature `Win32_System_ProcessStatus` of `windows-sys`, which is new; `GetProcessIoCounters` and `IO_COUNTERS` under `Win32_System_Threading`, which the crate had), 22 to 24 calls in the one file, `library-dependencies.txt` and rule 10 of `architecture.md` §4 brought up to date; the engine's baseline held strictly at 35 names and 19 libraries by 10A's audit, no `psapi.dll`, no `pdh.dll`; the private memory read as `PrivateUsage` (the private commit of the process) and not as the working set |

## 3. Installations, downloads and what is written

### 3.1 Installations and downloads

- **Nothing is installed on the machine** and no system setting changes (D11). The benchmarks run the built programs against the test server of the repository, which generates its content and stores nothing (`tests/support/examples/fault-server.rs`), on the loopback interface.
- **S8 reaches other machines**, on the owner's word alone: the two hosts of Phase 8's and 9's live checks and the mirror the owner names (Decision C); every connection of the run is watched and named afterwards as `scripts/engine-live-jobs.ps1` watches them.
- **No new crate.** The monitor is a module of `crates/service-host` over counters `crates/download-engine` and `crates/platform-services` already keep or gain (section 4.1); the `windows-sys` features of `platform-services` grow by `Win32_System_ProcessStatus` for the one call (decision I), which `library-dependencies.txt` records.

### 3.2 What is written (the owner's guardrail 1)

The runs are counted by `target\tmp\counted-run.ps1` as in Phases 8 and 9 (a job of Windows for the processes of the run and the volume's counter beside it), one row each in `docs/reports/data/phase-10/written.csv`; a run made by hand outside the counter is put down as an estimate and says so. The lines: **10A 6 GiB, 10B 8, 10C 6, 10D 30.5, 3 of contingency, 53.5 in all; a soft line of 55 GiB and a hard stop at 60** (Decision B). Phase 9 passed its line of 35 by 24 GiB, for S10 at the plan's own size (18 GiB) and four runs of the end-to-end script; this plan sizes the benchmarks at what they write, below.

**10D's 20 GiB, itemised** (the sizes of section 9; what a scenario writes is its files and the records, the engine's own binary builds counted under the closing):

| | What is written | GiB |
|---|---|---|
| S1 | Nothing: the programs at rest | 0.0 |
| S2 | The engine before the disk (`--keep-nothing` of the measurement build: nothing written) at 4 GiB, three runs on one and on eight connections, for the processor time a GiB and the peak memory; then written to the disk at 512 MiB, three runs on one and on eight: \(6 \times 0.5\) | 3.0 |
| S3, S4 | 256 MiB, three runs each, the server limiting each connection and then all together: \(2 \times 3 \times 0.25\) | 1.5 |
| S5 | 1,000 files of 1 MiB, three runs (two through the pipe, one through `serve` for row 39), the records beside them (about 0.3 GiB a run in the write-ahead log, as Phase 5A measured): \(3 \times 1.3\) | 3.9 |
| S6 | **Once at 8 GiB and twice at 2 GiB** (Decision B), the output of each run removed before the next starts: \(8 + 2 + 2\). The test server generates the 8 GiB on the fly from its seed and stages nothing (section 3.1) | 12.0 |
| S7 | 256 MiB under injected latency, loss and resets, three runs | 0.75 |
| S8 | The real link: the two small files of the live checks and the mirror's file, three rounds alternating, sized by what the owner names (a netinst image of about 0.7 GiB assumed): \(3 \times 0.8\) | 2.4 |
| S9 | Three downloads of 256 MiB with the window open, minimised and closed, three rounds: \(3 \times 3 \times 0.25\) | 2.25 |
| S10 | Reused from Phase 9 (section 4.4); a targeted spot-check of 512 MiB only where 10C changed a default it depends on | 0 to 0.5 |
| S11 | Start-up: nothing but the records of a start | 0.1 |
| S12 | 100,000 records put on record three times: \(3 \times 0.25\) | 0.75 |
| The closing | Fresh release builds (0.5), the six audits (0.3), `clippy` and the workspace's tests (5.0 as 9D measured), the end-to-end script once (0.9), the smoke test and the isolation self-test (0.1) | 6.8 |
| **Together** | | **33.5 to 34.0** |

The sum is above the 20 GiB the kickoff put the bucket at: the benchmarks at the sizes above put 10D at 34 GiB and the phase at 56. Of the three ways to close the gap the draft offered, the owner chose **(a)** S2's written runs at 256 MiB and S6's two small runs at 1 GiB each (10D 30.5 GiB) and **(b)** 10C's engine tests through the three proxies once per change instead of per round (10C 6 GiB), over (c), which would have cut S6 to one small run and S9 to two rounds: the buckets are **10A 6, 10B 8, 10C 6, 10D 30.5, 3 of contingency, 53.5 GiB in all**, and the lines were raised with the approval to **55 GiB soft and 60 hard**, since 53.5 under a stop of 55 left 1.5 GiB while 135.7 GiB are free on the disk. The sizes of section 9 are written for (a). Should a benchmark need its full size to answer its question (S6 does, once), the ledger says so beside the row.

- **S6 streams and leaves nothing behind**: the test server answers a request from its generator and keeps no file (`fault-server serve --size 8589934592 --seed <n>`, as the end-to-end script runs it at 256 MiB); the engine writes the one partial file and renames it; the script that runs S6 checks the digest against `fault-server sha256` and removes the output before the next run begins, so that at most one output of S6 is on the disk at any moment.

## 4. Design

### 4.1 The resource monitor (the owner's guardrail 3)

- **The words**, matched to the slots `api.md` §1.6 and §1.7 reserved in Phase 5A: `stats.get`, "one sample of the resource monitor", a method of the capability `stats`; `engine.stats`, "resource monitor is open, 1 per second", an event under the topic `stats` (the topic is in the list of `events.subscribe` already). One sample is one message: the engine's processor share since the last sample (per cent of one logical processor, from `GetProcessTimes`), its private memory and peak (decision I), the system's memory and its free share (`GlobalMemoryStatusEx`, read already for the controller's vetoes), the bytes read from the network and written to the disk since the last sample (from the engine's own counters: the coordinator counts what arrives and what the writers write; the process's I/O counters of decision I beside them, so that the records' writes show), the buffer pool's blocks in use and its cap (row 28: the harness prints the most used; the pool gains a reading of the moment), the connections open at the moment, the downloads at work and waiting, the runtime's worker and blocking threads alive, and `gpu: unavailable` (Decision A). No path, no address, no name of a download is in a sample.
- **Two readings, kept apart** (the owner's clarification): the sampler of the topic keeps the snapshot its rates are over (the processor time, the bytes read and written, the moment) and no other reading touches it, so that a `stats.get` cannot shorten or lengthen a subscriber's second; a one-shot `stats.get` takes its sample against no snapshot at all: its totals and its readings of the moment are as the sampler's (the processor time since the engine started, the private memory as `PrivateUsage`, the pool, the connections, the downloads, the threads), its `interval_ms` is `null`, and so is every rate that needs an interval (the processor share, the bytes read and written a second); the engine's own rate of the network, which the engine measures for itself over its downloads at work, is given on both. A client that wants rates follows the topic.
- **Sampling only while somebody listens** (the owner's guardrail 3): the download service keeps no sampler; a session that subscribes to `stats` starts one interval of a second on the service's own loop, the way the progress coalescer runs only while a session follows `progress` and a download is at work (`download-engine.md` §17), and the interval is dropped when the last subscriber of the topic unsubscribes or its session ends; `stats.get` takes one sample on request and starts nothing. The page subscribes when the panel is opened and the window can be seen, and unsubscribes when the panel closes or the window is hidden or minimised (`architecture.md` §8.3's rule for `progress`, extended to `stats`). A test of the service holds the timer count of an idle engine with the words of `performance.md` §1 ("an idle engine has no pending timer other than schedule deadlines"): zero subscribers, zero timers; one subscriber, one; and none again after it leaves. The harness's D18 reading of 10D (the programs at rest with the Resources page open and the panel closed) shows the same from outside.
- **The baseline stays at 35 names** (the owner's guardrail 3): the calls of decision I are of `kernel32.dll`, which the engine links already, and fall in none of the six sections the audit itemises; the audit of 10A's closing proves it, and the audit fails the build should any call land in a watched section or pull `psapi.dll` or `pdh.dll` in.
- **The panel** (`apps/desktop`): a fold of the Resources page under the mode's choice, "Monitor", with the sample's numbers in a table that a screen reader reads as a table, one line a second, the processor share and the memory also as a short history of the last sixty samples drawn as text, not as a canvas (no animation while nothing changes; `performance.md` §3); the fake engine serves `stats.get` and sends `engine.stats` for the tests. `packetloom-cli stats` prints one sample as JSON, and `--follow <seconds>` prints one a second for that long, through the topic, with the exit codes of Phase 7.
- **What the monitor is for in this phase**: 10B's profiling reads the monitor beside the system's counters, so that the engine's own account (its bytes, its pool, its threads) stands beside what Windows counts for its process; a disagreement is itself a finding.

### 4.2 The version of a tool, asked once (the owner's guardrail 4)

- **What exists**: since subphase 8C the inventory remembers the version a program said under its path, its size and its time of modification (`Inventory::version_of`, `Known`, `marks_of`; `crates/media-manager/src/tools/inventory.rs`), and 9A put the encoders and 9C the H.264 probe beside it under the same key; `tools.use_own` and `tools.install` forget the path they touch. Yet the live check of 8H saw the official tool started at each `tools.list` (2.1 s and 30.8 MB unpacked each time; D151 point 6).
- **10B measures before it mends**: ten `tools.list` in one run of the engine with the official yt-dlp in the tools folder and this machine's Node, counting the tool's starts (the wrapper's log, the `_MEI` folders of the tools' `tmp`) and the time of each answer; then the cause is found and named in the report — whether the key misses (a `modified` that is not stable, a path spelt two ways), whether the runtime's candidates are asked each time (`find` under `auto` asks Deno, Node and QuickJS in turn), or whether the start seen in 8H was `tools.check`'s or the probe's and not `tools.list`'s at all.
- **What is built either way**: the cache keyed by `(path, size, modified)` is the one helper the encoders use, and every path of the tool is **forgotten on `tools.install`, `tools.remove` and `tools.use_own`** — the version, the encoders and the H.264 probe together, and for FFmpeg and FFprobe, which share one folder and one install (9A), **the entries of both tools on either's install or removal** (the whole tool's entries, not the one path: a copy that was replaced in place within the same tick of the clock, with the same size, cannot answer with the version of the file before it), and `tools.check`, which asks the release page and not the file, bypasses nothing and invalidates nothing. There is no `tools.update` among the words (the "newer release" check is `tools.check`, `api.md` §1.22); should one come, it joins the three. A test of the service holds: two `tools.list` in a row start a tool once; after `tools.use_own` of a file that was replaced in place with the same size and time, the tool is asked again; after `tools.remove` the path is not answered from memory. The same run counts the `_MEI` folders the official tool leaves, so that D151 point 6's second number (30.8 MB a start, swept at the next start) is read again after the mend.

### 4.3 The list of trusted authorities kept for ten minutes (D78)

One list for an engine, set up by the first download and read again by the first download that begins more than ten minutes after it was read, with a clock the tests move (`network-manager`); every download sets it up today at 3.15 ms of processor time, 3.04 of it the reading of the system's store. The reload is guarded: two downloads that begin at once on a cold start, or at the ten-minute mark, read the store once between them (the first reads while the others wait for its list, which they then share), and a read that fails is not kept as a list — the download that met the failure fails as a download fails today, and the next read is tried by the next download. The change touches the path every connection is made on, so the engine's two test programs run through each kind of proxy with it once (section 7), and S5 reads the saving (a thousand downloads are a thousand set-ups today, about 3 s of processor time of the 41 to 46 ms an item).

### 4.4 The S10 reuse caveat (the owner's guardrail 2)

S10 was measured in 9D on the defaults of Phase 9 (`reports/phase-9.md` §6.1; `performance.md` §4). The Phase 10 report reuses those readings **unless 10C changes a default of `download-engine.md` §16 that a transfer or a job of FFmpeg depends on** (the connection ceilings, the controller's numbers, the buffer pool, the write block, the checkpoint interval, the media jobs and their threads, the processor cap of a mode); where one changed, 10D runs a targeted spot-check of S10 (one download of 512 MiB beside one transcode in the mode the change touches, three rounds, 0.5 GiB of writes in the ledger) and reports both; where none changed, the report labels S10 **"measured in 9D on the defaults before the tuning of 10C"** in so many words.

### 4.5 The tuning discipline (the owner's guardrail 5)

- **No default of §16 changes without a paired measurement**: the same scenario on the same build with the default as it is and as proposed, in turns (A, B, A, B, …), at least three rounds each, on a quiet machine (the system's busy share recorded beside every reading, as Phase 4B's tables have it; a reading taken while the machine was in use is marked and not used for a decision), the medians and the ranges reported. A change is adopted only where the gain is outside the spread of both series in every round; a gain inside the spread is reported and the default stays. The loopback's own spread is wide and bimodal (Phase 8's M5: 0.52 to 0.54 s or 1.04 to 1.08 s from round to round; Phase 9's S10: 0.98 to 3.5 s for 512 MiB), so a number of the loopback decides nothing by itself: processor time a GiB, peak memory and the bytes the server saw stand beside it, and `--keep-nothing` separates the engine from the disk.
- **D30 under that discipline** (Decision E): S2 on one, eight and sixteen connections at 64 KiB and at 128 KiB, three rounds in turns, the processor time a GiB and the peak memory with the throughput; 64 KiB stays unless 128 is clearly and repeatably better in throughput or processor time at eight to sixteen connections without a cost in memory the target of §1 would feel.
- **The other candidates**: the required marginal gain and the epoch of each mode against S3 and S4 (the controller's own readings of Phase 4B); the write block and the checkpoint interval against S2, S5 and S6 (the bytes the records write, row 2's question); the count of wrong answers a host is allowed (row 1) by a test of the engine first and a reading second; the Economy mode's numbers against S9 and the tray (section 4.7). Every number that moves is edited in `download-engine.md` §16 with the readings that moved it, and every number that stays is listed as read and kept.

### 4.6 The covered-window spike (row 14; the owner's guardrail 5)

Time-boxed to **one half-day and one counted run**. First the cost: S9 with the window open and then covered by another window, three rounds, the WebView's and the engine's processor time; a difference inside the spread of S9 ends the item as "measured and left". Then, only where the cost is outside the spread, whether the shell can tell a covered window at all without a new import in `packetloom.exe` (what Tauri and wry import of `user32.dll` already is read from the desktop baseline; an occlusion check that needs `dwmapi.dll` is out by the condition of section 1.2): the spike ends with a finding in the report and, at most, a §2.1 row that says what a later phase would build. Nothing is built in the spike.

### 4.7 Economy and background behaviour

What the brief asks of Economy and of the program in the background is measured, not assumed: the engine in the tray with no download (D18 of Phase 7 again, with the monitor's panel closed, section 4.1), with one download in Economy (one place, two connections, the pool of 4 MiB, the priority below normal, the progress at two a second), and with three in Balanced minimised (S9); the tray's look at the counts (row 26: a session, a handshake and a log line each time, measured; a session kept for the tray's lifetime where the reading says it is worth it); the events that cross the pipe while the window is hidden (row 40: the delivery report counts them by name; what a hidden page is sent that it cannot use is a finding for 10C); the WebView's active processor time with the window open (row 41, D95: the WebView's processes by state over S9, the progress rate against the page's cost); the scheduler's one timer and the limiter's none, read back from the monitor's thread and timer counts. The defaults that follow from the readings go through section 4.5.

### 4.8 The limit check of the end-to-end script (row 38)

The fifth run's check that the limit is in force reads the server's writes over twenty seconds, which ran ahead of the limit on a runner (128.7 per cent in the sixty-third run; the engine's own intake was at the limit). 10B has the check read the engine's intake — the bytes the row of each download gained over the same twenty seconds, which the page shows and the engine counts — and keeps the server's count as information beside it; the bounds of 70 to 115 per cent apply to the intake.

### 4.9 The profiling of the service (rows 39 to 41)

- **S5 a download** (row 39): `serve` and the pipe in turns on a quiet machine, a thousand files of 1 MiB, with the service's own work a download read from the monitor and the timings of the measurement build (`--timings`: every sync of the file and every write to the records); what Phases 5B to 9 added to the path of a download (the records of a queue, a category, a schedule's look, the media's columns, the thumbnails' cache, the sessions' sealing) is read as a cost each, and what costs more than its share is a candidate for 10C or a finding for the report.
- **The playlist's line** (D151 point 3): the 145 ms an item with the stand-in is the engine's own, since the stand-in answers at once: two starts of a process under a job object, two runs of the wrapper, the writes of a probe's answer and of a transfer's record; measured apart with the monitor and the timings; cut where a write is made twice or a start can be spared, and otherwise reported with the tool's own cost beside it (two starts of the official tool are two unpackings of 30.8 MB; nothing of this phase can make a one-file program unpack less, section 14).
- **The shell and the engine hidden** (row 40) and **the WebView open** (row 41): as section 4.7 has them.

## 5. Work breakdown

| Sub | Content | Line (GiB) |
|---|---|---|
| 10A | The opening commit of section 1.1 (1); the words `stats.get`, `engine.stats`, the topic and the capability, `check-types`; the engine's counters (the pool's reading of the moment, the bytes in and out, the threads; decision I's two calls in `platform-services`); the sampler of the service that lives only while a session listens; the panel of the Resources page and the fake engine's part; `packetloom-cli stats`; the tests of section 7; `api.md` §1.30, `architecture.md` §12 as built, `README.md`; the run of the workflow | 6 |
| 10B | The measurement of `tools.list` and its mend (section 4.2); D78's list (section 4.3); the limit check of the end-to-end script (section 4.8); the profiling of sections 4.7 and 4.9 with the monitor and `--timings`; the covered-window spike (section 4.6); the readings written to `reports/data/phase-10/`; what each reading says for 10C listed in `phase-10-plan.md` §15 | 8 |
| 10C | The paired measurements of section 4.5 for D30 and for every candidate 10B named; the §16 defaults edited with their evidence or listed as read and kept; the engine's tests through the three proxies once per change (not per round); `download-engine.md` §16, `performance.md` §2 | 6 |
| 10D | S1 to S12 at the sizes of section 9 on a quiet machine, S8 on the owner's word, S10 by section 4.4; D18 with the panel; the IDM sentence; `reports/phase-10.md`; the closing run with the six audits on fresh builds; the ledger | 30.5 |
| Contingency | A repeated run, a fix run of the workflow | 3 |
| | **Soft line 55 GiB; hard stop 60** | **53.5** |

The buckets, as sized after section 3.2 (a) and (b), sum to 1.5 GiB under the soft line; the stop is never passed: a reading that would need it is left unmeasured and said so in the report.

## 6. Dependencies and licences

- **No new crate or package.** `platform-services` gains one feature of `windows-sys` it already depends on (`Win32_System_ProcessStatus`, for `K32GetProcessMemoryInfo`; decision I), recorded in `xtask/baselines/library-dependencies.txt`; nothing moves in `Cargo.lock` or `pnpm-lock.yaml` otherwise, and `licenses --check-notices` says so.
- **The opening commit's notices** (section 1.1): `vaapi` and `vapoursynth` added to the FFmpeg entry of `xtask/src/licences.rs`, `THIRD-PARTY-NOTICES.md` written again and checked.
- **IDM** is not installed and nothing of it is read (Decision D).

## 7. Tests

| Layer | Tests |
|---|---|
| `ipc-protocol` | `stats.get` and `engine.stats` pinned to the character; every number of a sample bounded; `check-types` |
| `download-engine` | The pool's reading of the moment under load and at rest; the counters of bytes in and out against the test server's count; the count of wrong answers a host is allowed, where 10C changes it (row 1) |
| `network-manager` | The trust list set up once and again after ten minutes by a clock the test moves; a download that begins inside the ten minutes sets nothing up; two that begin at once read the store once; a read that fails is not kept (D78) |
| `platform-services` | The two calls of decision I: the memory of this process grows with an allocation it makes and shrinks when it is let go; the I/O counters grow with a write and not with a wait, in the form of `processor_time_grows_with_work_and_not_with_waiting` |
| `service-host` | A session that follows `stats` is sent one sample a second and no more; two sessions share one sampler; no sampler and no timer with none; `stats.get` starts nothing; the sample carries no path and no address; `tools.list` twice starts a tool once; the three words that forget; the version asked again after a replacement in place (section 4.2) |
| `media-manager` | The inventory's forgetting by tool, and the key helper shared with the encoders |
| The page | The Resources page's panel: subscribes when opened and seen, unsubscribes when closed, hidden or minimised; the table and the history read as text; the fake engine's samples |
| The CLI | `stats` and `--follow` against the fake engine, with the exit codes of Phase 7 |
| End to end | The limit check by the engine's intake (section 4.8); the panel opened in the fifth run with the status bar's words; D18 at rest with the panel closed (no timer, no sample) |
| Mistakes made on purpose, each found by a test that exists before the mistake | A sampler left running after the last subscriber leaves; a sample sent to a hidden window; a path written into a sample; the trust list set up by every download again; a tool's version answered from memory after `tools.use_own`; the pool's cap reported in place of its use; a default of §16 changed without its evidence in the table (found by the review, not a test, and said so) |

## 8. Privacy and resource checks

- **The monitor costs nothing to nobody**: no timer and no sample without a subscriber; a hidden window subscribes to nothing; D18 shows the programs at rest with the Resources page open and the panel closed exactly as Phase 7 showed them.
- **A sample carries numbers alone**: no path, no address, no name; the log gains nothing by a sample.
- **S8 reaches the hosts the owner names and no other**, watched as the live runs of Phases 8 and 9 were watched; the user's profile folders and `TEMP` compared before and after.
- **The disk**: every scenario's files removed when measured; S6's one output at a time; the ledger per run; nothing kept below `target\tmp` that is not JSON or CSV.

## 9. Measurements

### 9.1 The benchmarks of 10D (`performance.md` §4; the sizes after section 3.2 (a))

| | Scenario | How, and how many | Target (`performance.md` §1) |
|---|---|---|---|
| S1 | Idle: the engine alone; with the shell in the tray; the window open | Ten minutes each, the processor time, the memory, the threads, the sockets, the timers from the monitor and from outside (`scripts/measure.ps1`, D18's form) | Idle processor below 0.5 % of one core; no timer but a schedule's |
| S2 | Loopback at full speed, one and eight connections | `--keep-nothing` at 4 GiB, three runs each, for the processor time a GiB and the peak memory; written at 256 MiB, three runs each (`scripts/engine-measure.ps1`) | The engine's own overhead, read against Phase 4B's table |
| S3, S4 | The server limiting each connection; all together | 256 MiB, three runs each, Performance for S3 and Balanced for S4 as in Phase 4B | The controller converges; no useless connection |
| S5 | 1,000 files of 1 MiB | Three runs, two through the pipe and one through `serve`, with the timings (section 4.9) | Phase 5A's 6.96 s and 12 ms an item explained or recovered (row 39) |
| S6 | One large file | Once at 8 GiB and twice at 1 GiB, the output removed between runs; the peak memory against the pool of the mode | Memory independent of the file's size: within 8 MiB of the pool, and the two sizes within 8 MiB of each other |
| S7 | Injected latency, loss and resets | 256 MiB, three runs, the test server's faults (`scripts/engine-harness-test.ps1`'s cases) | Retries bounded; the file whole |
| S8 | Real downloads over the internet link | The two files of the live checks and the mirror's file, three rounds in turns, on the owner's word; the spread reported | Real throughput with its variance; no target |
| S9 | Three downloads with the window open, minimised and closed | 256 MiB each, three rounds, the WebView's and the engine's processor time by state (`scripts/measure.ps1`, Phase 6's M6 form) | The UI's cost read against Phases 5B, 6 and 7 (rows 40, 41) |
| S10 | A conversion beside a download | Reused from 9D, or spot-checked (section 4.4) | As 9D read it |
| S11 | Start-up: the engine to ready; the shell to first paint | Twenty starts, the medians | Read against Phase 5B's step 10 |
| S12 | 100,000 records: scroll, sort, search | Three runs of the end-to-end script's second run with its timings | Read against Phase 5B |

### 9.2 The measurements of 10B (M1 to M6)

| | What | How | Target |
|---|---|---|---|
| M1 | `tools.list` ten times in one run | The tool's starts counted, the `_MEI` folders, the time of each answer, before and after the mend (section 4.2) | One start a copy a run; a list in under 50 ms after the first |
| M2 | The trust list | A thousand downloads with the list set up once against each setting it up (section 4.3) | About 3 ms of processor time a download saved; no change in what a connection trusts |
| M3 | The tray and the hidden page | The sessions and the log lines of the tray's looks; the events across the pipe while hidden, by name (section 4.7) | What a hidden page is sent that it cannot use: zero, or named |
| M4 | The playlist's line | 50 items through the stand-in with the monitor and the timings (section 4.9) | The 145 ms an item split into its parts; what can be spared, spared |
| M5 | The covered window | S9 open and covered, three rounds (section 4.6) | A difference inside S9's spread ends the item |
| M6 | The sampler itself | The engine with one subscriber for ten minutes against none | The sampler's own cost below 0.1 % of one core |

## 10. Exit criteria

1. The four subphases are done and committed, each closed by its checks and a green run of the workflow.
2. The format check, the lints, all Rust tests, the interface's checks, the architecture check and the licence check pass on Windows, on the final tree, in one closing run; the six audits pass on fresh builds, the engine's Windows baseline at 35 names and 19 libraries, `packetloom.exe`, `packetloom-bridge.exe` and `packetloom-cli.exe` unchanged; the smoke test, the isolation self-tests and the end-to-end script pass.
3. Every test of Phases 3 to 9 passes, unchanged in what it asserts; a test that had to change is listed with the reason.
4. The monitor serves `stats.get` and `engine.stats` as `api.md` reserved them, costs nothing with nobody listening (M6, D18), and shows on the Resources page and in the CLI.
5. Every default of `download-engine.md` §16 is either changed with its paired evidence or listed as read and kept (section 4.5); D30 is decided (Decision E); the rows of `roadmap.md` §2.1 that waited for "the other numbers" are closed or moved with a reason.
6. The benchmark report holds S1 to S12 in the form of `performance.md` §7, each target of §1 met or its miss explained with its evidence; S8 with its spread; S10 by section 4.4; the IDM sentence of Decision D.
7. The protocol is still version 1; the page of Phase 9 works against the engine of this phase; nothing is installed.
8. The disk writes are counted run by run, and the report holds the ledger against Decision B.
9. The phase report is delivered.

## 11. Risks and stop conditions

- **A reading that will not settle**: the loopback's bimodal behaviour (section 4.5) can leave a paired measurement undecided; the discipline keeps the default and reports the spread, and the phase does not spend a second ledger on it.
- **The sampler and the baseline**: a counter that needs a call outside `kernel32.dll` is not added; the monitor reports that number as `unavailable`, as it does the GPU.
- **S8 and the mirror**: a mirror that throttles or redirects across hosts is reported as seen; the watch names every host, and an unnamed one stops the run.
- **The stop conditions**: the ledger at 60 GiB (the soft line of 55 is said when it is passed, with what passed it); a new import in any of the six programs; a benchmark that damages a file (none has, in nine phases); a test of Phases 3 to 9 that has to change in what it asserts without a reason the owner accepts.

## 12. Commitments

- No new crate or package; no change to the protocol's version; no new import in `packetloom.exe`, the bridge or the CLI; rule 10 untouched; the engine's baseline at 35 names; nothing installed; S8 on the owner's word; every default changed with its evidence; the ledger per run.

## 13. Documents brought into line after approval

`api.md` (§1.30 the monitor as served; §1.6 and §1.7's reserved rows marked as served), `architecture.md` (§12 as built), `feature-spec.md` (§4.11 as built), `performance.md` (§2 the budgets read again, §4 the Phase 10 table), `download-engine.md` (§16 with the evidence of each default, §17 the sampler's timer), `security.md` (§12 privacy: a sample carries numbers alone), `README.md` (`packetloom-cli stats`, the scripts), `roadmap.md` (D157 and on; §2.1 closed rows), `THIRD-PARTY-NOTICES.md` (the opening commit), this plan's as-built sections.

## 14. What is parked, and why nothing here depends on it

The Unix process group and `nice` (Phase 11, Decision F); migration 11 for a playlist item's reason (Decision G); the one-file tool's unpacking at each start (nothing of this phase can make PyInstaller unpack less; the version cache spares a start, and the item stays as the tool's nature); a typed address that takes the field's folder and not its category's (row 37; a later phase); the covered window's detection where the spike finds it needs a new import (section 4.6); the IDM comparison (Decision D; `performance.md` §6 stands); the Phase 7 owner items (the check in branded Chrome, the private key of the Chromium extension off OneDrive, `dev.dlm.placeholder`); the GPU counters (Decision A).

## 15. As built in 10A (2026-12-26)

What 10A built against sections 1.1 (1) and (2), 4.1 and 7, and where it settled something otherwise (`roadmap.md`, D157):

- **The opening commit** (`dbe1a15`) folded in the five findings of the owner's audit of 9D and the two script items as section 1.1 (1) lists them; D156 is confirmed and Phase 9 closed.
- **The words** are as section 4.1 has them, with two things settled otherwise: the processor share is a whole number of tenths of a per cent (`processor_tenths`), since the protocol writes no fraction and an event has to be comparable whole; and a reading the system does not say is left out of the sample rather than sent as null, as every optional field of the protocol is.
- **The two calls of decision I** are made, `K32GetProcessMemoryInfo` under `Win32_System_ProcessStatus` and `GetProcessIoCounters` under `Win32_System_Threading`, behind `system::process_memory` (`PrivateUsage`, and `PeakPagefileUsage` for the most) and `system::process_io`; the one file with `unsafe` makes twenty-four calls; the engine's baseline stays at 35 names and 19 libraries, which 10A's audit holds.
- **The sampler** is the service's and lives only while a session follows the topic, as section 4.1 asks: the router tells the service of the first subscriber and the last to leave, the timer ticks only meanwhile, and `stats.get` reads against no snapshot. One deviation: the runtime's blocking threads are not in the sample, since Tokio counts them only under `tokio_unstable`; the worker threads and the tasks alive are.
- **The panel and the command line** are as section 4.1 has them; `stats --follow` collects its samples and prints them when the span ends.
- **Not built in 10A**: the end-to-end script's look at the panel and D18 with the panel closed (section 7, "End to end"), which 10B makes with its other change to the script (row 38) and its reading of D18.
- **The hundred-and-second run** (`3be2a18`) passed on Windows and failed on Linux in one test of the service, which assumed the processor share that Windows alone says: on Linux and macOS `platform-services` asks the system for none of the process's processor time, memory and I/O (`system.rs`, as Phase 7 left it), and a sample there has its interval, the engine's own readings and the processors' count and nothing of those (`api.md` §1.30). The fix expects of each reading what the crate says of the system it runs on, with no `cfg` outside `platform-services`, and went with the findings of the owner's audit of 10A: every tool process the live script sees is recorded with `of_the_run`, those outside the run listed and expected none (M-a); the features of the two calls said right (M-b); `stats --follow` says in its usage that it prints together at the end (N1); the share is clamped to every processor of the machine (N2); and a session that goes without a word is tested to take the sampler with it, at the router and at the front door (N3). The hundred-and-third run carries it.
- **The ledger** of 10A is in `reports/data/phase-10/written.csv`.

## 16. As built in 10B (2026-12-26 and 27)

What 10B built and measured against sections 4.2, 4.3, 4.6 to 4.9 and 9.2, and where it settled something otherwise (`roadmap.md`, D158):

- **M1, `tools.list`** (section 4.2): measured first, as the owner asked. In one run of the engine the ten listings started the official tool not once; the one start was the cold first listing of the run. What 8H saw was the cold listing of each of its engine starts and `tools.install`'s double start (the program asked to verify the fetch, forgotten, asked again by the listing after), 4.5 s and 2 × 30.8 MB, measured before the mend. The listings took 21 to 87 ms, most of it `find::on_path` opening every folder of the `PATH` to compare it with the working folder before looking for the file. Mended: the install remembers the verified version; the three words forget by tool, FFmpeg and FFprobe together; one key helper for the version, the encoders and the probe; the `PATH` looked at only when no own or fetched copy answers, and compared only on a hit. After: 9 to 29 ms a listing, one start a copy a run (`reports/data/phase-10/tools-list-before.json`, `-after.json`, `-after-unwatched.json`). The wrapper of the media manager logs no start of its own: the starts were counted from the system's table of processes and the `_MEI` folders.
- **D78** (section 4.3) as the section has it, with the lock held while the store is read; the engine's tests plain and once through each proxy. M2: 14.06 to 9.89 ms a download (`serve`), 15.86 to 9.22 (the pipe), at 64 KiB a file (`scripts/engine-measure-service.ps1 -FileBytes`, a size added for the reading), one run each; the saving 4 to 6 ms a download, above the plan's 3.
- **`processor_ms`** optional on the owner's word with D157's confirmation.
- **The end-to-end script** (section 4.8): the limit by the engine's intake at its door; the fold Monitor opened in the fifth run and read against the status bar. Passed whole on the third run of the day (168 checks); the two runs before it broke on changes of the window's focus from outside the script, and on a wrong field name in the new check.
- **D18 and M6** (sections 4.1 and 4.7): the engine at 0.000 s over ten minutes with the Resources page open and the fold closed; 0.094 s with it open (0.016 per cent of one core, under the 0.1 of section 9.2); the WebView 0.79 per cent for the table once a second.
- **S9 with the covered state, M3, M5, rows 40 to 42** (sections 4.6 and 4.7): the covered window costs what the open one does (the WebView 7.1 to 7.2 per cent against 4.9 to 6.4), minimised 0.2 to 1.7, in the tray 0; the shell 0.000 hidden; nothing crosses the pipe to a hidden page; the tray looks five times a round, a session, a handshake, three requests and a log line each; two rounds whole and the third broken off after two of its four states. The spike ends as "measured and left", with `roadmap.md` §2.1 saying what a later phase would build (`reports/data/phase-10/s9-covered.json`).
- **M4** (section 4.9): 24.1 ms an item of engine time for the line of fifty, the monitor and the job counters agreeing; 8H's 145 ms not reproduced; nothing cut (`reports/data/phase-10/m4-playlist.json`).
- **Row 39, S5 a download**: read with M2 at 64 KiB; the measurement build's timings not used (`serve` takes none, the harness runs no thousand); 10D's S5 at 1 MiB reads it again.
- **The ledger**: 10.81 GiB against the line of 8 GiB, the end-to-end script run three times (0.9 GiB each), the engine's tests through three proxies (1.6 GiB) and S9 (0.85 GiB) the largest of it; the phase at 16.76 GiB of its soft line of 55.

**Candidates for 10C**, each with the paired measurement of section 4.5 that decides it:

| Candidate | What 10B read | The paired test of 10C | What would move |
|---|---|---|---|
| The records' writes a download: the write-ahead log and the checkpoints | 207 KB written beside each file of 64 KiB (1,000 downloads: 275 MB written for 64 MB of files; 1.3 KB of database growth a download); 87 KB an item of the playlist's line | S5 at 1,000 × 64 KiB, `serve`, the bytes written beside the files and the processor time a download, with the checkpoint interval of §16 and the records' durability as they are and as proposed, three rounds in turns | `download-engine.md` §16: the checkpoint interval; `storage`'s write-ahead log settings (row 2's question) |
| D30, the buffer of a connection (Decision E) | Not read in 10B | S2 on one, eight and sixteen connections at 64 and at 128 KiB, three rounds in turns, the processor time a GiB and the peak memory | §16: the buffer |
| The rate of the numbers to the page against the page's cost | The WebView at 4.9 to 6.4 per cent of one core with the numbers four times a second (Balanced); Economy sends two | S9 open in Balanced against Economy's rate, three rounds in turns, the WebView's processor time and what the page shows | §16: the progress interval of a mode (section 4.7) |
| The events a download sends a client that follows it | 5 events a download in S5's form (added, updated, completed, the numbers); 3.3 an item of the playlist's line, `download.updated` twice | S5 with a client that follows `downloads` and one that does not, the service's user time a download | Nothing of §16: a finding for the report unless a write is made twice |
| The required marginal gain and the epoch of a mode | Not read in 10B | S3 and S4 as section 4.5 has them | §16: the controller's numbers |
| The count of wrong answers a host is allowed (row 2) | Not read in 10B | A test of the engine first, a reading of S7 second | §16 |

What 10B did not find a candidate in: `tools.list` (13 ms a listing after the mend), the trust list (built), the sampler (0.016 per cent), the tray's looks (five a round), the playlist's line (two starts an item are the probe and the transfer).
