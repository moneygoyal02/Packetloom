# Phase 11 — the three systems, the layers of isolation and the reliability

| | |
|---|---|
| Phase | 11 (`docs/phase-11-plan.md`, approved 2026-12-27; subphases 11A to 11H) |
| Status | **In progress.** This file is begun in subphase 11D with what the plan asks the report to hold before the closing (the review of the crash path, the restart test's instructions); 11H writes the rest (`phase-11-plan.md` §12). 11A `76ce7c3` (D162), 11B `7aa7a31` (D163), 11C `76ea14a` + `a707d38` + `4526a9b` (D164), 11D `3021bca` + `693604a` + `dd2accc` (D165, confirmed pending its green run), 11E begun with the commit of its two self-driven scripts (D166, put to the owner) |
| Report | The points of `phase-11-plan.md` §12 once 11H closes: what was built on each system, the tests, the runs of the three jobs, the audits against the baselines of three systems, the reliability and the security report, the owner's checklist on real hardware, the rating of Phase 10 appended to `reports/phase-10.md` §8.4 |

## 1. What was implemented

Sections 1 to 6 are written by 11H with the whole phase before them. Until then `docs/roadmap.md` §9 (revisions 125 onward) and the decisions D161 to D165 say what each subphase built and what was settled on the way.

## 7. What the owner runs by hand

### 7.1 The restart of Windows (11D, `phase-11-plan.md` §4.6)

Not run by 11D and not marked done: the test restarts Windows, which only the owner does. The script is `scripts/engine-restart-test.ps1`, the one Phase 4C wrote (`reports/phase-4c.md`, section 5.3), and it is run in two halves around a restart:

1. In a PowerShell at the root of the repository: `powershell -ExecutionPolicy Bypass -File scripts\engine-restart-test.ps1 -Step before`. The script builds the engine (release; `-SkipBuild` takes the build that is there), starts the test server on port 47821 of the loopback interface and a download of 512 MiB from it at 1 MiB a second, each in a window of its own, with a data folder below `target\tmp\restart-test`; the download would take eight and a half minutes. Leave both windows as they are (`-Minimised` starts them minimised).
2. While the download runs, restart Windows in the ordinary way (Start, Power, Restart): the system ends the engine as it ends every program, with the shutdown's notice and not by force. Nothing needs to be closed first.
3. After the sign-in, in a PowerShell at the root of the repository: `powershell -ExecutionPolicy Bypass -File scripts\engine-restart-test.ps1 -Step after`. The script starts the server again on the same port with the same file, asks the engine what is on record, takes the download up with `resume --all`, and checks what came of it: the start must say that the database was not closed and is in order, the download must be taken up with what was on record, the server must be asked for what was missing and for nothing else, and the finished file must have the SHA-256 the server generated.
4. The result goes to `docs\reports\data\phase-4c\restart-test.txt` (the script's own place since 4C; 11H copies the lines of this run beside this report under `docs\reports\data\phase-11\`). Beside what the script checks, look in the data folder for a `.damaged-` or `.replaced-` file (`database.md` §8): there must be none.

What the test shows that no job can: the engine ended by the system's shutdown, its database closed in order under that end, and the partial files as the system left them after a restart that takes the disk's caches with it.

### 7.2 What the first runs of 11E's self-driven scripts are read for

The two scripts (`scripts/smoke-self-test.ps1`, `scripts/isolation-self-test.ps1`) run in the three jobs of the workflow since 11E's first commit, and the isolation self-test puts the page's whole report on the summary page of each run. What to read there, once:

| Job | Step | Read for |
|---|---|---|
| Linux | Smoke test, self-driven | Whether the program starts under Xvfb with a session bus; the timings of its start; whether `--quit` reached it (the check "the program quit on the word"); the delivery report's counts (what crossed the pipe to the visible page); any `WEBKIT_*` variable the runner sets beyond the two that pass (printed as `env`) |
| Linux | Page isolation self-test, self-driven | The report on WebKitGTK: `measures` as 11B gave them, every attempt's outcome, and above all "nothing reached the listeners" and "no attempt succeeded"; D58's exception for `libsoup-3.0` and D79's hold on the end-to-end run are reviewed against it (D166, point 2) |
| macOS | both | Whether a window can be opened on the runner; the report on WKWebView, which has no measure of the WebView's own: an attempt that reaches the listeners decides 11B.1 (D163, point 2 (c); D166, point 3) |
| Windows | both | That the self-driven form agrees with the UI Automation scripts beside it (8 and 12 checks on the development machine) |

Not read on any runner: a hidden or minimised page (D163, point 3), which stays the owner's checklist on a real Mac and the Windows measurement of 5B and 10B.

## 8. Reviews

### 8.1 The crash path of `download-engine.md` §9 and §18 (11D; D159 point 1, D161 point K)

**What was reviewed.** Whether the four writes of a download's end could become one, which Phase 10's profile (D159, point 1) named as the one candidate worth about 63 KB of log a download: the write that says `verifying` (**V**, the record says the whole file is on the disk, with its size and its parts, before the file is closed and checked), the write of the checks (**D**, the digest compared, the integrity on record), the write of a name (**N**, only where the name on record is not the one the file is given), and the write that says `completed` (**C**, after the move and the mark). The engine's test hooks stand after each step of finishing (`download_engine::config::testing::Step`: `OnRecord` after V and the close, `Checked` after D, `Moved` after the move and N, `Marked` after the mark; `coordinator.rs`, section 18's steps 1 to 5), and a test ends a download at any of them as a program is ended by force.

**The outcome: the one-write ending stays parked**, and the order V, D, N, C is not changed in 11D. Folding V into C would keep the rule of §9 ("the record never says more than the disk holds": C would still come after every byte is synced) but breaks §18, as the audit of 10C noted (Agent 2's finding): a file that arrived as one stream, from a server without ranges, is not checkpointed and claims nothing on record until V; without V, a run ended after the move and before C leaves a record that says `downloading` with a partial path that no longer exists, since the file has its final name by then, and the next start discards the finished file as a download whose partial file is gone and begins again, or finds the name taken. The same holds for the last interval of a segmented file: between the last checkpoint and C the record is behind the disk by one interval, which the next start fetches again instead of finishing a file that was whole. V is what makes a stop anywhere in finishing readable for the next start, and D is what keeps a file found complete under its final name from being hashed a second time. The saving would be about 63 KB of log a download, in a log that the next checkpoint folds into the database anyway; the cost would be a fresh start for every file the engine was ended on after its move. The ending is built only on the owner's word after this review (Decision K), and the review says: not worth it. **The owner's call, 2026-12-29 (D165, point 6): the one-write ending stays parked for v1.**

**The hooks, counted.** Where the tests end a download at a step of finishing (`crates/download-engine/tests/resumption/recovering.rs`, each with the next start taking the file up from where it was; every download of these tests is one stream unless said otherwise):

| Hook | Ended there by | With a reference | Without | Counts |
|---|---|---|---|---|
| `OnRecord` (after V) | `a_run_that_ends_after_any_step_of_finishing…` (one stream, a size stated), `a_file_whose_size_no_server_stated…` (one stream, no size), `the_start_of_an_engine_sorts_what_the_run_before_left…` (one of its downloads) | 1 | 3 | 4 |
| `Checked` (after D) | `a_run_that_ends_after_any_step…`, `a_file_that_had_both_names…` (the half of a move on a volume with links), `another_file_under_the_final_name…` (the three policies), `a_file_that_is_under_neither_name…`, `a_copy_that_a_move_across_volumes_left_unfinished…` (the partial file in the application's folder) | 2 | 7 | 9 |
| `Moved` (after the move and N) | `a_run_that_ends_after_any_step…`, `a_file_whose_size_no_server_stated…` | 1 | 2 | 3 |
| `Marked` (after the mark, before C) | `a_run_that_ends_after_any_step…` | 1 | 1 | 2 |

Eighteen ends at the hooks, all of them one-stream downloads: the hooks stand on the path of finishing, which a segmented file reaches as a one-stream file does once its last part is written (the writer's checkpoint of V covers the whole file either way). The segmented case is the kill loop's: round E2 ("a file with `--sha256`, ended while it is being finished", one connection, a kill drawn within a window around `verifying`), round F2 ("across volumes, ended in the copy or just after it", which runs as round A where no second volume is given, as on the development machine) and the service's rounds H and I, which end the engine once for each file that has a digest within 60 ms of its `verifying` ("`ended_at_the_finish_of`"; `xtask/src/killloop/service.rs`), with the controller's connections. The kill loop ends the engine at moments it draws, not at the hooks, so its counts are of rounds and not of steps: two kills in E2, two in F2 and one for each file with a digest in H and I, eight in a closing run. A kill of E2 that lands after V is recorded as "whole on record" and costs 0 bytes (both of Phase 8's closing run, `reports/data/phase-8/kill-loop-closing.txt`; 12 of the 15 of Phase 6's); one that lands a moment before V, while the last bytes are arriving, costs the last interval as any kill in fetching does. No kill in finishing has left a file that the next start did not finish, in any closing run since Phase 4C. Nothing of this changes in 11D; the counts are recorded so that the owner's word on Decision K is given against them.
