# Phase 6 — download management

| | |
|---|---|
| Plan | `phase-6-plan.md`, approved on 2026-12-15 (decisions D97 to D103) |
| Subphases | 6A to 6F built and delivered between 2026-12-17 and 2026-12-18; 6G, the verification and the closing, begun on 2026-12-18 |
| Verified on | Windows 11, the development machine (Rust 1.100.1, Tauri 2.13, WebView2 159); the Windows and Linux jobs of the workflow on GitHub (WebView2 131 on the runners) |
| Decisions on the way | D104 to D112 in `roadmap.md` |
| State of this report | **Written while the closing run stands interrupted at the disk-write line of D101.** Section 8 says what was not run and why |

## 1. What was implemented

Everything of `phase-6-plan.md` §1.1, in the places Decision A puts it: the queues, the schedules and the categories in the download service (`crates/service-host`), the limiter in the engine (`crates/download-engine`), the words in `crates/ipc-protocol` with their generated TypeScript, the seventh migration in `crates/storage`, and the three pages, the groups, the column, the commands and the tray's entries in the desktop program.

- **6A, the words and the seventh migration.** Sixteen methods, ten events under the topic `queues`, four capabilities, the fields of a row, the parameters of adding, updating and listing, `engine.speed_limit` and `in_force`, each pinned to the character by the wire tests; the migration from each of the six earlier versions, with the places of the downloads dense in their queues (`api.md` §1.12; `database.md` §3.6).
- **6B, the queues.** One line per queue and the chooser of Decision G (`chooser.rs`, a pure function under a property test): places by priority between queues, in turns among equals, a floor of one for every running queue, the queues' own ceilings beside the mode's; `queues.*`; a stop that takes the downloads at work out of their places and a start that takes them up first; a start by hand that runs in an idle queue (D104); the recovery at a start (`api.md` §1.13).
- **6C, the limiter.** One limiter for everything, one for a queue and one for a download, the lowest in force, with the reservation kept across reads so that no second bursts beyond a tenth above the limit (D105); set where what they belong to is set, by Decision C (`download-engine.md` §14; `api.md` §1.14).
- **6D, the schedules.** The clock and the calendar through `jiff` in one module (Decision F; D102): the evaluation of a day with the hour the clock skips and the hour it shows twice, the window across midnight and the day the calendar skipped; the judgement of what is due from the record; the holds in force beside the settings; the timer in slices of at most a minute, which exists only while a schedule is enabled; `quit_app` in the shell without a question (D106; `api.md` §1.15).
- **6E, the categories.** The six that come with the program, a download sorted when it is added by the category the request names, else by the ending of its name, given the category's folder, the name its rule makes and its policy where the request names none, and nothing moved after the first byte (Decision D; D107; `api.md` §1.16).
- **6F, the window and the shell.** The pages Queues, Schedules and Categories, each record a form; the queues as groups beside the list and the list of a queue in the queue's order; the commands that move a download within its queue and to another; the queue and the category in the dialogs that add, with the category's folder proposed; the speed limit on the Connections page, in the status bar and in the tray's menu; the fifth run of the end-to-end script (D108).
- **6G, what the verification added.** `downloads.fetch_checksum` served, as one request of the engine by the rules of a download's first request with the cap of 64 KiB (D109; `api.md` §1.17); a stop of a queue that holds back the downloads the user had started by hand (D110); the two pages saying each sentence in one text, for screen readers and for UI Automation; the scripts held to ASCII by a nineteenth architecture rule; a schedule made after a window of its day had ended no longer called skipped for it (D112); a second, idle queue on record through round H of the kill loop.

## 2. Files created

Sixty-four files (`git diff --name-status 09966ef HEAD`): in `crates/ipc-protocol/src` `queues.rs`, `schedules.rs`, `categories.rs`; in `crates/storage` the migration `0007_queues_schedules_categories.sql` and `queues.rs`, `schedules.rs`, `categories.rs`, `queue_tests.rs`; in `crates/service-host/src` `downloads/queues.rs`, `chooser.rs`, `queue_commands.rs`, `schedule_commands.rs`, `schedule_tests.rs`, `categories.rs`, and `schedules/mod.rs`, `day.rs`, `holds.rs`; in `crates/download-engine` `src/limiter.rs` and `tests/engine/limits.rs`; in `apps/desktop/src` `settings/QueuesPage.tsx`, `SchedulesPage.tsx`, `CategoriesPage.tsx`, `limitInput.tsx`, `records.tsx`, `recordsPages.test.tsx`, `state/recordStore.ts`, `recordStore.test.ts`, `moving.ts`, `add/SortingFields.tsx`, `sorting.test.tsx`, `list/queues.test.tsx`; thirty generated files in `packages/protocol/src/generated`; `docs/phase-6-plan.md`; and the data of this report, `docs/reports/data/phase-6/written.csv` and `kill-loop-closing.txt`.

## 3. Files modified

A hundred and thirty-eight files, 26,243 lines added and 794 removed over the phase. The heaviest: `crates/service-host/src/downloads/mod.rs`, `adding.rs`, `commands.rs`, `waiting.rs` and `rows.rs`; `crates/service-host/tests/downloads.rs` and `host.rs`; `crates/download-engine/src/coordinator.rs`, `pump.rs`, `inspect.rs` and `lib.rs`; `crates/storage/src/lib.rs` and `settings.rs`; `apps/desktop/src/App.tsx`, `strings.ts`, `test/fakeEngine.ts`, the dialogs that add, `list/DownloadsTable.tsx`, `GroupsNav.tsx`, `components/StatusBar.tsx`, `settings/SettingsDialog.tsx` and `pages.tsx`; `apps/desktop/src-tauri/src/tray.rs` and `shell.rs`; `scripts/desktop-e2e.ps1` and `common.ps1`; `xtask/src/killloop/service.rs`, `sources.rs` and `main.rs`; and the documents of `phase-6-plan.md` §13, every one of them (`roadmap.md`, `architecture.md`, `download-engine.md`, `database.md`, `api.md`, `security.md`, `performance.md`, `feature-spec.md`, `README.md`).

## 4. Tests executed

On Windows, on the development machine, every run counted in `docs/reports/data/phase-6/written.csv`:

- At the end of each subphase: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `pnpm typecheck`, `pnpm lint`, `pnpm format:check` (from 6E on, after the fiftieth run of the workflow refused one line), `pnpm test`, `cargo xtask check-types`, `check-architecture` and `licenses`, and the audit of the harness; the workspace's tests in one run in 6A to 6F.
- The engine's two test programs through each kind of proxy, HTTP, HTTPS and SOCKS5, at the end of 6C, the one subphase that changed the engine; not again, as the owner asked, since nothing of the limiter or the network changed afterwards (the one function 6G added to the engine, `fetch_text`, is covered by the service's tests).
- M1, M2 and M4 as the plan's §9 asks (section 6).
- The closing run of 6G, on the tree of `a4f531c`: the workspace's tests in one run; the kill loop in full, rounds A to H with a schedule and an idle queue on record in round H; the old page of Phase 5B (`09966ef`) against this phase's fake engine and protocol package; and the interface's checks and the targeted tests of every change that followed.
- On the runners of the workflow, runs 46 to 58: both jobs on every push, the Windows job with the smoke test, the isolation self-tests, the project rules and the end-to-end script with its fifth run.

## 5. Test results

- **The closing run:** 1,808 tests of the workspace in one run, 0 failed, 14 ignored (twelve are measurements run by hand, two need a second volume); 550 tests of the interface in 42 files; `fmt`, `clippy`, `check-types`, `check-architecture` with 19 checks, `licenses`, `typecheck`, `lint` and `format:check` clean.
- **The kill loop in full** (`reports/data/phase-6/kill-loop-closing.txt`): 342 forced ends in 2,570 s over rounds A to H, every file whole by the server's own program, no kill above the engine's promise (0 of 342), 314 of the 319 runs that followed a kill finding the database open from the kill, checked and in order; in round H a schedule on record through the kills, fired once, its window ending with the files of its queue, and a second queue, idle, holding its download through every kill and found as made after each, started once the other three files were complete.
- **The old page of Phase 5B against this engine:** 479 of 481 tests pass; the two that fail are the additive changes the roadmap lists for 6B to 6E: the optional `category` in the answer of `downloads.probe`, and six capabilities on the Advanced page where there were two.
- **Every test of Phases 3 to 5B passes unchanged in what it asserts,** but for those the rows of 6A to 6G in `roadmap.md` list with their reasons: the capabilities the handshake lists, the fields a row and the probe's answer gained, the one row-name check of D96, and the test of the words of Phase 6 in `tests/host.rs`, named for what it shows now.
- **The workflow:** run 51 (6E) passed on both jobs; 52 and 53 (6F, then 6G's first commit) failed three checks of the fifth run of the end-to-end script on Windows, its first execution anywhere, by the rate as the page writes it, by a sentence of the Queues page in four texts, and by a stop of a queue that gave the freed place to a download started by hand, with an ellipsis of the script read in the code page of the system (D110); 54 failed one check, the proposal of a category the script had not waited for the server for (D111); 55 one, a read of the status bar before the download was taken up; **56, 57 and 58 passed on both jobs,** the fifth run whole, with the queue's stop seen to hold back the downloads started by hand on the runner.

## 6. Performance and resources

Every number here was measured, on the development machine, release builds, the test server on the loopback interface; the conditions and the ranges are in `roadmap.md` (D104, D105) and in `performance.md` §4.

- **M1, the accuracy of a limit** (6C): over thirty seconds a transfer under a limit came at 99.4 to 100.3 % of it, at 1, 4 and 16 MiB/s, on one and on eight connections, three runs each; the busiest second 105.7 to 109.8 %. Both targets hold: ±5 % over thirty seconds, never more than a tenth above in a second.
- **M2, fairness under one limit** (6C): four downloads under 4 MiB/s together, 99.2 to 99.8 % of the limit, each within 1.3 % of a quarter. The round-robin bucket of the plan's §4.5 was not needed.
- **M4, what the order of a queue costs** (6B): with 10,000 downloads in one queue a move to the top, a move to the end and a removal in the middle take 54, 94 and 54 ms; with 100,000, 2,068, 2,128 and 1,998 ms, since dense places make a move write every other row of the queue. **The target of 250 ms is missed at a hundred thousand and met at ten thousand.** A list read beside the write waited for nothing (the longest of sixty-three reads 22 ms); what waits is the service's own task. Kept for the phase by the owner's decision; gapped places are a Phase 10 item (D104).
- **M3, M5 and M6 were not run** (section 8). Of M3 what holds by test: the service has one pending timer while a schedule is enabled and none without, and a limit adds no timer and no task.
- **The harness** `dlm-engine` grew from 12,132,352 bytes at the tree of 6D to 12,310,016 at 6G's first commit (the audit of the imports unchanged); the size at the closing tree is not measured, since the audit is among the runs that wait (section 8).
- **Disk writes** (Decision E, D101): 58.6 GiB counted over the phase against 48 expected and the line of 60, by subphase 5.9, 8.2, 10.2, 8.3, 5.6, 5.7 and 14.6 GiB for 6A to 6G, in the ledger `reports/data/phase-6/written.csv` with both counts, the job's and the volume's. Of 6G, 2.3 GiB were the workspace's tests and 9.6 GiB the kill loop in full, where the estimate had taken the 1.5 to 1.9 GiB of the short loops every closing run since Phase 5A had used. One start of the short round H was interrupted when the tool's session restarted, after its release build had begun: its writes are not in the ledger, and are not zero.

## 7. Known issues and limits

- **A move in a queue of a hundred thousand stalls the service for two seconds** (M4): the dense places. Phase 10 weighs gapped places with sparse renumbering (D104).
- **A download added from a typed address without the server asked** lands in the folder the field showed and not its category's (D111): the dialog asks the server when the address field is left, pasted into or opened with an address, and the two answer buttons do not have it asked, so that a typed add does not wait for a server that is down. A later phase may leave `folder` out of the request where the field was not touched and the settings hold a folder (`roadmap.md` §2.1).
- **A schedule made and left before its first occurrence, with the engine started again in between,** may have the occurrence before its making called skipped once at that start, since the record holds no moment of writing (D112; `api.md` §1.15).
- **Sleep and shutdown at the end of a schedule's window** wait for the installer of Phase 12 (D98); a schedule that names one is refused as not served.
- **The runners' WebView2 (131) and the development machine's (159) differ in what UI Automation reads:** a row's name that stays behind (D96, Phase 5B) and, found in this phase, a sentence put together from several texts read as several (D110). The pages say each sentence in one text since; nothing of it is in the page's own behaviour.
- **macOS and Linux** are not supported; nothing of this phase was run on either beyond the Linux job of the workflow, which passed on every push.

## 8. Remaining tasks

The closing run of 6G stands interrupted at 58.6 GiB of the 60 GiB line of D101, after the kill loop in full cost 9.6 GiB where 1.5 to 2.0 were estimated (section 6). The owner's decision is awaited, between finishing the plan's remaining items past the line, a trimmed set, and closing on what is done. Not run so far, each ready to run:

- **M3:** the program at rest for ten minutes with a schedule enabled and ten without, and one download limited to 4 MiB/s against one at full speed, at 512 MiB each by the owner's decision of 2026-12-18 (the unlimited leg kept at a gibibyte if it finishes too fast to sample).
- **M5:** the engine's start with 100,000 downloads on record, five queues and three schedules, against the 36 ms of D95.
- **M6:** S9 of Phase 5B with two queues and a limit.
- **The nine mistakes made on purpose** of `phase-6-plan.md` §7, each to be found by a test that exists.
- **The audits of the four built programs** against their reviewed lists at the closing tree, with the smoke test and the isolation self-tests on that program.
- **The old end-to-end script of Phase 5B against this program** (the second half of exit criterion 9).

Beyond the phase: Phase 7, browser integration, begins with its plan; branding (D2) and the licence (D9) stay open; the items of `roadmap.md` §2.1 keep their phases.
