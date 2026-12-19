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
| No polling loops | An idle engine has no pending timer other than schedule deadlines. As built in Phase 6 (`api.md` §1.15): the download service has one pending timer while a schedule is enabled, its sleep towards the next moment of interest in slices of at most sixty seconds, and none while no schedule is; a speed limit adds no timer and no task, since the limiter sleeps the connection that asked and nothing else (`download-engine.md` §14) | Timer inventory test (`Timers` in `crates/service-host/src/downloads/mod.rs`, asked by the tests of the schedules); context switches per second |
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
