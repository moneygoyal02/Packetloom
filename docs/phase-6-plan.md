# Phase 6 Plan — Queues, schedules and limits: the engine told when, how many and how fast

| | |
|---|---|
| Status | **Approved by the owner on 2026-12-15**, decisions A to G, with the answers recorded in section 14 (decisions D97 to D103 of `roadmap.md`). Subphase 6A was begun the same day |
| Revision | 2 (2026-12-15): the owner's answers recorded in section 14. Sections 1 to 13 are the plan as it was presented and approved, unchanged. Revision 1 (2026-12-15): the plan as presented |
| Builds on | `roadmap.md` §3 and §4 (row 6), D51, D54, D85, D93 (points 5 and 11), D95; `architecture.md` §3.4, §4, §6, §13 and §18; `download-engine.md` §13, §14, §16, §17 and §21; `database.md` §3, §5, §7 and §8; `api.md` §1.4, §1.6, §1.9, §1.11 and §3; `security.md` §8 and §10; `performance.md` §1, §2 and §4; `feature-spec.md` §4.5, §4.6 and §4.10; `reports/phase-5b.md` |

## 1. Scope, conditions and order

### 1.1 What Phase 6 builds

Since Phase 5B the window does everything the engine can do with one download. What the engine cannot yet be told is *when* a download runs, *how many* run beside it, *how fast* they may go together, and *where* a file goes by what it is. This phase builds those four things, in the seven areas the owner named on 2026-12-15, and the three small items the roadmap's row for the phase adds.

1. **Queues that are on record, with priorities and an order** (section 4.2). Every download belongs to one queue; a default queue is always there. A queue has a name, a priority, a ceiling on the downloads it has at work at once, a speed limit of its own, and whether it is running. The line of the download service, which gives the places by priority and then in the order of asking since Phase 5A (D51), becomes the admission of the queues: a free place goes to a running queue by its priority, within it by the download's priority, and then by position. Queues that were running when the engine ended run again at its next start.
2. **Schedules** (section 4.3): a start, a stop or both, once, daily or on chosen weekdays, in the time the clock on the wall shows; what a start does (start queues, hold a speed limit, hold a mode) and what a stop does; what happens when a window ends with nothing left to do; a start that was missed because the engine was not running, or the machine was asleep, taken up when the engine starts or wakes inside the window; and the cases of the clock that daylight-saving time makes.
3. **Limits on bandwidth** (section 4.4): the limiter of `download-engine.md` §14, built in the engine as designed there, with three levels, for everything at once, for a queue and for one download; and the setting, the words and the control by which each is set.
4. **Places and bandwidth shared with the resources in mind** (section 4.5): how the places a mode allows (one, three or five at work) are shared among running queues so that none starves, what a queue's ceiling and the user's ceiling do beside the mode's, and how the limiter and the adaptive controller work together so that a download under a limit holds fewer connections and costs less, in each of the three modes.
5. **Categories and where a file goes** (section 4.6): categories on record, built-in and the user's own, by the ending of a name and by the kind the server states; a folder for each; the category decided when a download is added and shown before; and, if the owner wants it in this phase, a rule for the name of a file (Decision D).
6. **The window and the tray** (section 4.8): the settings pages for queues, schedules and categories; the queue and the category in the dialogs that add; the queue in the list, as a column and as a group; the commands that move a download between queues and within one; the control for the speed limit beside the status bar; the tray's entries for the queues and the limit.
7. **Verification** (sections 7, 9 and 10): that the places are given fairly, that a limit holds to within five per cent over thirty seconds (the roadmap's criterion), that queues and schedules are as they were after a restart and after the engine is killed, and that the engine at rest with a schedule enabled has the one timer the schedule needs and no other.

The roadmap's row adds three things that belong with these: **file-name rules** and **conflict policies** (the policies are built since Phase 4C and chosen in the dialogs since 5B; nothing is left of them but a category's own policy, section 4.6), and **fetching a checksum file from a server as an action of the Add dialog** (D85; section 4.7).

### 1.2 What it does not build

| Not in 6 | Where |
|---|---|
| The engine as a process of its own, "quit and keep downloading", the `dlm` command-line client, browser integration | 7. **The engine stays inside the desktop program through this phase (D31),** and every part of this plan is built so that moving it out changes nothing of it: the queues, the schedules and the limiter live behind the protocol, and the shell and the page reach them by its words alone |
| Putting the machine to sleep or shutting it down when a schedule's window ends | Decision B: 12, with the installer, unless the owner decides otherwise |
| Rows dragged to reorder a queue (`feature-spec.md` §2) | Built as commands in this phase (move up, down, to the top, to the end, to another queue); the drag itself is a component test and not an end-to-end one, since UI Automation drags nothing (section 4.8) |
| The resource monitor, `stats.get`, resource indicators in the status bar | 10 |
| A limit for media downloads delegated to an external tool (`download-engine.md` §14, last point) | 9 |
| Notifications when a schedule starts or ends; "open at login", by which a schedule could run without the user | 12 (D82, D85). **Schedules fire only while the engine runs** (`feature-spec.md` §4.5, point 6), which this phase holds to and says in the page |
| Linux and macOS verification of this phase | When each system is brought up; the jobs build and test it blind, as before |
| A second language; a queue imported or exported | Not in v1 |

### 1.3 Conditions and order

- The owner's standing conditions hold: nothing is installed, nothing needs elevation, no system setting is changed; privacy is kept by construction and shown by tests that run; only what was run is reported.
- Windows is where this phase is built and verified. Linux and macOS count as built and tested for it when their jobs have passed with it; neither is supported.
- **The protocol stays at version 1.** Everything this phase adds is a method, an event, a capability, an optional field of a request or a field of an answer, which the rules of `api.md` §3 allow without a new number. Nothing that is on the wire today changes its meaning. A page of Phase 5B against an engine of Phase 6 works as it did; a page of Phase 6 against an engine without the new capabilities shows the new controls as not offered and says why, as the handshake rule has it (`api.md` §1.4).
- **The page stays what it is:** React against the generated types, with the fake engine held to them, no command of Tauri's own, no network API, no worker. What the shell learns in this phase it learns by the protocol (one event, section 4.3).
- The engine's transfer code is touched in one place, the limiter, and the controller in one, where it already expects the limiter (`resource-manager::controller`, `limiter_wait`). No step of this plan changes what a download writes, how it resumes or how it is checked.
- I ask the owner to close a running `dlm-desktop` before a step that builds or starts the program, and never end one myself. Every test run of the program keeps to a folder of its own below `target\tmp\desktop-runs`, as since Phase 5B.
- The disk writes of every run are counted from the first run on, by the rule of Decision E.
- The subphases of section 5 are built in their order, and each is closed by its own checks before the next is begun, so that the owner can stop the phase at the end of any of them with what is built working and tested.

## 2. Decisions for the owner

### 2.1 Decision A — where admission, the schedules and the limiter live

- **Option 1 (recommended): the queues and the schedules in the download service, the limiter in the engine.** The service already owns admission: the line of `service-host::downloads::waiting` and the ceiling of the mode (D51). The queues are that line made of several, with a priority and a ceiling each; the recovery at a start is the service's start-up, which already reads what was at work. The schedules are a task of the service beside the one that owns the downloads, with the one timer `download-engine.md` §17 describes, and their actions are what the service does already for a command: start and stop queues, put a limit or a mode in force. The limiter goes into `download-engine`, where the bytes are taken: a worker reserves from its buckets before it accepts bytes, as §14 designs it, and the controller, which already reads `limiter_wait`, sheds connections under a limit. No new crate. The architecture check gains the rules of section 4.1 for what each module may name.
- **Option 2: a crate `scheduler` for the queues and the schedules.** Cleaner to the eye, but it would need the service's `Waiting`, `Active` and the engine's handle to cross a crate boundary that was drawn in Phase 5A around exactly those (`architecture.md` §4), and it moves nothing closer to Phase 7, where the whole service becomes the process and not a crate of it.
- Either way, `download-engine.md` §17 says "the timer lives in the engine"; as built since Phase 5A the service host *is* the engine to every client, and the words of that section are brought into line (section 13).

### 2.2 Decision B — sleep and shutdown when a schedule's window ends

The feature specification gives a schedule four things to do when its window ends with nothing left: nothing, quit the program, put the machine to sleep, shut it down (`feature-spec.md` §4.5, point 4; `architecture.md` §6.2), the last two opt-in and with a countdown of sixty seconds that can be cancelled.

- **Option 1 (recommended): `none` and `quit_app` in this phase; `sleep` and `shutdown` with the installer (Phase 12).** The two words stay in the vocabulary and in the table (`schedules.on_complete`), and a schedule that names one is refused as `unsupported` with that word in the reason, as `downloads.compute_digest` was refused before step 9 of Phase 5A, so that nothing of the protocol changes when they are built. Why not now: each is a call into the system, `SetSuspendState` and `ExitWindowsEx`, and the second needs a privilege the process has to ask for (`SE_SHUTDOWN_NAME`); both go into the one file with `unsafe` code, whose every call the owner has decided one by one (D93, point 1: the tenth); both need a window of their own that counts down and can be cancelled, which is a notification in all but name (D82); and a quit at the end of a window with downloads at work is the question of D93, point 5, which the owner left for the installer. `quit_app` needs none of that: the window ends with nothing at work, by definition, and the program quits as `--quit` does.
- **Option 2: all four now.** Two more calls to Windows, a countdown window, and the decision of D93, point 5, taken in this phase.

### 2.3 Decision C — how the three limits are set

`api.md` §1.6 lists `limits.set` for "global, queue and download speed limits". As built, a download's own numbers are changed by `downloads.update`, a queue's by what will be `queues.update`, and what holds for everything is a setting of the engine. One method for three owners would be a second way to set what each owner's method sets.

- **Option 1 (recommended): each limit is set where its owner is, and `limits.set` is not built.** The limit for everything is a setting, `engine.speed_limit` (section 4.4), set and cleared through `settings.set` like the other ceilings of step 8 of Phase 5A, kept on record, and shown on the Connections page; a queue's limit is a field of `queues.create` and `queues.update`; a download's is a field of `downloads.update` and an option of `downloads.add`, which `speed_limit_bps` in `downloads` has waited for since Phase 4C. The row of `limits.set` leaves the table of `api.md` §1.6 with the note that says so, as the row of `downloads.open` did (D81).
- **Option 2: `limits.set` as listed,** beside the three.

### 2.4 Decision D — categories, where a file goes, and the name of a file

- **How a category is decided (recommended as follows).** When a download is added: by the ending of the name it will have, which is the user's name, the server's proposal where the dialog asked the server (`downloads.probe`), or the end of its address; where the name has no ending the dialog asked the server, by the kind the server stated (`content_type`, `mime_prefixes` of the category). A batch applies the rule to each address. The category and its folder are fixed with the record; **nothing is moved after the first byte is on the disk.** A download whose category is changed while nothing of it is on the disk (`queued`, `paused` or `stopped` with nothing fetched) takes the folder of the new category; one that holds bytes keeps its folder and only its category changes. What this does not do: decide by the kind the server states for a download added without the dialog asking (a batch, a pasted address). Such a download goes by its ending or, without one, to the default folder; the row shows its category, and the user may move it as above. The engine is not changed for it: the folder is part of the request, as it has been since Phase 4A.
- **The built-in categories:** Documents, Video, Audio, Images, Archives, Programs, each with its endings and its kinds (section 4.6), and none of them with a folder until the user gives one, so that a fresh program puts every file where it put them before. Built-in categories can be given a folder and endings, and cannot be removed; the user's own can.
- **File-name rules, now or later.** The roadmap's row names "filename templates". **Option 1 (recommended): a rule per category, in this phase, small:** a text with fields in braces, `{name}`, `{stem}`, `{ext}`, `{host}`, `{date}`, applied when the download is added and the user typed no name; what it yields goes through the engine's own rules for a name (`download-engine` `naming.rs`), and a rule that yields nothing usable falls back to `{name}`. **Option 2: later,** with the media of Phase 9, which is where names are most wanted; this phase then builds categories without a rule, and the column waits.

### 2.5 Decision E — disk writes: how much, and how they are counted

- **Counted as in Phase 5B, in a list of this phase's own** (`docs/reports/data/phase-6/written.csv`): every run through the script that puts it into a job of Windows, with what its programs wrote and, beside it, what the volume took from every program in that time; the thirty seconds of the volume at rest before every closing run, as a row. The line is held against the first count.
- **About 48 GiB are expected, and at 60 GiB I stop and ask.** By what the runs of Phase 5B wrote (`reports/data/phase-5b/written.csv`, 779 rows, 65.18 GiB in all): every Rust test of the workspace 0.9 GiB on the average and 2.3 at the most; the kill loop 1.5; the end-to-end script 0.4 to 0.65 with 100,000 records and 0.2 with 2,000; the tests of `storage` and the service 0.3 to 0.8; a build of the desktop program 0.1 to 0.2; the interface's checks and lints a few MiB.

| What | GiB |
|---|---:|
| 6A, the words and the seventh migration: four crates built and tested while it is written; its closing run with every Rust test, the engine's tests without records and through one kind of proxy | 7 |
| 6B, the queues in the service: the tests of the service and of `storage`, and the harness scripts, while it is written; its closing run | 6 |
| 6C, the limiter in the engine: the engine's tests, which write files, with limits that keep them small; the measurement of accuracy (M1, nine runs of thirty seconds at 1, 4 and 16 MiB/s: 1.3 GiB of files) and of fairness (M2); its closing run with every engine test through each kind of proxy once, since this subphase touches the transfer path | 9 |
| 6D, the schedules: tests on a clock of the tests' own, which write nothing; the recovery tests, which do; its closing run | 4 |
| 6E, categories and names: the tests of the service and of `storage`; its closing run | 3 |
| 6F, the window and the shell: builds of the program for the end-to-end script, the interface's tests, and what the script's downloads write (files of 1 to 32 MiB, and the long list of 100,000 once at the end) | 6 |
| 6G, verification: the kill loop once, in full, with queues and schedules on record (1.5); M3 to M6 (1); mistakes made on purpose (2) | 5 |
| The closing run of the phase, as that of Phase 5B (10.1 GiB in its step 11, with the kill loop shortened): every Rust test, the three proxies, the harness, the smoke test, the isolation self-tests, three end-to-end runs | 6 |
| Room for a second closing run or a measurement that has to be made again | 2 |
| **Together** | **48** |

- **What keeps it there.** A subphase closes with the tests of the crates it touched and the scripts that use them, and with no Rust test it did not touch; the engine's two test programs through each kind of proxy run twice, at the end of 6C and in the closing run of the phase, since 6C is the one subphase that changes the transfer path; the kill loop runs twice, in 6G in full and shortened in the closing run. The end-to-end script with 100,000 records runs at the end of 6F and in the closing run, and with 2,000 records for every step of the interface in between. I count again after every subphase and say where the phase is heading.

### 2.6 Decision F — the clock of the schedules, and daylight-saving time

A schedule is in the time the clock on the wall shows, and the roadmap's criterion asks for tests of the cases that daylight-saving time makes. To fire "02:30 daily" the service has to turn a wall-clock time of a given day into an instant, in the zone the machine is in, and to know that on one day of the year 02:30 does not exist and on another it exists twice. Rust's standard library has no zones. Three ways:

- **Option 1 (recommended): `jiff` 1.0.3,** which is in the lock file already, fetched for `serde_with` of the shell's dependencies, and is named by no crate of the workspace. It turns a civil time into an instant in a named zone, says when that time is in a gap or repeated and lets the caller choose, reads the machine's zone from the system, and on Windows carries the zone database with it (the system has none for it to read). Licence: Unlicense or MIT, which the licence check accepts. Costs: some hundreds of KiB in the program for the bundled zones, which the audit's record of sizes will measure; it asks the system for the name of the machine's zone, by one call that the audit of the built programs will list for review; a dependency the workspace did not name before, which section 6 lists for review. Only the module of the schedules may name it (section 4.1), as only `network-manager` may name hyper. Tests run in zones named by the tests, `Europe/Berlin` and `America/New_York` for the gap and the repeat, `Asia/Kolkata` for a zone without a change, and `Pacific/Apia` for a day that was skipped, whatever the machine's zone is.
- **Option 2: `chrono` 0.4.45,** also in the lock file, which converts in the machine's zone through the system and says when a time is in a gap or repeated, but has no zone of its own for a test: the tests of the daylight-saving cases would run only on a machine set to such a zone, which the development machine is not (India has no daylight-saving time), and so would not run here.
- **Option 3: no crate; two calls to Windows** (`GetTimeZoneInformationForYear`, `TzSpecificLocalTimeToSystemTime`) in the one file with `unsafe` code, and a conversion of this project's own over the two rules Windows describes a zone with. Smallest in bytes; two more calls for the owner to decide; the tests would need the rules of the zones above written into them by hand, which is where mistakes hide; and Linux and macOS would need a reader of their zone files later.

### 2.7 Decision G — how the places are shared among queues

`architecture.md` §6.1 gives a free place to the running queue of the highest priority that has a download waiting. Strictly read, a queue of lower priority with a thousand downloads waits for as long as a queue of higher priority has one, which is what "priority" means, and is also what the owner's word "fair" asks this phase to temper.

- **Option 1 (recommended): priority between queues, turns within a priority, and a floor of one.** Among running queues of one priority the free place goes to the queue that got one the longest ago, so that none of them starves; between priorities the higher goes first; and where the mode allows two places or more, every running queue with a download waiting gets at least one place before any queue gets a second, whatever the priorities, so that a queue of low priority still moves while a high one has the rest. In Economy, with one place, priority alone decides. A queue's own ceiling and the user's ceiling (`max_active_downloads`) hold below the mode's, as today. A download the user starts by hand bypasses the order of its queue and still counts for its queue's ceiling and the mode's, as §6.1 says.
- **Option 2: §6.1 as written,** strict priority, turns within a priority, no floor.

### 2.8 Where this plan differs from the approved documents, or settles what they left open

1. `download-engine.md` §17 and `architecture.md` §6.2 put the timer of the schedules "in the engine"; it goes into the download service, which is the engine to every client (Decision A).
2. `api.md` §1.6 lists `limits.set`; Decision C sets each limit where its owner is.
3. `architecture.md` §6.2 names sleep and shutdown; Decision B defers the two to Phase 12 and keeps their words.
4. `database.md` §3 shows `queue_items` as a table of its own, and a download's queue only there. As built in the seventh migration (section 4.7) the queue of a download is a column of `downloads` beside its position, `queue_id` and `queue_position`, with one index, and `queue_items` is not made: a row that cannot exist without its download and holds two numbers is two columns, the lists of Phase 5B select by columns of `downloads` and an index on them, and a download's row says its queue without a join.
5. `database.md` §3 gives `schedules` a `name` and `on_complete`, and `queues` an `on_complete` as well; as built, what happens when a window ends belongs to the schedule alone, and `queues.on_complete` is not made.
6. `architecture.md` §6.1 says admission is "by queue priority, then download priority, then position"; Decision G tempers the first with turns and a floor.
7. `feature-spec.md` §4.5, point 2, has queues reordered by drag and drop; this phase reorders by commands, with the drag a component test (section 4.8).
8. `database.md` §3 gives `categories` a `sort_order`; it is kept, for the order the settings page shows them in, and is not an admission order.
9. The roadmap's row names "filename templates"; Decision D makes them a rule of a category, or defers them.
10. The limit of the mode on progress messages (2 or 4 a second) and the batching of D95 are untouched; a queue's or a schedule's change of state is a `queue.updated` or `schedule.updated` event at once, like a download's.

## 3. Installations, downloads and what is written

- **Nothing is installed,** with the recommended options. No tool, no system component, no change of a system setting, no elevation, no new call to Windows (Decision B, option 1; Decision F, option 1).
- **Fetched by cargo:** nothing. `jiff` is in the lock file; naming it in a workspace crate changes `Cargo.lock` by no line of a package. The licence check lists it with what it depends on before anything is built on it.
- **No package for the interface.** `package.json` and the lock file do not change; if a step finds otherwise, I ask first.
- **Written by the work on this phase:** only below `target`. The measurements of 6C write files of the test server's own making, which are removed when their run is counted.
- **Written into the user's own data folder by a build of this phase,** when the owner runs it: the seventh migration, which a database of Phase 5B takes at its first start, with a snapshot of the day beside it as since Phase 5A; the default queue, into which every download on record goes in the order it was added; six built-in categories without folders. A database that was migrated is not opened by an older build, as since Phase 3.
- **Disk writes:** by Decision E.

## 4. Design

### 4.1 Where things live

| Part | Crate and module | May name |
|---|---|---|
| The words: queues, schedules, categories, limits, their events and capabilities | `ipc-protocol` (`queues.rs`, `schedules.rs`, `categories.rs`; `limits.rs` grows), generated into `packages/protocol` | As today |
| The tables and their queries | `storage` (`queues.rs`, `schedules.rs`, `categories.rs`; the seventh migration) | As today |
| Admission: the queues, their line, the places, the recovery at a start | `service-host::downloads::queues`, which replaces `waiting.rs` and keeps its tests | The service's own types |
| The schedules: the rows, the timer, the evaluation of a day, the actions in force | `service-host::schedules` | `jiff` (Decision F), and nothing else of the workspace names it; the architecture check holds the rule as it holds hyper to `network-manager` |
| The limiter: three buckets, the reservation, the pieces | `download-engine::limiter` | Nothing new. `resource-manager::controller` reads `limiter_wait`, as it does |
| Categories, the rule of a name | `service-host::downloads::categories`; the name through `download-engine::naming` | As today |
| The pages and the controls | `apps/desktop/src/queues`, `schedules`, `categories`, the settings pages, the list, the dialogs | The generated types |
| The tray's entries | `apps/desktop/src-tauri/src/tray.rs` | The protocol, through the shell's own session |

Nothing opens a connection that did not open one before; nothing reads a folder of the user's that was not read before; no secret is touched (section 8).

### 4.2 Queues

- **On record** (section 4.7): a queue has a number, a name (unique, at most 64 characters and 256 bytes), a priority (`low`, `normal`, `high`, the words of a download's priority), a ceiling on its downloads at work (1 to 5, the most a mode allows), a speed limit of its own or none, whether it is enabled, whether it is running, and whether it is the default. The default queue is made by the migration, is called "Downloads", has the ceiling of five so that the mode's ceiling alone decides for a fresh program as it does today, cannot be removed or disabled, and can be renamed and given numbers like any other. There is one default at any time.
- **Every download is in one queue,** at a position within it. A download that is added goes to the queue its request names, or to the default, at the end of that queue. Removing a queue is refused while it holds downloads, unless the request says where they go (`move_to`), and then they go to the end of that queue in their order. A download moved to another queue goes to its end; moved within its queue, it takes the position asked for and the others close ranks, in one transaction.
- **Running and idle.** A queue that is running hands its waiting downloads to the admission; one that is idle keeps them, and they stay `queued` on record, with the row saying that their queue holds them (`held_by_queue`, section 4.7). `queues.start` and `queues.stop` change the one word; a stop also takes the queue's downloads at work out of their places and puts them back at the head of the queue's line, `queued`, with the bytes they hold, as a pause by the user does without the word `paused`: a stopped queue stops its downloads, and a started one takes them up again first. A download the user starts by hand in an idle queue runs: the user's word goes before the queue's.
- **Admission** replaces the line of D51 with one line per queue and a chooser: a free place goes by Decision G; within a queue by the download's priority, then by position; `Rank::Finishing` (a file that only has to be finished) goes before everything, as today. The ceilings hold together: the mode's and the user's for everything at work, the queue's for its own. A queue's ceiling that falls takes no place away; one that rises gives free places at once; so for a mode, as today.
- **Recovery at a start.** The service reads the queues with their words as they were; queues that were running run; what was at work when the run before ended asks before what only waited (`line_of_a_start`, as today), within its queue; nothing of this is new work for the user.
- **Events.** `queue.added`, `queue.updated`, `queue.removed`, each with the queue as `queues.list` gives it, under the topic `queues`; a download whose queue or position changed is a `download.updated` with the two new fields of its row.

### 4.3 Schedules

- **On record:** a schedule has a number, a name, a start time in the clock's own form (`HH:MM`, and for `once` a date with it), a stop time or none, a recurrence (`once`, `daily`, or `weekly` with the ISO days), whether it is enabled, the queues it is for (at least one), what a start does and what a stop does, what happens when the window ends with nothing left (`none`, `quit_app`; `sleep` and `shutdown` by Decision B), and when its start and its stop last fired.
- **What a start does:** start its queues; hold a speed limit for everything, if it names one; hold a mode, if it names one. **What a stop does:** stop its queues; let go of the limit and the mode it held, if it held them. What is held is **in force beside the settings and is not written into them:** `settings.get` and `settings.changed` say what the user set, and a new part, `in_force`, says what holds now and which schedule holds it, where that differs; the status bar shows it (section 4.8). When the engine starts inside a window it puts the window's hold in force again from the record, and nothing of the user's settings has moved.
- **The clock.** A schedule's time is the wall clock; an instant is made from it with the machine's zone at the moment of evaluation (Decision F). A time a day does not have fires at the first minute the day has after it; a time a day has twice fires once, at the first. A window that ends before it begins (`23:00` to `02:00`) spans midnight. The next moment of interest is computed from the record each time something changes, and the task sleeps towards it in slices of at most sixty seconds, after each of which it compares the wall clock again, since a sleeping machine's monotonic clock may not move (`download-engine.md` §17); a start whose moment is found to have passed by more than a minute is still fired if the window is still open, and skipped with a line in the log if it has closed. `once` fires once and is disabled by its own firing.
- **Missed runs and restart recovery.** At the engine's start every enabled schedule is read: inside its window, with the start not yet fired for this occurrence (`last_start_fired_at` earlier than the occurrence's start), the start fires at once; past its window, the occurrence is skipped and logged; a stop whose window ended while the engine was not running fires at once if its start had fired, so that a hold does not outlive its window. A stop that is `none` ends when the queues it started have nothing left to do, which is the service's word (`waiting` and `active` both empty for those queues), and what the window does at its end happens then.
- **Overlap.** Two schedules may hold a limit at once: the one that started last holds, and when it stops the other's hold is put back; when the last window ends the user's settings hold alone. The same for the mode.
- **The timer exists only while a schedule is enabled,** which is what the idle test of `performance.md` §1 allows ("no pending timer other than schedule deadlines"), and M3 measures it.
- **Events:** `schedule.added`, `.updated`, `.removed`, and `schedule.fired` (`id`, `what`: `start`, `stop` or `completed`, `in_force` as above), under the topic `queues` as well: the shell quits on `completed` with `quit_app`, as it does for `--quit`, with nothing at work; the page says what fired.
- **Not done by this phase:** waking the machine; firing while the program is not running (`feature-spec.md` §4.5, point 6); the two system actions of Decision B.

### 4.4 Limits

- **The limiter** of `download-engine.md` §14 as designed: a bucket for everything, one for each queue with a limit, one for each download with a limit; virtual scheduling without a timer, $tat \leftarrow \max(tat,\ t - b/r) + n/r$, with a burst $b$ of 100 ms of the rate and pieces no larger than 100 ms of the rate, so that a limit of 64 KiB/s takes bytes in pieces of 6.4 KiB; a worker reserves from the buckets that apply to it before it accepts bytes and sleeps the longest of the delays; an atomic flag passes every bucket by while no limit is set, so that nothing is taken and nothing waits where nobody asked. A change of a limit holds from the next reservation.
- **Where the three are set** (Decision C): `engine.speed_limit` for everything, by `settings.set` and cleared by `clear`; the queue's in `queues.create` and `.update`; the download's in `downloads.add` (`speed_limit`) and `.update`, and cleared by `clear`. Each is bytes a second, at least 8 KiB/s (1 KiB/s would make pieces of a hundred bytes and a wait for each) and at most $2^{40}$, and a request outside is refused by the table of limits. A download's limit above its queue's or the whole's holds nothing; the lowest applicable holds.
- **What the controller does under a limit:** it already sheds connections when more than a fifth of an epoch was spent waiting for the limiter (`limiter_wait_that_sheds`), and holds them down afterwards; the engine's measurement of `limiter_wait`, which is 0 today, is made real in the worker. So a download under a limit comes to as few connections as serve the limit, which is where the resources go down with the limit (section 4.5).
- **What is reported:** the status bar's rate as today; `engine.info` says `speed_limit` in force, where one is; the row of a download and of a queue say their own.

### 4.5 Places and bandwidth, with the resources in mind

- **Places.** The mode's ceiling on downloads at work (1, 3, 5) and the user's (`max_active_downloads`, where lower) are the whole; a queue's ceiling bounds its own; Decision G says who gets a free place. The rules are kept to by a chooser that is a pure function of the queues' state, so that it is tested as such: with every mix of priorities, ceilings and running queues a property test holds that no queue exceeds its ceiling, the whole does not exceed the mode's, every running queue with a waiting download has a place when the whole allows as many as there are such queues (the floor), and among equal priorities the places go round.
- **Bandwidth.** Under a limit for everything, every connection of every download draws from the one bucket, in the order in which it asked, and sleeps the delay it is told; a download with eight connections asks eight times as often as one with one and gets, at the limit, about eight times the bytes, until the controller sheds what the limit does not use. The fairness the owner asks for is therefore measured and not only designed: M2 (section 9) holds that four downloads from servers that could each exceed the limit end thirty seconds within a band of each other. If the measured band is wider than Decision G's tolerance, the bucket for everything is replaced by one that takes turns among the downloads that wait (a round-robin over the waiters, still without a timer), which is a change inside `download-engine::limiter` and nowhere else; the plan carries that as a risk (section 11) and not as a second design.
- **Resources by mode.** Economy keeps one place, and so one download under any limit; Balanced three, Performance five. The processor rule of the controller (no connection added above the mode's share, `download-engine.md` §16) is untouched. M3 measures what a limit costs: the processor time of the program for a gibibyte at 4 MiB/s against full speed, in Balanced, and the connections it ends with.

### 4.6 Categories, where a file goes, and the name of a file

- **On record:** a category has a number, a name (unique, at most 64 characters and 256 bytes), a folder or none, its endings (lowercase, without the dot, at most 64, each at most 32 characters; an ending belongs to one category), the kinds the server may state (`mime_prefixes`, such as `video/`), whether it is built in, its place in the order of the settings page, and, by Decision D, a rule for the name or none, and a conflict policy of its own or none (`ask`, `rename`, `overwrite`, `skip`), which a download added without a policy of its own takes.
- **Built in:** Documents (`pdf doc docx odt rtf txt xls xlsx ods ppt pptx odp epub md csv`; `application/pdf`, `text/`), Video (`mp4 mkv webm avi mov wmv flv m4v mpg mpeg ts`; `video/`), Audio (`mp3 m4a aac flac wav ogg opus wma aiff`; `audio/`), Images (`jpg jpeg png gif webp bmp tiff tif svg heic avif`; `image/`), Archives (`zip rar 7z tar gz bz2 xz zst iso`; `application/zip`, `application/x-7z-compressed`, `application/gzip`), Programs (`exe msi msix appx dmg pkg deb rpm apk jar`; `application/x-msdownload`, `application/vnd.microsoft.portable-executable`). A download that matches none has no category and goes to the folder the settings name, as today.
- **Decided when the download is added** (Decision D): by the ending of the name it will have, else by the kind the server stated where the dialog asked it, else none. The dialog shows the category and the folder it proposes before anything is added, and the user may choose another. `downloads.update` takes a `category`, and `clear` may name it; the folder follows only while nothing is on the disk. A category that is removed leaves its downloads without one, and their folders as they are.
- **The rule for a name** (Decision D, option 1): a text of at most 255 bytes with fields in braces; `{name}` the name the download would have had, `{stem}` and `{ext}` its two parts, `{host}` the host of the address, `{date}` the day it was added as `YYYY-MM-DD`; any other text in braces refuses the rule when it is saved. The result goes through the engine's rules for a name as a user's name does; what the rules cannot make a name of falls back to `{name}`.
- **Nothing is moved by this phase** after the first byte, and no file is renamed after it is on the disk: that is the one limit of Decision D, said in the settings page.

### 4.7 Words added to the protocol, and the seventh migration

**Capabilities:** `queues`, `scheduler`, `categories`, `limits`, listed by this engine on every system. A page that does not find one of them shows the part as not offered and says that the engine does not serve it.

**Methods** (every one refused before the handshake, judged for its role and its parameters first, held to the table of limits, as all sixteen are; a `ui` role for all; the harness's `dlm-engine serve` speaks them too):

| Method | Parameters | Result |
|---|---|---|
| `queues.list` | None | `queues`: each as below, in their order |
| `queues.create` | `name`, `priority`, `max_active`, `speed_limit`, `enabled`, `running` | The queue |
| `queues.update` | `id`, and of `name`, `priority`, `max_active`, `speed_limit`, `enabled`, `clear` (`speed_limit`) what is to change | The queue |
| `queues.delete` | `id`, `move_to` (a queue; needed where the queue holds downloads) | Nothing |
| `queues.reorder` | `id`, `ids`: the downloads of the queue in the order they are to have; or `move`: `{ "download": id, "to": position }` | Nothing; the downloads say `download.updated` |
| `queues.start`, `queues.stop` | `ids` of queues | `accepted`, `refused`, as the commands for downloads |
| `schedules.list` | None | `schedules` |
| `schedules.create` | `name`, `start`, `stop`, `recurrence`, `queues`, `on_start` (`speed_limit`, `mode`), `on_stop` (nothing to say yet: it lets go of what the start held), `on_complete`, `enabled` | The schedule, with `next_start` and `next_stop` as instants |
| `schedules.update` | `id`, and what is to change | The schedule |
| `schedules.delete` | `id` | Nothing |
| `categories.list` | None | `categories` |
| `categories.create`, `.update`, `.delete` | As the queues, with the fields of section 4.6 | The category; nothing for delete |
| `downloads.fetch_checksum` (D85) | `url` | `text`: the text the server answered, at most 64 KiB, taken as `checksum_text` of a download that is added afterwards |

A queue as the protocol says it: `id`, `name`, `priority`, `max_active`, `speed_limit`, `enabled`, `running`, `is_default`, `counts` (`waiting`, `active`, `all`). A download's row gains `queue` (its queue's number), `queue_position`, `category` and `held_by_queue` (true while the download is `queued` and its queue is idle); the list takes a `queue` and a `category` beside its states and its text, both optional; `downloads.add` and `.add_batch` take `queue`, `category` and `speed_limit` among their options. `settings.get` gains `engine.speed_limit` and `in_force`. The checksum fetched for D85 is one request of the engine with the rules of a download's first request (`download-engine.md` §4), through the proxy in force, with the size cap of the text of a checksum file, kept nowhere, and refused for an address that the rules for addresses refuse; it is the dialog's and not a download.

**Events:** `queue.added`, `queue.updated`, `queue.removed`, `schedule.added`, `schedule.updated`, `schedule.removed`, `schedule.fired`, `category.added`, `category.updated`, `category.removed`, under the topic `queues` (the table of `api.md` §1.6 names it; `categories` has no topic of its own and goes with it); `settings.changed` carries `in_force` where it differs. Every event is one message, at once; none is batched with the progress.

**The seventh migration,** `0007_queues_schedules_categories.sql`, in a transaction, with a part in code for the default queue's rows:

```sql
CREATE TABLE queues (
  id              INTEGER PRIMARY KEY,
  name            TEXT    NOT NULL UNIQUE CHECK (octet_length(name) BETWEEN 1 AND 256),
  priority        TEXT    NOT NULL DEFAULT 'normal' CHECK (priority IN ('low', 'normal', 'high')),
  max_active      INTEGER NOT NULL DEFAULT 5 CHECK (max_active BETWEEN 1 AND 5),
  speed_limit_bps INTEGER CHECK (speed_limit_bps IS NULL OR speed_limit_bps >= 8192),
  enabled         INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  running         INTEGER NOT NULL DEFAULT 1 CHECK (running IN (0, 1)),
  is_default      INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1))
) STRICT;
CREATE UNIQUE INDEX idx_queues_default ON queues(is_default) WHERE is_default = 1;

-- In `downloads`, which is made anew as the fourth migration made it, every row copied with
-- every value it had (SQLite adds no column to a table that both refers to another table
-- and is NOT NULL): the queue and the place in it. Every row on record gets the default
-- queue, in the order it was added, by the part in code.
queue_id       INTEGER NOT NULL REFERENCES queues(id),
queue_position INTEGER NOT NULL DEFAULT 0 CHECK (queue_position >= 0),
category_id    INTEGER REFERENCES categories(id) ON DELETE SET NULL,
CREATE INDEX idx_downloads_queue    ON downloads(queue_id, queue_position, status);
CREATE INDEX idx_downloads_category ON downloads(category_id, created_at DESC);

CREATE TABLE schedules (
  id                  INTEGER PRIMARY KEY,
  name                TEXT    NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 256),
  start_time          TEXT    NOT NULL CHECK (octet_length(start_time) <= 16),  -- "HH:MM", or "YYYY-MM-DDTHH:MM" for once
  stop_time           TEXT    CHECK (stop_time IS NULL OR octet_length(stop_time) <= 16),
  recurrence          TEXT    NOT NULL CHECK (octet_length(recurrence) <= 32),  -- once, daily, weekly:1,2,3,4,5
  enabled             INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  start_speed_limit   INTEGER CHECK (start_speed_limit IS NULL OR start_speed_limit >= 8192),
  start_mode          TEXT    CHECK (start_mode IS NULL OR start_mode IN ('economy', 'balanced', 'performance')),
  on_complete         TEXT    NOT NULL DEFAULT 'none'
                        CHECK (on_complete IN ('none', 'quit_app', 'sleep', 'shutdown')),
  last_start_fired_at INTEGER,
  last_stop_fired_at  INTEGER
) STRICT;
CREATE TABLE schedule_queues (
  schedule_id INTEGER NOT NULL REFERENCES schedules(id) ON DELETE CASCADE,
  queue_id    INTEGER NOT NULL REFERENCES queues(id)    ON DELETE CASCADE,
  PRIMARY KEY (schedule_id, queue_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE categories (
  id              INTEGER PRIMARY KEY,
  name            TEXT    NOT NULL UNIQUE CHECK (octet_length(name) BETWEEN 1 AND 256),
  folder          TEXT    CHECK (folder IS NULL OR octet_length(folder) <= 32768),
  extensions      TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(extensions) <= 4096),   -- JSON, lowercase, no dot
  mime_prefixes   TEXT    NOT NULL DEFAULT '[]' CHECK (octet_length(mime_prefixes) <= 4096),
  name_rule       TEXT    CHECK (name_rule IS NULL OR octet_length(name_rule) <= 255),
  conflict_policy TEXT    CHECK (conflict_policy IS NULL OR conflict_policy IN ('ask', 'rename', 'overwrite', 'skip')),
  is_builtin      INTEGER NOT NULL DEFAULT 0 CHECK (is_builtin IN (0, 1)),
  sort_order      INTEGER NOT NULL DEFAULT 0
) STRICT;
```

- `start_actions` and `stop_actions` of `database.md` §3 become two typed columns and no JSON, so that the table refuses a word no build knows, as every other column of this database does; the two words of Decision B stay in the `CHECK` and are refused by the service until built.
- The migration's tests, as those of the fourth to the sixth (`database.md` §7): a database as a build of each of the six earlier versions left it, filled in every column, migrated and compared row by row, with every download in the default queue in the order of its adding and with the positions dense from 0; the new tables by their form and by what they refuse; a download removed takes its position with it and the others keep their order; the default queue cannot be removed on a connection that enforces references.
- **What a start costs with 100,000 on record:** the positions are dense per queue and reordering is a write of the rows between the two positions, which the test of 6B measures with 100,000 downloads in one queue (section 9, M4); the list by queue uses `idx_downloads_queue` and is held to the numbers of `database.md` §6 as the lists of Phase 5B were.

### 4.8 The window and the shell

- **Settings, three pages more:** Queues (the list of queues with their words and counts; add, rename, remove with where its downloads go; priority, ceiling, limit, enabled; start and stop), Schedules (the list; a form with the start, the stop, the recurrence with its days, the queues, the limit, the mode, what happens at the end; `next_start` shown as the engine computes it; a schedule that names sleep or shutdown is not offered until built), Categories (the built-in six and the user's; folder, endings, kinds, rule, policy). Every field a typed number or a choice, saved with the button of its group, as the pages of Phase 5B are (D94, point 2); no list that opens for a choice UI Automation cannot make.
- **The list:** a column "Queue", off by default and remembered like the others (`interface.columns`); a second set of groups beside the states, one for each queue with its count of what waits and is at work, by `queues.list`; a filter by category beside them. The rows a queue's group shows are in the queue's order, oldest first, and the sort heads stand aside while a queue is shown.
- **Commands:** for the selection, "Move to queue…" (a submenu of the queues), and within one queue "Move up", "Move down", "Move to the top", "Move to the end", offered where they can do something and saying why not where they cannot, as every command does (`phase-5b-plan.md` §4.4). A drag of a row within a queue's group does what "Move to" does, as a component test shows; the end-to-end script reorders by the commands.
- **The dialogs that add:** the queue and the category, proposed as section 4.6 says, each a choice; a speed limit for the download under "More options"; for many addresses the same for all. The button of D85, "Fetch a checksum file", beside the field for the text of one: the address is asked for, the engine fetches the text and the field shows it, and nothing is added by it.
- **The status bar:** the limit in force, where one is, as "Limit 2.0 MiB/s" with the schedule's name where a schedule holds it; a button beside it that turns the user's limit on and off (the last value is remembered in `interface.*`, section 4.9) and opens the Connections page to change it.
- **The tray:** "Speed limit" with a tick, and a submenu "Queues" with each queue's name, its words (running or idle, its counts) and "Start" or "Stop" for it, at most ten queues in the menu and "Settings…" for the rest; the counts the tray shows add what waits in idle queues to "queued". The tray reads through its own session, as today (D93, point 11).
- **What the page shows when the engine lacks a capability:** the page, the group, the column and the command say that the engine does not serve it; nothing is simulated.
- **Notes for 6F from the subphases before it** (the owner's decisions of D104 and D106): the page re-reads the slice of the list it shows on `queue.updated`, so that rows beyond the first thousand do not stay stale; the form of a schedule says "starts now" before the user saves a schedule whose start has passed today and whose window is open (a daily or weekly schedule without a stop, or one inside its window); and the form's copy says that a schedule without a stop ends its window when its queues have nothing left to do, which is when `completed` fires and `quit_app` quits the program.

### 4.9 What the interface remembers, and the settings of the engine

Two rows more of `settings` for the interface (`interface.limit_last`: the last limit the user turned on, bytes a second; `interface.groups`: whether the queues' groups are shown), written as the three of Phase 5B are. One setting more of the engine, `engine.speed_limit` (Decision C), with the semantics of the ceilings of step 8 of Phase 5A: at once, kept on record, cleared by `clear`.

### 4.10 Edge cases this plan holds to, and tests

| Case | What holds |
|---|---|
| A daily start at 02:30 on the day the clock goes from 02:00 to 03:00 | Fires at 03:00 that day; 02:30 the next |
| A daily start at 02:30 on the day the clock goes from 03:00 back to 02:00 | Fires once, at the first 02:30; the window's stop, if before the second 02:30, is the first too |
| A window from 23:00 to 02:00 | Spans midnight; a start inside it at the engine's start fires at once |
| A machine asleep across a start, awake inside the window | The slice ends, the wall clock says the start has passed, it fires; `last_start_fired_at` says once |
| Asleep across the whole window | Skipped and logged; the stop fires if the start had fired before the sleep |
| `once` with a moment that has passed | Refused when created; fired once and disabled when reached |
| `weekly` without a day; a stop equal to the start; a limit below 8 KiB/s; a mode word no build knows | Refused by the table of limits |
| The user changes the limit while a schedule holds one | The user's is written and shown as the user's; the schedule's stays in force until its stop; then the user's holds |
| Two schedules hold limits; the first stops | The second's holds; the last stop lets the user's hold |
| The zone of the machine changes while the engine runs | The next evaluation uses the new zone; a slice is at most sixty seconds away |
| A queue is stopped with downloads at work | They come to rest as a pause does and stand first in its line as `queued`; a start takes them up first |
| A queue is removed | Refused with downloads in it unless `move_to`; the default is never removed; a schedule that named only it is disabled and says so |
| A download is started by hand in an idle queue | It runs, within its queue's ceiling and the mode's |
| The mode falls to Economy with five at work | Nothing is taken away; no place is given until one is free (as today) |
| A queue's ceiling is above the mode's | The mode's holds; the queue's is kept as written |
| A download's limit above the queue's | The queue's holds; the download's is kept |
| Reordering while a download of the queue is at work | Its position changes; its place does not |
| 100,000 downloads in one queue, one moved to the top | One transaction over the rows between; measured (M4) |
| A category removed; an ending in two categories; a built-in category removed | The downloads keep their folders; refused; refused |
| A name rule that yields nothing the engine takes | `{name}` is used, and the download's history notes nothing (no new note) |
| The engine ends inside a window with a hold in force | Nothing of the hold is written into the settings; the next start inside the window puts it in force again |
| The page of Phase 5B against this engine; this page against an engine without the capabilities | Works as before; the parts are shown as not offered |

## 5. Work breakdown

Seven subphases, 6A to 6G. Each ends with the checks of what it touched, a commit, and a count of its writes; the owner can stop the phase after any of them with what is built working. 6A, 6B, 6D and 6E change the service and the storage; 6C alone changes the engine; 6F alone changes the page and the shell.

| Subphase | What | Shown by |
|---|---|---|
| **6A** The words and the seventh migration | The types of section 4.7 in `ipc-protocol`, the generated TypeScript, the capabilities; the migration with its part in code; the queries of `storage` for the three tables and the three columns; the fake engine of the page learns the words | The wire tests pin every message to the character; a database of each of the six earlier versions, filled in every column, is migrated and compared row by row, every download in the default queue in its order; the tables refuse what they must; `check-types` holds the generated types; every Rust test once. **Exit:** every method answered `unsupported` by a service that does not serve it yet, with the capability not listed, so that a page built against the words finds the engine honest |
| **6B** Queues in the service | `waiting.rs` becomes the lines of the queues with the chooser of Decision G; `queues.*`; the row's new fields; the counts; the recovery at a start; the harness's `serve` speaks the words | The chooser as a pure function under a property test (section 4.5); the tests of the service with two and three queues: places by priority, turns, the floor, the ceilings together, a stop with downloads at work, a start by hand, removal with `move_to`; a start after a run with running and idle queues (the records tests of `service-host`); M4 with 100,000 in one queue. **Exit:** `queues` listed; the end-to-end script of 5B passes unchanged on this engine |
| **6C** The limiter in the engine | `download-engine::limiter`; the worker's reservation; `limiter_wait` measured; `engine.speed_limit`, the queue's and the download's limits in force; the controller's shedding under a limit seen on a real transfer | The engine's tests at limits of 64 KiB/s to 4 MiB/s on the test server: within ±5 % over thirty seconds for one download with one and with eight connections (M1); the three levels together, the lowest holds; a limit changed in the middle holds from the next piece; no bucket, no timer and no reservation while no limit is set (the timer inventory test); the two engine test programs through each kind of proxy. **Exit:** M1 and M2 recorded; `limits` listed |
| **6D** Schedules | `service-host::schedules` with `jiff` (Decision F); the timer in slices; the evaluation of a day; the hold in force; missed runs; `schedules.*`; `schedule.fired`; `quit_app` in the shell | Tests on a clock of the tests' own, in the zones of Decision F, for every row of section 4.10 that concerns a schedule; the recovery tests: an engine started inside a window, past it, and after a hold; the kill loop with a schedule enabled in two of its rounds. **Exit:** `scheduler` listed; the idle test with a schedule enabled shows the one timer (M3) |
| **6E** Categories and names | `categories.*`; the decision when a download is added; the built-in six; the rule for a name (Decision D); the policy of a category | The tests of the service: by ending, by kind, by neither; a change of category with and without bytes on the disk; a removed category; the rule through the engine's naming with every field and with a rule that yields nothing. **Exit:** `categories` listed |
| **6F** The window and the shell | The three settings pages; the list's column, groups and filter; the commands that move; the dialogs' choices and the button of D85; the status bar's limit and its button; the tray's entries; the end-to-end script grows a fifth run | Component tests with the fake engine for every page and command; end to end: two queues with a ceiling of one each and the mode at three, downloads that go in the queues' order and turns; a queue stopped in the middle of a download and started again, the file finished with its digest; a download moved to the top and to another queue; a limit set through the window and measured by the server's count over thirty seconds; a schedule that starts in a minute and is seen to fire, and one that stops; a category with a folder, and a file that lands in it; after a restart every queue, schedule and category as it was. **Exit:** the end-to-end script passes with 2,000 and with 100,000 records |
| **6G** Verification, documents, the closing run, the report | M1 to M6 recorded (section 9); the kill loop in full with queues and schedules on record; the mistakes made on purpose (section 7); the documents of section 13; the closing run; the report in its eight points | Section 10 |

The Windows job of the workflow keeps its steps; the end-to-end script's fifth run is part of the step it has. What a run shows on the runner is the owner's to read (D33), and the step's output names every check that failed with what it saw, as since Phase 5B.

## 6. Dependencies and licences

| Crate or package | Version | Licence | Why | New to the lock file |
|---|---|---|---|---|
| `jiff` | 1.0.3 | Unlicense OR MIT | The clock of the schedules (Decision F, option 1) | No: fetched for `serde_with` since the shell was built. New as a dependency named by a workspace crate, which the licence check lists with what it depends on, and the audit of the built programs records in its imports |

Nothing else. No crate for token buckets (the limiter is small and the engine's own, as designed), none for categories, none for the page.

## 7. Tests

| Layer | Tests |
|---|---|
| `ipc-protocol` | Every new message pinned to the character on the wire; every limit of the table refused with the field named; the generated types held by `check-types`; `wire-samples.ts` |
| `storage` | The seventh migration from each of six versions; the three tables by their form and by what they refuse; positions dense after every write; the list by queue and by category against a plain count with 100,000 on record; the two rows of the interface |
| `service-host` | The chooser under a property test; the queues' commands; the recovery at a start; the schedules on the tests' clock in four zones; the hold in force and its end; `quit_app` as an event; the categories' decision; the name rule; every new method refused before the handshake, to the wrong role, and with bad parameters, as the sixteen are |
| `download-engine` | The limiter's arithmetic under a property test (never more than the rate plus one burst in any window); the reservation on one and on eight connections; the three levels; no reservation without a limit; the controller shedding under a limit on a real transfer against the test server; the two test programs through each kind of proxy at the end of 6C and of the phase |
| The page | Vitest with the fake engine: each page, the groups, the column, the commands, the dialogs' choices, the status bar's control; a page against an engine without the capabilities; a thousand `queue.updated` in a second cost a bounded number of requests |
| The shell | The tray's entries through the shell's session; `quit_app` with nothing at work; the audit of the desktop program against its reviewed list |
| End to end | The fifth run of `scripts\desktop-e2e.ps1` (6F); the kill loop with queues and schedules (6D, 6G); the smoke test and the isolation self-tests as before |
| Mistakes made on purpose, each found by a test that exists before the mistake | A place given to an idle queue; a second place given to a queue while another running queue of the same priority waits with none; a limit that lets a burst of two seconds through; a schedule that fires twice on the day the clock goes back; a start inside a window that is not fired at the engine's start; a hold written into the user's settings; a category's folder applied to a download with bytes on the disk; a name rule with an unknown field accepted; a method answered without a capability listed |

## 8. Privacy and resource checks

1. No new connection: the limiter, the queues, the schedules and the categories open none; the checksum fetched for D85 is one request of the engine by the rules of a download's first request, through the proxy in force, and the test server's account shows it asked for nothing else.
2. The audit of the built programs against lists reviewed with what this phase adds: the one call `jiff` makes for the zone, and nothing of the network beyond what Phase 5B's lists hold.
3. No secret is touched: a schedule holds no sign-in; the checksum text fetched is kept nowhere; the WebView's files hold nothing typed into the three pages (the end-to-end script looks through them as for the dialogs of Phase 5B).
4. The idle engine with a schedule enabled has one pending timer, the schedule's, and with none enabled it has none (the timer inventory test; M3).
5. No timer and no task exist for a limit that is not set; a limit that is set adds no task and no timer (the limiter sleeps the worker that asked, and nothing else).
6. The page asks for nothing while hidden, as before; the queues' groups are read when the page is seen and when `queue.updated` arrives, and not on a timer.
7. A schedule fires only while the engine runs, and the page says so where a schedule is made.

## 9. Measurements

| | Scenario | Answers | Target |
|---|---|---|---|
| M1 | One download at 1, 4 and 16 MiB/s from the test server at full speed, with one and with eight connections, thirty seconds each, three runs each; the server's count of bytes against the clock | Accuracy of a limit | Within ±5 % of the limit over thirty seconds (the roadmap's criterion), and never more than the limit plus one burst in any one second |
| M2 | Four downloads from servers that could each exceed the limit for everything, at 4 MiB/s, thirty seconds, three runs | Fairness under a limit | Each download within ±20 % of a quarter of the bytes (Decision G); if not, the round-robin bucket of section 4.5 and the measurement again |
| M3 | The program at rest with a schedule enabled and none, ten minutes each; and one download at 4 MiB/s against full speed in Balanced, a gibibyte | What a schedule and a limit cost | At rest: processor time of the mode's idle target (`performance.md` §1), one timer with a schedule and none without; the limited transfer costs no more processor time for a gibibyte than the full-speed one, and ends with fewer connections |
| M4 | 100,000 downloads in one queue: a move to the top, a move to the end, a removal in the middle, a list by queue at its end | What the order costs | Each write under 250 ms, as the lists of Phase 5B were held; the list by queue within the numbers of `database.md` §6 |
| M5 | The engine's start with 100,000 on record, five queues, three schedules | What recovery costs at a start | Within 36 ms of a start on an empty list, as Phase 5B measured (D95), or the difference explained |
| M6 | S9 as in Phase 5B (three downloads, the window open, minimised and closed), with two queues and a limit | That the page's cost did not grow | As the Phase 5B step 10 report has it, within its spread |

Every measurement with its date, commit, build, machine, runs, median and range, as `performance.md` §7 asks; a target missed is reported with its cause.

## 10. Exit criteria

1. The subphases of section 5 are done and committed, each closed by its checks.
2. The format check, the lints, all Rust tests, the interface's checks, the architecture check (with the rules of section 4.1) and the licence check pass on Windows, on the final tree, in one closing run; the audits of the four programs pass against lists reviewed with what this phase adds; the smoke test and the isolation self-tests pass on that program.
3. Every test of Phases 3 to 5B passes, unchanged in what it asserts; a test that had to change is listed with the reason.
4. The roadmap's three criteria: the schedule tests pass, the daylight-saving cases among them (section 4.10); a measured rate is within ±5 % of its limit over thirty seconds (M1); queues recover after a restart, and after the kill loop, as they were.
5. The end-to-end script passes on Windows with its fifth run, with 2,000 and with 100,000 records.
6. M1 to M6 are recorded with their conditions, and their targets hold or are reported as missed with their cause.
7. Every privacy check of section 8 passes, and each mistake of section 7 is found.
8. The disk writes are counted run by run, with both counts, and the report holds the list.
9. The protocol is still version 1, and the page of Phase 5B still works against the engine of this phase (one run of the old page's tests against the new fake engine's words, and the old end-to-end script against the new program).
10. The phase report is delivered, in its eight points.

## 11. Risks and stop conditions

I stop and ask, and build nothing further on it, if:

- the limiter cannot hold ±5 % over thirty seconds without a timer, or costs measurably more processor time than the transfer it limits;
- a schedule is seen to fire twice, or not at all, in a case of section 4.10, after the test that shows it;
- the chooser of Decision G cannot be made a pure function that the property test holds;
- `jiff` brings a licence outside the policy, a library the audit refuses, or more than a megabyte to the program;
- a step needs a crate, a package, a call to the system or a word of the protocol that this plan does not name;
- a change of the protocol's version would be needed for anything of this plan;
- the count of the disk writes, with the next run's estimate, passes 60 GiB;
- a change to a test of an earlier phase would make it assert less.

Risks that are known and carried:

- **Fairness under one bucket.** A token bucket serves whoever asks; with downloads of unequal connections the shares are unequal until the controller sheds. M2 measures it, and the round-robin bucket is the remedy if the band is missed (section 4.5).
- **The clock on a machine that sleeps.** Slices of sixty seconds bound how late a start is noticed; a start noticed late inside its window still fires. What a sleeping machine does with the engine's connections is Phase 4C's matter and unchanged.
- **The seventh migration makes `downloads` anew once more,** as the fourth did; what it takes with 100,000 rows is measured (M5), and a snapshot of the day stands beside the database as since Phase 5A.
- **The pages are three more than Phase 5B's six,** and the end-to-end script grows a run; its time on the runner grows by about a minute, which the job's hour allows.
- **The order of a queue under a sort of the list.** A queue's group shows the queue's order and no other; the sort heads stand aside there, which is new to the list and shown in a component test before the page is built on it.
- **Linux and macOS are built blind,** as before; `jiff` reads the zone there by the system's files, which the jobs will show.
- **The plan is long.** If the owner prefers a shorter phase: 6E (categories and names) and the tray's queue entries can each move to a later phase without anything else depending on them; Decision D, option 2, takes the name rule out.

## 12. Commitments

- Nothing is installed, nothing is elevated, no system setting is changed, no new call to Windows. No program is started that the project's own tool and scripts do not start.
- No connection to a public address: every transfer of this phase is against the test server on the loopback interface.
- The owner's `dlm-desktop` is never ended or started by me outside the scripts that test it, and not while the owner's own runs. No script reads or writes the owner's data folder.
- The nine old drafts stay untouched. Branding and the licence stay open (D2, D9).
- The engine stays inside the desktop program; nothing of this phase makes Phase 7 harder.
- `main` is pushed when a subphase is delivered and its checks pass, or when the owner asks (D33). Never a forced push.
- Every number in the report is one that was measured, with its conditions; what was not run is said.
- No subphase is begun before this plan is approved, and Phase 7 is not begun before its plan is.

## 13. Documents brought into line after approval

- `roadmap.md`: the row of Phase 6 with the decisions D96 onward; section 2.1 with the deferrals of Decision B and the limit for delegated media.
- `architecture.md` §4 (the rules of section 4.1), §6 (Decisions A, C, G; sleep and shutdown deferred), §8.5 (the tray's entries), §13 (the tests of section 7).
- `download-engine.md` §14 (as built), §17 (the timer in the service), §16 (what a limit does to the controller).
- `database.md` §3 (the seventh migration as built, with items 4, 5 and 8 of section 2.8), §5, §7.
- `api.md` §1.6 (the rows of this phase, `limits.set` by Decision C), a new §1.12 with the words as built, §3 unchanged.
- `security.md` §10 (the one call of `jiff`; nothing of secrets).
- `performance.md` §1 (the timer of the schedules), §4 (M1 to M6 as scenarios).
- `feature-spec.md` §4.5 (points 2 and 4 as built).
- `README.md`: what the program does with queues, schedules and limits, and what it does not yet.

## 14. The owner's answers (2026-12-15)

The plan is approved: decisions A to G, with the recommended option of each.

| Decision | The owner's answer | Recorded as | What follows |
|---|---|---|---|
| A (section 2.1) | **Option 1:** admission and the schedules in the download service, the limiter in the engine, no new crate | D97 | 6B, 6C and 6D build there; the architecture check gains the rules of section 4.1 |
| B (section 2.2) | **Option 1:** `none` and `quit_app` in this phase; sleep and shutdown wait for the installer, Phase 12 | D98 | The two words stay in the vocabulary and the table, refused as `unsupported` until built; the row of Phase 12 |
| C (section 2.3) | **Option 1:** each limit is set where its owner is: `engine.speed_limit`, `queues.update`, `downloads.update`; `limits.set` is not built | D99 | The row of `limits.set` leaves the table of `api.md` §1.6 with the note that says so |
| D (section 2.4) | **Approved as recommended:** six built-in categories, decided when a download is added, nothing moved after the first byte; the rule for a name per category, in this phase, with `{name}`, `{stem}`, `{ext}`, `{host}` and `{date}`, so that it ships with the seventh migration | D100 | 6E; `name_rule` is a column of `categories` from the migration on |
| E (section 2.5) | **Approved:** about 48 GiB expected, stop and ask at 60 GiB | D101 | Every run goes through the counting script; the list is `docs/reports/data/phase-6/written.csv`, begun with 6A |
| F (section 2.6) | **Option 1:** `jiff` 1.0.3 | D102 | Named by `service-host` alone, for the module of the schedules; the licence check and the audits list it in 6D |
| G (section 2.7) | **Option 1:** priority between queues, turns within a priority, a floor of one place for every running queue where the mode allows | D103 | The chooser of 6B, and its property test |

Beside the decisions: the commit that holds this plan is not pushed by itself. It is pushed with the first work of 6A, so that the workflow does not run for documents alone (D33), and not while a run of the workflow for the repair of D96 is still under way, which a push would cancel.
