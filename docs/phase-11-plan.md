# Phase 11 plan — security and reliability: v1 on Windows, Linux and macOS together

| | |
|---|---|
| Phase | 11 (`roadmap.md` §4: tests in `security.md` §14, the dependency audit, soak and recovery tests, a way to put a snapshot back; D85) |
| Drafted | 2026-12-27, from `roadmap.md` §2.1, §4, §5 and §7, `security.md` §14, `architecture.md` §4 and §18, `api.md` §1.30, the deferred decisions F and G of `phase-10-plan.md` §2 and D159, and the owner's word that **v1 targets Windows, Linux and macOS together** |
| Status | **Approved by the owner on 2026-12-27** (D161, with the refinements of its decisions C, E, G, H, L and N folded in below). 11A begun the same day with the cross-target check |
| Before it | Phase 10 is provisionally closed (`reports/phase-10.md` §8.4: the quiet-desktop batch and the rating wait for a quiet window of the owner's); the Phase 7 owner items stay open (the check in branded Chrome, the Chromium extension's private key off the synchronised folder, `dev.dlm.placeholder`) |

## 1. Scope, conditions and order

### 1.1 What the phase delivers

Phase 11 turns "built and tested on Linux and macOS by a job" into **v1 on three systems**, and closes the security and reliability items that nine phases parked:

- **The macOS job caught up** (11A): the first run started by hand since step 6 of Phase 5A (2026-12-07), the drift of Phases 5B to 10 compiled and tested there, and the five import baselines that are a forecast replaced by what that system records (rows 11 and 31 of `roadmap.md` §2.1). Nothing of security or of the process layers is added before the three jobs build and test the same tree.
- **The page cut off from the network on WebKit** (11B; row 6, D58): WebKitGTK on Linux and WKWebView on macOS held to the bundled interface by more than its own content, the isolation self-test passing on each system, and the shell's part for a minimised window measured and switched on where WebKit tells its page nothing (row 16). The WebView's arguments from the environment cleared before a WebView starts (row 26).
- **The process layer on Unix and the tools' sandbox** (11C): the process group and `nice` of Decision F; every tool process (yt-dlp, FFmpeg, FFprobe, the JavaScript runtime) under a sandbox of the system's own on each system, to the depth the owner chooses (section 4.3); the engine's `User-Agent` `Packetloom/<version>` (section 4.5); the provenance of a finished file on every system and the system's own check before a file is opened (section 4.4); open file and open folder on Linux and macOS with the checks Windows has.
- **Reliability** (11D): a snapshot put back by the program (row 9, D85); a database damaged after an orderly close met at the start and not at the first read (row 10); a file that cannot be replaced for a moment tried once more (row 8); the port the tests' servers let go (row 21); migration 11 (Decision G and what else of the record waits, section 4.7); the soak of hours; the restart of Windows (`scripts/engine-restart-test.ps1`, the owner's hands).
- **The scripts on Linux and macOS** (11E): the smoke test, the isolation self-test, the kill loop and the measurements that a job can run on every system, in the form that needs no UI Automation (section 4.8); the exception of D58 (`libsoup-3.0`) reviewed against the isolation of 11B.
- **The security tests of `security.md` §14 and the dependency audit** (11F): every row of the table has its tests, each gap filled, the audits of dependencies in the workflow, the endings list of row 4 compared with published lists.
- **The resource monitor's counters on Linux and macOS** (11G; `api.md` §1.30), by the owner's call (section 4.10).
- **The verification and the closing** (11H): the reliability report and the security report with no open high-severity finding, the three jobs green on the final tree, the audits against recorded baselines on every system, `reports/phase-11.md`, and the rating of Phase 10 appended once its deferred batch has run (`reports/phase-10.md` §8.4).

### 1.2 Conditions

- **No machine of Linux or macOS at hand.** Everything on those systems runs on the runners of the workflow, or is checked beforehand on the development machine with `cargo check --target x86_64-unknown-linux-gnu` and `--target aarch64-apple-darwin` (the targets' standard libraries from rustup, no linking), which catches what does not compile before a minute of the runners is spent. What a job does not hold (a window, a person) is covered by the self-test modes of section 4.8 and by the owner's checklist on real hardware where the owner has it (Decision C).
- **The macOS runner costs about ten times a Linux minute** (D67). The job stays on demand; the plan says in section 5 how many runs each subphase needs and asks the owner to start each one, as D67 has it. A subphase counts as built and tested on macOS only when such a run has passed with it.
- **The disk writes are counted run by run** (`target\tmp\counted-run.ps1`; `reports/data/phase-11/written.csv`), with `CARGO_INCREMENTAL=0` and no `cargo clean` before 11A (`target\` at 18.9 GiB on 2026-12-27); the cross-target checks add their own artefacts, so `target\` is read at every subphase's close and the owner asked when it passes 30 GiB. The lines are in section 5; the soft line is 60 GiB and the hard stop 65 (Decision L). The first step of 11A was taken with the plan: `cargo check` and `cargo clippy --all-targets -- -D warnings` of the whole workspace for `aarch64-apple-darwin` on the development machine, clean (1.32 GiB and five rows of the ledger; section 4.1 says how the C build scripts were got past without a cross compiler).
- **The baselines of the audits may move on Linux and macOS** where a subphase adds a call of the system on purpose (the sandbox, the provenance marks, the counters); each move is named in the subphase's decision record before the baseline is recorded, and the Windows baselines move for nothing but what the owner approves here (section 4.3 and 4.4 name the candidates). `packetloom.exe`, the bridge and the CLI gain no import on Windows.
- **Rule 10 of `architecture.md` §4** (`unsafe` in one file) stays; the Unix calls of this phase go into `crates/platform-services` behind the same rule, the file being `windows.rs` today and a sibling for Unix if the owner allows a second file (Decision E names it).
- **Nothing is installed** on the development machine; nothing reaches another machine but on the owner's word.

### 1.3 Order

11A first, alone, until the macOS job is green on the tree of Phase 10: every later subphase changes what is compiled for Linux and macOS, and a drift of three weeks must not be told apart from a fault of the new code. Then 11B and 11C, which change the programs' imports and need the three jobs; 11D and 11F, which are tests and record; 11E, which gives the jobs the self-tests the earlier subphases need to show their work on every system (its self-test modes are built early enough for 11B's isolation test, so 11E's first step is pulled forward into 11B where section 5 says so); 11G by the owner's call; 11H last.

## 2. Decisions for the owner (D161)

| | Decision | Proposed |
|---|---|---|
| A | The subphases and their order (section 5), 11A first | As drafted |
| B | The cadence of the macOS job: on demand as D67 has it, started by the owner at each subphase's close and at each fix of 11A (about eight runs over the phase, two to four of them in 11A); or the job on every push to `main` for the phase, at ten times the cost | On demand, as D67; the plan asks for each run |
| C | What "supported" means for v1 on each system (section 3): the three jobs green with the audits against recorded baselines; the smoke and the isolation self-tests passing in each job in their self-driven form (section 4.8); the end-to-end run through a WebDriver where the system has one (Linux); the owner's checklist on real hardware for what no job can see. Whether macOS can be called supported without a Mac the owner has sat at | **Decided 2026-12-27**: the bar of section 3; the phase does not stall for want of a Mac: macOS carries the label "built and tested in CI; awaiting the owner's checklist on a real Mac" until the owner has one at hand, with Phase 12's notarisation at the latest |
| D | The isolation of the page on WebKit (section 4.2): on Linux WebKitGTK's network settings turned to a proxy that leads nowhere and the content held by a policy of its own, on macOS a content rule list that blocks every load that is not the interface's own scheme, each proved by the self-test on its system | As drafted; the exception of D58 kept while WebKitGTK links `libsoup-3.0`, and reviewed in 11E |
| E | The depth of the tools' sandbox (section 4.3): **the floor** on each system (Windows the job object as built, Linux a process group with `nice` and a seccomp filter that refuses the calls a tool has no business making, macOS a process group with `nice` and `sandbox-exec`'s profile) or **the full measure** (an AppContainer on Windows, Landlock on Linux beside seccomp, the App Sandbox on macOS), which costs new imports on Windows and two crates (`seccompiler`, `landlock`) named here. Where the Unix calls live: a second file under rule 10 (`crates/platform-services/src/unix.rs`) | **Decided 2026-12-27**: the floor in Phase 11 on every system with Landlock on Linux where the runner's kernel has it; rule 10 widened to the two files `windows.rs` and `unix.rs`, held by `check-architecture`; `sandbox-exec` is deprecated by Apple and is a temporary floor until Phase 12's App Sandbox, verified on the runner in 11C; the floor must leave yt-dlp what it needs (the unpacking of its `_MEI` folder in the tools' temporary folder, the start of its runtime and of FFmpeg, the writes into the destination, the egress over TLS), shown by the stand-in and by the real tool; the licences of `seccompiler` and `landlock` verified against the policy when they are added; the AppContainer and the App Sandbox parked for Phase 12 with the installers, which decide how a tool is placed |
| F | The process group and `nice` on Unix (Decision F of Phase 10): built in 11C, every tool in a group of its own, the group ended as a whole on cancel and at the engine's end, `nice 10` for Economy and Balanced | As drafted |
| G | The provenance of a finished file (section 4.4): the quarantine attribute on macOS (`com.apple.quarantine`), the origin attributes on Linux (`user.xdg.origin.url`, `user.xdg.referrer.url`), and on Windows the Attachment Execution Service's scan and mark (`IAttachmentExecute::Save`), which is a COM call and new imports in the engine; or the mark of the origin as it is on Windows (the zone identifier since Phase 4A) and the shell's question before an executable opens | **Decided 2026-12-27**: the two attributes built, and a file system that refuses them (`ENOTSUP`, `EOPNOTSUPP`) costs the download nothing: the file is complete, the log says once that the mark could not be written; the Attachment Execution Service not in v1 (the zone identifier and the shell's question stand), reviewed with Phase 12's installer and SmartScreen |
| H | The `User-Agent`: `Packetloom/<version>` from the crate's version, the placeholder `dlm/0.1.0` gone (`crates/download-engine/src/config.rs`), documented in `download-engine.md` §4 and `security.md`; the brand is provisional (D2) and the string follows it | **Decided 2026-12-27**: `Packetloom/<version>`, or with the address of the repository in parentheses after it as the owner prefers at the closing commit; built in 11A's closing commit, since it touches one constant and the tests that name it |
| I | Migration 11 (section 4.7): the reason of a failed playlist item (Decision G of Phase 10, row 43) and the answer a download waits with for a place (row 7), in one migration; the rank of the states for the sorted list (row 19) left out | As drafted; row 19 parked |
| J | The monitor's counters on Linux and macOS (section 4.10): built from `getrusage` and `/proc/self` on Linux and `getrusage` with the task's basic information on macOS (calls of the C library and of the system library already linked), the rates with them; or `unavailable` for v1 | Built in 11G |
| K | The end as one write of the records (D159): parked, optional, after a review of the crash path of `download-engine.md` §9 in 11D's reliability tests; built only if that review finds the two writes cost more than their guarantee is worth | Parked, the review made in 11D and its outcome recorded |
| L | The ledger: lines of section 5 (11A 4, 11B 7, 11C 8, 11D 9, 11E 6, 11F 8, 11G 3, 11H 12, contingency 3: 60 GiB), a soft line of 60 and a hard stop of 65; no `cargo clean` before 11A; `target\` read at each close and the owner asked past 30 GiB | **Decided 2026-12-27** as drafted; the cross-target check and clippy of 11A's first step clean at 1.32 GiB in five rows; `CARGO_INCREMENTAL=0` kept |
| M | The endings list of row 4: compared line by line with the published lists (Chromium's file types that are handled with care, Firefox's executable extensions, Windows' unsafe kinds of file) in 11F, the differences put to the owner with the list | As drafted |
| N | The stale rows of section 15: the calls proposed there for rows 7, 19, 22, 24, 28 and 30 | **Decided 2026-12-27** as proposed, row 30 with the owner's words: attributed to the scheduling of a busy machine (10D's S5 in Balanced swung by about two at a busy share of 66 to 76 per cent); Performance not run again on its own |

## 3. What v1 means on each system (the verification bar)

`roadmap.md` §5 counts a system as verified for a phase when its builds and tests have passed there, and never from another system's evidence; the tracker of §7 asks for "CI green on three OSes; manual checklist per OS". For v1 this plan sets the bar as follows, and a system is called **supported** only when every line holds for it:

| Line | Windows | Linux | macOS |
|---|---|---|---|
| The job of the workflow green on the final tree, every step (`security.md` §14's layers among them) | Holds since Phase 3 | Holds since 2026-12-06 | 11A |
| The six audits against baselines **recorded on that system**, none a forecast | Holds | Holds | 11A (five forecasts replaced) |
| The page cut off from the network, shown by the isolation self-test on that system | Holds (WebView2) | 11B | 11B |
| The smoke test and the isolation self-test run by the job, in their self-driven form | By UI Automation today; the self-driven form beside it in 11E | 11E | 11E |
| The end-to-end run through the window | By UI Automation (Phases 5B to 10) | 11E, through WebKitWebDriver and `tauri-driver` on the runner | No driver exists for WKWebView: the self-driven form and the owner's checklist |
| The kill loop (`cargo xtask kill-loop`) and the engine's scripts on the built harness | Holds | 11E, in the job `stress` | 11E, in the job `stress` |
| The system's proxy setting read, the credentials' key kept by the system's store, the origin of a finished file marked | Holds | 11C (the store: the Secret Service, or the key in a file the user alone may read, named in 11C's record; the setting is read since 4D) | 11C (the keychain, the proxy setting of D46, the quarantine attribute) |
| The owner's checklist on real hardware (`reports/phase-11.md` §7, the list of what no job sees: the tray, the dialogs of the system, the browser registrations, a download from a public site) | The development machine | A machine or a virtual machine of the owner's | A Mac the owner has sat at (Decision C); until then the system carries the label "built and tested in CI; awaiting the owner's checklist on a real Mac" and the phase does not wait for it |

A line that cannot be met by the end of the phase is reported as missing in so many words, and the system stays "built and tested, not supported", as `roadmap.md` §5 has had Linux and macOS since Phase 4D.

## 4. Design

### 4.1 11A: the macOS job caught up (D67; rows 11 and 31)

- **What drifted.** Since the run of `90fb973` (step 6 of Phase 5A, 2026-12-07) nothing has been built on macOS: steps 7 to 13 of 5A, Phases 5B to 10. What is compiled for that system alone since then: the key kept in no store there ("there is no store here", 5A step 7), the proxy setting not read (D46), the endpoint and the signals of 7B on Unix, the file-type framework of the folder dialog (D91), the stand-ins and the tools of Phases 8 and 9 (the job object is Windows-only; the PATH walk, the `_MEI` sweep and the temporary folder are not), the monitor's `platform-services` that asks Windows alone (10A: a sample without the counters), and every test that assumes a path, a separator or a store.
- **How it is caught up without a Mac.** First the development machine: `rustup target add aarch64-apple-darwin x86_64-unknown-linux-gnu`, then `cargo check --workspace --all-targets --target aarch64-apple-darwin` (and the Linux target beside it, as a control that the Linux job already proves green): what does not compile is fixed before any run; `cargo check` links nothing, so the crates that bind the system's frameworks are checked and not linked; the three build scripts that compile C for the target (`ring`, `libsqlite3-sys`, `objc2-exception-helper`) want a C compiler the development machine has none of for that target, and are got past with a stand-in named in `CC_aarch64_apple_darwin` and `AR_aarch64_apple_darwin` that answers the family probe as clang and writes empty objects, since nothing is linked; made below `target/tmp` for the check and removed after it, never part of the repository. Run on 2026-12-27 on the tree of this plan: the whole workspace, every target, clean of errors and of warnings, and `clippy -D warnings` likewise, so the drift of macOS is not one of compiling. Then one run of the job started by the owner on the tree of this plan's opening commit, read whole: every step that fails is fixed in the order the job runs them (the interface's checks, the release build, the Rust checks, the engine's tests through the proxies and in the sandbox without the network, the rules, the audits). Expected two to four runs.
- **The baselines.** The five files of `WRITTEN_BY_HAND` in `xtask/src/binary.rs` (`desktop`, `storage-tests`, `platform-tests`, `cli`, `bridge` on `macos-aarch64`) are replaced by what the audit prints on the summary page of the run that reaches them, each reviewed line by line before it is copied in and taken off the list (row 11); the engine's macOS baseline, recorded in Phase 4B, is expected to have moved with 7B's endpoint and signals and 10B's trust list (the system's certificate store is read through the platform verifier there), and is re-recorded the same way with its reasons (row 31). Every move is named in 11A's decision record.
- **What 11A does not do.** No feature: the store of the key, the proxy setting, the counters and the marks of macOS belong to 11C and 11G. A test that fails on macOS for a reason of the test (a path, a store that is not there) is corrected in what it assumes; a test that fails for a reason of the product is listed, and fixed where the fix is small, or carried to the subphase that owns the path with the owner's word.
- **The closing of 11A**: the job green on `main`; the `User-Agent` of Decision H in the same commit (one constant and its tests); the cross-target checks added to the local closing of every subphase after it.

### 4.2 11B: the page cut off from the network on WebKit (rows 6, 16, 26; D58)

- **Linux, WebKitGTK.** The measures of WebView2 (`architecture.md` §18.2) have no twin: a proxy setting that leads nowhere for the WebView's network session (`WebKitNetworkSession` with a custom proxy to an address nothing listens on, and no exceptions), the interface served through the bundled scheme alone, a content security policy on the page that allows its own origin and nothing else, and the WebView's data manager made ephemeral (no cookies, no cache, no storage on the disk, as the private mode of Windows). `libsoup-3.0` stays linked (D58) and is what the proxy setting is applied through; the exception stays in the audit's rule with its reason, reviewed in 11E once the self-test shows the page reaches nothing.
- **macOS, WKWebView.** A content rule list (`WKContentRuleList`) compiled at start that blocks every load whose scheme is not the interface's own, the non-persistent data store, and the policy on the page as on Linux. The App Sandbox's network entitlement is Phase 12's (the installer signs the bundle); the rule list does not depend on it.
- **The isolation self-test on each system** (section 4.8's self-driven form): the program started with its profile never used, the page told to try every way out it has (plain HTTP and HTTPS, a name to be looked up, a WebSocket, `fetch` and an image, a script, a form, a link opened), while its own pipe to the shell stays whole, the WebView's own log of requests read where the system gives one, the system's table of sockets read for the WebView's processes, and the report printed as JSON; the job fails on any request that left the machine's own scheme. Phase 3's self-test on Windows stands as the model; the PowerShell script keeps driving it there.
- **Row 16, the minimised window.** Measured first on each system by the self-driven run: whether the page's `visibilitychange` fires when the window is minimised or hidden. Where it does not, the shell's part (`platform.rs`, the constant that tells the WebView) is switched on for that system and the same run shows that nothing crosses the pipe to a hidden page, as 10B showed on Windows (M3).
- **Row 26, the environment.** The shell clears the variables WebView2 reads (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, `WEBVIEW2_BROWSER_EXECUTABLE_FOLDER`, `WEBVIEW2_USER_DATA_FOLDER`, `WEBVIEW2_RELEASE_CHANNEL_PREFERENCE`) and WebKit's (`WEBKIT_INSPECTOR_SERVER`, `WEBKIT_DISABLE_COMPOSITING_MODE` and their kin) from its own environment before a WebView starts, except where the isolation self-test sets the one it uses on purpose, which it says in so many words; a test starts the program with each set and shows the WebView did not read it.
- **Row 24, the two folders of the WebView**: the rule to take the folder that was let go of longer ago, built here while the code is open (section 15).

### 4.3 11C: the process layer on Unix, the tools' sandbox, the User-Agent, the provenance and the opening

- **The process group and `nice`** (Decision F): on Linux and macOS every tool starts in a process group of its own (`setpgid`), is given `nice 10` in Economy and Balanced and `nice 0` in Performance, and is ended as a group (`SIGTERM` to the group, `SIGKILL` after the grace of `media-manager`'s cancel) on cancel and at the engine's end, so that a runtime the tool started goes with it as `KILL_ON_JOB_CLOSE` takes it on Windows (9B). The calls (`setpgid`, `nice`, `killpg`) go into `platform-services` behind rule 10. The stall timer and the caps of 9B are read again under `nice`.
- **The sandbox, to the depth of Decision E.** The floor: Linux, a seccomp filter put on the tool before `exec` (`seccompiler`, a crate of the rust-vmm project, Apache-2.0 or BSD-3) that refuses `ptrace`, the mounts, the module and the keyring calls, `connect` for FFmpeg and FFprobe (which have no business on the network, as 9D showed: zero connections) and leaves yt-dlp and its runtime the network they need; Landlock (`landlock`, MIT or Apache-2.0) holding a tool to the download's folder, the tools' folder and its temporary folder where the runner's kernel offers it (5.13 and later; the runner's is newer), skipped with a note where it does not. macOS, `sandbox-exec` with a profile that names the same folders and, for FFmpeg and FFprobe, no network (`sandbox_init` is deprecated by Apple and still runs, which 11C verifies on the runner; it is a temporary floor until Phase 12's App Sandbox). Windows: the job object as built. On every system the floor leaves yt-dlp what it needs, shown by the stand-in and by the real tool on the owner's word: the unpacking of its `_MEI` folder in the tools' temporary folder, the start of its JavaScript runtime and of FFmpeg, the writes into the destination, and the egress over TLS; the licences of `seccompiler` and `landlock` are checked against the policy at the moment they are added. The full measure (AppContainer, App Sandbox) is Phase 12's with the installers.
- **The User-Agent** (Decision H): `Packetloom/<version>`, one place, and every test that names the agent follows it; the proxy's `CONNECT` carries the same.
- **The provenance of a finished file** (Decision G): on Windows the zone identifier as since Phase 4A; on macOS `com.apple.quarantine` written after the rename with the agent's name, the flags, the time and the origin (the final address without its query, as the record keeps it); on Linux `user.xdg.origin.url` and `user.xdg.referrer.url` where the file system takes extended attributes; a file system that refuses them (`ENOTSUP`, `EOPNOTSUPP`) costs the download nothing, the file being complete, and the log says once that the mark could not be written. The Attachment Execution Service on Windows is not in v1 (the decision names why).
- **Open file and open folder** on Linux and macOS (`platform-services::opening`): the checks Windows has (a plain file of the recorded length, a plain folder, the question before an ending of the list runs) and then `xdg-open` or `open` with the path as one argument, never a shell; the shell asks the same question before a file the list names opens, on every system.
- **The store of the key and the proxy setting** on macOS and Linux (the lines of section 3): the keychain on macOS (`SecItemAdd`, `SecItemCopyMatching`, which the engine's baseline there gains with its reasons), the Secret Service on Linux where a session bus is there, and otherwise the key in a file of the data folder that the user alone may read (`0600`), said in the settings as "kept by the program, not by the system"; the system's proxy setting on macOS read through `CFNetworkCopySystemProxySettings` (D46), with the same words as on the two other systems when a proxy script is set.

### 4.4 The marks and the checks a file gets, on each system

| | Windows | Linux | macOS |
|---|---|---|---|
| The origin of a finished file | The zone identifier (since 4A) | `user.xdg.origin.url`, `user.xdg.referrer.url` (11C) | `com.apple.quarantine` (11C) |
| The question before a file of the list opens | The shell asks (5B step 8) | The shell asks (11C) | The shell asks (11C) |
| The system's own check before opening | Not in v1 (Decision G); SmartScreen acts on the zone identifier when the user opens the file | None the system offers | Gatekeeper acts on the quarantine attribute |

### 4.5 The User-Agent

`Packetloom/<version>`, from `CARGO_PKG_VERSION`, with the address of the repository in parentheses after it if the owner prefers it at the closing commit of 11A; sent on every request of the engine and in the `CONNECT` to a proxy; the browser's session replaces it for a captured download as 8B has it. Wikimedia's throttling of the placeholder (D160, point 2) is the first cost of the placeholder; the string stays this simple on purpose (no system, no architecture, no language: `security.md` §12).

### 4.6 11D: reliability

- **A snapshot put back** (row 9; D85): two words of the protocol, `snapshots.list` (the snapshots of the folder with their dates and sizes) and `snapshots.restore` (one of them put in place at the next start, with the database of now moved aside beside it; refused while downloads are at work), and the Storage page listing them with the question first; after a database was moved aside at a start for failing its check, the offer to go on from the newest snapshot. No migration: the snapshots are files.
- **A database damaged after an orderly close** (row 10): at every start a check that costs little (`PRAGMA quick_check` on the first start of a day, the day the snapshot is made, and the header and the schema every start), and the test row 10 names, a database overwritten further in, which today ends with `internal` for every request: it is to be met as a database that failed its check is met (moved aside, the snapshot offered).
- **A file that cannot be replaced for a moment** (row 8): a download under the policy `overwrite` that meets `fs_permission` at its rename waits once, a quarter of a second, and tries once more before it fails; a test with a file held open by the test for a moment.
- **The port the tests' servers let go** (row 21): the servers and the proxies of the tests that listen again on their port keep the socket bound while they are away (`bind_exactly` holds its listener and stops accepting instead of closing), so that nobody else is given the port.
- **Migration 11** (section 4.7), with the tests of every migration from every version before it, as 5A to 9A have them.
- **The soak**: the engine under the kill loop's faults and the service with a thousand small downloads in turns for four hours on the development machine (one counted run of about 12 GiB, in 11H's line), the memory of the engine read every minute by the monitor and flat within 5 MB over the last three hours, every file whole; a shorter form in the job `stress` on each system.
- **The restart of Windows** (`scripts/engine-restart-test.ps1 -Step before` and `-Step after`): the owner's hands, once, with the result in the report.
- **The crash path of `download-engine.md` §9 reviewed** for Decision K, with the kill loop's rounds that end the engine between the file's last sync and its naming counted; the outcome recorded, the one-write ending built only on the owner's word after it.

### 4.7 Migration 11

One migration, tested from every version 1 to 10 as the earlier ones are (`crates/storage/src/migrations.rs`): `playlist_items.failure_code` and `failure_detail` (Decision G of Phase 10; the Playlists page shows them; the line writes them where it writes its warning today), and `downloads.waiting_answer` (row 7: the answer the download was given while it waits for a place, `start_over`, `keep` or `ask_first`, read when the download is taken up and cleared when it starts, so that an answer survives the engine's end). The rank of the states (row 19) is left out (section 15). `database.md` §3.10, `api.md` for the two fields, `check-types`.

### 4.8 11E: the scripts on Linux and macOS

- **The self-driven form of the smoke test and the isolation self-test**: a mode of the desktop program (`packetloom --self-test smoke|isolation --folders <run folder> --report <file>`, allowed where diagnostics are, as the list benchmark's guard has it) in which the shell drives its own window through the same commands the page sends it, reads the page's state through the same IPC the end-to-end script reads, and writes the report as JSON: what the Windows scripts check through UI Automation, less what needs a person (the tray's icon on the screen, the dialogs of the system). Each job runs both modes on the built program; the PowerShell scripts keep running on Windows beside them and compare their report with the mode's, so that the mode is held to the script and not the other way round.
- **The end-to-end run on Linux**: `tauri-driver` with WebKitWebDriver on the runner, the script of Phase 5B's checks rewritten against WebDriver where the runner has a display (`xvfb`); macOS has no driver for WKWebView and keeps the self-driven form and the owner's checklist (section 3).
- **The kill loop and the engine's scripts**: `cargo xtask kill-loop` runs on every system today in the job `stress` (its rounds A to K); the engine's PowerShell scripts (`engine-harness-test.ps1`, `engine-network.ps1`) run under `pwsh` on the runners where they read nothing of Windows alone, and the readings of the Windows counters are replaced by `/proc` and `rusage` on Linux and `rusage` on macOS, or left out and said so.
- **The measurements**: S1, S2 before the disk, S5 and S6 once on each system's runner in `stress`, for a first reading of what the engine costs there (no target but Windows' numbers beside them, with the runner's own busy share); the rest stays Windows' until the owner has the hardware.
- **D58 reviewed**: with 11B's isolation shown by the self-test on Linux, the exception for `libsoup-3.0` is either kept with the reason that the page is held by more than its content now, or the audit's rule is tightened to the functions WebKitGTK alone needs; the review's outcome in the decision record.

### 4.9 11F: the security tests of `security.md` §14 and the dependency audit

Every row of the table inventoried first: which tests exist (most of TLS, privacy, IPC, bridge and tools do since Phases 4A to 9), which do not, and the gaps filled: the table tests of the URL policy (schemes, encodings, literal addresses, every IPv6 form, redirects to each blocked class); the sanitiser and the `Content-Disposition` parser under property tests (`proptest`, in the workspace since 4B) with a corpus of the known forms; the paths on each OS (traversal, links planted in the destination, reserved names, long paths) in the job of each system; the IPC's connection as another user where a job allows it, oversized frames, methods outside the role, the missing handshake, flooding; the bridge's fuzzed frames and the rate limit; the secrets scan of the database after a captured download; option injection through addresses and names, local inputs that look like playlists; `cargo audit` and `cargo deny` with the policy of `xtask/baselines/licences.txt`, and `pnpm audit`, as steps of the workflow that fail the job on an advisory above low, with the allowance list in the repository and reviewed; the endings list of row 4 compared with the published lists (Decision M). The report lists every row with its tests by name.

### 4.10 11G: the monitor's counters on Linux and macOS (`api.md` §1.30)

By Decision J: `processor_ms` from `getrusage(RUSAGE_SELF)` on both; `private_bytes` from `/proc/self/statm` (the resident set's private part) on Linux and from `task_info(MACH_TASK_BASIC_INFO)` on macOS, the peak kept by the sampler as the most it saw where the system keeps none; `read_bytes` and `written_bytes` from `/proc/self/io` on Linux and from `proc_pid_rusage` on macOS (`libproc`, which the system library carries); the machine's memory from `/proc/meminfo` and `host_statistics64`. These are the calls as planned; 11G names the exact ones in its record once each has been verified on the runner of its system, and `api.md` §1.30 says which field comes from which. The calls go into `platform-services` behind rule 10, the engine's baselines on the two systems gain them with their reasons, and the tests of 10A that gate on `Some(...)` read them. The GPU stays `unavailable` on every system (Decision A of Phase 10).

### 4.11 The one-write ending (D159)

Parked, by Decision K: the review of section 4.6 decides whether it is built at all, and not before Phase 12 if the review finds the two writes worth their guarantee.

### 4.12 The endings list (row 4)

Compared line by line in 11F with Chromium's list of file types handled with care, Firefox's list of executable extensions and Windows' unsafe kinds of file (as the system's own dialog knows them), the differences put to the owner with the list, and the list amended on the owner's word; the shell's question before such a file opens is on every system since 11C.

## 5. Work breakdown

| Sub | Content | Line (GiB) | Runs of the macOS job |
|---|---|---|---|
| 11A | The cross-target checks on the development machine; the macOS job caught up with the drift of 5B to 10 fixed; five forecast baselines replaced, the engine's re-recorded; the `User-Agent` of Decision H; `roadmap.md` §5 and §2.1 rows 11 and 31 | 4 | 2 to 4 |
| 11B | The page cut off on WebKitGTK and WKWebView; the self-driven isolation self-test (pulled forward from 11E) on each system; the minimised window measured and the shell's part switched on where needed; the environment cleared; the folder let go of longer ago | 7 | 1 |
| 11C | The process group and `nice`; the sandbox's floor on each system; the provenance attributes; open file and folder on Unix; the key's store and the proxy setting on macOS and Linux; the audits' baselines moved with their reasons | 8 | 1 |
| 11D | Snapshot restore; the damaged database at the start; the replaced file tried once more; the ports; migration 11; the §9 review of Decision K; the restart test by the owner | 9 | 1 |
| 11E | The self-driven smoke test; the end-to-end run on Linux through WebDriver; the engine's scripts and the measurements on the runners; D58 reviewed | 6 | 1 |
| 11F | The inventory of `security.md` §14 and its gaps filled; `cargo audit`, `cargo deny`, `pnpm audit` in the workflow; the endings list compared | 8 | 0 (the Linux job covers the gaps; macOS at 11H) |
| 11G | The counters on Linux and macOS | 3 | 1 |
| 11H | The soak (12 of the line); the closing run and the six audits on three systems; the reliability and the security report; `reports/phase-11.md`; the rating of Phase 10 once its batch has run | 12 | 1 |
| Contingency | A repeated run, a fix run | 3 | 1 |
| | **Soft line 60 GiB; hard stop 65** | **60** | **9 to 11** |

## 6. Dependencies and licences

Two crates may be added, each named before it is, with its licence within `xtask/baselines/licences.txt`: `seccompiler` (rust-vmm; Apache-2.0 OR BSD-3-Clause) and `landlock` (MIT OR Apache-2.0), both Linux-only and in `platform-services` alone (Decision E). `tauri-driver` is a program of the runner, not a dependency of the product. No new package of the interface. The audits of dependencies (`cargo audit`, `cargo deny`, `pnpm audit`) are tools of the workflow and of the development machine, installed into the toolchain's own folder and not into the program. The exception of D58 (`libsoup-3.0`) is reviewed in 11E and not widened.

## 7. Tests

| Layer | Tests |
|---|---|
| `platform-services` | The process group and `nice` (a child's group, ended as a group); the seccomp filter refuses what it must and allows what a tool does (a stand-in that tries each); Landlock holds the stand-in to its folders; the quarantine and the origin attributes written and read back; `xdg-open`/`open` called with one argument; the keychain and the Secret Service behind the same interface as Windows' store, with the file store as the fallback; the counters of 11G under load and at rest |
| `download-engine` | The agent string; the provenance mark after the rename on each system; the retry after `fs_permission`; the §9 review's cases in the kill loop |
| `storage` | Migration 11 from every version before it; `snapshots.list` and `restore`; the damaged database met at the start |
| `service-host` | The two words of the snapshots through the front door; the waiting answer across a restart; the playlist item's reason on record and shown |
| The shell | The environment cleared before a WebView; the content policy and the proxy setting of 11B applied; the self-test modes' reports against the scripts' |
| The extension and the bridge | The fuzzed frames and the rate limit of §14 where not yet present |
| `xtask` | The rule for a second `unsafe` file where Decision E allows one; the baselines on three systems; the audit steps |
| End to end | The self-driven smoke and isolation runs in each job; the WebDriver run on Linux; the Windows scripts beside them |
| Mistakes made on purpose, each found by a test that exists before the mistake | A tool started outside its group; a seccomp filter that lets `connect` through for FFmpeg; a quarantine attribute with the address's query in it; a snapshot restored while a download is at work; a migration applied twice; the environment variable left in place; the page reaching the network through a form on WebKitGTK |

## 8. Privacy and resource checks

- **Nothing reaches another machine but on the owner's word**: the sandbox's tests use the stand-ins; the audits of dependencies read the advisory databases, which is a reach of the workflow and of the development machine and is said so.
- **The provenance marks carry the address without its query and the referrer as the record keeps them**, no cookie, no name of the user; a test reads the attribute back.
- **The self-test modes write their report where they are told and nothing into the user's folders**; the runs keep to `target/tmp` as every script does.
- **The baselines of the audits move only where this plan names the call and the subphase's record repeats it**; a run that finds an import the plan did not name stops the subphase (section 11).
- **The soak's files are removed when it ends**; the ledger counts it.

## 9. Measurements

- **The soak** (section 4.6): four hours, the engine's memory by the monitor every minute, flat within 5 MB over the last three hours; the files whole; the retries bounded.
- **The sandbox's cost**: a remux and a transcode through the stand-in under the floor against without it, three rounds in turns on Linux's runner (`stress`), the processor time and the elapsed; no target but that the floor costs less than 5 per cent of a job's time.
- **The counters of 11G** against the runner's own reading (`/usr/bin/time`, `ps`) within 5 per cent.
- **S1, S2 before the disk, S5 and S6 once on each runner**, as section 4.8 has them: a first reading, no target.
- **The isolation self-test on each system**: zero requests out, as Phase 3's on Windows.

## 10. Exit criteria

1. The eight subphases done and committed, each closed by its checks and a green run of the Windows and the Linux job, and a green run of the macOS job started by the owner where section 5 asks for one.
2. The three jobs green on the final tree, every step; the six audits on three systems against baselines recorded on each (no forecast left); the engine's Windows baseline moved for nothing this plan did not name; `packetloom.exe`, the bridge and the CLI unchanged on Windows.
3. Every test of Phases 3 to 10 passes unchanged in what it asserts; a test that changed is listed with its reason.
4. The page cut off from the network on each system, shown by the isolation self-test there; the smoke test in its self-driven form green in each job; the end-to-end run green on Windows and Linux.
5. Every row of `security.md` §14 has its tests, named in the report; the audits of dependencies green with their allowance list reviewed; no open high-severity finding.
6. The reliability report: the snapshot restored and the damaged database met in the tests; the soak flat; the restart test's result; the kill loop's rounds on three systems.
7. Decisions A to N recorded as made; every baseline that moved named; migration 11 tested from every version before it; the protocol still version 1, additive.
8. The disk writes counted run by run, the ledger against Decision L; the macOS runs counted against Decision B.
9. `reports/phase-11.md` delivered, with section 3's table filled for each system in so many words (supported, or built and tested with what is missing), and the rating of Phase 10 appended to `reports/phase-10.md` §8.4 once its batch has run.

## 11. Risks and stop conditions

- **The drift of macOS is larger than two to four runs can clear**: 11A pauses after the fourth run with what is left, and the owner decides between more runs and a narrowed v1 (macOS "built and tested, not supported" with the list of what is missing).
- **WebKitGTK's proxy setting does not hold a load the page makes**: the self-test shows it; the content policy and the scheme handler are the second line, and Linux stays "not supported" until the self-test passes, as D58 has it.
- **A sandbox breaks a tool** (yt-dlp's runtime needs a call the filter refuses): the filter is loosened to what the stand-in and the real tool show they need, each call named in the record; a tool that cannot run under the floor on a system runs without it there, said in the settings and the log, and the owner decides.
- **An import this plan did not name** appears in any program: the subphase stops until the owner has read it.
- **The ledger at 65 GiB**, the soft line of 60 said when it is passed; the macOS runs beyond eleven, the owner asked first.
- **A test of Phases 3 to 10 that has to change in what it asserts** without a reason the owner accepts.

## 12. Commitments

- The protocol stays version 1, additive (`snapshots.list`, `snapshots.restore`, the two fields of migration 11). No new crate but the two of section 6, each named before it is added. No new import on Windows in `packetloom.exe`, the bridge or the CLI; the engine's Windows baseline unchanged. Rule 10 kept, a second file only by Decision E. Nothing installed; nothing reaches another machine but on the owner's word; the ledger per run.

## 13. Documents brought into line after approval

`security.md` (§4 the sandbox, §8 the key's stores, §12 the agent and the marks, §14 the tests by name), `architecture.md` (§4 rule 10 as decided, §9.3 the stale row of the media button, §18 the isolation on WebKit), `download-engine.md` (§4 the agent, §9 the review of Decision K), `database.md` (§3.10 migration 11, §8 the snapshots put back), `api.md` (the snapshots' words, the fields of migration 11, §1.30 the counters), `performance.md` (the sandbox's cost, the counters), `README.md` (the self-test modes, the scripts on three systems, the agent), `roadmap.md` (D161 and on; §2.1 the rows closed and moved; §5 the three systems; §7 the tracker), this plan's as-built sections.

## 14. What is parked, and the hand-off to Phase 12

Parked in Phase 11: the AppContainer and the App Sandbox (Decision E), the Attachment Execution Service (Decision G), the one-write ending (Decision K), the rank of the states (row 19), the GPU counters (Phase 10's Decision A), the IDM comparison, the Phase 7 owner items.

**Phase 12's list** (`roadmap.md` §4 row 12; D82, D85, D67, D152):

- The installers and packages for the three systems from Tauri's bundler (MSI and NSIS; `.deb`, `.rpm` and an AppImage; a `.dmg` and the bundle), produced by the workflow and installed on each system; the registration of the bridge with the browsers at install (`platform-services::browsers` as the installer's step) and its removal at uninstall; `docs/installation.md`.
- The Tauri plugins the brief's notifications and "open at login" need (D82, D85), which need a program the system knows by its name.
- The tools beside the installer: whether yt-dlp (Unlicense) and an LGPL build of FFmpeg ("2.1 or 3; never GPL", D146 and the living documents) are placed by the installer or stay fetched on request as the pins have them; the notices of every bundled library in `THIRD-PARTY-NOTICES.md` by the same reading as 9D's; what the Mozilla Public License asks of anything bundled under it, and the extension's own packages (unpacked and unsigned by D152, with AMO's signing for a permanent install on release Firefox left to the owner).
- The JavaScript runtime of yt-dlp: the owner's note of a migration to Deno before October 2027, when the Node that Decision K chose (22) reaches its end of life; the pin and `tools.list` follow.
- Signing and notarisation: Authenticode on Windows, the Developer ID and notarisation on macOS (which decides Decision C's Mac), the repository's signing on Linux; the signing of updates, and the default of the update check (row 36: on or off, the owner's), which `security.md` §12 holds to a request that carries nothing of the user.
- The full sandbox of the tools where the installer places them (AppContainer, App Sandbox), the Attachment Execution Service on Windows with SmartScreen, and whatever Phase 11's section 3 leaves "built and tested, not supported".

## 15. The inventory brought up to date with this plan, and the stale rows

What the commit of this plan changes in `roadmap.md` and `architecture.md`, so that the inventory the plan is drawn from says what is: §4's rows of Phases 9 and 10 (delivered and closed; delivered provisionally); §5's rows of Linux (the job green with every subphase through the hundred-and-eighth run; nothing beyond the job run there) and of macOS (nothing run since step 6 of Phase 5A; the five forecasts; 11A); §7's rows of the media manager and FFmpeg (holding on Windows since Phases 8 and 9) and of the documents (the reports of Phases 7 to 10 written, 10 provisional); `architecture.md` §9.3's row of the media button (no store review since D152; the button on every page); §2.1's row 29 closed (the pool's use is in the monitor's sample since 10A: `pool_blocks_in_use`, `pool_blocks_most`, `pool_blocks_capacity`), row 32 closed (superseded by `run` in 7B, which ends in order at the session's signals; `serve` is the tests' door), row 43 moved to Phase 11 (migration 11, section 4.7).

The stale rows the owner asked a call on, each with the call this plan proposes (Decision N):

| Row | Item | Proposed call | Why |
|---|---|---|---|
| 7 | An answer that waits with its download for a place | **Build in 11D** (migration 11's `waiting_answer`; the place beyond the ceiling for a download that only finishes its file left as it is) | The migration is made anyway for Decision G; a column beside it costs one review. The place beyond the ceiling changes admission for a case that lasts a moment |
| 19 | The states sorted by the engine's words | **Park** | A rank on record is a sixth covering index: about four frames more a download on the 48 of 10C's profile, for an order the list shows as none today; revisit with a request of the owner's or Phase 12's polish |
| 22 | The first rows 2.0 s after a start with 100,000 on record (5B step 6) | **Close with the deferred batch of Phase 10** (`reports/phase-10.md` §8.4) | 5B's investigation found the WebView's own start as the variable part (0.36 to 1.39 s) and nothing slower in the program; S11 and S12 of the deferred batch read it once more and close the row with their numbers |
| 24 | A window opened again while both WebView folders are held waits for the first | **Build in 11B** (the folder let go of longer ago) and close | One rule in the code 11B opens; no third folder |
| 28 | A first start that cuts a very long history holds 34.5 MiB for a moment | **Close as read** | Once, after a history allowed to grow to its largest; 0.7 s and 34.5 MiB under the 100 MB of `performance.md` §1; the monitor of 10A shows it if it ever matters |
| 30 | One run of S5 in Performance took three times as long as its repeat (5A) | **Close by 10D's reading** (the owner's words): attributed to the scheduling of a busy machine; 10D's S5 in Balanced swung by about two at a busy share of 66 to 76 per cent (D160, point 1); Performance not run again on its own | The machine, not the program |
