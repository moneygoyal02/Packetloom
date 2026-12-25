# Performance Plan

| | |
|---|---|
| Phase | 2 — Architecture (first baseline in Phase 3, engine baseline in Phase 4, report in Phase 10) |
| Status | Plan approved by the project owner on 2026-12-01. **This document contains no results.** The first measurements, of the empty shell on Windows, are in `reports/phase-3.md` §6. The first measurements of the engine are in `reports/phase-4a.md` §6: one connection on the loopback interface, on Windows (S2 with one connection, the same over TLS, S6, and the comparison of a 256 MiB with an 8 GiB transfer). One target of section 1, "memory independent of file size", was not met in its first wording: a 256 MiB and an 8 GiB transfer, as they ran, differed by 13.1 MiB. The owner reworded it on 2026-12-02 (`roadmap.md`, D22). In its present wording it is met: no measured transfer exceeded its buffer pool by more than 4.4 MiB, and the two sizes differ by 0.07 MiB when both fill the pool (`reports/phase-4a.md` §9). The measurements of Phase 4B are in `reports/phase-4b.md` §6: S2 with eight connections, S3, S4, S6, and the memory target with eight connections. As the engine was first built, eight connections exceeded the target; with the buffer a connection is read into held to 64 KiB (`roadmap.md`, D30) no measured transfer exceeded its pool by more than 5.1 MiB, and the two sizes differ by 0.02 MiB with eight connections. That report also shows that the processor time for a gibibyte cannot be compared between two days on the development machine: it depends on which cores the system gives a run (§6.6). The measurements of Phase 5A, with the engine behind the protocol, are in `reports/phase-5a.md` §6: S5 through the download service in each mode, the engine's side of S12 with 100,000 downloads on record, read in the crate, through the client of the desktop program and through the pipe of `dlm-engine serve`, the memory ceiling over TLS on four threads, what the service costs beside the engine, the digests, a start after an unclean end, and S11 for the desktop program with the engine inside, in turns with the program without it. The ceiling on memory holds for the engine there, 5.5 to 5.7 MiB above the pool; the service has 9 to 11 MiB of its own beside the pool, and how the ceiling is to be worded for that process is put to the owner (§7.1 of that report). The [Phase 5B step 10 report](reports/phase-5b-step-10.md) covers S9, S11, the interface side of S12, idle resources and the progress-message limit missed during a burst of completions. The [Phase 5B closing report](reports/phase-5b.md) records the corrected burst, four scroll cycles in one renderer and the follow-ups for Phase 10. |
| Brief sections | §6, §19, §20, §21 |

## 1. Targets and how each is measured

The brief's targets are engineering goals, not promises. Each has one definition so results are comparable across phases and platforms.

| Target | Definition | Method |
|---|---|---|
| Idle CPU below 0.5 % | $100 \cdot \Delta t_{cpu} / \Delta t_{wall}$ for the engine process, as a percentage of one logical core, over 10 minutes with no active download and no window | Process CPU-time counters read at start and end |
| Engine memory below 100 MB | Steady state with three active downloads in Balanced mode. Windows: private working set. Linux: proportional set size. macOS: physical footprint. Peak values also recorded | OS process counters |
| Negligible GPU use | Engine: no graphics library in its dependency graph. UI: GPU utilisation of the WebView's processes with an active list on screen | Dependency check; Windows GPU counters. macOS and Linux measured with platform tools by hand, or reported as not measured |
| 2–4 progress updates per second | Progress messages per second received by a subscriber | Counting subscriber in a protocol test |
| Memory independent of file size | Peak engine memory of one transfer never exceeds the buffer pool of its mode by more than 8 MiB, whatever the file size; and two transfers that both fill the pool differ by less than 8 MiB | Generated-stream tests. The first part is judged over every measured transfer. The second compares a 256 MiB and an 8 GiB transfer whose writes are held back, so that both fill the pool. Reworded on 2026-12-02 by decision D22. The first wording compared the two sizes as they ran, which measures how far the pool filled and not what the size of the file does: a small file that the disk keeps up with ends before it needs its whole pool |
| No unbounded tasks or threads | With 1,000 queued downloads, live async tasks and OS threads stay within the configured ceilings | Runtime metrics and thread count |
| No polling loops | An idle engine has no pending timer other than schedule deadlines. As built in Phase 6 (`api.md` §1.15): the download service has one pending timer while a schedule is enabled, its sleep towards the next moment of interest in slices of at most sixty seconds, and none while no schedule is; a speed limit adds no timer and no task, since the limiter sleeps the connection that asked and nothing else (`download-engine.md` §14). As built in Phase 8, subphase 8E: a delegated transfer at work has a timer of its own beside the tool's process, a look at the tool's progress every 250 ms for the record (`crates/service-host/src/downloads/delegated.rs`), which ends with the transfer; an idle engine has none of it | Timer inventory test (`Timers` in `crates/service-host/src/downloads/mod.rs`, asked by the tests of the schedules); context switches per second |
| Stable after frontend reload | A transfer continues and completes across a page reload and a window close | End-to-end test |
| No corrupted files | Hash of every transferred file equals the generator's, including fault-injection and kill tests | Every transfer test |

The UI's own cost (WebView processes) is measured and reported separately from the engine, as the brief specifies.

## 2. Design-time budgets

These are budgets the design is built to stay within, in Balanced mode. They are estimates until measured.

| Component | Budget | Basis |
|---|---|---|
| Buffer pool | 16 MiB, hard cap | Fixed pool; see `download-engine.md` §8.1 |
| SQLite page caches | 4 MiB as built; the plan said 6 | One connection that writes and one that reads, 2 MiB each (Phase 5A). The plan had two readers |
| The download service around the engine | 9 to 11 MiB, measured | Private memory of `dlm-engine serve` beside its buffer pool, on Windows in Phase 5A: 11.1 MiB at rest with 100,000 downloads on record. Its runtime of four threads, the router, the database's two connections and the log. For a moment 34.5 MiB at a first start that cuts 575,638 entries of history and makes a snapshot (`reports/phase-5a.md` §6.3) |
| Connection state (TLS and HTTP) | About 0.12 MiB for each connection | Measured on Windows in Phase 4B with eight connections and the pool in full use: 0.82 MiB more than with one. It was 0.48 MiB for each before the buffer a connection is read into was given a size of 64 KiB (`roadmap.md`, D30). Up to 16 connections; sixteen were not measured |
| In-memory download records | Active and queued downloads only | History stays in SQLite |
| Media processing | None in the engine process | Child processes with their own limits |
| Thumbnail generation | None in the engine process; one job at a time | Disk cache capped at 200 MiB |

## 3. What the design already does for each resource

| Resource | Lever |
|---|---|
| CPU | Event-driven I/O; one copy per byte; hashing outside the network path; progress coalesced; no timers when idle; connections added only for measured gain |
| Memory | Fixed pool with backpressure; windowed list queries; history not held in memory; WebView released when the window closes |
| GPU | No engine graphics; no continuous animation; no rendering while hidden |
| Disk | One partial file and no rebuild pass; block-sized positional writes; one sync per checkpoint interval; one database transaction per interval |
| Network | Keep-alive reuse through bounded request spans; per-host ceilings; backoff that respects the server |

## 4. Scenarios

| ID | Scenario | Answers |
|---|---|---|
| S1 | Idle: engine alone; engine with shell in tray; shell with window open | Idle CPU and memory of each part; processes, threads, open sockets, listening ports and wake-ups at idle |
| S2 | Loopback at full speed, 1 and 8 connections | CPU seconds per GiB and peak memory: the engine's own overhead |
| S3 | Server limiting each connection (for example 2 MiB/s, up to 16 connections) | Acceleration factor and time to converge |
| S4 | Server limiting total throughput | That the controller does not add useless connections |
| S5 | 1,000 files of 1 MiB | Per-download overhead, database write volume |
| S6 | One 8 GiB file | Memory flatness, checkpoint cost |
| S7 | Injected latency, loss and resets | Retry overhead and stability |
| S8 | Real downloads over the internet link | Real-world throughput, with variance reported |
| S9 | Three downloads with the window open, minimised and closed | Cost of the UI |
| S10 | A conversion running during a download | Whether media work slows transfers |
| S11 | Start-up: engine to ready; shell to first paint | Start-up time |
| S12 | History of 100,000 records: scroll, sort, search | List responsiveness and memory |

S1–S7 and S9–S12 use the local fault-injection server and are repeatable. S8 depends on the network and is reported with its spread.

**The measurements of Phase 6** (`phase-6-plan.md` §9; the numbers with their conditions in `roadmap.md`, D104 and D105, and in `reports/phase-6.md`):

| ID | Scenario | Answers | Result |
|---|---|---|---|
| M1 | One download at 1, 4 and 16 MiB/s against a server at full speed, one and eight connections, thirty seconds, three runs each | Accuracy of a limit | Measured in 6C: 99.4 to 100.3 % of the limit over thirty seconds, 105.7 to 109.8 % in the busiest second, with the reservation kept across reads (D105) |
| M2 | Four downloads under one limit of 4 MiB/s, thirty seconds, three runs | Fairness under a limit | Measured in 6C: each within 1.3 % of a quarter; the round-robin bucket of the plan's §4.5 was not needed |
| M3 | The program at rest with a schedule enabled and none, ten minutes each; one download limited to 4 MiB/s against one at full speed, in Balanced | What a schedule and a limit cost | Measured in 6G (`reports/phase-6.md` §6). At rest, in the tray, ten minutes each: 0 s of processor time for the shell with a schedule enabled and 0 s without (21 readings each; 9.1 and 9.5 MB of private working set, 30 threads, 324 and 335 handles, no socket in 1,311 readings of `netstat`); the timer inventory holds by test (one timer with a schedule, none without). The transfers, at 512 MiB each by the owner's decision of 2026-12-18, through the service on the loopback: at full speed 487 MiB/s, 1.05 s, 1.22 s of processor time a GiB, 19.3 MiB of private memory at the peak; limited to 4 MiB/s, 128.0 s, 2.25 s a GiB, 10.2 MiB; one connection in both. **The target as worded is missed:** the limited transfer costs more processor time a gibibyte, since the costs the service pays by the second (the checkpoints, the progress numbers, the limiter's wake-ups) run over 122 times as many seconds, 1.13 s of processor time over 128 s against 0.61 s over 1.05 s, which is 0.9 % of one core; and it ends with the same one connection, not fewer. The full-speed leg ran 1.05 s, which is coarse for a reading of processor time taken from the process at its exit (the clock ticks every 15.6 ms, about 2.6 % of its 0.61 s): noted, and not run again at a gibibyte |
| M4 | 100,000 downloads in one queue: a move to the top, to the end, a removal in the middle, a list by queue | What the order of a queue costs | Measured in 6B: at 10,000 rows 54, 94 and 54 ms, within the target; at 100,000 rows the dense renumbering stalls the service's task and the checkpoint write for 2.0 to 2.1 s, above the 250 ms target, while the list by queue stays within `database.md` §6 (22 ms or less). Kept for Phase 6 by the owner's decision; gapped positions are a Phase 10 item (D104) |
| M5 | The engine's start with 100,000 on record, five queues, three schedules | What recovery costs at a start | Measured in 6G (`reports/phase-6.md` §6; `reports/data/phase-6/service-starts.csv`): five starts of each kind, the first list answered 63 ms after the start with an empty record (median), 77 ms with 100,000 downloads paused in five queues with three daily schedules, 14 ms more and **within the 36 ms of D95**; with the 100,000 queued or held in idle queues 165 ms, 102 ms more, since the start builds the five lines of 20,000 each before it answers. The first start of each full record took 266 to 331 ms, the day's snapshot of the database; the handshake answered in 42 to 93 ms whatever the record |
| M6 | S9 with two queues and a limit | That the page's cost did not grow | Measured in 6G (`reports/phase-6.md` §6; `reports/data/phase-6/m6-s9.json`): S9 as in step 10 of Phase 5B, with downloads 2 and 3 in a second running queue and the limit for everything at what the three servers allow together, three rounds, and a control of two rounds on the same build with one queue and no limit. The shell with the window open 3.1 to 4.1 % of one core (5B: 2.7 to 7.4 %), minimised 1.5 to 3.0 %, in the tray 1.7 to 2.4 %; the WebView minimised 0.2 to 1.7 %, in the tray 0; its memory 188 to 203 MB; the progress messages 230 to 234 a minute, at most 4 in a second; the window opened again from the tray in 703 and 717 ms. **The WebView with the window open is above the spread of Phase 5B:** 5.2 to 8.2 % of one core (median 6.2) where step 10 had 2.0 to 5.1 %, and the control 4.2 to 4.4 %: about a point and a half is the page as 6F left it, and about two more come with the queue's groups and the limit shown. A Phase 10 profiling item (D113) |

**The measurements of Phase 7** (`phase-7-plan.md` §9; the engine in a process of its own, reached through its endpoint; the numbers with their conditions in `reports/phase-7.md` §6 and `reports/data/phase-7/`; D130):

| ID | Scenario | Answers | Result |
|---|---|---|---|
| M1 | A request and its answer over the pipe, 1,000 times in each of five starts; the first list of 100,000 downloads after a start, through the pipe and through `serve` | What the endpoint costs | Measured in 7G: round trips with medians of 0.22 to 0.71 ms (`serve` 0.15 to 0.41), **within the target of 1 ms**; the first list 99 to 189 ms through the pipe (median 139) and 78 to 363 through `serve` the same hour (median 256), **within the 20 ms of the target against the same hour's `serve`**, and 62 ms above Phase 6's 77 ms, which the hour's noise does not let be told apart. The machine was in use |
| M2 | A download begun in Edge, fifty times, twice | How fast a capture is | Measured in 7G: from the browser's request to the engine's answer a median of 157 ms (123 to 257) and 206 ms (132 to 374); every one taken, none near the extension's 1,500 ms, so in none did both sides keep a copy. **Within the target** |
| M3 | S1 with the three processes: the shell with the window open, minimised and in the tray, and the engine alone after a quit with `engine.background` on, ten minutes each; the sockets of each process | What Stage B costs at rest, and D18 | Measured in 7G: the shell 0 s of processor time open, 0.016 % of one core minimised and 0.005 % in the tray, 8.9 to 9.1 MB, with no socket in 3,649 readings; the engine beside it 0 s and 6.5 to 6.7 MB; alone, once the download it kept after the quit was complete, 0 s and 7.1 MB with a schedule on record, and without one ending by itself ten seconds after its last client. **Within the targets**, the engine alone below Phase 6's tray figures for the one process; the WebView's own connection to Microsoft the only socket seen |
| M4 | S9 as in Phase 6's M6, with the engine apart | That the split did not cost the page or the engine | Measured in 7G: the WebView with the window open 5.7 to 6.1 % of one core, **within Phase 6's 5.2 to 8.2**, its memory 188 to 189 MB; the shell 0.41 % open and 0 hidden; the engine 3.1 to 4.0 % open, 2.5 to 4.8 minimised, 2.7 to 4.9 in the tray. **The shell and the engine together are partly above Phase 6's spread for its one process** (open 3.5 to 4.4 against 3.1 to 4.1; minimised 2.5 to 4.9 against 1.5 to 3.0; tray 2.7 to 4.9 against 1.7 to 2.4), the highest values in the first round, the system 28 to 32 % busy against 18 to 20; the two processes about 5 MB above the one. A Phase 10 item (`roadmap.md` §2.1). The shell held no socket in about 17,000 readings during the transfers |
| M5 | 1,000 files of 1 MiB through the pipe (S5); the progress messages to a page over the pipe | That the pipe carries the engine's rates without loss | Measured in 7G: S5 in the Balanced mode 22.5 s, 44.4 files a second, 46 ms of processor time each, **missed against Phase 5A's 6.96 s**, and not the pipe's doing: two hundred files each way the same hour, `serve` 53.9 a second and the pipe 47.6, 41 and 46 ms each. A Phase 10 item. The events: 5,000 read through the pipe, five for each download, every completion seen; to the page, from S9: 248 to 251 progress messages a round, at most four in a second, none lost and none undelivered. **The second part holds** |

**The measurements of Phase 8** (`phase-8-plan.md` §9; the media manager with the stand-in for yt-dlp of the tests, and once with the official yt-dlp 2026.12.12 on this machine (Decision K); the numbers with their conditions in `reports/phase-8.md` §6 and `reports/data/phase-8/`; D151):

| ID | Scenario | Answers | Result |
|---|---|---|---|
| M1 | `media.probe` fifty times with the stand-in answering at once, against the stand-in started by hand fifty times; the official tool once, its start timed and what it unpacks measured | What a probe costs beyond the tool's own run; what the real tool's start costs | Measured in 8H (`scripts/engine-measure-media.ps1`): through the engine a median of 62.9 ms (36.8 to 104.9), the stand-in by hand 44.8 ms, so the engine's own cost is 18.1 ms, **within the 50 ms of the target**. The official tool (`scripts/engine-live-media.ps1`): `--version` in 2,086 ms, unpacking 30,819,196 bytes into its temporary folder (`_MEI<number>`, removed at its orderly end); a probe of a file of Wikimedia Commons answered in 3,539 ms, one of a video of YouTube in 9,780 ms, the latter with 11.6 MB of JSON read, 11.2 MB of it automatic captions (the cap of a probe raised from 4 to 32 MiB for it, and those keys passed over as the document is read) |
| M2 | A delegated transfer of 512 MiB through the stand-in, which writes the file in steps of a mebibyte with a line of progress for each; the official tool beside the one delegated transfer of the live check | The engine's cost beside a delegated transfer | Measured in 8H: 512 MiB in 18.36 s, the engine's processor time 0.156 s, which is **0.85 % of one core and 0.31 s a GiB**, its private memory from 7.93 to 8.59 MB (**0.65 MB of growth**), both within the targets (5 % and 5 MB); the stand-in's own cost apart, 11.8 s of processor time (a debug build that computes every byte). With the official tool: the 2,047,568-byte file of the live check, the engine's processor time 0.016 s over the tool's 10 s (its extraction included), its private memory at most 7.8 MB. A 512 MiB file through the real tool against the test server was not run: a probe of a loopback address is refused by design (D147), and the media the owner named offer no large single-file stream that is delegated |
| M3 | A playlist of 1,000 items imported from a fixture through the stand-in; its first and last pages of 100; the line queuing the first 50 with the stand-in transferring 100 KB each | What a playlist costs | Measured in 8H: the import answered in 88.4 ms whole, the stand-in by hand 44.4 ms, so **44 ms beyond the tool** (target 2 s), the engine's memory 0.11 MB up; the first page in 9.1 ms, the last in 6.7 ms (**target 200 ms**); the line: 50 of 50 completed in 7.25 s, the engine's private memory **1.75 MB up at most** (target 10 MB), 10.4 MB after; its processor time 7.27 s over those 7.25 s, about 145 ms an item for a probe run, a transfer run and the writes of each, which is a Phase 10 profiling item (`roadmap.md` §2.1). What the line writes to the tools' temporary folder with the official tool, from M1's one start: about 1.5 GB for 50 items and about 31 GB for 1,000 (two starts an item, 30.8 MB each; the plan's estimate was 50 MB a start) |
| M4 | 50 downloads begun in Edge behind the test server's sign-in, the host granted the browser's session and a `Cookie` header of 4 KiB going with the browser's request and the engine's (`scripts/desktop-e2e-browsers.ps1 -MeasureSession 50`; `reports/data/phase-8/m4-captures.csv`) | That a session does not slow a capture | Measured in 8H's window run: every one taken, the browser's copy erased; from the browser's request to the engine's answer a median of 149.5 ms (100.2 to 225.4), to the engine's first request 147.1 ms, the engine's own part 13.5 ms (11.0 to 62.0); none at or after 1,500 ms. **Within 20 ms of Phase 7's 157 ms**, and under it |
| M5 | A plain file of 512 MiB from the test server, once as an ordinary download and once queued through `media.enqueue` as a native transfer; then 256 MiB three rounds each, the two taking turns | That the native media path is the engine's own download | Measured in 8H: at 512 MiB the ordinary download 2.05 s and 0.703 s of processor time (1.41 s a GiB), the native media transfer 1.13 s and 0.734 s (1.47 s a GiB): **processor time within 4.4 %** (target 10 %); the elapsed 45 % apart, the ordinary one being the run's first transfer. At 256 MiB, three rounds taking turns: processor time medians 0.391 s and 0.375 s (**4.1 % apart**); the elapsed of both ways either 0.52 to 0.54 s or 1.04 to 1.08 s from round to round, the medians 0.54 and 1.04 s, so **the elapsed target of 5 % cannot be judged on the loopback at this size**: the server and the disk, not the path, decide it. The row of the native transfer says `delegated: false` and it goes through the coordinator as a typed download does |

## 5. Hardware tiers

| Tier | Available now | Plan |
|---|---|---|
| Mid to high | This development machine: Intel Core i5-12500H (12 cores, 16 threads), 31.7 GB RAM, Windows 11 | Reference for all Windows results |
| Low end | None | Approximated on the same machine by restricting the process to two cores, capping CPU rate and memory. Labelled as an approximation. Real low-end results need real hardware |
| macOS, Linux | None locally | CI runners for functional results; performance numbers need a physical machine and are reported as missing until one is used |

## 6. Comparison with IDM

A comparison is made only under these conditions, and only its measured results are reported:

1. The same files from the same servers, over the same network, in the same session.
2. Equivalent connection settings. IDM's configured maximum is read from its interface and matched.
3. Alternating order (A, B, A, B, …) with at least five runs each, to cancel drift in network conditions.
4. Different URLs or cache-busting where a CDN would favour the second request.
5. Reported per tool: median and range of throughput, CPU time, peak memory, and disk bytes written, using the same OS counters for both.
6. IDM is treated as a black box: it is run and measured, nothing more.

IDM is not installed on the development machine. This comparison waits until the user installs it. Until then the project makes no statement about being faster or lighter than IDM.

## 7. Report format

Every phase report carries actual measurements for the scenarios that phase can run. The first are the shell baselines in `phase-3-plan.md` §7. Each phase report and the Phase 10 benchmark report record:

- Date, commit, build profile, OS version, hardware, power state (mains or battery).
- Scenario, settings and mode.
- Number of runs, median, minimum and maximum.
- Any target missed, the profile evidence, and the planned change.

A target that cannot be met is documented with its cause. Data integrity and reliability are never traded for a number.
