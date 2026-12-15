# Phase 5B, step 10 — the desktop under load (Windows, 2026-12-15)

**The engine host stayed under 100 MB. Hidden windows received no progress in the measured intervals. The visible window exceeded four progress messages per second during rapid completions.** This is a measurement, not a change to the engine's behaviour. The 100,000-row list kept a small document but the renderer's memory did not return to its starting value within one minute.

## 1. Scope and conditions

Windows 11 Pro, Core i5-12500H, 16 logical processors, 31.7 GiB RAM, on mains power. Other programs were running. CPU is per process or process group as a percentage of one logical processor unless marked system. WebView2 is separate from the Rust host. The release application was built from `ac6d766`, SHA-256 `4999dd60a8a137bdbc704d8ad798a37f283736b086fae03631508822561d3429`. Only the in-page timing probe used a separate instrumented copy. The release executable's hash was unchanged. All tests used isolated folders. Nothing here establishes results for Linux or macOS.

## 2. Windows regression and changes

Linux passed on `ac6d766`. Windows passed the spare-folder isolation test but the end-to-end test stopped after checking the mode in the status bar. The script still had proxy downloads and restart checks left. A live UI Automation result is not guaranteed to have a readable control type. The log establishes a failed `ProgrammaticName` lookup, not the exact control that expired.

The shared lookup in `scripts/common.ps1` checks the type before reading its name, skips unavailable elements and keeps looking for a valid match. `scripts/desktop-e2e.ps1` guards focus reads and asks the provider for checkboxes in the absence check, rather than interpreting an unreadable type as proof of absence. Strict mode remains on. A new Windows workflow test exercises missing, expired, unexpected, valid and wrong-type results. No product code or timeout changed.

## 3. Checks and evidence

The regression, formatting, 18 architecture checks and generated-type checks (85 files) passed locally. The [100,000-record Windows run](data/phase-5b/step-10-windows.txt) passed **142 checks** with `-SkipBuild -Patience 8`, without the workflow-only clipboard test. Both proxy downloads passed. Settings survived a restart. The password scan found no plain text and read all 252 WebView files. The application folder belonging to the user did not change. The next hosted Windows result is still required.

[Observations](data/phase-5b/step-10-observations.json) contain `active-2`, `small`, `list`, `list-cooldown` and `ubuntu`. [Idle samples and start times](data/phase-5b/step-10-idle/) are separate. The recorded Step 10 jobs wrote 4.44 GiB, bringing the recorded phase total to 55.09 GiB against the 70 GiB line. The [write ledger](data/phase-5b/written.csv) includes the aborted first S9 attempt. An earlier combined idle invocation was interrupted before the counter returned; only its completed startup series is used. **Its writes are unknown, not zero.** The ledger is therefore a lower bound on measured job writes, not a complete budget reconciliation. Do not spend the full nominal remaining allowance.

## 4. Idle resources

Each state was measured in a fresh run for ten minutes after a 60-second settle. Memory columns are medians in MiB. WS means private working set; commit is private bytes. A zero for the WebView in the tray reflects no remaining measured WebView processes.

| State | Host CPU % | WebView CPU % | System CPU % | Host WS | Host commit | WebView WS | Socket samples |
|---|---:|---:|---:|---:|---:|---:|---:|
| Open | 0.005 | 0.104 | 11.8 | 9.2 | 11.0 | 107.5 | 1,292 |
| Minimised | 0.013 | 0.299 | 33.6 | 9.2 | 11.0 | 100.0 | 1,169 |
| Tray | 0.003 | 0 | 23.3 | 9.0 | 10.8 | 0 | 1,252 |

No sockets were seen in 3,713 samples. Sampling cannot exclude short-lived connections or prove the absence of timers. The CPU readings were below 0.5% even with the page included, but these are not controlled idle-machine results. Five starts after warm-up gave medians of 29.5 ms to engine ready and 827.4 ms to interface ready; neither measures the first populated row.

## 5. S9 and a burst of small files

Three 128 MiB loopback transfers in Balanced mode at 512 KiB/s each. Three rounds rotated the three window states, 60 seconds per state. The first attempt stopped on the minimised-to-tray transition. The repeat closed the minimised window directly rather than restoring it immediately before closing. Medians of the three complete rounds:

| State | Host CPU % | WebView CPU % | Progress delivered in full seconds |
|---|---:|---:|---|
| Open | 3.397 | 2.798 | 707 in 177 s; at most four per second |
| Minimised | 9.410 | 0.467 | None |
| Tray | 4.306 | 0 | None |

The hidden intervals covered 355 full seconds together. The host lifetime peak was 27,648,000 private bytes, below the 100 MB target. CPU varied widely (tray: 2.878–17.735%); these data do not show that hiding the window costs more CPU. All 66 available samples of the busiest WebView GPU engine read 0% at the counter's resolution. Reopening by a second launch took 731 and 706 ms to an active row. This is not a timed tray click.

**Burst:** 1,000 local files of 1 MiB each completed in 20.303 s with the window open. All SHA-256 checks passed. No lost or failed events were reported. The process used 49.58 CPU seconds and WebView used 21.88. Host peak private bytes were 29,233,152; WebView private bytes went from 190,226,432 to 257,282,048. The log counted 5,000 update messages and **990 progress messages**. Counts cover the run, not precisely aligned one-second intervals. They are incompatible with the four-per-second aggregate limit. The `ended` path in `crates/service-host/src/downloads/mod.rs` sends final progress outside the 250 ms tick. Proposed correction: coalesce final progress at the same boundary without delaying state changes or displaying stale progress after completion. Test rapid completions and hidden-window transitions before accepting the correction.

## 6. S11 and S12 — start-up and list

Paired launch times from process start to the empty view or first populated rows via UI Automation, in ms: empty 1,095 / 1,148 / 983 (median 1,095); 100,000 records 1,626 / 1,131 / 1,033 (median 1,131). Three pairs do not establish a regression or its absence. No same-day Phase 5A comparison: that build predates `--folders`, and using the real profile would violate test isolation.

The page-clock probe in a separate copy used 100,000 paused records. It moved by 90 rows per jump and activated the sort, group and search controls in the page. Timings include observation of the rendered result and an animation frame, not physical key-to-screen latency. These are not directly comparable to engine-only reads of 1.6–13.6 ms.

- 1,000 jumps: median 24.0 ms, p95 51.9 ms, maximum 106.7 ms. Initially 24 rows in the document, at most 30 observed.
- Sorts 20.8–43.8 ms; groups 13.7–28.3 ms (many empty); search 430.3 ms including a 333 ms debounce.
- Renderer private memory in the first run went from 39.0 to 145.28 MB. In the repeat it went from 35.93 to 147.56 MB. With the search cleared and the full list restored it fell to 59.49 MB after 15 seconds and 57.23 MB after 60 seconds. This proves neither a leak nor a fixed memory ceiling. Repeat several cycles at different record counts before claiming memory independence.

## 7. Ubuntu Mini ISO — one authorised real-site check

UI Automation used Add with the [Ubuntu image](https://cdimage.ubuntu.com/ubuntu-mini-iso/releases/noble/release/ubuntu-mini-iso-24.04.5-mini-iso-amd64.iso) and the reference SHA-256. Pause was requested at 31%, acknowledged at 33%. Closing to tray and reopening preserved 33%. Resume reused 33,965,252 bytes without restarting (generation 0). The application reported `hash_verified` for 102,651,904 bytes in 22.870 s including the pause. An independent file hash agreed: `d528bd5a55e287430cf2848a3e2a1799fb4c9737e1b2737c0d55913b65cda3cb`. The isolated file was checked directly and removed with the test folder. Neither Explorer nor the image was launched.

## 8. Reproduction and remaining work

From the repository root on Windows, with the release desktop, engine and test programs built, the desktop closed and the screen available. The list builder needs the matching built web assets. These commands do not repeat the external download.

```powershell
.\scripts\ui-identity-test.ps1
.\scripts\desktop-e2e.ps1 -Records 100000 -SkipBuild -Patience 8
foreach ($state in 'open','min','tray') {
    .\scripts\measure.ps1 -IdleOnly $state -OutputFolder "$PWD\target\tmp\idle-repeat"
}
.\scripts\measure-desktop.ps1 -Scenario S9
.\scripts\measure-desktop.ps1 -Scenario Small
.\scripts\build-list-benchmark.ps1
.\scripts\measure-desktop.ps1 -Scenario List
```

`-Scenario Ubuntu` is a separate, opt-in external transfer. Do not include it in routine checks. Before closing Phase 5B, decide on the progress correction and the memory follow-up, account conservatively for the interrupted job, and confirm the workflow result. Keep CPU variability for Phase 10 profiling. The older build, literal tray-click and physical input comparisons remain unmeasured.
