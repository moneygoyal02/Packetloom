# Phase 5B — desktop integration

**Windows closing report, 2026-12-15.** All eleven steps delivered. The visible-window progress limit missed in step 10 now holds in the repeated burst. The repeated list test showed a plateau after the second rest. Neither result is a guarantee across machines. The final tree still needs hosted verification. See the [approved plan](../phase-5b-plan.md), [step 10 report](phase-5b-step-10.md) and [closing evidence](data/phase-5b/step-11-closing.json).

## 1. What was implemented

The desktop uses the in-process service for its searchable, sortable, virtualised list, selection, bulk and keyboard commands, Add and Add many, file and folder operations by download ID, history and nine interactive waits. It handles interrupted downloads, executable warnings, active-work quit confirmation, tray commands and counts. General, Downloads, Connections (including proxy sign-in), Resources, Storage and Advanced (including Diagnostics) persist effective settings. There is no new account or remote service.

D95 changes only progress delivery, not transfers, checkpoints or state events. The service now sends final zero-rate samples with changed live samples at the next regular tick (250 ms, 500 ms in Economy). The last pending sample can keep one tick alive with no active slots. The last unsubscribe discards pending samples. Queueing, restarting or removing an ID invalidates its previous final count. A delayed tick does not trigger catch-up sends. Up to 1,024 distinct finals fit in the buffer; if overloaded the immediate state event remains authoritative even when an extra final sample cannot be queued. Immediate shutdown does not wait for progress.

## 2. Files created

Phase additions include migration 6, the interface's data stores, list, dialogs, details and settings views and tests; Windows picker and shell support; the isolated window test, UI Automation regression and measurement scripts; the [per-step evidence](data/phase-5b/). This closing step adds this report and the closing JSON. For the exact phase inventory run `git diff --name-status 813cdc3 HEAD` at the closing revision, filtering with `--diff-filter=A` for additions.

## 3. Files modified

The phase extended the typed protocol and its generated interface, storage, service, platform abstraction, Tauri shell, architecture checks, CI and documentation. The closing code changes are in `crates/service-host/src/downloads/{mod,tests}.rs`, `scripts/list-measure.js` and `scripts/measure-desktop.ps1`. The API, architecture, roadmap, feature and performance documents, README and write ledger accompany them. No new dependency or protocol word for D95. The corresponding inventory filter is `--diff-filter=M`.

## 4. Tests executed

Windows release desktop SHA-256 `b60350cc888caff0bb3a1153de229abe8db54df8e52db21564628845cee383af`. The isolated benchmark builder verified that it did not change this executable. The closing run used offline Cargo, incremental compilation disabled, isolated application folders and local fixtures. No local clipboard check, second external download, elevation or installation. The earlier approved Ubuntu run is reported below.

- Workspace formatting, Clippy with warnings denied, Rust tests, measurement and custom-protocol features, interface type and lint checks, Prettier, Vitest, generated types, architecture and dependency licences, four Windows import audits.
- Without records, through each of three proxies, release harness and `cargo xtask kill-loop --kills 2 --skip-build` (all rounds, shortened for the disk budget; not the full stress schedule).
- UI Automation regression, smoke, isolation with network logging on normal and spare WebView folders, then three independent end-to-end runs: 100,000 records, 2,000 records, 2,000 with `-Patience 8`.
- D95 tests cover rapid endings including the last active slot, clearing hidden samples, replacement and removal, bounded coalescing and ordered unique IDs. The burst script now fails on missing progress, any lost event or more than four progress deliveries in one reported second. The list probe repeats the same 1,000 jumps four times without recycling the renderer or forcing garbage collection. To repeat, build the isolated list fixture and use `-Scenario List -Rounds 1` (one startup pair; four scroll cycles).

## 5. Test results

| Check | Result |
|---|---|
| Workspace | 1,716 passed, zero failed, nine ignored (second-volume and opt-in measurements) |
| Desktop custom protocol / harness measurement | 79 / 86 passed |
| Interface | 481 passed in 38 files |
| Without records | 242 passed, two ignored |
| HTTP / SOCKS5 / HTTPS fixtures | 346 passed per route, two ignored per route |
| Project checks | 18 architecture checks, generated types, licences, formatting, lints and all four import audits passed |
| Harness / recovery | 98 checks; 23 forced stops, all rounds passed; all 22 subsequent unclean starts checked the database successfully |
| Shell | 42 smoke checks; 17 ordinary and 18 spare-profile isolation checks passed |
| End to end | 142 checks passed in each of three runs; no clipboard access requested |

These are overlapping suites, not independent counts to add. The window tests include reload, closing while active, resume after quit, conflict and expired-address recovery, proxy credentials and checking stored files and logs for marked data. The network logs saw no successful request in the isolation runs. This does not establish that every WebView2 version or operating system is network silent.

The earlier shell tests now exercise the actual interface instead of the empty page, use isolated `--folders` roots, and find Diagnostics under Advanced. UI Automation now skips missing control types without weakening the absence check. Storage assertions account for the migration and derived search names. The earlier progress assertions remain in place. The per-step reports and roadmap D86–D94 record changes to fixtures, assertions and deliberate-fault tests. CI #40 passed on Windows and Linux at `142a72d` (before D95); macOS and stress were skipped.

## 6. Performance and resources

On the Windows development machine (Core i5-12500H, 16 logical processors, 31.7 GiB RAM, mains, other programs running), the [step 10 measurements](phase-5b-step-10.md) recorded median host private working sets of 9.2, 9.2 and 9.0 MiB open, minimised and in tray. Median host private commit was 11.0, 11.0 and 10.8 MiB. Idle CPU was 0.005%, 0.013% and 0.003% of one logical processor. No sockets in 3,713 samples. The WebView was separate and absent in tray. S9 Balanced with three transfers peaked at 27,648,000 host private bytes, under 100 MB. Hidden progress was zero across 355 full seconds. Those figures predate D95 and were not remeasured as a full S9 run.

**Burst recheck.** The same 1,000 local one-MiB files all matched SHA-256. The earlier 990 progress messages became 61, at most four in any recorded second. All 5,000 state updates were delivered, with no lost or undelivered events. Elapsed time was 16.513 s (previously 20.303 s); host peak 27,004,928 private bytes. The diagnostic report stayed open 600 ms after completion to catch the last tick. This is one repeat, not a controlled throughput comparison.

**Renderer recheck.** Private memory in decimal MB, same renderer ID throughout. Start 38.36 MB; 100,000 paused records. The probe returned to the top after each cycle and allowed about 30 s of rest.

| Cycle | After 1,000 jumps | After rest |
|---|---:|---:|
| 1 | 171.97 | 62.81 |
| 2 | 78.95 | 74.68 |
| 3 | 84.03 | 74.44 |
| 4 | 79.57 | 74.44 |

The last three resting samples span less than 0.25 MB; the document held at most 30 rows. After the subsequent sort, group and search probes and restoration of the list, the renderer held 72.50 MB after 60 s. The retained level is above cold start; this plateau at one record count does not prove absence of leaks or independence from record count. The earlier matched three-pair launch medians were 1,095 ms empty and 1,131 ms populated. The single later pair was 3,000 and 2,468 ms, illustrating why the 36 ms difference should not be treated as a fixed cost.

**Real site.** Step 10 added the authorised Ubuntu Mini ISO, paused, closed to tray, reopened and resumed without restarting: 33,965,252 bytes reused, 102,651,904 bytes total in 22.870 seconds. Both the engine and independent SHA-256 matched `d528bd5a55e287430cf2848a3e2a1799fb4c9737e1b2737c0d55913b65cda3cb`. No repeat for Step 11.

**Writes.** [Per-run job and volume counters](data/phase-5b/written.csv). Recorded phase total about 65.2 GiB against 70 GiB; Step 11 about 10.1 GiB including the burst, list seed and recovery. One interrupted Step 10 idle job returned no counter, so the actual total cannot be certified. Volume counters include unrelated writes and are not a substitute. The closing 30-second volume baseline was 38.7 MiB. No further large local runs are planned.

## 7. Known issues and limits

Active CPU varied: defer profiling to Phase 10. The historical Phase 5A comparison was waived rather than exposing the normal profile to an older binary. Tray reopening was measured with a second launch, and list latency with page actions, not physical input. The privacy and fault checks are scoped to their fixtures. Linux CI is not desktop support: WebKitGTK isolation remains outstanding. No macOS desktop verification. OS notifications and installer behaviour remain Phase 12 work. Product identity and the project licence remain undecided.

## 8. Remaining tasks

Review the hosted run on the closing commit. Plan Phase 6 (queues, scheduling and bandwidth controls) separately for approval. No Phase 6 implementation is included. Retain the CPU and memory observations for Phase 10 and the platform limitations for release qualification.
