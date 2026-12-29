//! The download service: the engine behind the protocol (docs/phase-5a-plan.md, sections 4.1
//! and 4.2; docs/download-engine.md, section 2).
//!
//! One task owns the downloads that are at work, decides which may start, takes the commands
//! and says what happened. Everything that happens to a download happens in the order in which
//! this task comes to it, so no lock is needed and no two commands can cross.
//!
//! - **Places** (docs/roadmap.md, D51). As many downloads are at work as the mode allows: one,
//!   three or five. The others are `queued` and wait in a line, by priority and then in the
//!   order of asking ([`waiting`]). A download that waits before its next attempt keeps its
//!   place; one that is paused, stopped, failed, complete or waiting for the user has none.
//! - **Records.** The service puts a new download on record itself and has the engine run it by
//!   taking it up: a record that holds nothing is a download that has not begun. While a
//!   download is at work, the engine writes its record and nobody else writes its state.
//! - **Events** come from what was written, in the order in which it was written: the
//!   database tells this task of every write to a record ([`Service::written`]). A download
//!   that is at work is told of only when something a list shows has changed.
//! - **Numbers** of the downloads at work are read from the engine at the rate of the mode,
//!   and only while a client asks for them ([`Service::say_the_numbers`]).
//! - **What waits for something else** does not hold this task up: a preflight asks a server,
//!   and a list or one download is read from the database, beside it, and answers when it is
//!   done.
//! - **A download that waits for the user** is answered with `downloads.resolve`, by one of the
//!   answers its kind of wait takes and by no other, or given a new address with
//!   `downloads.refresh_url` ([`commands`]; docs/phase-5a-plan.md, section 4.5). An answer
//!   puts the download back in the line. What the record can hold of an answer is written
//!   there; the rest waits with the download for its turn ([`waiting::How`]).
//! - **The settings of the engine** are read at a start, before the engine is made, and are
//!   the service's to answer for and to change from then on ([`settings`];
//!   docs/phase-5a-plan.md, section 4.8).
//! - **Digests** (docs/phase-5a-plan.md, section 4.7). A download is compared with the digest
//!   the user gave it, by itself or as the line for its file in the text of a checksum file
//!   ([`checksums`]); without one, with the strongest digest its server states, which the
//!   engine sees and puts on record. A digest that is given to a download whose file did not
//!   have the one it should have has the file compared again, and the digest of a completed
//!   file is computed on request, beside this task ([`commands`]).
//! - **A snapshot of the database** is made at a start, beside this task, where the settings
//!   say so and none was made within the last day ([`Service::snapshot_at_a_start`];
//!   docs/phase-5a-plan.md, section 4.3). Nothing else makes or removes one.
//! - **The tools of the media manager** (Phase 8, subphase 8C) are listed, fetched, removed and
//!   checked beside this task, one fetch at a time ([`tools`]).
//! - **A delegated transfer** (Phase 8, subphase 8E) is a download whose place is taken by a
//!   run of yt-dlp rather than by the engine's connections ([`delegated`]): it is given its
//!   place as every download is, told what every download is told, and reports its end where
//!   every end is heard; its record is this service's to write while it is at work.

mod adding;
mod bridge;
mod categories;
mod checksums;
mod chooser;
mod commands;
mod delegated;
mod jobs;
mod media;
mod operations;
mod playlists;
mod queue_commands;
mod queues;
mod rows;
mod schedule_commands;
mod secrets;
mod settings;
mod snapshots;
mod stats;
mod tools;
mod waiting;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use download_engine::{
    Download, DownloadId, Engine, EngineConfig, Environment, Mode, Outcome, Progress, Resume, ResumeError,
    SharedLimit,
};
use ipc_protocol::{
    AttentionRequired, Command, DownloadState, DownloadSummary, EngineSettingsPatch, ErrorBody, ErrorCode,
    Event, ModeChanged, ProgressData, ProgressRow, ResourceMode, Role, SettingsPatch, ShutdownMode,
    ShutdownResult,
};
use serde_json::Value;
use storage::{Database, DownloadChange, DownloadPatch, Durability, Snapshot, SourceKind, WaitingAnswer};
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinSet};

use crate::records::SqliteRecords;
use crate::router::{Responder, RouterMessage, Told};
use crate::schedules::{Holds, Wall};
use categories::Categories;
use queues::Queues;
use schedule_commands::Schedules;
pub(crate) use secrets::Secrets;
use waiting::{How, Next, Rank};

/// How long the end of the service waits for what it cannot go on without: the downloads to
/// come to rest, and the database to be let go of by whoever still holds it.
const END_GRACE: Duration = Duration::from_secs(20);

/// How long a command waits for a download that is on record as ended to give its place back.
/// It is a moment in every case that is known; this bounds the one that is not.
const REST_GRACE: Duration = Duration::from_secs(5);

/// What the service is made of.
pub(crate) struct Setup {
    pub(crate) config: EngineConfig,
    pub(crate) environment: Environment,
    pub(crate) database: Arc<Database>,
    /// What is known of the key under which credentials are stored.
    pub(crate) secrets: Secrets,
    /// Set to `true` when the service has ended and the database is closed.
    pub(crate) ended: watch::Sender<bool>,
    /// Where the service says which mode the engine is in, and which limit on bytes a second
    /// is in force: when it has read its settings, before it serves anything, and whenever
    /// either is changed.
    pub(crate) mode: watch::Sender<Option<Told>>,
    /// Where the service says whether it has nothing to do (Phase 7; docs/roadmap.md, D117):
    /// no download at work, nobody waiting for a place in a line that gives one, no final
    /// numbers to say, and no schedule enabled. The engine process ends by itself when that
    /// is so and no client is connected. `false` until the service has sorted the records of
    /// the run before.
    pub(crate) idle: watch::Sender<bool>,
    /// The clock on the wall and the zone of the machine, as the schedules read them.
    pub(crate) wall: Arc<dyn Wall>,
    /// The folder the tools of the media manager are kept in (Phase 8, subphase 8C):
    /// `tools` in the data folder.
    pub(crate) tools_dir: std::path::PathBuf,
    /// What the tools are fetched through: the engine's own network code, unless a test
    /// gives another (`HostConfig::tool_fetcher`).
    pub(crate) tool_fetcher: Option<Arc<dyn media_manager::tools::Fetcher>>,
    /// The `PATH` the tools are looked for on: the process's own, unless a test gives another.
    pub(crate) tool_search_path: Option<std::ffi::OsString>,
    /// The folder the thumbnails of the media manager are cached in (Phase 8, subphase 8D):
    /// `thumbnails` in the data folder.
    pub(crate) thumbnails_dir: std::path::PathBuf,
}

/// What the router hands to the service.
pub(crate) enum ToService {
    /// A request the router has judged: its handshake, its role and its parameters are in order.
    Command {
        command: Box<Command>,
        role: Role,
        respond: Responder,
    },
    /// Whether any session wants the numbers of the downloads at work.
    NumbersWanted(bool),
    /// Whether any session wants the samples of the resource monitor (Phase 10, subphase
    /// 10A): one a second while one does, none otherwise.
    StatsWanted(bool),
    /// The host ends. Every download at work is ended in order and queued again, the records
    /// are brought up to date, and the database is closed.
    End,
    /// A test asks which timers the service has at this moment (docs/performance.md, section
    /// 1: the timer inventory).
    #[cfg(test)]
    Timers(tokio::sync::oneshot::Sender<Timers>),
}

/// The timers of the service at one moment: the sleep towards the schedules' next moment of
/// interest, where a schedule is enabled, and whether the numbers are read on a timer; and,
/// for the tests of the schedules, the starts found skipped so far.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timers {
    pub(crate) schedules: Option<Duration>,
    pub(crate) numbers: bool,
    /// Whether the samples of the resource monitor are made on a timer (Phase 10).
    pub(crate) stats: bool,
    /// The schedule and the start, in milliseconds since 1970, of each start found skipped.
    pub(crate) skipped_starts: Vec<(i64, i64)>,
}

/// What a download at work is told.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tell {
    Pause,
    Stop,
    /// Another limit on its connections: `None` for as many as the mode allows.
    Limit(Option<usize>),
    /// Its queue was stopped: it gives its place back and is `queued` again, with what it
    /// holds (docs/phase-6-plan.md, section 4.2).
    GiveBack,
    /// Another limit on bytes a second of its own: `None` for none (section 4.4).
    SpeedLimit(Option<u64>),
    /// It moved to another queue: the limit of that queue, or none.
    QueueLimit(Option<SharedLimit>),
    /// The limit in force for everything is another, or the limit of its queue was changed
    /// (Phase 8, subphase 8E): a delegated transfer starts its tool again under the smallest of
    /// its limits; a download of the engine reads the shared limits as it goes and is told
    /// nothing it needs here.
    Limits {
        whole: Option<u64>,
    },
    /// The engine ends: a delegated transfer ends its tool and is queued again (subphase 8E);
    /// a download of the engine is ended by the engine, in order, and is told nothing here.
    End,
}

/// A download at work has ended.
struct Ended {
    id: u64,
    outcome: Outcome,
}

/// A download that has a place: it is at work in the engine.
struct Active {
    /// The queue the place is counted for.
    queue: i64,
    tell: mpsc::UnboundedSender<Tell>,
    numbers: watch::Receiver<Progress>,
    /// The row as the subscribers were last told of it. A write that changes nothing of it is
    /// not told.
    told: Option<DownloadSummary>,
    /// The numbers as the subscribers were last told of them: bytes, speed, connections.
    numbers_told: Option<(u64, u64, u32)>,
    /// The download is to be removed when it has ended, with its completed file or without.
    remove: Option<bool>,
    /// Its transfer is the tool's, not the engine's (Phase 8, subphase 8E; [`delegated`]).
    delegated: bool,
}

/// How the service was told to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    /// Once nothing is at work or queued.
    WhenIdle,
    Now,
}

/// Internal errors: the cause goes to the log, and the client gets a reference to it.
#[derive(Clone, Default)]
struct Faults(Arc<AtomicU64>);

impl Faults {
    fn internal(&self, operation: &str, error: &dyn std::fmt::Display) -> ErrorBody {
        let number = self.0.fetch_add(1, Ordering::Relaxed) + 1;
        // Apart from the references of the router, which count on their own.
        let reference = format!("d{number:05x}");
        tracing::error!(reference, operation, %error, "internal error");
        ErrorBody::internal(&reference)
    }
}

fn encode<T: serde::Serialize>(result: T) -> Result<Value, ErrorBody> {
    serde_json::to_value(result)
        .map_err(|error| ErrorBody::bad_request(format!("the result could not be encoded: {error}")))
}

const fn mode_of(mode: ResourceMode) -> Mode {
    match mode {
        ResourceMode::Economy => Mode::Economy,
        ResourceMode::Balanced => Mode::Balanced,
        ResourceMode::Performance => Mode::Performance,
    }
}

const fn resource_mode(mode: Mode) -> ResourceMode {
    match mode {
        Mode::Economy => ResourceMode::Economy,
        Mode::Balanced => ResourceMode::Balanced,
        Mode::Performance => ResourceMode::Performance,
    }
}

/// The number of a download as the engine and the database write it.
fn number(id: u64) -> i64 {
    i64::try_from(id).unwrap_or(i64::MAX)
}

fn now_in_milliseconds() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// Final samples share the regular timer, never a second path to the router.
/// State changes do not wait for this buffer. Bound even a stalled timer: a
/// completion's authoritative count is already in its immediate state event.
#[derive(Default)]
struct ProgressBatch {
    wanted: bool,
    finals: HashMap<u64, u64>,
}

impl ProgressBatch {
    const LIMIT: usize = 1024;

    fn subscribe(&mut self, wanted: bool) {
        self.wanted = wanted;
        if !wanted {
            self.finals.clear();
        }
    }

    fn needs_tick(&self, active: bool) -> bool {
        self.wanted && (active || !self.finals.is_empty())
    }

    fn remember(&mut self, id: u64, bytes: u64) {
        if self.wanted && (self.finals.len() < Self::LIMIT || self.finals.contains_key(&id)) {
            self.finals.insert(id, bytes);
        }
    }

    fn forget(&mut self, id: u64) {
        self.finals.remove(&id);
    }

    fn take_rows(&mut self) -> Vec<ProgressRow> {
        self.finals
            .drain()
            .map(|(id, bytes)| ProgressRow(id, bytes, 0, 0))
            .collect()
    }
}

struct Service {
    engine: Engine,
    database: Arc<Database>,
    router: mpsc::UnboundedSender<RouterMessage>,
    faults: Faults,
    /// The mode in force, as the engine names it: a schedule's where one holds one, and the
    /// settings' otherwise (docs/phase-6-plan.md, section 4.3).
    mode: Mode,
    /// The limit on bytes a second in force for everything, the same way.
    limit: Option<u64>,
    /// The settings of the engine as they are in force ([`settings`]).
    settings: settings::InForce,
    /// The schedules, with their timer ([`schedule_commands`]).
    schedules: Schedules,
    /// What the schedules whose windows are open hold in force.
    holds: Holds,
    /// The categories, with the six that come with the program ([`categories`]).
    categories: Categories,
    /// Told the mode, and the limit in force, whenever either is another: whoever answers
    /// `engine.info` reads them there.
    say_mode: watch::Sender<Option<Told>>,
    /// The queues, each with its line of those who wait (docs/phase-6-plan.md, section 4.2).
    queues: Queues,
    active: HashMap<u64, Active>,
    /// What the database says was written of a download, in the order of the writes.
    changes: mpsc::UnboundedReceiver<DownloadChange>,
    /// Where the task that follows a download says that the download has ended, and where
    /// that is heard.
    report_end: mpsc::UnboundedSender<Ended>,
    ends: mpsc::UnboundedReceiver<Ended>,
    /// The captures of the browser's bridge whose answer waits for the engine's first request,
    /// and those that were left to the browser ([`bridge`]).
    captures: bridge::Captures,
    /// Where the task that follows the download of a capture says what its server first
    /// answered, and where that is heard.
    report_first: mpsc::UnboundedSender<(u64, bridge::First)>,
    firsts: mpsc::UnboundedReceiver<(u64, bridge::First)>,
    batch: ProgressBatch,
    /// Downloads that were given a new address and have not asked it yet. Such a download asks
    /// before it gives up what it holds, if the file there is not shown to be the same one
    /// (docs/phase-5a-plan.md, section 4.5). Kept in memory: after a start of the engine such
    /// a download is taken up as any other, and a file that has changed starts over.
    new_addresses: HashSet<u64>,
    /// What is being answered beside this task: a preflight, a list, one download.
    side_tasks: JoinSet<()>,
    /// The key under which the user and the password of a download are stored, and who keeps
    /// it ([`secrets`]).
    secrets: Secrets,
    ending: Option<Ending>,
    /// Told when the service has ended and the database is closed.
    say_ended: watch::Sender<bool>,
    /// Told whether the service has nothing to do ([`Setup::idle`]).
    say_idle: watch::Sender<bool>,
    /// Sorting the records of the run before failed: nothing can be started on them.
    broken: Option<ErrorBody>,
    /// The tools of the media manager ([`tools`]).
    tools: tools::Tools,
    /// The media manager's probe and thumbnails, and what the rows say of the media a
    /// download is ([`media`]).
    media: media::Media,
    /// The lines of the playlists of the media manager ([`playlists`]).
    lines: playlists::Lines,
    /// The line of the jobs of the media manager (Phase 9, subphase 9B; [`jobs`]), beside
    /// this task; what it says of a download's job, for its row; and how many jobs are
    /// queued or running, for whether the service has nothing to do.
    jobs: jobs::Line,
    job_changes: mpsc::UnboundedReceiver<jobs::JobChanged>,
    jobs_at_work: usize,
    /// The sampler of the resource monitor (Phase 10, subphase 10A): wanted while a session
    /// follows the topic `stats`, and nothing otherwise.
    stats: stats::Sampler,
}

/// Runs the service to its end: until the host ends, or a client has asked for the engine to
/// shut down and that is due.
pub(crate) async fn run(
    setup: Setup,
    router: mpsc::UnboundedSender<RouterMessage>,
    mut inbox: mpsc::UnboundedReceiver<ToService>,
) {
    let Setup {
        mut config,
        environment,
        database,
        secrets,
        ended: say_ended,
        mode: say_mode,
        idle: say_idle,
        wall,
        tools_dir,
        tool_fetcher,
        tool_search_path,
        thumbnails_dir,
    } = setup;
    let faults = Faults::default();
    // Asked for before anything is written: the first thing told is the first thing written.
    let changes = database.watch_downloads();
    // The settings say how the engine is made: its mode, its ceilings, its way to its sources,
    // and how much of the history its start leaves. What nobody can read of the secrets is
    // let go of first, because the settings say whether a sign-in of the proxy is stored.
    secrets::let_go_of_what_has_no_key(&database, &faults).await;
    let in_force = settings::at_a_start(&database, &mut config, &faults).await;
    let mode = mode_of(in_force.now.mode);
    let records = SqliteRecords::sharing(Arc::clone(&database)).keeping(in_force.history_kept());
    let engine = Engine::with_records(config, environment, Arc::new(records));
    // From here on whoever asks about the engine is told the mode it is in, and the limit.
    say_mode.send_replace(Some(Told {
        mode: in_force.now.mode,
        speed_limit: in_force.now.speed_limit,
    }));
    let (report_end, ends) = mpsc::unbounded_channel();
    let (report_first, firsts) = mpsc::unbounded_channel();
    // The tools fetch through the engine's own network code, unless a test gives another way.
    let fetcher: Arc<dyn media_manager::tools::Fetcher> = match tool_fetcher {
        Some(fetcher) => fetcher,
        None => Arc::new(tools::EngineFetcher {
            engine: engine.clone(),
        }),
    };
    let tools = tools::Tools::new(tools_dir, Arc::clone(&fetcher), tool_search_path);
    tools.read_own_copies(&database).await;
    let media = media::Media::new(thumbnails_dir, fetcher, &database, &faults).await;
    // The line of the jobs (Phase 9, subphase 9B): what the run before left is swept first.
    let (job_changed, job_changes) = mpsc::unbounded_channel();
    let jobs = jobs::Line::start(
        Arc::clone(&database),
        router.clone(),
        faults.clone(),
        in_force.now.mode,
        job_changed,
    );
    let mut service = Service {
        engine,
        database,
        router,
        faults,
        mode,
        limit: in_force.now.speed_limit,
        settings: in_force,
        schedules: Schedules::new(wall),
        holds: Holds::default(),
        categories: Categories::default(),
        say_mode,
        queues: Queues::from_record(Vec::new()),
        active: HashMap::new(),
        changes,
        report_end,
        ends,
        captures: bridge::Captures::default(),
        report_first,
        firsts,
        batch: ProgressBatch::default(),
        new_addresses: HashSet::new(),
        side_tasks: JoinSet::new(),
        secrets,
        ending: None,
        say_ended,
        say_idle,
        broken: None,
        tools,
        media,
        lines: playlists::Lines::new(),
        jobs,
        job_changes,
        jobs_at_work: 0,
        stats: stats::Sampler::default(),
    };
    service.start_up().await;
    service.snapshot_at_a_start();
    service.say_whether_idle();
    let mut numbers = numbers_timer(service.mode);
    let mut made_numbers = false;
    // The timer of the samples of the resource monitor: one a second, ticked only while a
    // session follows the topic (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1).
    let mut samples = samples_timer();
    let mut made_samples = false;

    while !service.is_to_end() {
        // The numbers are read while a session asks for them and something is at work. When
        // that begins, the first reading is one interval away: they are said at the rate of
        // the mode from the first message on.
        let makes_numbers = service.batch.needs_tick(!service.active.is_empty());
        if makes_numbers && !made_numbers {
            numbers.reset();
        }
        made_numbers = makes_numbers;
        let makes_samples = service.stats.is_wanted();
        if makes_samples && !made_samples {
            samples.reset();
        }
        made_samples = makes_samples;
        let mode = service.mode;
        // The timer of the schedules: one sleep towards the next moment of interest, in
        // slices, while a schedule is enabled; none otherwise (docs/download-engine.md,
        // section 17).
        let slice = service.schedules.sleep_for();
        // The wait of the captures: a timer only while a capture waits for its first answer.
        let capture_due = service.captures.next_due();
        tokio::select! {
            // What was written comes first: a download that has ended is on record as ended
            // before its end is reported, and is told of in that order.
            biased;
            Some(change) = service.changes.recv() => service.written(change),
            // What a server first answered comes before the end of its download: a file that
            // is whole a moment after its first answer is judged by the answer.
            Some((id, first)) = service.firsts.recv() => service.heard_the_first_answer(id, first).await,
            Some(end) = service.ends.recv() => service.ended(end).await,
            // A line of a playlist probed an item, or ended (Phase 8, subphase 8F).
            Some(step) = service.lines.steps.recv() => service.line_stepped(step).await,
            // A job of a download changed its state, or came further (Phase 9, subphase 9B).
            Some(change) = service.job_changes.recv() => service.job_changed(change).await,
            // Before the next request: a capture that is given up is given up on time, for
            // the browser that waits on it, however many requests wait.
            () = tokio::time::sleep_until(capture_due.unwrap_or_else(tokio::time::Instant::now)),
                if capture_due.is_some() =>
            {
                service.captures_due().await;
            }
            message = inbox.recv() => match message {
                Some(ToService::Command { command, role, respond }) => {
                    service.command(*command, role, respond).await;
                }
                Some(ToService::NumbersWanted(wanted)) => service.want_numbers(wanted),
                Some(ToService::StatsWanted(wanted)) => service.stats.subscribe(wanted),
                // The host ends; or the router has gone, and with it everybody who could ask
                // for anything.
                Some(ToService::End) | None => service.ending = Some(Ending::Now),
                #[cfg(test)]
                Some(ToService::Timers(answer)) => {
                    let _ = answer.send(Timers {
                        schedules: service.schedules.sleep_for(),
                        numbers: makes_numbers,
                        stats: makes_samples,
                        skipped_starts: service.schedules.skipped_starts(),
                    });
                }
            },
            // A final sample keeps one tick alive after the last slot is freed.
            _ = numbers.tick(), if makes_numbers => {
                service.say_the_numbers();
                // A late tick must not be followed by a catch-up burst.
                numbers.reset();
            },
            // A slice of the schedules' timer ended: the clock on the wall says what is due.
            () = tokio::time::sleep(slice.unwrap_or_default()), if slice.is_some() => {
                service.schedules_due().await;
            }
            // One sample of the resource monitor, for the sessions that follow it.
            _ = samples.tick(), if makes_samples => {
                service.say_a_sample();
                samples.reset();
            }
        }
        // A window without a stop ends when its queues have nothing left to do, which
        // whatever just happened may have brought about.
        if service.watches_a_window() {
            let now = service.schedules.now();
            service.watch_the_windows(now).await;
        }
        // A schedule can change the mode as a command can.
        if service.mode != mode {
            numbers = numbers_timer(service.mode);
        }
        service.say_whether_idle();
    }
    service.end(inbox).await;
}

/// The timer of the samples of the resource monitor: once a second.
fn samples_timer() -> tokio::time::Interval {
    let every = Duration::from_secs(1);
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer
}

/// The timer of the numbers: four times a second, and twice in Economy.
fn numbers_timer(mode: Mode) -> tokio::time::Interval {
    let every = mode.settings().progress_interval.max(Duration::from_millis(10));
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer
}

/// Follows one download at work: passes on what it is told, lets go of what it says, and
/// reports its end. The handle of the download lives here; letting go of it would stop the
/// download.
///
/// Where a capture waits on the download, `first` is where the first thing its server answers
/// is said, once: the first valid answer, or the failure of the first attempt.
async fn follow(
    id: u64,
    mut download: Download,
    mut told: mpsc::UnboundedReceiver<Tell>,
    report_end: mpsc::UnboundedSender<Ended>,
    mut first: Option<mpsc::UnboundedSender<(u64, bridge::First)>>,
) {
    let mut listening = true;
    loop {
        tokio::select! {
            word = told.recv(), if listening => match word {
                Some(Tell::Pause) => download.pause(),
                Some(Tell::Stop) => download.stop(),
                Some(Tell::Limit(limit)) => download.set_max_connections(limit),
                Some(Tell::GiveBack) => download.give_back(),
                Some(Tell::SpeedLimit(limit)) => download.set_speed_limit(limit),
                Some(Tell::QueueLimit(limit)) => download.set_queue_limit(limit),
                // The shared limits are read as the download goes; the engine ends its
                // downloads itself: both words are for a delegated transfer.
                Some(Tell::Limits { .. } | Tell::End) => {}
                // The service has let go of this download without a word, which it does only
                // when it ends, after it has told the engine to end every download in order.
                None => listening = false,
            },
            // What a download says on the way is in the log, and in its record where it
            // matters. Its states arrive as writes to its record.
            event = download.next_event() => {
                let Some(event) = event else {
                    break;
                };
                let said = match event {
                    download_engine::Event::Started { total, media_type, .. } => {
                        Some(bridge::First::Answered { total, media_type })
                    }
                    download_engine::Event::Retrying { failure, .. } => {
                        Some(bridge::First::Failed(failure.detail))
                    }
                    _ => None,
                };
                if let Some(said) = said
                    && let Some(first) = first.take()
                {
                    let _ = first.send((id, said));
                }
            }
        }
    }
    let outcome = download.finished().await.outcome;
    let _ = report_end.send(Ended { id, outcome });
}

impl Service {
    fn publish(&self, event: Event) {
        // A router that has gone has no session to send to.
        let _ = self.router.send(RouterMessage::Publish(Box::new(event)));
    }

    /// Tells whoever answers `engine.info` the mode the engine is in and the limit in force.
    fn say_in_force(&self) {
        self.say_mode.send_replace(Some(Told {
            mode: resource_mode(self.mode),
            speed_limit: self.limit,
        }));
        // The jobs that start from here on take the share of the mode (Phase 9, Decision B).
        self.jobs.ask(jobs::Request::Mode(resource_mode(self.mode)));
    }

    /// A job of a download changed (Phase 9, subphase 9B): its row says so, and whoever
    /// follows the downloads is told the row.
    async fn job_changed(&mut self, change: jobs::JobChanged) {
        self.jobs_at_work = change.at_work;
        let Some(mut row) = self.media.row_of(change.download) else {
            return;
        };
        if row.job.as_ref() == Some(&change.brief) {
            return;
        }
        row.job = Some(change.brief);
        self.media.remember_row(change.download, row);
        if let Ok(mut rows) = self.database.download_rows(vec![number(change.download)]).await
            && let Some(Some(record)) = rows.pop()
        {
            let summary = self.summary(&record);
            self.publish(Event::DownloadUpdated(summary));
        }
    }

    fn is_to_end(&self) -> bool {
        match self.ending {
            Some(Ending::Now) => true,
            // A download that waits for its queue, which is idle, waits for nothing the engine
            // does: it is not at work and will not be.
            Some(Ending::WhenIdle) => self.has_nothing_at_work(),
            None => false,
        }
    }

    /// Whether nothing is at work and nothing waits for the engine to do something: no
    /// download has a place, nobody asks for one in a line that gives places, no final
    /// numbers wait to be said, and no line of a playlist runs (Phase 8, subphase 8F).
    fn has_nothing_at_work(&self) -> bool {
        self.active.is_empty()
            && self.queues.nobody_asks()
            && self.batch.finals.is_empty()
            && self.lines.is_idle()
            && self.jobs_at_work == 0
    }

    /// Says whether the service has nothing to do, where that changed ([`Setup::idle`]): nothing
    /// at work, and no schedule enabled that could put something to work.
    fn say_whether_idle(&self) {
        let idle = self.has_nothing_at_work() && self.schedules.sleep_for().is_none();
        self.say_idle.send_if_modified(|was| {
            let changed = *was != idle;
            *was = idle;
            changed
        });
    }

    /// What a start does before anything is served: the engine is given the credentials that
    /// are stored ([`secrets`]), the records of the run before are sorted
    /// (docs/download-engine.md, section 9), and everything that is to run gets its place in
    /// the line ([`line_of_a_start`]).
    async fn start_up(&mut self) {
        // First: a download that is taken up below asks its server with them.
        self.take_up_the_secrets().await;
        let recovered = match self.engine.recover().await {
            Ok(recovered) => recovered,
            Err(error) => {
                self.broken = Some(
                    self.faults
                        .internal("sorting the records of the run before", &error),
                );
                return;
            }
        };
        // The queues as they were when the run before ended: those that were running run
        // (docs/phase-6-plan.md, section 4.2).
        match self.database.list_queues().await {
            Ok(rows) => self.queues = Queues::from_record(rows),
            Err(error) => {
                self.broken = Some(self.faults.internal("reading the queues", &error));
                return;
            }
        }
        let queued = match self.database.queued_downloads().await {
            Ok(queued) => queued,
            Err(error) => {
                self.broken = Some(self.faults.internal("reading the downloads that wait", &error));
                return;
            }
        };
        let verifying: Vec<i64> = recovered.verifying.iter().map(|id| id.get()).collect();
        let interrupted: Vec<i64> = recovered.interrupted.iter().map(|id| id.get()).collect();
        for (id, queue, rank, answer) in line_of_a_start(&verifying, &interrupted, queued) {
            // None of them is started because the user asks for it now: a wait before its next
            // attempt that is on record is waited out. An answer that waited with the download
            // when the run before ended waits with it again (Phase 11, subphase 11D): the file
            // starts over, or is kept and goes first as a file that is only to be finished; a
            // download given a new address asks before it starts over.
            match answer {
                None => self.queues.push(queue, id, rank, false),
                Some(WaitingAnswer::StartOver) => self.queues.push_answered(
                    queue,
                    id,
                    rank,
                    How {
                        start_over: true,
                        keep_despite_mismatch: false,
                    },
                ),
                Some(WaitingAnswer::Keep) => self.queues.push_answered(
                    queue,
                    id,
                    Rank::Finishing,
                    How {
                        start_over: false,
                        keep_despite_mismatch: true,
                    },
                ),
                Some(WaitingAnswer::AskFirst) => {
                    self.new_addresses.insert(id);
                    self.queues.push(queue, id, rank, false);
                }
            }
        }
        if !interrupted.is_empty() || !verifying.is_empty() {
            tracing::info!(
                interrupted = interrupted.len(),
                being_finished = verifying.len(),
                "downloads of the run before are taken up"
            );
        }
        if let Err(error) = self.read_the_schedules().await {
            self.broken = Some(error);
            return;
        }
        if let Err(error) = self.read_the_categories().await {
            self.broken = Some(error);
            return;
        }
        self.give_places().await;
        // What the record says is due is due: a start inside its window fires now, a stop
        // whose window ended while the engine was not running fires now, and a hold of an
        // open window is in force again (docs/phase-6-plan.md, section 4.3).
        self.schedules_due().await;
        // The playlists whose lines had begun go on (Phase 8, subphase 8F).
        self.continue_the_lines().await;
    }

    /// Has a snapshot of the database made, where the settings say that a start makes one:
    /// at most one a day, and the three newest are kept (docs/database.md, section 8). It
    /// holds the records as this run begins with them: those of the run before are sorted,
    /// and the history is cut.
    ///
    /// It is made beside this task, which goes on with what is asked of it. What is to be
    /// written meanwhile waits for it; what is read does not. One that cannot be made is in
    /// the log, and the engine runs without it: a database that cannot be read to its end is
    /// not copied, and the snapshots that are there stay.
    fn snapshot_at_a_start(&mut self) {
        if !self.settings.makes_snapshots() {
            return;
        }
        let database = Arc::clone(&self.database);
        self.beside(async move {
            match database.snapshot_if_due(SystemTime::now()).await {
                Ok(Snapshot::Made { path, bytes, removed }) => {
                    tracing::info!(
                        snapshot = %path.display(),
                        bytes,
                        removed,
                        "a snapshot of the database was made"
                    );
                }
                Ok(Snapshot::NotDue { .. }) => {
                    tracing::debug!("no snapshot of the database is due: one was made within the last day");
                }
                Err(error) => tracing::warn!(%error, "no snapshot of the database was made"),
            }
        });
    }

    /// Gives the places that are free to those whose turn it is.
    ///
    /// A place is not taken from a download that has one: where more are at work than the
    /// ceiling allows, after the mode was changed, none is started until enough have ended.
    async fn give_places(&mut self) {
        while self.ending != Some(Ending::Now) {
            let Some((queue, next)) = self.queues.next(self.ceiling(), self.active.len()) else {
                break;
            };
            self.place(queue, next).await;
        }
    }

    /// Has the engine take up the download whose turn it is, for a place of `queue`; a download
    /// whose transfer is delegated to the tool is taken up by the tool ([`delegated`]).
    async fn place(&mut self, queue: i64, next: Next) {
        self.batch.forget(next.id);
        // What kind of source it is decides who runs it (Phase 8, subphase 8E). A record that
        // is gone is nothing to start.
        let row = match self.database.download_rows(vec![number(next.id)]).await {
            Ok(mut rows) => rows.pop().flatten(),
            Err(error) => {
                let _ = self
                    .faults
                    .internal("reading the record of a download to take up", &error);
                None
            }
        };
        let Some(row) = row else {
            return;
        };
        if row.source_kind == SourceKind::MediaDelegated {
            self.place_delegated(queue, next, row).await;
            return;
        }
        // A media transfer the engine makes itself: its first answer decides whether it stays
        // with the engine or is handed to the tool, the first time it asks.
        if row.source_kind == SourceKind::MediaNative && row.downloaded_size == 0 && row.part_path.is_none() {
            self.media.firsts.insert(next.id);
        }
        // Asked once for each new address: the mark goes with the asking.
        let has_a_new_address = self.new_addresses.remove(&next.id);
        let how = Resume {
            // What the user answered, if the download waited for an answer.
            start_over: next.how.start_over,
            keep_despite_mismatch: next.how.keep_despite_mismatch,
            // A policy for a file of the same name that was the user's answer is on record.
            conflict: None,
            // A download the user has asked for asks its server at once. One that the service
            // starts by itself waits out a wait before its next attempt that is on record.
            by_itself: !next.by_user,
            // Where the settings say that a file that has changed is not begun again without
            // a question. And, whatever they say, the first time a download asks an address it
            // was given; not if what it holds is to be given up anyway.
            ask_before_starting_over: self.settings.asks_before_starting_over()
                || (has_a_new_address && !next.how.start_over),
        };
        // Under the limit of its queue, where the queue has one (docs/phase-6-plan.md, section
        // 4.4).
        let queue_limit = self.queues.limit_of(queue);
        match self
            .engine
            .resume_under(DownloadId::new(number(next.id)), how, queue_limit)
            .await
        {
            Ok(download) => {
                let (tell, told) = mpsc::unbounded_channel();
                let numbers = download.watch_progress();
                // What its server first answers is told where a capture waits for it, and
                // where a media transfer of the engine's own may be handed to the tool.
                let first = (self.captures.hears(next.id) || self.media.firsts.contains(&next.id))
                    .then(|| self.report_first.clone());
                tokio::spawn(follow(next.id, download, told, self.report_end.clone(), first));
                self.queues.took_a_place(queue);
                self.active.insert(
                    next.id,
                    Active {
                        queue,
                        tell,
                        numbers,
                        told: None,
                        numbers_told: None,
                        remove: None,
                        delegated: false,
                    },
                );
                // A line of a playlist that waited for this download to be taken up goes on.
                self.lines.download_moved(next.id);
            }
            // Removed, or completed, since it was put in the line: there is nothing to start.
            Err(ResumeError::NotOnRecord(_) | ResumeError::Completed(_)) => {}
            Err(error) => {
                // The download stays `queued` on record and out of the line: a start by the
                // user, or the next start of the engine, puts it back.
                let _ = self.faults.internal("taking up a download", &error);
            }
        }
    }

    /// Something was written of a download: the subscribers of `downloads` are told, unless
    /// it is the download of a capture nobody has been told of ([`Service::unless_withheld`]).
    fn written(&mut self, change: DownloadChange) {
        let Some(change) = self.unless_withheld(change) else {
            return;
        };
        match change {
            DownloadChange::Added(row) => {
                let summary = self.summary(&row);
                self.publish(Event::DownloadAdded(summary));
            }
            DownloadChange::Removed(row) => {
                self.batch.forget(unsigned(row.id));
                self.media.forget(unsigned(row.id));
                self.lines.download_moved(unsigned(row.id));
                let summary = self.summary(&row);
                self.publish(Event::DownloadRemoved(summary));
            }
            DownloadChange::Updated(row) => {
                let row = self.summary(&row);
                if row.state == DownloadState::Queued {
                    self.batch.forget(row.id);
                } else {
                    // One that left the line of its queue without being taken up, paused or
                    // stopped there: a line of a playlist that waited on it goes on.
                    self.lines.download_moved(row.id);
                }
                let mut waits_now = None;
                if let Some(active) = self.active.get_mut(&row.id) {
                    // The engine writes many things of a download at work that no list
                    // shows. A row that says what the last one said is not sent again.
                    if active.told.as_ref() == Some(&row) {
                        return;
                    }
                    // A download at work that now waits for the user has just begun to: no
                    // command leads into that state.
                    let waited = active
                        .told
                        .as_ref()
                        .is_some_and(|told| told.state == DownloadState::NeedsAttention);
                    if row.state == DownloadState::NeedsAttention && !waited {
                        waits_now = row.attention;
                    }
                    active.told = Some(row.clone());
                }
                let id = row.id;
                self.publish(Event::DownloadUpdated(row));
                if let Some(kind) = waits_now {
                    self.publish(Event::AttentionRequired(AttentionRequired {
                        id,
                        kind,
                        answers: kind.answers().to_vec(),
                    }));
                }
            }
        }
    }

    /// The row of a download as a client is told it: with whether its queue holds it back
    /// (docs/phase-6-plan.md, section 4.2), which the record does not say and the service knows.
    fn summary(&self, row: &storage::DownloadRow) -> DownloadSummary {
        rows::summary(
            row,
            |queue, id| self.queues.holds(queue, id),
            |id| self.engine.has_session(DownloadId::new(number(id))),
            |id| self.media.row_of(id),
        )
    }

    /// A download at work has ended: its place is free.
    async fn ended(&mut self, end: Ended) {
        // A capture that still waited for its first answer is left to the browser, and its
        // download marked to go as it comes to rest here.
        self.capture_ended(&end).await;
        let Some(active) = self.active.remove(&end.id) else {
            return;
        };
        self.queues.gave_a_place_back(active.queue);
        // A media transfer of the engine's own that ended before or at its first answer, or
        // was stopped for what the answer was, is handed to the tool, once (subphase 8E).
        if self.media.hands_to_the_tool(end.id, &end.outcome) && active.remove.is_none() {
            self.hand_to_the_tool(end.id).await;
        } else if self.media.row_of(end.id).is_some() {
            // The item of a playlist the download was made of stands as it ended (8F).
            self.item_of_download_ended(end.id, &end.outcome).await;
        }
        if end.outcome == Outcome::Requeued && active.remove.is_none() {
            // Its queue was stopped while it was at work: it stands first in the line of its
            // queue, which takes it up again when it runs.
            self.put_back_at_the_head(end.id).await;
        }
        if self.batch.wanted && !self.captures.withholds(end.id) {
            // The last numbers of a download: its count, no speed and no connection.
            let last = *active.numbers.borrow();
            let last = (last.bytes, 0, 0);
            if active.numbers_told != Some(last) {
                self.batch.remember(end.id, last.0);
            }
        }
        if let Outcome::Failed(failure) = &end.outcome
            && failure.code == ErrorCode::Internal
        {
            self.note_an_end_without_a_record(end.id, &failure.detail).await;
        }
        if matches!(end.outcome, Outcome::Completed(_)) {
            // A download that is complete asks no server anything any more. What was stored
            // for it went with the write that said so; what the engine held goes here.
            self.engine.forget_credentials(DownloadId::new(number(end.id)));
        }
        if let Some(delete_file) = active.remove {
            self.remove_what_was_stopped_for_it(end.id, delete_file).await;
        }
        self.give_places().await;
    }

    /// Puts a download that gave its place back at the head of the line of its queue, as its
    /// record has it: `queued`, in that queue, with that priority. One whose record says
    /// something else by now, or is gone, is left as its record says.
    async fn put_back_at_the_head(&mut self, id: u64) {
        let rows = match self.database.download_rows(vec![number(id)]).await {
            Ok(rows) => rows,
            Err(error) => {
                let _ = self.faults.internal(
                    "reading the record of a download that gave its place back",
                    &error,
                );
                return;
            }
        };
        if let Some(Some(row)) = rows.into_iter().next()
            && row.status == DownloadState::Queued
        {
            self.queues
                .push_at_the_head(row.queue_id, id, Rank::from(row.priority));
        }
    }

    /// Waits until the downloads of `ended_on_record` that still have a place have given it
    /// back. Returns whether there was anything to wait for.
    ///
    /// A download that ends is on record as ended a moment before its place is free: its task
    /// writes the state, closes its file, lets go of its connections, and reports then. A
    /// client that hears of the state can ask for the next thing in that moment. What it asks
    /// waits for the report, so that the command finds the download where its record says it
    /// is, and is not taken for a download at work, to which it would do nothing.
    ///
    /// What was written is still told before an end is heard, as at any other time.
    async fn let_them_come_to_rest(&mut self, ended_on_record: &[u64]) -> bool {
        let still_has_a_place =
            |service: &Self| ended_on_record.iter().any(|id| service.active.contains_key(id));
        if !still_has_a_place(self) {
            return false;
        }
        let deadline = tokio::time::Instant::now() + REST_GRACE;
        while still_has_a_place(self) {
            tokio::select! {
                biased;
                Some(change) = self.changes.recv() => self.written(change),
                Some(end) = self.ends.recv() => self.ended(end).await,
                () = tokio::time::sleep_until(deadline) => {
                    tracing::warn!("a download that is on record as ended has not reported its end");
                    break;
                }
            }
        }
        true
    }

    /// A download that was at work when it was to be removed was stopped first. It has come to
    /// rest, and is removed as one that was at rest is.
    ///
    /// If that cannot be done, the download stays on record as it ended, and the log says why:
    /// the request was answered when the download was told to stop.
    async fn remove_what_was_stopped_for_it(&mut self, id: u64, delete_file: bool) {
        for (id, error) in self.remove_at_rest(&[id], delete_file).await {
            tracing::warn!(
                download = id,
                code = %error.code,
                reason = %error.message,
                "a download that was stopped to be removed is still on record"
            );
        }
    }

    /// What the engine itself says of the moment, for a sample of the resource monitor
    /// (Phase 10, subphase 10A): its pool, its connections, its downloads at work and their
    /// rate as it measures it, the queues' lines, the line of jobs, and the runtime.
    fn readings(&self) -> stats::Readings {
        let blocks = self.engine.buffers();
        let bytes = self.engine.buffer_bytes();
        let activity = self.engine.activity();
        let network_bytes_per_second = self
            .active
            .values()
            .map(|active| active.numbers.borrow().bytes_per_second)
            .fold(0u64, u64::saturating_add);
        let metrics = tokio::runtime::Handle::try_current().map(|handle| handle.metrics());
        stats::Readings {
            network_bytes_per_second,
            pool_blocks_in_use: blocks.in_use,
            pool_blocks_most: blocks.most_in_use,
            pool_blocks_capacity: blocks.capacity,
            pool_bytes_in_use: bytes.in_use,
            pool_bytes_capacity: bytes.capacity,
            connections: activity.connections,
            downloads_active: self.active.len(),
            downloads_waiting: self.queues.waiting_count(),
            jobs_active: self.jobs_at_work,
            worker_threads: metrics
                .as_ref()
                .map_or(0, tokio::runtime::RuntimeMetrics::num_workers),
            tasks_alive: metrics
                .as_ref()
                .map_or(0, tokio::runtime::RuntimeMetrics::num_alive_tasks),
        }
    }

    /// One sample of the resource monitor for the sessions that follow it.
    fn say_a_sample(&mut self) {
        let readings = self.readings();
        let sample = self.stats.sample(&readings, now_in_milliseconds());
        self.publish(Event::Stats(sample));
    }

    /// Whether any session wants the numbers of the downloads at work. One that begins to
    /// want them is told the numbers of every download at work, whatever was told before.
    fn want_numbers(&mut self, wanted: bool) {
        if wanted && !self.batch.wanted {
            for active in self.active.values_mut() {
                active.numbers_told = None;
            }
        }
        self.batch.subscribe(wanted);
    }

    /// Does something beside this task, which goes on with what comes next: what waits for a
    /// server or reads many rows answers when it is done (docs/phase-5a-plan.md, section 4.1).
    fn beside(&mut self, work: impl Future<Output = ()> + Send + 'static) {
        self.beside_with_a_handle(work);
    }

    /// As [`Service::beside`], with the handle by which the work is ended before its time:
    /// the line of a playlist is ended with its playlist (Phase 8, subphase 8F).
    fn beside_with_a_handle(&mut self, work: impl Future<Output = ()> + Send + 'static) -> AbortHandle {
        // What has been answered is let go of.
        while self.side_tasks.try_join_next().is_some() {}
        self.side_tasks.spawn(work)
    }

    /// A download whose task ended without saying how has not put its end on record either. Its
    /// record would say for ever that it is at work; it says that it failed.
    async fn note_an_end_without_a_record(&mut self, id: u64, detail: &str) {
        let Ok(rows) = self.database.download_rows(vec![number(id)]).await else {
            return;
        };
        let Some(Some(row)) = rows.first() else {
            return;
        };
        if row.status.is_terminal() {
            return;
        }
        let failed = DownloadPatch::new()
            .status(DownloadState::Failed)
            .error(Some((ErrorCode::Internal, detail)));
        if let Err(error) = self
            .database
            .update_downloads(vec![(number(id), failed)], Durability::Full)
            .await
        {
            let _ = self.faults.internal("recording the end of a download", &error);
        }
    }

    /// Reads the numbers of the downloads at work and sends those that have changed, all in
    /// one message. With nothing changed, nothing is sent.
    fn say_the_numbers(&mut self) {
        let mut rows = self.batch.take_rows();
        for (id, active) in &mut self.active {
            // Nothing is told of the download of a capture that is not taken yet.
            if self.captures.withholds(*id) {
                continue;
            }
            let now = *active.numbers.borrow();
            let numbers = (
                now.bytes,
                now.bytes_per_second,
                u32::try_from(now.connections).unwrap_or(u32::MAX),
            );
            if active.numbers_told != Some(numbers) {
                active.numbers_told = Some(numbers);
                rows.push(ProgressRow(*id, numbers.0, numbers.1, numbers.2));
            }
        }
        if rows.is_empty() {
            return;
        }
        rows.sort_unstable_by_key(ProgressRow::id);
        self.publish(Event::DownloadProgress(ProgressData {
            t: now_in_milliseconds(),
            rows,
        }));
    }

    /// One request, in the order in which it came.
    async fn command(&mut self, command: Command, role: Role, respond: Responder) {
        // A service that could not sort the records of the run before starts nothing on them.
        // It can still be told to end, and it still answers for the settings.
        if let Some(broken) = &self.broken
            && !matches!(
                command,
                Command::EngineShutdown(_) | Command::SettingsGet | Command::SettingsSet(_)
            )
        {
            respond.answer(Err(broken.clone()));
            return;
        }
        match command {
            // These wait for a server or read many rows: they are answered beside this task.
            Command::DownloadsProbe(params) => self.probe(role, params, respond),
            Command::DownloadsList(params) => self.list(params, respond),
            Command::DownloadsCounts => self.counts(respond),
            Command::DownloadsGet(params) => self.get(params, respond),

            Command::DownloadsAdd(params) => {
                let answer = self.add(role, params).await;
                respond.answer(answer);
            }
            Command::DownloadsAddBatch(params) => {
                let answer = self.add_batch(role, params).await;
                respond.answer(answer);
            }
            Command::DownloadsStart(params) => {
                let answer = self.many(commands::Verb::Start, params.ids).await;
                respond.answer(answer);
            }
            Command::DownloadsPause(params) => {
                let answer = self.many(commands::Verb::Pause, params.ids).await;
                respond.answer(answer);
            }
            Command::DownloadsResume(params) => {
                let answer = self.many(commands::Verb::Resume, params.ids).await;
                respond.answer(answer);
            }
            Command::DownloadsStop(params) => {
                let answer = self.many(commands::Verb::Stop, params.ids).await;
                respond.answer(answer);
            }
            Command::DownloadsRemove(params) => {
                let answer = self.remove(params).await;
                respond.answer(answer);
            }
            Command::DownloadsUpdate(params) => {
                let answer = self.update(params).await;
                respond.answer(answer);
            }
            Command::DownloadsResolve(params) => {
                let answer = self.resolve(params).await;
                respond.answer(answer);
            }
            Command::DownloadsRefreshUrl(params) => {
                let answer = self.refresh_url(params).await;
                respond.answer(answer);
            }
            Command::DownloadsComputeDigest(params) => self.compute_digest(params, respond).await,
            Command::EngineSetMode(params) => {
                let answer = self.set_mode(params.mode).await;
                respond.answer(answer);
            }
            Command::SettingsGet => {
                let answer = self.settings_now().await.and_then(encode);
                respond.answer(answer);
            }
            Command::SettingsSet(patch) => {
                let answer = self.set_settings(patch).await;
                respond.answer(answer);
            }
            Command::EngineShutdown(params) => {
                // Answered first: for an engine that ends at once it is the last answer.
                respond.answer(encode(ShutdownResult { mode: params.mode }));
                self.ending = Some(match (params.mode, self.ending) {
                    (ShutdownMode::PauseAll, _) | (_, Some(Ending::Now)) => Ending::Now,
                    (ShutdownMode::WhenIdle, _) => Ending::WhenIdle,
                });
                tracing::info!(mode = %params.mode, "the engine was asked to shut down");
            }
            // The queues (docs/phase-6-plan.md, section 4.2; subphase 6B).
            Command::QueuesList => self.queues_list(respond),
            Command::QueuesCreate(params) => {
                let answer = self.queues_create(params).await;
                respond.answer(answer);
            }
            Command::QueuesUpdate(params) => {
                let answer = self.queues_update(params).await;
                respond.answer(answer);
            }
            Command::QueuesDelete(params) => {
                let answer = self.queues_delete(params).await;
                respond.answer(answer);
            }
            Command::QueuesReorder(params) => {
                let answer = self.queues_reorder(params).await;
                respond.answer(answer);
            }
            Command::QueuesStart(params) => {
                let answer = self.queues_run(params.ids, true).await;
                respond.answer(answer);
            }
            Command::QueuesStop(params) => {
                let answer = self.queues_run(params.ids, false).await;
                respond.answer(answer);
            }
            // The schedules (docs/phase-6-plan.md, section 4.3; subphase 6D).
            Command::SchedulesList => respond.answer(self.schedules_list()),
            Command::SchedulesCreate(params) => {
                let answer = self.schedules_create(params).await;
                respond.answer(answer);
            }
            Command::SchedulesUpdate(params) => {
                let answer = self.schedules_update(params).await;
                respond.answer(answer);
            }
            Command::SchedulesDelete(params) => {
                let answer = self.schedules_delete(params).await;
                respond.answer(answer);
            }
            // The categories (docs/phase-6-plan.md, section 4.6; subphase 6E).
            Command::CategoriesList => respond.answer(self.categories_list()),
            Command::CategoriesCreate(params) => {
                let answer = self.categories_create(params).await;
                respond.answer(answer);
            }
            Command::CategoriesUpdate(params) => {
                let answer = self.categories_update(params).await;
                respond.answer(answer);
            }
            Command::CategoriesDelete(params) => {
                let answer = self.categories_delete(params).await;
                respond.answer(answer);
            }
            // The checksum file fetched for the dialog (docs/roadmap.md, D85; subphase 6G): it
            // waits for a server, so it is answered beside this task.
            Command::DownloadsFetchChecksum(params) => self.fetch_checksum(role, params, respond),
            // The browser's bridge (Phase 7, subphase 7D): a capture is a download put on
            // record by the rules, and the status is those rules. A capture that is put on
            // record is answered later, by the engine's first request for it (subphase 7F).
            Command::BridgeCapture(params) => self.capture(params, respond).await,
            Command::BridgeStatus => respond.answer(self.bridge_status()),
            // The tools of the media manager (Phase 8, subphase 8C; docs/phase-8-plan.md,
            // section 4.4): each waits for a program or a server, so each is answered beside
            // this task.
            Command::ToolsList => self.tools_list(respond),
            Command::ToolsInstall(params) => self.tools_install(params, respond),
            Command::ToolsRemove(params) => self.tools_remove(params, respond),
            Command::ToolsUseOwn(params) => self.tools_use_own(params, respond),
            Command::ToolsCheck(params) => self.tools_check(params, respond),
            // The media manager's probe and thumbnails (Phase 8, subphase 8D; docs/phase-8-plan.md,
            // section 4.7): each waits for a program or a server, so each is answered beside
            // this task.
            Command::MediaProbe(params) => self.media_probe(params, respond),
            Command::MediaThumbnail(params) => self.media_thumbnail(params, respond),
            // A probed item queued (Phase 8, subphase 8E; section 4.8): put on record here, as
            // every download is, and given its place.
            Command::MediaEnqueue(params) => {
                let answer = self.media_enqueue(role, params).await;
                respond.answer(answer);
            }
            // The playlists of the media manager (Phase 8, subphase 8F; section 4.9): an
            // import, a refresh and the reads wait for a program or read many rows, and are
            // answered beside this task; the rest is this task's own.
            Command::MediaPlaylistImport(params) => self.playlist_import(params, respond),
            Command::MediaPlaylistList => self.playlist_list(respond),
            Command::MediaPlaylistItems(params) => self.playlist_items(params, respond),
            Command::MediaPlaylistSelect(params) => {
                let answer = self.playlist_select(params).await;
                respond.answer(answer);
            }
            Command::MediaPlaylistEnqueue(params) => {
                let answer = self.playlist_enqueue(role, params).await;
                respond.answer(answer);
            }
            Command::MediaPlaylistRefresh(params) => self.playlist_refresh(params, respond),
            Command::MediaPlaylistDelete(params) => {
                let answer = self.playlist_delete(params).await;
                respond.answer(answer);
            }
            // The router answers these itself: nothing of them is this task's to do; the media
            // a browser offers (Phase 8, subphase 8G) go to the window as the links do.
            other @ (Command::EngineHello(_)
            | Command::EngineInfo
            | Command::EventsSubscribe(_)
            | Command::EventsUnsubscribe(_)
            | Command::BridgeAddUrls(_)
            | Command::BridgeOfferMedia(_)
            | Command::BrowsersList
            | Command::BrowsersRegister(_)
            | Command::BrowsersUnregister(_)) => {
                respond.answer(Err(ErrorBody::unsupported(other.method())));
            }
            // The operations of the user (Phase 9, subphase 9C; docs/phase-9-plan.md, section
            // 4.6): what the file allows, and one job queued.
            Command::MediaOperations(params) => self.media_operations(params, respond),
            Command::MediaConvert(params) => self.media_convert(params, respond),
            // The jobs of the media manager (Phase 9, subphase 9B; docs/phase-9-plan.md,
            // section 4.2): the list and the cancel are the line's, answered beside this task.
            Command::MediaJobsList => {
                let line = self.jobs.clone();
                self.beside(async move {
                    let answer = line.list().await.and_then(encode);
                    respond.answer(answer);
                });
            }
            Command::MediaJobCancel(params) => {
                let line = self.jobs.clone();
                self.beside(async move {
                    let answer = line.cancel(params.id).await.and_then(encode);
                    respond.answer(answer);
                });
            }
            // One sample of the resource monitor (Phase 10, subphase 10A): of the moment,
            // with no rate, and the sampler of the topic untouched.
            Command::StatsGet => {
                let readings = self.readings();
                respond.answer(encode(stats::Sampler::one_shot(&readings, now_in_milliseconds())));
            }
            // The snapshots of the database (Phase 11, subphase 11D): listed, and one of them
            // put back at the next start, on the user's word, where no download is at work.
            Command::SnapshotsList => respond.answer(self.snapshots_list()),
            Command::SnapshotsRestore(params) => respond.answer(self.snapshots_restore(params)),
        }
    }

    /// Puts another mode in force (docs/phase-5a-plan.md, section 2.7, item 10). The engine
    /// takes its numbers at once; here the ceiling on the downloads at work and the rate of the
    /// numbers follow. A mode that allows more gives the places that are free now; one that
    /// allows fewer takes none away.
    ///
    /// The mode is a setting of the engine, and this is the short way to set it: it is
    /// written as `settings.set` writes it, and the engine starts in it the next time.
    async fn set_mode(&mut self, mode: ResourceMode) -> Result<Value, ErrorBody> {
        if mode_of(mode) != self.mode {
            let of_the_mode = SettingsPatch {
                general: None,
                engine: Some(EngineSettingsPatch {
                    mode: Some(mode),
                    ..EngineSettingsPatch::default()
                }),
                interface: None,
                browser: None,
                media: None,
            };
            self.set_settings(of_the_mode).await?;
        }
        encode(ModeChanged {
            mode: resource_mode(self.mode),
        })
    }

    /// Ends the service: every download at work is ended in order and queued again, what that
    /// writes is told, and the database is closed.
    async fn end(mut self, inbox: mpsc::UnboundedReceiver<ToService>) {
        // Whoever asks from here on is told that the engine is not running: nothing is taken
        // that would not be done.
        drop(inbox);
        // What was being answered beside this task is given up, and its client is told the
        // same: a preflight that waits for a server would hold the engine, and the engine the
        // database.
        self.side_tasks.shutdown().await;
        // A capture that waits is answered by nobody any more: the browser keeps its download,
        // and the engine's is taken off the record as it comes to rest below.
        self.give_up_the_captures().await;
        // The tools of the delegated transfers are ended first, each download queued again
        // with its part file, and then the engine's own downloads in order (subphase 8E).
        for active in self.active.values().filter(|active| active.delegated) {
            let _ = active.tell.send(Tell::End);
        }
        self.engine.end_in_order().await;

        // Each download has put its end on record and reports it. What they wrote is told.
        let deadline = tokio::time::Instant::now() + END_GRACE;
        while !self.active.is_empty() {
            tokio::select! {
                biased;
                Some(change) = self.changes.recv() => self.written(change),
                end = self.ends.recv() => match end {
                    Some(end) => {
                        // One that was stopped to be removed is removed all the same.
                        if let Some(active) = self.active.remove(&end.id)
                            && let Some(delete_file) = active.remove
                        {
                            self.remove_what_was_stopped_for_it(end.id, delete_file).await;
                        }
                    }
                    None => break,
                },
                () = tokio::time::sleep_until(deadline) => {
                    tracing::warn!(left = self.active.len(), "downloads did not report their end in time");
                    break;
                }
            }
        }
        while let Ok(change) = self.changes.try_recv() {
            self.written(change);
        }
        // The line of the jobs ends: a job still running is ended by force and marked, and the
        // line lets go of the database (Phase 9, subphase 9B).
        self.jobs.end(END_GRACE).await;
        // The timer of the engine's checkpoints ends by itself a moment after its last file.
        while !self.engine.activity().is_at_rest() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let Self {
            engine,
            database,
            router,
            say_ended,
            changes,
            tools,
            media,
            ..
        } = self;
        // The router lets go of the database when it hears this, and answers everything from
        // then on as an engine that is not running.
        let _ = router.send(RouterMessage::EngineEnded);
        // The tools and the media manager fetch through a copy of the engine, which holds the
        // records: let go of here, with the engine, and not at the end of this function, after
        // the wait below.
        drop(tools);
        drop(media);
        drop(engine);
        drop(changes);
        // The database is closed by the last one to hold it. That is this task, once the
        // router and the engine have let go of it.
        let mut database = database;
        loop {
            match Arc::try_unwrap(database) {
                Ok(only) => {
                    only.close();
                    break;
                }
                Err(shared) if tokio::time::Instant::now() < deadline => {
                    database = shared;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Err(_) => {
                    tracing::warn!(
                        "the database is still held by another task; it closes when that one ends"
                    );
                    break;
                }
            }
        }
        tracing::info!("the download service has ended");
        say_ended.send_replace(true);
    }
}

/// A number of the database as the protocol carries it.
fn unsigned(id: i64) -> u64 {
    u64::try_from(id).unwrap_or(0)
}

/// The downloads that are to run after a start, in the order in which they ask for a place.
///
/// First those whose file was being finished when the run before ended (`verifying`): each
/// holds every byte of its file and needs no connection. Then everything that is `queued`,
/// which the line sorts by priority; and among downloads of one priority those that were at
/// work when the run before ended without warning (`interrupted`) ask before those that only
/// waited, each group in the order of their numbers. A download that was fetching is not
/// overtaken by one that had not begun.
fn line_of_a_start(
    verifying: &[i64],
    interrupted: &[i64],
    queued: Vec<storage::Queued>,
) -> Vec<(u64, i64, Rank, Option<WaitingAnswer>)> {
    let queue_of = |id: i64| {
        queued
            .iter()
            .find(|waiting| waiting.id == id)
            .map(|waiting| waiting.queue_id)
    };
    let being_finished: Vec<(u64, i64, Rank, Option<WaitingAnswer>)> = verifying
        .iter()
        .map(|id| (unsigned(*id), queue_of(*id).unwrap_or(1), Rank::Finishing, None))
        .collect();
    let (were_at_work, were_waiting): (Vec<_>, Vec<_>) = queued
        .into_iter()
        .filter(|waiting| !verifying.contains(&waiting.id))
        .partition(|waiting| interrupted.contains(&waiting.id));
    being_finished
        .into_iter()
        .chain(were_at_work.into_iter().chain(were_waiting).map(|waiting| {
            (
                unsigned(waiting.id),
                waiting.queue_id,
                Rank::from(waiting.priority),
                waiting.waiting_answer,
            )
        }))
        .collect()
}

#[cfg(test)]
mod schedule_tests;
#[cfg(test)]
mod tests;
