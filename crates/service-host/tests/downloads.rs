//! The download service through the front door: the client the desktop shell uses, a real
//! database in a folder of the test, and files that arrive from a server of the test and are
//! compared with what that server has, byte for byte, wherever one is completed
//! (docs/phase-5a-plan.md, section 5, step 5, and section 7).
//!
//! What only shows where the router and the service stand, that nothing is made of an event
//! nobody asked for, is tested there (`src/router.rs`, `src/downloads/tests.rs`).

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use download_engine::{Hasher, ProxySetting, SpanLimits};
use ipc_protocol::{
    AddBatchResult, AnswerKind, AttentionKind, AttentionRequired, BatchItem, BrowserName, BrowserSettings,
    Capability, CaptureRefusal, CaptureResult, CategoriesResult, Category, ChangedSource, ChecksumText,
    CloseButton, ColumnSetting, ComputedDigest, ConflictPolicy, DatabaseMovedAside, Digest, DigestAlgorithm,
    DigestOrigin, DownloadCounts, DownloadDetail, DownloadOrigin, DownloadState, DownloadSummary, EngineInfo,
    EngineSettings, EngineSettingsPatch, ErrorBody, ErrorCode, EventEnvelope, EventsLost, FilePart,
    FiredWhat, GeneralSettings, HelloResult, HistoryEntry, HistoryKind, HistoryRetention, IdsResult, InForce,
    IntegrityLevel, InterfaceSettings, ListColumn, ListOrder, ListResult, ListSort, MediaSettings,
    ModeChanged, NoteKind, OnComplete, Priority, ProbeResult, ProgressData, ProxyChoice, Queue, QueueCounts,
    QueuesResult, RangeSupport, RequestEnvelope, ResourceMode, ResponseEnvelope, Schedule, ScheduleFired,
    SchedulesResult, Settings, SettingsPatch, ShutdownMode, ShutdownResult, SnapshotsRestoreResult,
    SnapshotsResult, StatsSample, Theme, TopicsResult, method,
};
use platform_services::keys::{KeptKey, KeyFile};
use platform_services::{AppIdentity, AppPaths, LockError, paths};
use serde_json::{Value, json};
use service_host::keeping::{KeepError, Kept, KeyKeeper, NoStore};
use service_host::{EngineClient, HostConfig, HostError, InProcessClient, ServiceHost};
use storage::SecretKey;
use test_support::encoding::base64;
use test_support::{
    Content, FileResource, Limits, Offered, Options, ProxyOptions, Reply, Request, TempDir, TestProxy,
    TestServer, scratch_dir, sha256_of_file,
};
use tokio::sync::mpsc;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
/// The length of one request of a download in these tests: a file is asked for in pieces of
/// this size, so that a slow one is asked for many times.
const SPAN: u64 = 64 * KIB;
/// What a slow server of these tests sends on one connection in a second: a span takes a
/// quarter of a second.
const SLOW: u64 = 256 * KIB;
/// No test waits longer than this for something that has to happen.
const PATIENCE: Duration = Duration::from_secs(30);

/// Drives client futures on a small runtime of the test's own, separate from the engine's.
fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

/// The folders of one test: those of the application, and one that downloads go into.
struct Lab {
    folder: TempDir,
}

impl Lab {
    fn new() -> Self {
        let folder = scratch_dir();
        std::fs::create_dir(folder.path().join("downloads")).unwrap();
        Self { folder }
    }

    fn paths(&self) -> AppPaths {
        let identity = AppIdentity::new("test.app").unwrap();
        paths::layout_xdg(
            &self.folder.path().join("data"),
            &self.folder.path().join("state"),
            &self.folder.path().join("cache"),
            &identity,
        )
    }

    /// A host as the tests want it: its engine goes directly to the servers of the test,
    /// whatever the proxy setting of this machine is, and asks for a file in short pieces.
    fn config(&self) -> HostConfig {
        let mut config = HostConfig::new(self.paths());
        config.cloud_sync_roots.clear();
        config.worker_threads = 2;
        config.engine.proxy = ProxySetting::Direct;
        config.engine.spans = SpanLimits {
            shortest: SPAN,
            longest: SPAN,
            ..SpanLimits::default()
        };
        config
    }

    fn start(&self) -> ServiceHost {
        ServiceHost::start(self.config()).unwrap()
    }

    /// A host whose key of the stored credentials is kept by `keeper`.
    fn start_with(&self, keeper: Arc<dyn KeyKeeper>) -> ServiceHost {
        let mut config = self.config();
        config.keeper = keeper;
        ServiceHost::start(config).unwrap()
    }

    /// The folder downloads go into.
    fn downloads(&self) -> PathBuf {
        self.folder.path().join("downloads")
    }

    /// The same folder as a request names it.
    fn folder(&self) -> String {
        self.downloads().to_str().unwrap().to_owned()
    }

    /// A second folder downloads can go into.
    fn other_folder(&self) -> PathBuf {
        let folder = self.folder.path().join("elsewhere");
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// The names of what is in the folder downloads go into, in the order of the alphabet.
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.downloads())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    }

    /// The options of a download into the folder of the lab, with what `more` adds.
    fn options(&self, more: Value) -> Value {
        let mut options = json!({ "folder": self.folder() });
        if let (Some(options), Value::Object(more)) = (options.as_object_mut(), more) {
            options.extend(more);
        }
        options
    }

    /// The write-ahead log of the database: how many bytes it holds. A database that was closed
    /// leaves none.
    fn write_ahead_log(&self) -> u64 {
        let log = format!("{}-wal", self.paths().database_file().display());
        std::fs::metadata(log).map_or(0, |metadata| metadata.len())
    }

    /// Whether the database or its write-ahead log holds `text`, at this moment: for a look
    /// while the engine runs, when the lock of the data folder cannot be read.
    fn the_database_or_its_log_holds(&self, text: &str) -> bool {
        let database = self.paths().database_file();
        let log = PathBuf::from(format!("{}-wal", database.display()));
        [database, log].iter().any(|file| {
            let bytes = std::fs::read(file).unwrap();
            bytes.windows(text.len()).any(|window| window == text.as_bytes())
        })
    }

    /// Whether any file of the application's own folders holds `text`: its database, and
    /// whatever else it has written there. For a look after the engine has ended.
    fn anything_on_the_disk_holds(&self, text: &str) -> bool {
        self.anything_on_the_disk_holds_bytes(text.as_bytes())
    }

    /// The same for bytes that are no text: a key.
    fn anything_on_the_disk_holds_bytes(&self, bytes: &[u8]) -> bool {
        self.anything_on_the_disk_but_one_file_holds_bytes(None, bytes)
    }

    /// The same, with one file left out of the search: the key file, on the system where it
    /// holds the key itself and is looked at by itself (`assert_they_are_nowhere`).
    fn anything_on_the_disk_but_one_file_holds_bytes(&self, left_out: Option<&Path>, bytes: &[u8]) -> bool {
        fn holds(folder: &Path, left_out: Option<&Path>, wanted: &[u8]) -> bool {
            std::fs::read_dir(folder).unwrap().any(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    holds(&path, left_out, wanted)
                } else if left_out == Some(path.as_path()) {
                    false
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    bytes.windows(wanted.len()).any(|window| window == wanted)
                }
            })
        }
        ["data", "state", "cache"]
            .into_iter()
            .map(|name| self.folder.path().join(name))
            .filter(|folder| folder.is_dir())
            .any(|folder| holds(&folder, left_out, bytes))
    }
}

/// What a session was told.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Heard {
    Added(DownloadSummary),
    Updated(DownloadSummary),
    Removed(DownloadSummary),
    Numbers(ProgressData),
    Attention(AttentionRequired),
    Mode(ResourceMode),
    Settings(Settings),
    /// The database of the run before was moved aside: where it is now.
    MovedAside(String),
    /// Events for this session were dropped: how many.
    Lost(u64),
    /// A queue was made, changed or removed (Phase 6, subphase 6B).
    QueueAdded(Queue),
    QueueUpdated(Queue),
    QueueRemoved(Queue),
    /// A schedule was made, changed or removed, or fired (subphase 6D).
    ScheduleAdded(Schedule),
    ScheduleUpdated(Schedule),
    ScheduleRemoved(Schedule),
    ScheduleFired(ScheduleFired),
    /// A category was made, changed or removed (subphase 6E).
    CategoryAdded(Category),
    CategoryUpdated(Category),
    CategoryRemoved(Category),
}

impl Heard {
    fn of(envelope: EventEnvelope) -> Self {
        let data = envelope.data;
        match envelope.event.as_str() {
            "download.added" => Self::Added(serde_json::from_value(data).unwrap()),
            "download.updated" => Self::Updated(serde_json::from_value(data).unwrap()),
            "download.removed" => Self::Removed(serde_json::from_value(data).unwrap()),
            "download.progress" => Self::Numbers(serde_json::from_value(data).unwrap()),
            "attention.required" => Self::Attention(serde_json::from_value(data).unwrap()),
            "engine.mode_changed" => Self::Mode(serde_json::from_value::<ModeChanged>(data).unwrap().mode),
            "settings.changed" => Self::Settings(serde_json::from_value(data).unwrap()),
            "engine.database_moved_aside" => {
                Self::MovedAside(serde_json::from_value::<DatabaseMovedAside>(data).unwrap().path)
            }
            "events.lost" => Self::Lost(serde_json::from_value::<EventsLost>(data).unwrap().count),
            "queue.added" => Self::QueueAdded(serde_json::from_value(data).unwrap()),
            "queue.updated" => Self::QueueUpdated(serde_json::from_value(data).unwrap()),
            "queue.removed" => Self::QueueRemoved(serde_json::from_value(data).unwrap()),
            "schedule.added" => Self::ScheduleAdded(serde_json::from_value(data).unwrap()),
            "schedule.updated" => Self::ScheduleUpdated(serde_json::from_value(data).unwrap()),
            "schedule.removed" => Self::ScheduleRemoved(serde_json::from_value(data).unwrap()),
            "schedule.fired" => Self::ScheduleFired(serde_json::from_value(data).unwrap()),
            "category.added" => Self::CategoryAdded(serde_json::from_value(data).unwrap()),
            "category.updated" => Self::CategoryUpdated(serde_json::from_value(data).unwrap()),
            "category.removed" => Self::CategoryRemoved(serde_json::from_value(data).unwrap()),
            other => panic!("an event this test does not know: {other}"),
        }
    }

    /// The row this carries, if it carries one.
    fn row(&self) -> Option<&DownloadSummary> {
        match self {
            Self::Added(row) | Self::Updated(row) | Self::Removed(row) => Some(row),
            Self::Numbers(_)
            | Self::Attention(_)
            | Self::Mode(_)
            | Self::Settings(_)
            | Self::MovedAside(_)
            | Self::Lost(_)
            | Self::QueueAdded(_)
            | Self::QueueUpdated(_)
            | Self::QueueRemoved(_)
            | Self::ScheduleAdded(_)
            | Self::ScheduleUpdated(_)
            | Self::ScheduleRemoved(_)
            | Self::ScheduleFired(_)
            | Self::CategoryAdded(_)
            | Self::CategoryUpdated(_)
            | Self::CategoryRemoved(_) => None,
        }
    }

    /// Whether this says that download `id` is in `state` now.
    fn says(&self, id: u64, state: DownloadState) -> bool {
        matches!(self, Self::Updated(row) if row.id == id && row.state == state)
    }
}

/// The row the last thing that was heard carries.
fn last_row(heard: &[Heard]) -> DownloadSummary {
    heard
        .last()
        .and_then(Heard::row)
        .cloned()
        .unwrap_or_else(|| panic!("the last thing heard carries no row: {heard:#?}"))
}

/// The states download `id` was said to enter, in order; a state that was said twice in a
/// row, because something else of the row changed, once.
fn states_of(heard: &[Heard], id: u64) -> Vec<DownloadState> {
    let mut states: Vec<DownloadState> = heard
        .iter()
        .filter_map(|event| match event {
            Heard::Updated(row) if row.id == id => Some(row.state),
            _ => None,
        })
        .collect();
    states.dedup();
    states
}

/// Whether a download in `state` has a place: the engine is at work on it.
const fn has_a_place(state: DownloadState) -> bool {
    matches!(
        state,
        DownloadState::Connecting
            | DownloadState::Downloading
            | DownloadState::WaitingRetry
            | DownloadState::Verifying
            | DownloadState::Processing
    )
}

/// The most downloads that had a place at the same moment, by what a session was told, and
/// the downloads in the order in which each was first given one.
fn places_given(heard: &[Heard]) -> (usize, Vec<u64>) {
    let mut at_work = BTreeSet::new();
    let mut most = 0;
    let mut order = Vec::new();
    for event in heard {
        match event {
            Heard::Added(row) | Heard::Updated(row) => {
                if has_a_place(row.state) {
                    if at_work.insert(row.id) && !order.contains(&row.id) {
                        order.push(row.id);
                    }
                } else {
                    at_work.remove(&row.id);
                }
            }
            Heard::Removed(row) => {
                at_work.remove(&row.id);
            }
            Heard::Numbers(_)
            | Heard::Attention(_)
            | Heard::Mode(_)
            | Heard::Settings(_)
            | Heard::MovedAside(_)
            | Heard::Lost(_)
            | Heard::QueueAdded(_)
            | Heard::QueueUpdated(_)
            | Heard::QueueRemoved(_)
            | Heard::ScheduleAdded(_)
            | Heard::ScheduleUpdated(_)
            | Heard::ScheduleRemoved(_)
            | Heard::ScheduleFired(_)
            | Heard::CategoryAdded(_)
            | Heard::CategoryUpdated(_)
            | Heard::CategoryRemoved(_) => {}
        }
        most = most.max(at_work.len());
    }
    (most, order)
}

/// The most files a server was being asked for at the same moment: a file is being asked for
/// from the first request for its path to the last.
fn most_asked_for_at_once(requests: &[Request]) -> usize {
    let mut asked: BTreeMap<&str, (Duration, Duration)> = BTreeMap::new();
    for request in requests {
        let times = asked.entry(request.path()).or_insert((request.at, request.at));
        times.0 = times.0.min(request.at);
        times.1 = times.1.max(request.at);
    }
    let mut marks: Vec<(Duration, i32)> = asked
        .values()
        .flat_map(|(first, last)| [(*first, 1), (*last, -1)])
        .collect();
    // A file whose first request arrives at the moment of another's last counts with it.
    marks.sort_by_key(|(at, change)| (*at, -*change));
    let (mut now, mut most) = (0, 0);
    for (_, change) in marks {
        now += change;
        most = most.max(now);
    }
    usize::try_from(most).unwrap()
}

/// One client of the engine: its requests and what it is told.
struct Session {
    client: InProcessClient,
    events: mpsc::Receiver<EventEnvelope>,
    asked: Cell<u64>,
    /// Every answer and every event the session was given, as it came: what a test of the
    /// secrets searches for what must be in none of them.
    given: RefCell<String>,
}

impl Session {
    /// A client that has completed its handshake as the desktop shell and follows `topics`.
    async fn connect(host: &ServiceHost, topics: &[&str]) -> Self {
        let client = host.connect();
        let events = client.take_events().unwrap();
        let session = Self {
            client,
            events,
            asked: Cell::new(0),
            given: RefCell::new(String::new()),
        };
        let hello: HelloResult = session
            .ok(
                method::ENGINE_HELLO,
                json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } }),
            )
            .await;
        assert_eq!(
            hello.capabilities,
            [
                Capability::Settings,
                Capability::Downloads,
                Capability::Queues,
                Capability::Limits,
                Capability::Scheduler,
                Capability::Categories,
                Capability::Browser,
                Capability::Session,
                Capability::Tools,
                Capability::Media,
                Capability::Jobs,
                Capability::Stats,
                Capability::Snapshots
            ]
        );
        if !topics.is_empty() {
            let subscribed: TopicsResult = session
                .ok(method::EVENTS_SUBSCRIBE, json!({ "topics": topics }))
                .await;
            assert_eq!(subscribed.topics.len(), topics.len());
        }
        session
    }

    async fn call(&self, method_name: &str, params: Value) -> ResponseEnvelope {
        let id = self.asked.get() + 1;
        self.asked.set(id);
        let request = RequestEnvelope::new(id, method_name, params);
        let response = tokio::time::timeout(PATIENCE, self.client.request(request))
            .await
            .unwrap_or_else(|_| panic!("{method_name} was not answered"));
        assert_eq!(response.id, id, "{method_name}");
        self.note(&response);
        response
    }

    /// Keeps an answer or an event as the session was given it.
    fn note(&self, message: &impl serde::Serialize) {
        let mut given = self.given.borrow_mut();
        given.push_str(&serde_json::to_string(message).unwrap());
        given.push('\n');
    }

    /// Every answer and every event the session was given so far, each on a line of its own.
    fn given(&self) -> String {
        self.given.borrow().clone()
    }

    /// The answer to a request that has to be taken.
    async fn ok<T: serde::de::DeserializeOwned>(&self, method_name: &str, params: Value) -> T {
        let response = self.call(method_name, params).await;
        assert!(response.ok, "{method_name} was refused: {:?}", response.error);
        serde_json::from_value(response.result.unwrap()).unwrap()
    }

    /// Why a request was refused that has to be.
    async fn refused(&self, method_name: &str, params: Value) -> ErrorBody {
        let response = self.call(method_name, params).await;
        assert!(!response.ok, "{method_name} was taken: {:?}", response.result);
        response.error.unwrap()
    }

    /// Adds one download into the folder of `lab`, with what `more` adds to its options.
    async fn add(&self, lab: &Lab, url: &str, more: Value) -> DownloadSummary {
        self.ok(
            method::DOWNLOADS_ADD,
            json!({ "url": url, "options": lab.options(more) }),
        )
        .await
    }

    async fn get(&self, id: u64) -> DownloadDetail {
        self.ok(method::DOWNLOADS_GET, json!({ "id": id, "history": 200 }))
            .await
    }

    /// Every download on record, in the order in which they were added.
    async fn list(&self) -> Vec<DownloadSummary> {
        let list: ListResult = self.ok(method::DOWNLOADS_LIST, json!({ "length": 500 })).await;
        assert_eq!(list.matching, list.rows.len() as u64);
        list.rows
    }

    /// The state of every download on record, by its number.
    async fn states(&self) -> BTreeMap<u64, DownloadState> {
        self.list()
            .await
            .into_iter()
            .map(|row| (row.id, row.state))
            .collect()
    }

    /// What the session is told next, if it is told anything within `patience`.
    async fn hear_within(&mut self, patience: Duration) -> Option<Heard> {
        let event = tokio::time::timeout(patience, self.events.recv())
            .await
            .ok()
            .flatten()?;
        self.note(&event);
        Some(Heard::of(event))
    }

    /// Everything the session is told up to the first thing of which `enough` says that it is
    /// the last, that one included.
    async fn until(&mut self, what: &str, mut enough: impl FnMut(&Heard) -> bool) -> Vec<Heard> {
        let deadline = Instant::now() + PATIENCE;
        let mut heard = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(next) = self.hear_within(left).await else {
                panic!("waited for {what}, and heard only {heard:#?}");
            };
            let last = enough(&next);
            heard.push(next);
            if last {
                return heard;
            }
        }
    }

    /// Everything the session is told until download `id` is said to be in `state`.
    async fn until_state(&mut self, id: u64, state: DownloadState) -> Vec<Heard> {
        self.until(&format!("download {id} to be {state}"), |heard| {
            heard.says(id, state)
        })
        .await
    }

    /// Everything the session is told until each of these downloads has been said to be in the
    /// state named with it, in whatever order.
    async fn until_each(&mut self, wanted: &[(u64, DownloadState)]) -> Vec<Heard> {
        let mut left: BTreeSet<usize> = (0..wanted.len()).collect();
        self.until(&format!("{wanted:?}"), |heard| {
            left.retain(|index| !heard.says(wanted[*index].0, wanted[*index].1));
            left.is_empty()
        })
        .await
    }

    /// Everything the session is told until each of `ids` has been said to be in `state`.
    async fn until_all(&mut self, ids: &[u64], state: DownloadState) -> Vec<Heard> {
        let mut left: BTreeSet<u64> = ids.iter().copied().collect();
        self.until(&format!("downloads {ids:?} to be {state}"), |heard| {
            if let Heard::Updated(row) = heard
                && row.state == state
            {
                left.remove(&row.id);
            }
            left.is_empty()
        })
        .await
    }

    /// What the session has been told and has not read yet.
    fn told_so_far(&mut self) -> Vec<Heard> {
        let events: Vec<EventEnvelope> = std::iter::from_fn(|| self.events.try_recv().ok()).collect();
        events
            .into_iter()
            .map(|event| {
                self.note(&event);
                Heard::of(event)
            })
            .collect()
    }

    /// What the session is told in the time that is given.
    async fn hear_for(&mut self, time: Duration) -> Vec<Heard> {
        let deadline = Instant::now() + time;
        let mut heard = Vec::new();
        while let Some(next) = self
            .hear_within(deadline.saturating_duration_since(Instant::now()))
            .await
        {
            heard.push(next);
        }
        heard
    }
}

/// Waits until `happened` says so. What it looks at changes on other threads.
async fn eventually(what: &str, mut happened: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !happened() {
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A server that has `content` under every path, and sends it as fast as it can.
fn server(content: Content) -> TestServer {
    let file = FileResource::new(content);
    TestServer::start(move |request| file.respond(request))
}

/// A server that has `content` under every path, and sends [`SLOW`] bytes a second on each
/// connection.
fn slow_server(content: Content) -> TestServer {
    let file = FileResource::new(content);
    TestServer::start_with(
        Options::new().limits(Limits::none().per_connection(SLOW)),
        move |request| file.respond(request),
    )
}

/// The requests a server received for `path`, in order.
fn requests_for(server: &TestServer, path: &str) -> Vec<Request> {
    server
        .requests()
        .into_iter()
        .filter(|request| request.path() == path)
        .collect()
}

/// Whether a piece of the file at `path` has arrived whole at whoever asks for it: a connection
/// that asked for a piece of it has asked for another, which it does when the first is there.
/// The bytes a server has sent do not say that of one file among several.
fn a_piece_has_arrived(server: &TestServer, path: &str) -> bool {
    let mut asked_on = BTreeSet::new();
    requests_for(server, path)
        .iter()
        .any(|request| !asked_on.insert(request.connection))
}

fn assert_file_is(path: &Path, content: Content) {
    assert_eq!(
        std::fs::metadata(path).map(|metadata| metadata.len()).ok(),
        Some(content.len()),
        "{} has not the length of the file the server has",
        path.display()
    );
    assert_eq!(
        sha256_of_file(path).unwrap(),
        content.sha256(),
        "{} is not the file the server has",
        path.display()
    );
}

/// The digest of `content` as a request writes one.
fn digest_of(content: Content) -> String {
    format!("sha-256:{}", content.sha256_hex())
}

/// The numbers of the downloads a command was taken for, and for each it was refused for the
/// code of the refusal.
fn taken_and_refused(result: &IdsResult) -> (Vec<u64>, Vec<(u64, ErrorCode)>) {
    let refused = result
        .refused
        .iter()
        .map(|refused| (refused.id, refused.error.code))
        .collect();
    (result.accepted.clone(), refused)
}

fn now_in_milliseconds() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    u64::try_from(since.as_millis()).unwrap()
}

/// The rows of a batch whose every address was added.
fn all_added(batch: &AddBatchResult) -> Vec<DownloadSummary> {
    batch
        .items
        .iter()
        .map(|item| match item {
            BatchItem::Added { download } => (**download).clone(),
            other => panic!("an address was not added: {other:?}"),
        })
        .collect()
}

/// The names a list by name says, in its order, with what `more` adds to the request.
async fn names_in_order(session: &Session, more: Value) -> Vec<String> {
    let mut params = json!({ "sort": "name", "order": "ascending", "length": 10 });
    params
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    let list: ListResult = session.ok(method::DOWNLOADS_LIST, params).await;
    list.rows
        .into_iter()
        .map(|row| row.file_name.unwrap_or_default())
        .collect()
}

#[test]
fn a_download_without_a_name_is_called_sorted_and_found_by_the_name_its_address_gives_it() {
    let content = Content::new(9117, 3 * KIB);
    // A server that names its file itself, whatever the address says.
    let mut named = FileResource::new(content);
    named.content_disposition = Some("attachment; filename=\"Annual Report.pdf\"".to_owned());
    let naming = TestServer::start(move |request| named.respond(request));
    let plain = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let paused = json!({ "start_paused": true });
        // Nobody names these files. Each is called by what its address ends with, read as a
        // name: with the percent-encoding undone, and without what no file can be called.
        let zebra = session
            .add(&lab, &plain.url("/pub/Zebra.iso"), paused.clone())
            .await;
        let holiday = session
            .add(
                &lab,
                &plain.url("/My%20Holiday%20%C3%84.jpg?size=large"),
                paused.clone(),
            )
            .await;
        let from_a_script = session
            .add(&lab, &naming.url("/get.php?id=7"), paused.clone())
            .await;
        // The user names this one.
        let chosen = session
            .add(
                &lab,
                &plain.url("/zzz.bin"),
                json!({ "start_paused": true, "file_name": "Beta.bin" }),
            )
            .await;
        assert_eq!(
            [&zebra, &holiday, &from_a_script, &chosen].map(|row| row.file_name.as_deref()),
            [
                Some("Zebra.iso"),
                Some("My Holiday \u{c4}.jpg"),
                Some("get.php"),
                Some("Beta.bin")
            ]
        );
        // The events say the same as the answers did.
        let told = session.hear_for(Duration::from_millis(300)).await;
        assert_eq!(
            told,
            [&zebra, &holiday, &from_a_script, &chosen].map(|row| Heard::Added(row.clone()))
        );

        // A list by name has them in the order of those names, in either case of a letter.
        assert_eq!(
            names_in_order(&session, json!({})).await,
            ["Beta.bin", "get.php", "My Holiday \u{c4}.jpg", "Zebra.iso"]
        );
        // A text finds a download by that name, also where its address writes the name in
        // another way, and finds no download by a name it is not called by.
        assert_eq!(
            names_in_order(&session, json!({ "text": "my holiday \u{e4}" })).await,
            ["My Holiday \u{c4}.jpg"]
        );
        assert_eq!(
            names_in_order(&session, json!({ "text": "ZEBRA" })).await,
            ["Zebra.iso"]
        );

        // The user's name taken away: the download is called by its address again, and listed so.
        let cleared: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": chosen.id, "clear": ["file_name"] }),
            )
            .await;
        assert_eq!(cleared.file_name.as_deref(), Some("zzz.bin"));
        assert_eq!(
            names_in_order(&session, json!({})).await,
            ["get.php", "My Holiday \u{c4}.jpg", "Zebra.iso", "zzz.bin"]
        );
        // And given a name: that one is its name.
        let given: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": zebra.id, "file_name": "Aardvark.iso" }),
            )
            .await;
        assert_eq!(given.file_name.as_deref(), Some("Aardvark.iso"));
        assert_eq!(
            names_in_order(&session, json!({})).await,
            ["Aardvark.iso", "get.php", "My Holiday \u{c4}.jpg", "zzz.bin"]
        );
        session.told_so_far();

        // A download that starts is given the name of its file by its first answer. The name
        // its address gave it was nobody's choice: the server's own name for the file takes
        // its place, on the disk and in the lists.
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [from_a_script.id] }))
            .await;
        session
            .until_state(from_a_script.id, DownloadState::Completed)
            .await;
        assert_file_is(&lab.downloads().join("Annual Report.pdf"), content);
        assert_eq!(
            names_in_order(&session, json!({})).await,
            [
                "Aardvark.iso",
                "Annual Report.pdf",
                "My Holiday \u{c4}.jpg",
                "zzz.bin"
            ]
        );
        // And a download nobody named, whose server names nothing either, keeps the name its
        // address gave it: that is the name its file gets.
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [holiday.id] }))
            .await;
        session.until_state(holiday.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("My Holiday \u{c4}.jpg"), content);
        assert_eq!(lab.files(), ["Annual Report.pdf", "My Holiday \u{c4}.jpg"]);
    });
    host.shutdown();
}

#[test]
fn a_download_that_is_added_runs_to_its_end_and_its_file_is_the_servers() {
    let content = Content::new(9001, 300 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let url = server.url("/files/report.pdf?token=abc");
        let before = now_in_milliseconds();

        let added = session.add(&lab, &url, json!({})).await;

        // The row as it was put on record: of the file nothing is known yet, and the download
        // is called by what its address ends with (docs/roadmap.md, D89).
        assert_eq!(
            added,
            DownloadSummary {
                id: 1,
                url: url.clone(),
                file_name: Some("report.pdf".to_owned()),
                folder: lab.folder(),
                state: DownloadState::Queued,
                total_size: None,
                downloaded_size: 0,
                content_type: None,
                priority: Priority::Normal,
                error: None,
                attention: None,
                range_support: RangeSupport::Unknown,
                integrity: IntegrityLevel::Pending,
                added_at: added.added_at,
                completed_at: None,
                next_retry_at: None,
                // In the default queue, first in it: the first download of this record.
                queue: Some(1),
                queue_position: Some(0),
                held_by_queue: None,
                // Among the Documents, by its ending (Phase 6, subphase 6E).
                category: Some(1),
                speed_limit: None,
                origin: None,
                media: None,
            }
        );
        assert!(added.added_at >= before && added.added_at <= now_in_milliseconds());

        // What follows is told in the order in which it happened: the download as it was
        // added, and then each state it entered.
        let heard = session.until_state(1, DownloadState::Completed).await;
        assert_eq!(heard[0], Heard::Added(added.clone()));
        assert_eq!(
            states_of(&heard, 1),
            [
                DownloadState::Connecting,
                DownloadState::Downloading,
                DownloadState::Verifying,
                DownloadState::Completed,
            ]
        );
        assert!(heard.iter().all(|event| event.row().is_some()), "{heard:#?}");
        let done = last_row(&heard);
        assert_eq!(
            done,
            DownloadSummary {
                file_name: Some("report.pdf".to_owned()),
                state: DownloadState::Completed,
                total_size: Some(content.len()),
                downloaded_size: content.len(),
                content_type: Some("application/octet-stream".to_owned()),
                range_support: RangeSupport::Yes,
                integrity: IntegrityLevel::SizeVerified,
                completed_at: done.completed_at,
                ..added.clone()
            }
        );
        // The moment it ended is noted in milliseconds, as the moment it was added is.
        assert!(
            done.completed_at
                .is_some_and(|at| at >= added.added_at && at <= now_in_milliseconds()),
            "added at {}, completed at {:?}",
            added.added_at,
            done.completed_at
        );

        // The file is the server's, under the name the address gave it, and nothing else is
        // left in the folder.
        assert_file_is(&lab.downloads().join("report.pdf"), content);
        assert_eq!(lab.files(), ["report.pdf"]);
        server.assert_downloads_only();

        // Everything that is on record of it.
        let detail = session.get(1).await;
        assert_eq!(detail.download, done);
        assert_eq!(
            detail.parts,
            [FilePart {
                start: 0,
                length: content.len()
            }]
        );
        let history: Vec<(HistoryKind, Option<DownloadState>)> = detail
            .history
            .iter()
            .map(|entry| (entry.kind, entry.state))
            .collect();
        assert_eq!(
            history,
            [
                (HistoryKind::Added, None),
                (HistoryKind::State, Some(DownloadState::Connecting)),
                (HistoryKind::State, Some(DownloadState::Downloading)),
                (HistoryKind::Verified, None),
                (HistoryKind::State, Some(DownloadState::Verifying)),
                (HistoryKind::State, Some(DownloadState::Completed)),
            ]
        );
        assert!(detail.history.windows(2).all(|pair| pair[0].at <= pair[1].at));
        // What the check of the whole file came to, in full: the size was all there was to
        // check, and it is noted in the same write that says the file is being finished.
        let checked = detail.history[3];
        assert_eq!(
            checked,
            HistoryEntry {
                at: detail.history[4].at,
                kind: HistoryKind::Verified,
                state: None,
                error: None,
                attention: None,
                answer: None,
                integrity: Some(IntegrityLevel::SizeVerified),
                bytes: None,
                note: None,
            }
        );
        // The address the file came from is on record without its query: that it had one is
        // all that is said of it.
        assert_eq!(
            detail.final_url,
            Some(format!("{}?\u{2026}", server.url("/files/report.pdf")))
        );
        assert_eq!(
            (
                detail.partial_path,
                detail.error_detail,
                detail.referrer,
                detail.max_connections
            ),
            (None, None, None, None)
        );
        assert_eq!(
            (detail.conflict_policy, detail.size_cap, detail.reference_digest),
            (ConflictPolicy::Ask, None, None)
        );
        // No digest was asked for, and the file was not read a second time for one.
        assert_eq!(detail.computed_digest, None);
        assert_eq!(
            (detail.generation, detail.retry_count, detail.private_allowed),
            (0, 0, false)
        );

        // And in a list.
        assert_eq!(session.list().await, [done]);
        // One that is not on record.
        let error = session.refused(method::DOWNLOADS_GET, json!({ "id": 2 })).await;
        assert_eq!(error, ErrorBody::not_found(2));
    });
    host.shutdown();
}

#[test]
fn what_a_download_is_given_is_what_it_is_held_to() {
    let content = Content::new(9002, 200 * KIB);
    let other = Content::new(9003, 200 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;

        // A name, a digest, a referrer and a limit on its connections.
        let named = session
            .add(
                &lab,
                &server.url("/get?id=7"),
                json!({
                    "file_name": "../Quarterly: report?.pdf",
                    "digest": digest_of(content),
                    "referrer": "https://pages.example/list?session=9",
                    "max_connections": 2,
                    "priority": "high",
                }),
            )
            .await;
        // The name is one a file can have, in the folder and nowhere else.
        assert_eq!(named.file_name.as_deref(), Some("Quarterly_ report_.pdf"));
        assert_eq!(named.priority, Priority::High);
        let done = last_row(&session.until_state(named.id, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("Quarterly_ report_.pdf"), content);
        let detail = session.get(named.id).await;
        let reference = detail.reference_digest.unwrap();
        assert_eq!(
            (reference.digest.as_str(), reference.origin),
            (digest_of(content).as_str(), DigestOrigin::User)
        );
        assert_eq!(detail.computed_digest, Some(digest_of(content)));
        assert_eq!(detail.max_connections, Some(2));
        assert_eq!(
            detail.referrer.as_deref(),
            Some("https://pages.example/list?session=9")
        );
        // The referrer is on record, and was sent to nobody: the server did not ask for it.
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request.header("referer").is_none())
        );

        // A digest the file does not have: the file is not given its name, and the download
        // waits for the user, who may fetch it again or keep it all the same (since step 6;
        // until then it ended as failed).
        let wrong = session
            .add(
                &lab,
                &server.url("/wrong.bin"),
                json!({ "digest": digest_of(other) }),
            )
            .await;
        let waiting = last_row(&session.until_state(wrong.id, DownloadState::NeedsAttention).await);
        assert_eq!(
            (waiting.error, waiting.attention, waiting.integrity),
            (
                Some(ErrorCode::HashMismatch),
                Some(AttentionKind::DigestMismatch),
                IntegrityLevel::Mismatch
            )
        );
        assert!(!lab.downloads().join("wrong.bin").exists());

        // A cap the file is beyond.
        let capped = session
            .add(&lab, &server.url("/capped.bin"), json!({ "size_cap": 1_000 }))
            .await;
        let failed = last_row(&session.until_state(capped.id, DownloadState::Failed).await);
        assert_eq!(failed.error, Some(ErrorCode::SizeLimit));
        assert_eq!(session.get(capped.id).await.size_cap, Some(1_000));
        assert!(!lab.downloads().join("capped.bin").exists());

        // A referrer that is no address of a page is left out: it is not on record.
        let odd = session
            .add(
                &lab,
                &server.url("/odd.bin"),
                json!({ "referrer": "about:blank" }),
            )
            .await;
        session.until_state(odd.id, DownloadState::Completed).await;
        assert_eq!(session.get(odd.id).await.referrer, None);
        assert_file_is(&lab.downloads().join("odd.bin"), content);
    });
    host.shutdown();
}

#[test]
fn no_more_downloads_are_at_work_than_the_mode_allows() {
    // A file takes a little over half a second: three requests, a quarter of a second apart.
    let content = Content::new(9010, 160 * KIB);
    for (mode, ceiling, count) in [
        ("economy", 1_usize, 4_usize),
        ("balanced", 3, 12),
        ("performance", 5, 12),
    ] {
        let server = slow_server(content);
        let lab = Lab::new();
        let host = lab.start();

        run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            let changed: ModeChanged = session.ok(method::ENGINE_SET_MODE, json!({ "mode": mode })).await;
            assert_eq!(changed.mode.as_str(), mode);

            let urls: Vec<String> = (0..count)
                .map(|number| server.url(&format!("/file-{number:02}.bin")))
                .collect();
            let batch: AddBatchResult = session
                .ok(
                    method::DOWNLOADS_ADD_BATCH,
                    json!({ "urls": urls, "options": lab.options(json!({ "max_connections": 1 })) }),
                )
                .await;
            let ids: Vec<u64> = all_added(&batch).iter().map(|row| row.id).collect();
            assert_eq!(ids, (1..=u64::try_from(count).unwrap()).collect::<Vec<_>>());

            let heard = session.until_all(&ids, DownloadState::Completed).await;

            // By what was told: as many at work as the mode allows, and never one more.
            let (most, order) = places_given(&heard);
            assert_eq!(most, ceiling, "{mode}");
            // Places went in the order of asking. Downloads that are given places at the same
            // moment say so in any order, and no download was overtaken by more than those.
            for (position, id) in order.iter().enumerate() {
                let asked = ids.iter().position(|known| known == id).unwrap();
                assert!(position.abs_diff(asked) < ceiling, "{mode}: {order:?}");
            }
            // By what the server saw: as many files were being asked for at once, and no more.
            assert_eq!(most_asked_for_at_once(&server.requests()), ceiling, "{mode}");

            for number in 0..count {
                assert_file_is(&lab.downloads().join(format!("file-{number:02}.bin")), content);
            }
            assert_eq!(lab.files().len(), count);
        });
        host.shutdown();
    }
}

#[test]
fn forty_downloads_that_are_added_at_once_do_not_start_at_once() {
    let content = Content::new(9020, 24 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let urls: Vec<String> = (0..40)
            .map(|number| server.url(&format!("/small-{number:02}.bin")))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({})) }),
            )
            .await;
        let rows = all_added(&batch);
        assert!(rows.iter().all(|row| row.state == DownloadState::Queued));
        let ids: Vec<u64> = rows.iter().map(|row| row.id).collect();

        let heard = session.until_all(&ids, DownloadState::Completed).await;

        // Balanced: three at a time, however many wait.
        let (most, _) = places_given(&heard);
        assert!((1..=3).contains(&most), "{most} downloads were at work at once");
        // Every one of them was told of as added, once, before anything else of it.
        for id in &ids {
            let told: Vec<&Heard> = heard
                .iter()
                .filter(|event| event.row().is_some_and(|row| row.id == *id))
                .collect();
            assert!(matches!(told[0], Heard::Added(_)), "{id}: {told:#?}");
            assert_eq!(
                told.iter()
                    .filter(|event| matches!(event, Heard::Added(_)))
                    .count(),
                1
            );
        }
        for number in 0..40 {
            assert_file_is(&lab.downloads().join(format!("small-{number:02}.bin")), content);
        }
        let rows = session.list().await;
        assert_eq!(rows.len(), 40);
        assert!(rows.iter().all(|row| row.state == DownloadState::Completed));
    });
    host.shutdown();
}

#[test]
fn a_change_of_mode_takes_no_place_away_and_gives_the_new_places_at_once() {
    // A file takes a second and a quarter.
    let content = Content::new(9030, 320 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads", "settings"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Balanced));
        // The queues among the capabilities since Phase 6, subphase 6B, the limits since 6C,
        // the scheduler since 6D and the categories since 6E; the browser's bridge since
        // Phase 7, subphase 7D; the session and the tools since Phase 8, subphases 8B and 8C;
        // the jobs of the media manager since Phase 9, subphase 9B.
        assert_eq!(
            info.capabilities,
            [
                Capability::Settings,
                Capability::Downloads,
                Capability::Queues,
                Capability::Limits,
                Capability::Scheduler,
                Capability::Categories,
                Capability::Browser,
                Capability::Session,
                Capability::Tools,
                Capability::Media,
                Capability::Jobs,
                Capability::Stats,
                Capability::Snapshots
            ]
        );
        assert_eq!(info.speed_limit, None);

        let changed: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "performance" }))
            .await;
        assert_eq!(changed.mode, ResourceMode::Performance);
        let urls: Vec<String> = (1..=8)
            .map(|number| server.url(&format!("/file-{number}.bin")))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({ "max_connections": 1 })) }),
            )
            .await;
        assert_eq!(all_added(&batch).len(), 8);

        // Performance: five have places, three wait.
        let mut fetching = BTreeSet::new();
        let mut heard = session
            .until("five downloads to be fetching", |heard| {
                if let Heard::Updated(row) = heard
                    && row.state == DownloadState::Downloading
                {
                    fetching.insert(row.id);
                }
                fetching.len() == 5
            })
            .await;
        assert_eq!(heard[0], Heard::Mode(ResourceMode::Performance));
        assert_eq!(fetching, BTreeSet::from([1, 2, 3, 4, 5]));

        // Economy has one place. None of the five loses the place it has.
        let changed: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        assert_eq!(changed.mode, ResourceMode::Economy);
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Economy));
        // The mode it is in already: taken, and nobody is told.
        let again: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        assert_eq!(again.mode, ResourceMode::Economy);

        heard.extend(session.until_state(6, DownloadState::Connecting).await);
        let sixth_began = heard
            .iter()
            .position(|event| event.says(6, DownloadState::Connecting))
            .unwrap();
        for id in 1..=5 {
            // Each of the five went on to its end, and never back to the line or to rest.
            let states = states_of(&heard, id);
            assert!(
                states
                    .iter()
                    .all(|state| has_a_place(*state) || *state == DownloadState::Completed),
                "download {id}: {states:?}"
            );
            // And the sixth was given a place only when all five had ended.
            assert!(
                heard[..sixth_began]
                    .iter()
                    .any(|event| event.says(id, DownloadState::Completed)),
                "download {id} was at work when the sixth was given a place"
            );
        }
        assert_eq!(
            heard
                .iter()
                .filter(|event| matches!(event, Heard::Mode(_)))
                .collect::<Vec<_>>(),
            [
                &Heard::Mode(ResourceMode::Performance),
                &Heard::Mode(ResourceMode::Economy)
            ]
        );

        // Performance again, while the sixth is at work: the two that wait are given places
        // at once.
        let changed: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "performance" }))
            .await;
        assert_eq!(changed.mode, ResourceMode::Performance);
        let heard = session.until_all(&[6, 7, 8], DownloadState::Completed).await;
        let sixth_ended = heard
            .iter()
            .position(|event| event.says(6, DownloadState::Completed))
            .unwrap();
        for id in [7, 8] {
            assert!(
                heard[..sixth_ended]
                    .iter()
                    .any(|event| event.says(id, DownloadState::Downloading)),
                "download {id} waited for the sixth to end"
            );
        }

        for number in 1..=8 {
            assert_file_is(&lab.downloads().join(format!("file-{number}.bin")), content);
        }
    });
    host.shutdown();
}

#[test]
fn places_are_given_by_priority_and_then_in_the_order_of_asking() {
    // The first download holds the one place of the Economy mode for two seconds.
    let slow = Content::new(9040, 512 * KIB);
    let quick = Content::new(9041, 16 * KIB);
    let holder = slow_server(slow);
    let files = server(quick);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let first = session.add(&lab, &holder.url("/holder.bin"), json!({})).await;
        session.until_state(first.id, DownloadState::Downloading).await;

        let low = session
            .add(&lab, &files.url("/low.bin"), json!({ "priority": "low" }))
            .await;
        let normal = session.add(&lab, &files.url("/normal.bin"), json!({})).await;
        let high = session
            .add(&lab, &files.url("/high.bin"), json!({ "priority": "high" }))
            .await;
        let second_normal = session.add(&lab, &files.url("/normal-2.bin"), json!({})).await;
        let second_low = session
            .add(&lab, &files.url("/low-2.bin"), json!({ "priority": "low" }))
            .await;
        assert_eq!(
            [low.priority, normal.priority, high.priority, second_low.priority],
            [Priority::Low, Priority::Normal, Priority::High, Priority::Low]
        );
        // All five wait: the place is taken.
        let states = session.states().await;
        assert_eq!(states[&first.id], DownloadState::Downloading);
        assert!(
            states
                .iter()
                .all(|(id, state)| *id == first.id || *state == DownloadState::Queued),
            "{states:?}"
        );

        // The one that asked first is given the highest priority while it waits. It stands
        // among those of that priority where its asking puts it: before the one that was high
        // all along and asked after it.
        let raised: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": low.id, "priority": "high" }),
            )
            .await;
        assert_eq!(
            (raised.priority, raised.state),
            (Priority::High, DownloadState::Queued)
        );

        let everyone = [
            first.id,
            low.id,
            normal.id,
            high.id,
            second_normal.id,
            second_low.id,
        ];
        let heard = session.until_all(&everyone, DownloadState::Completed).await;
        let (most, order) = places_given(&heard);
        assert_eq!(most, 1);
        assert_eq!(
            order,
            [
                first.id,
                low.id,
                high.id,
                normal.id,
                second_normal.id,
                second_low.id
            ]
        );
        assert_file_is(&lab.downloads().join("holder.bin"), slow);
        for name in ["low.bin", "normal.bin", "high.bin", "normal-2.bin", "low-2.bin"] {
            assert_file_is(&lab.downloads().join(name), quick);
        }
    });
    host.shutdown();
}

#[test]
fn a_download_is_paused_resumed_stopped_and_started_and_its_file_is_whole_in_the_end() {
    // Two seconds for each file.
    let content = Content::new(9050, 512 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // One place: the second download waits in the line.
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let first = session.add(&lab, &server.url("/first.bin"), json!({})).await;
        let second = session.add(&lab, &server.url("/second.bin"), json!({})).await;
        assert_eq!((first.id, second.id), (1, 2));
        session.until_state(1, DownloadState::Downloading).await;
        assert_eq!(
            session.states().await,
            BTreeMap::from([(1, DownloadState::Downloading), (2, DownloadState::Queued)])
        );
        eventually("two pieces of the first file to arrive", || {
            server.bytes_served() >= 2 * SPAN
        })
        .await;

        // Pause: the one at work, the one in the line, one that is not on record, and the
        // first once more.
        let paused: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [1, 2, 99, 1] }))
            .await;
        assert_eq!(
            taken_and_refused(&paused),
            (vec![1, 2], vec![(99, ErrorCode::NotFound)])
        );
        assert_eq!(paused.refused[0].error, ErrorBody::not_found(99));
        let heard = session.until_all(&[1, 2], DownloadState::Paused).await;
        // Each went from where it was to its rest, the second without ever having had a place.
        assert!(
            states_of(&heard, 1)
                .iter()
                .all(|state| matches!(state, DownloadState::Downloading | DownloadState::Paused))
        );
        assert_eq!(states_of(&heard, 2), [DownloadState::Paused]);
        // The place is free, and nobody waits for it: nothing more happens.
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);

        // What the first holds is on record, with its partial file.
        let detail = session.get(1).await;
        let held = detail.download.downloaded_size;
        assert!((SPAN..content.len()).contains(&held), "{held} bytes are held");
        assert_eq!(
            detail.parts,
            [FilePart {
                start: 0,
                length: held
            }]
        );
        let partial = PathBuf::from(detail.partial_path.unwrap());
        assert!(partial.is_file());
        assert_eq!(partial.parent(), Some(lab.downloads().as_path()));
        assert_eq!(partial.extension().unwrap(), "dlmpart");
        assert_eq!(lab.files(), [partial.file_name().unwrap().to_str().unwrap()]);

        // Paused once more: taken, and nothing is done.
        let again: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [1, 2] }))
            .await;
        assert_eq!(taken_and_refused(&again), (vec![1, 2], vec![]));
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // Resumed, the first waits for its place, has it at once, and goes on.
        let resumed: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [1] })).await;
        assert_eq!(taken_and_refused(&resumed), (vec![1], vec![]));
        let heard = session.until_state(1, DownloadState::Downloading).await;
        assert_eq!(
            states_of(&heard, 1),
            [
                DownloadState::Queued,
                DownloadState::Connecting,
                DownloadState::Downloading
            ]
        );

        // Stopped: the one at work, and the one that is paused.
        let stopped: IdsResult = session.ok(method::DOWNLOADS_STOP, json!({ "ids": [1, 2] })).await;
        assert_eq!(taken_and_refused(&stopped), (vec![1, 2], vec![]));
        session.until_all(&[1, 2], DownloadState::Stopped).await;
        // Resuming is for what was paused, and pausing for what runs or is to run.
        for method_name in [method::DOWNLOADS_RESUME, method::DOWNLOADS_PAUSE] {
            let refused: IdsResult = session.ok(method_name, json!({ "ids": [1, 2] })).await;
            assert_eq!(
                taken_and_refused(&refused),
                (vec![], vec![(1, ErrorCode::Conflict), (2, ErrorCode::Conflict)]),
                "{method_name}"
            );
            assert_eq!(
                refused.refused[0].error,
                ErrorBody::conflict("download 1 is stopped")
            );
        }
        // Stopped once more: taken, and nothing is done.
        let again: IdsResult = session.ok(method::DOWNLOADS_STOP, json!({ "ids": [2] })).await;
        assert_eq!(taken_and_refused(&again), (vec![2], vec![]));
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // Started by name, both: the second asked first this time, and has the place first.
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [2, 1] }))
            .await;
        assert_eq!(taken_and_refused(&started), (vec![2, 1], vec![]));
        let heard = session.until_all(&[1, 2], DownloadState::Completed).await;
        let (most, order) = places_given(&heard);
        assert_eq!((most, order), (1, vec![2, 1]));

        assert_file_is(&lab.downloads().join("first.bin"), content);
        assert_file_is(&lab.downloads().join("second.bin"), content);
        assert_eq!(lab.files(), ["first.bin", "second.bin"]);
        // The first went on from what it held each time: after its first request, none asked
        // for the beginning of the file again.
        let asked: Vec<u64> = requests_for(&server, "/first.bin")
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert_eq!(asked[0], 0);
        assert!(asked[1..].iter().all(|from| *from >= SPAN), "{asked:?}");
        assert!(asked.windows(2).all(|pair| pair[0] <= pair[1]), "{asked:?}");

        // Everything that happened to it is in its history, in order: every change of state,
        // that it was taken up again with what it held, both times, and what the check of the
        // whole file came to.
        let history = session.get(1).await.history;
        let told: Vec<(HistoryKind, Option<DownloadState>)> =
            history.iter().map(|entry| (entry.kind, entry.state)).collect();
        assert_eq!(
            told,
            [
                (HistoryKind::Added, None),
                (HistoryKind::State, Some(DownloadState::Connecting)),
                (HistoryKind::State, Some(DownloadState::Downloading)),
                (HistoryKind::State, Some(DownloadState::Paused)),
                (HistoryKind::State, Some(DownloadState::Queued)),
                (HistoryKind::State, Some(DownloadState::Connecting)),
                (HistoryKind::TakenUp, None),
                (HistoryKind::State, Some(DownloadState::Downloading)),
                (HistoryKind::State, Some(DownloadState::Stopped)),
                (HistoryKind::State, Some(DownloadState::Queued)),
                (HistoryKind::State, Some(DownloadState::Connecting)),
                (HistoryKind::TakenUp, None),
                (HistoryKind::State, Some(DownloadState::Downloading)),
                (HistoryKind::Verified, None),
                (HistoryKind::State, Some(DownloadState::Verifying)),
                (HistoryKind::State, Some(DownloadState::Completed)),
            ]
        );
        // After the pause it went on with what it held then, and after the stop with no less.
        let taken_up: Vec<Option<u64>> = history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::TakenUp)
            .map(|entry| entry.bytes)
            .collect();
        assert_eq!(taken_up[0], Some(held));
        assert!(
            taken_up[1].is_some_and(|bytes| (held..content.len()).contains(&bytes)),
            "{taken_up:?}"
        );
        // No digest was given to compare with: the size is what was checked.
        let checked: Vec<Option<IntegrityLevel>> = history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::Verified)
            .map(|entry| entry.integrity)
            .collect();
        assert_eq!(checked, [Some(IntegrityLevel::SizeVerified)]);
        // Each entry says what its kind has to say, and nothing else.
        assert!(history.iter().all(|entry| {
            (entry.kind == HistoryKind::TakenUp) == entry.bytes.is_some()
                && (entry.kind == HistoryKind::Verified) == entry.integrity.is_some()
                && entry.answer.is_none()
        }));

        // A download that is complete takes none of the four.
        for method_name in [
            method::DOWNLOADS_START,
            method::DOWNLOADS_PAUSE,
            method::DOWNLOADS_RESUME,
            method::DOWNLOADS_STOP,
        ] {
            let refused: IdsResult = session.ok(method_name, json!({ "ids": [1] })).await;
            assert_eq!(refused.accepted, Vec::<u64>::new(), "{method_name}");
            assert_eq!(
                refused.refused[0].error,
                ErrorBody::conflict("download 1 is complete"),
                "{method_name}"
            );
        }
        // A command without a download, or with one too many, is no command.
        for ids in [json!([]), json!((1..=1001).collect::<Vec<u64>>())] {
            let error = session
                .refused(method::DOWNLOADS_PAUSE, json!({ "ids": ids }))
                .await;
            assert_eq!(error.code, ErrorCode::BadRequest);
        }
    });
    host.shutdown();
}

#[test]
fn a_command_that_follows_the_end_of_a_download_at_once_finds_it_ended() {
    // A download is on record as paused or stopped a moment before its place is free. A client
    // that hears of the state and asks for the next thing at once is in that moment.
    let content = Content::new(9051, 1024 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session
            .add(&lab, &server.url("/back-and-forth.bin"), json!({}))
            .await;
        let id = added.id;
        session.until_state(id, DownloadState::Downloading).await;

        for round in 0..10 {
            let _: IdsResult = session.ok(method::DOWNLOADS_PAUSE, json!({ "ids": [id] })).await;
            session.until_state(id, DownloadState::Paused).await;
            // Resumed the moment it is said to be paused: taken, and it runs again.
            let resumed: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [id] })).await;
            assert_eq!(taken_and_refused(&resumed), (vec![id], vec![]), "round {round}");
            let heard = session.until_state(id, DownloadState::Downloading).await;
            assert_eq!(
                states_of(&heard, id),
                [
                    DownloadState::Queued,
                    DownloadState::Connecting,
                    DownloadState::Downloading
                ],
                "round {round}"
            );

            let _: IdsResult = session.ok(method::DOWNLOADS_STOP, json!({ "ids": [id] })).await;
            session.until_state(id, DownloadState::Stopped).await;
            // Resumed the moment it is said to be stopped: refused, as a stopped download is.
            let resumed: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [id] })).await;
            assert_eq!(
                taken_and_refused(&resumed),
                (vec![], vec![(id, ErrorCode::Conflict)]),
                "round {round}"
            );
            // Its priority changed in the same moment: it is not a download at work any more.
            let _: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_UPDATE,
                    json!({ "id": id, "conflict_policy": "overwrite" }),
                )
                .await;
            // And started: taken, and it runs again.
            let started: IdsResult = session.ok(method::DOWNLOADS_START, json!({ "ids": [id] })).await;
            assert_eq!(taken_and_refused(&started), (vec![id], vec![]), "round {round}");
            session.until_state(id, DownloadState::Downloading).await;
        }

        session.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("back-and-forth.bin"), content);
        assert_eq!(lab.files(), ["back-and-forth.bin"]);
    });
    host.shutdown();
}

#[test]
fn removing_a_download_takes_its_record_and_its_partial_file_and_leaves_the_file_it_completed() {
    let content = Content::new(9060, 384 * KIB);
    let slow = slow_server(content);
    let quick = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // One that is complete, one that is paused with part of its file, and one that never
        // began.
        let complete = session.add(&lab, &quick.url("/done.bin"), json!({})).await;
        let complete = last_row(&session.until_state(complete.id, DownloadState::Completed).await);
        let partly = session.add(&lab, &slow.url("/part.bin"), json!({})).await;
        session.until_state(partly.id, DownloadState::Downloading).await;
        eventually("a piece of the file to arrive", || slow.bytes_served() >= SPAN).await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [partly.id] }))
            .await;
        let partly = last_row(&session.until_state(partly.id, DownloadState::Paused).await);
        let never = session
            .add(&lab, &slow.url("/never.bin"), json!({ "start_paused": true }))
            .await;
        assert_eq!(never.state, DownloadState::Paused);
        assert_eq!(
            session.hear_for(Duration::from_millis(100)).await,
            [Heard::Added(never.clone())]
        );
        let files = lab.files();
        assert_eq!(files.len(), 2, "{files:?}");
        assert!(files.iter().any(|name| name.ends_with(".dlmpart")), "{files:?}");

        // `delete_file` has to be said, either way.
        let error = session
            .refused(method::DOWNLOADS_REMOVE, json!({ "ids": [complete.id] }))
            .await;
        assert_eq!(error.code, ErrorCode::BadRequest);

        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [complete.id, partly.id, never.id, 99], "delete_file": false }),
            )
            .await;
        assert_eq!(
            taken_and_refused(&removed),
            (
                vec![complete.id, partly.id, never.id],
                vec![(99, ErrorCode::NotFound)]
            )
        );
        // Each is told of as removed, with the row it had.
        let heard = session.hear_for(Duration::from_millis(300)).await;
        assert_eq!(
            heard,
            [
                Heard::Removed(complete.clone()),
                Heard::Removed(partly.clone()),
                Heard::Removed(never.clone())
            ]
        );

        // The partial file went with its record. The file that was completed is the user's,
        // and is where it was.
        assert_eq!(lab.files(), ["done.bin"]);
        assert_file_is(&lab.downloads().join("done.bin"), content);
        assert_eq!(session.list().await, []);
        for id in [complete.id, partly.id, never.id] {
            let error = session.refused(method::DOWNLOADS_GET, json!({ "id": id })).await;
            assert_eq!(error, ErrorBody::not_found(id));
            let started: IdsResult = session.ok(method::DOWNLOADS_START, json!({ "ids": [id] })).await;
            assert_eq!(
                taken_and_refused(&started),
                (vec![], vec![(id, ErrorCode::NotFound)])
            );
        }

        // The number of a download that was removed is not given to the next one: whoever
        // still names it finds nothing, and never another download.
        let next = session.add(&lab, &quick.url("/next.bin"), json!({})).await;
        assert_eq!(next.id, never.id + 1);
        session.until_state(next.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("next.bin"), content);
    });
    host.shutdown();
}

#[test]
fn the_file_a_download_completed_is_deleted_only_on_request_and_only_while_it_is_that_file() {
    let content = Content::new(9061, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["/a.bin", "/b.bin", "/c.bin", "/d.bin"] {
            let added = session.add(&lab, &server.url(name), json!({})).await;
            session.until_state(added.id, DownloadState::Completed).await;
            ids.push(added.id);
        }
        let folder = lab.downloads();

        // Asked for: the record goes, and the file with it.
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[0]], "delete_file": true }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![ids[0]], vec![]));
        assert!(!folder.join("a.bin").exists());

        // Another file has the name by now, of another length: it is not the file the
        // download left. Nothing is deleted, and the download stays on record.
        std::fs::write(folder.join("b.bin"), b"this one is mine").unwrap();
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[1]], "delete_file": true }),
            )
            .await;
        assert_eq!(
            taken_and_refused(&removed),
            (vec![], vec![(ids[1], ErrorCode::Conflict)])
        );
        assert!(
            removed.refused[0]
                .error
                .message
                .starts_with("the file is not deleted"),
            "{}",
            removed.refused[0].error.message
        );
        assert_eq!(std::fs::read(folder.join("b.bin")).unwrap(), b"this one is mine");
        assert_eq!(session.get(ids[1]).await.download.state, DownloadState::Completed);
        // Its record can go without the file.
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[1]], "delete_file": false }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![ids[1]], vec![]));
        assert_eq!(std::fs::read(folder.join("b.bin")).unwrap(), b"this one is mine");

        // A folder under the name is no file of a download either.
        std::fs::remove_file(folder.join("c.bin")).unwrap();
        std::fs::create_dir(folder.join("c.bin")).unwrap();
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[2]], "delete_file": true }),
            )
            .await;
        assert_eq!(
            taken_and_refused(&removed),
            (vec![], vec![(ids[2], ErrorCode::Conflict)])
        );
        assert!(folder.join("c.bin").is_dir());

        // The user has deleted the file already: there is nothing to delete, and the record
        // goes.
        std::fs::remove_file(folder.join("d.bin")).unwrap();
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[3]], "delete_file": true }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![ids[3]], vec![]));

        assert_eq!(lab.files(), ["b.bin", "c.bin"]);
        let left: Vec<u64> = session.list().await.iter().map(|row| row.id).collect();
        assert_eq!(left, [ids[2]]);
    });
    host.shutdown();
}

#[test]
fn a_download_at_work_is_stopped_first_and_removed_when_it_has_come_to_rest() {
    let content = Content::new(9062, 384 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session.add(&lab, &server.url("/busy.bin"), json!({})).await;
        session.until_state(added.id, DownloadState::Downloading).await;
        eventually("a piece of the file to arrive", || server.bytes_served() >= SPAN).await;
        assert_eq!(lab.files().len(), 1);

        // Taken at once; what becomes of the download follows.
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [added.id], "delete_file": true }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![added.id], vec![]));
        let heard = session
            .until("the download to be removed", |heard| {
                matches!(heard, Heard::Removed(_))
            })
            .await;
        assert_eq!(states_of(&heard, added.id).last(), Some(&DownloadState::Stopped));
        let gone = last_row(&heard);
        assert_eq!((gone.id, gone.state), (added.id, DownloadState::Stopped));

        // Nothing of it is left: no record, no partial file, and no request any more.
        assert_eq!(session.list().await, []);
        assert_eq!(lab.files(), Vec::<String>::new());
        let asked = server.requests().len();
        assert_eq!(session.hear_for(Duration::from_millis(400)).await, []);
        assert_eq!(server.requests().len(), asked);
    });
    host.shutdown();
}

#[test]
fn what_a_download_is_given_can_change_while_nothing_of_its_file_is_on_the_disk() {
    let content = Content::new(9070, 200 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();
    let elsewhere = lab.other_folder();
    let elsewhere_text = elsewhere.to_str().unwrap().to_owned();
    std::fs::write(elsewhere.join("final.bin"), b"here before").unwrap();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session
            .add(
                &lab,
                &server.url("/original.bin"),
                json!({ "start_paused": true, "file_name": "first.bin" }),
            )
            .await;
        assert_eq!(
            (added.state, added.file_name.as_deref()),
            (DownloadState::Paused, Some("first.bin"))
        );
        // A download that starts paused is told of as added, and does nothing.
        assert_eq!(
            session.hear_for(Duration::from_millis(200)).await,
            [Heard::Added(added.clone())]
        );

        // Everything a download can be given, at once.
        let updated: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({
                    "id": added.id,
                    "priority": "high",
                    "max_connections": 2,
                    "conflict_policy": "rename",
                    "digest": digest_of(content),
                    "file_name": "sub/../final.bin",
                    "folder": elsewhere_text,
                }),
            )
            .await;
        assert_eq!(
            updated,
            DownloadSummary {
                priority: Priority::High,
                file_name: Some("final.bin".to_owned()),
                folder: elsewhere_text.clone(),
                ..added.clone()
            }
        );
        assert_eq!(
            session.hear_for(Duration::from_millis(200)).await,
            [Heard::Updated(updated.clone())]
        );
        let detail = session.get(added.id).await;
        assert_eq!(
            (detail.max_connections, detail.conflict_policy),
            (Some(2), ConflictPolicy::Rename)
        );
        assert_eq!(
            detail
                .reference_digest
                .map(|reference| (reference.digest, reference.origin)),
            Some((digest_of(content), DigestOrigin::User))
        );

        // What it has of its own can be taken away again, by name.
        let cleared: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": added.id, "clear": ["max_connections", "digest", "file_name"] }),
            )
            .await;
        // Without a name of the user's the download is called by its address again.
        assert_eq!(cleared.file_name.as_deref(), Some("original.bin"));
        let detail = session.get(added.id).await;
        assert_eq!((detail.max_connections, detail.reference_digest), (None, None));
        // And given again.
        let given: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": added.id, "file_name": "final.bin", "digest": digest_of(content) }),
            )
            .await;
        assert_eq!(given, updated);
        session.hear_for(Duration::from_millis(100)).await;

        // What cannot be, is refused, and changes nothing.
        let missing = lab.downloads().join("not-there");
        for (params, code) in [
            (
                json!({ "id": added.id, "folder": "downloads" }),
                ErrorCode::PathInvalid,
            ),
            (
                json!({ "id": added.id, "folder": missing.to_str().unwrap() }),
                ErrorCode::PathInvalid,
            ),
            (
                json!({ "id": added.id, "file_name": "..." }),
                ErrorCode::PathInvalid,
            ),
            (
                json!({ "id": added.id, "digest": "md5:0123" }),
                ErrorCode::BadRequest,
            ),
            (
                json!({ "id": added.id, "max_connections": 0 }),
                ErrorCode::BadRequest,
            ),
            (
                json!({ "id": added.id, "digest": digest_of(content), "clear": ["digest"] }),
                ErrorCode::BadRequest,
            ),
            (json!({ "id": added.id, "nonsense": true }), ErrorCode::BadRequest),
            (json!({ "id": 99, "priority": "low" }), ErrorCode::NotFound),
        ] {
            let error = session.refused(method::DOWNLOADS_UPDATE, params.clone()).await;
            assert_eq!(error.code, code, "{params}");
        }
        assert_eq!(session.get(added.id).await.download, updated);
        // A request that says nothing is answered with the row, and nobody is told.
        let same: DownloadSummary = session
            .ok(method::DOWNLOADS_UPDATE, json!({ "id": added.id }))
            .await;
        assert_eq!(same, updated);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // Resumed, it is the download it was given to be: in the other folder, under the name
        // it was given, beside the file that had that name, and checked against its digest.
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [added.id] }))
            .await;
        let done = last_row(&session.until_state(added.id, DownloadState::Completed).await);
        assert_eq!(done.file_name.as_deref(), Some("final (1).bin"));
        assert_eq!(done.folder, elsewhere_text);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&elsewhere.join("final (1).bin"), content);
        assert_eq!(
            std::fs::read(elsewhere.join("final.bin")).unwrap(),
            b"here before"
        );
        assert_eq!(lab.files(), Vec::<String>::new());

        // A download that is complete: what its file is to be cannot change any more. Its
        // priority can, for whatever it is worth.
        for params in [
            json!({ "id": added.id, "file_name": "other.bin" }),
            json!({ "id": added.id, "folder": lab.folder() }),
            json!({ "id": added.id, "conflict_policy": "overwrite" }),
            json!({ "id": added.id, "clear": ["digest"] }),
        ] {
            let error = session.refused(method::DOWNLOADS_UPDATE, params.clone()).await;
            assert_eq!(
                error,
                ErrorBody::conflict(format!("download {} is complete", added.id)),
                "{params}"
            );
        }
        let lowered: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": added.id, "priority": "low" }),
            )
            .await;
        assert_eq!(lowered.priority, Priority::Low);
    });
    host.shutdown();
}

#[test]
fn what_a_file_is_to_be_does_not_change_under_a_download_at_work_or_once_part_of_it_is_there() {
    let content = Content::new(9071, 384 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();
    let elsewhere = lab.other_folder();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session.add(&lab, &server.url("/busy.bin"), json!({})).await;
        let id = added.id;
        session.until_state(id, DownloadState::Downloading).await;

        // At work: the engine has read what the file is to be.
        for params in [
            json!({ "id": id, "conflict_policy": "overwrite" }),
            json!({ "id": id, "digest": digest_of(content) }),
            json!({ "id": id, "file_name": "other.bin" }),
            json!({ "id": id, "folder": elsewhere.to_str().unwrap() }),
            json!({ "id": id, "clear": ["file_name"] }),
        ] {
            let error = session.refused(method::DOWNLOADS_UPDATE, params.clone()).await;
            assert_eq!(error.code, ErrorCode::Conflict, "{params}");
            assert_eq!(
                error.message,
                format!("download {id} is at work: what its file is to be can change while it is not")
            );
        }
        // Its priority and the number of its connections change at any time.
        let changed: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "priority": "high", "max_connections": 1 }),
            )
            .await;
        assert_eq!(changed.priority, Priority::High);
        assert_eq!(session.get(id).await.max_connections, Some(1));

        eventually("a piece of the file to arrive", || server.bytes_served() >= SPAN).await;
        let _: IdsResult = session.ok(method::DOWNLOADS_PAUSE, json!({ "ids": [id] })).await;
        session.until_state(id, DownloadState::Paused).await;

        // At rest, with part of the file on the disk: its name and its folder stay.
        for params in [
            json!({ "id": id, "file_name": "other.bin" }),
            json!({ "id": id, "folder": elsewhere.to_str().unwrap() }),
            json!({ "id": id, "clear": ["file_name"] }),
        ] {
            let error = session.refused(method::DOWNLOADS_UPDATE, params.clone()).await;
            assert_eq!(
                error,
                ErrorBody::conflict(format!(
                    "part of the file of download {id} is on the disk: its name and its folder stay"
                )),
                "{params}"
            );
        }
        // What the finished file must be can still be said.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "digest": digest_of(content), "conflict_policy": "overwrite" }),
            )
            .await;

        let _: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [id] })).await;
        let done = last_row(&session.until_state(id, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_eq!(done.file_name.as_deref(), Some("busy.bin"));
        assert_file_is(&lab.downloads().join("busy.bin"), content);
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    });
    host.shutdown();
}

#[test]
fn the_connections_of_a_download_at_work_follow_the_limit_it_is_given() {
    let content = Content::new(9072, 2 * 1024 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let mut config = lab.config();
    // Four connections from the start, and nothing that decides about them but the limit.
    config.engine.fixed_connections = Some(4);
    config.engine.smallest_segment = SPAN;
    config.engine.watch_interval = Duration::from_millis(20);
    let host = ServiceHost::start(config).unwrap();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut numbers = Session::connect(&host, &["progress"]).await;
        let added = session.add(&lab, &server.url("/wide.bin"), json!({})).await;
        let id = added.id;
        eventually("four connections", || server.open_connections() == 4).await;

        // Fewer: nothing is closed for it. Each connection ends when it has finished its piece.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "max_connections": 1 }),
            )
            .await;
        eventually("one connection", || server.open_connections() == 1).await;
        // The numbers of the download say the same.
        numbers
            .until("the numbers to say one connection", |heard| {
                matches!(heard, Heard::Numbers(said) if said.rows.iter().any(|row| row.id() == id && row.connections() == 1))
            })
            .await;
        assert_eq!(session.get(id).await.max_connections, Some(1));

        // As many as the mode allows again.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "clear": ["max_connections"] }),
            )
            .await;
        eventually("four connections again", || server.open_connections() == 4).await;

        session.until_state(id, DownloadState::Completed).await;
        assert_eq!(session.get(id).await.max_connections, None);
        assert_file_is(&lab.downloads().join("wide.bin"), content);
        // Nothing was broken off and nothing was fetched twice on the way down or up.
        let coverage = server.content_coverage(content.len());
        assert!(coverage.is_exact(), "{coverage:?}");
    });
    host.shutdown();
}

#[test]
fn an_address_that_is_on_record_is_refused_unless_the_request_says_again() {
    let content = Content::new(9080, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let url = server.url("/once.bin?key=1");
        let first = session.add(&lab, &url, json!({})).await;
        session.until_state(first.id, DownloadState::Completed).await;

        // The same address: refused, and the refusal names the download that has it.
        let params = json!({ "url": url, "options": lab.options(json!({})) });
        let error = session.refused(method::DOWNLOADS_ADD, params).await;
        assert_eq!(error, ErrorBody::already_on_record(first.id));
        assert_eq!(error.download, Some(first.id));
        // With a user and a password written into it, it is the same address still: a record
        // holds an address without them.
        let with_credentials = url.replace("http://", "http://someone:hunter2@");
        let params = json!({ "url": with_credentials, "options": lab.options(json!({})) });
        let error = session.refused(method::DOWNLOADS_ADD, params).await;
        assert_eq!(error, ErrorBody::already_on_record(first.id));
        assert!(!error.message.contains("hunter2"));
        assert_eq!(session.hear_for(Duration::from_millis(100)).await, []);

        // Another query is another address.
        let other = session
            .add(
                &lab,
                &server.url("/once.bin?key=2"),
                json!({ "conflict_policy": "rename" }),
            )
            .await;
        let done = last_row(&session.until_state(other.id, DownloadState::Completed).await);
        assert_eq!(done.file_name.as_deref(), Some("once (1).bin"));

        // Said in so many words, the address is added once more.
        let again = session
            .add(
                &lab,
                &url,
                json!({ "again": true, "conflict_policy": "overwrite" }),
            )
            .await;
        assert_eq!(again.url, first.url);
        session.until_state(again.id, DownloadState::Completed).await;
        // Of several downloads that have an address, a refusal names the oldest.
        let params = json!({ "url": url, "options": lab.options(json!({})) });
        let error = session.refused(method::DOWNLOADS_ADD, params).await;
        assert_eq!(error, ErrorBody::already_on_record(first.id));

        assert_eq!(lab.files(), ["once (1).bin", "once.bin"]);
        assert_file_is(&lab.downloads().join("once.bin"), content);
        assert_file_is(&lab.downloads().join("once (1).bin"), content);
        assert_eq!(session.list().await.len(), 3);
    });
    host.shutdown();
}

/// What became of each address of a batch, in a word: for one that was refused, the code.
fn outcomes(batch: &AddBatchResult) -> Vec<String> {
    batch
        .items
        .iter()
        .map(|item| match item {
            BatchItem::Added { download } => format!("added as {}", download.id),
            BatchItem::Accepted => "accepted".to_owned(),
            BatchItem::Refused { error } => match error.download {
                Some(id) => format!("{} naming {id}", error.code),
                None => error.code.to_string(),
            },
        })
        .collect()
}

#[test]
fn a_batch_is_taken_address_by_address_and_can_be_checked_without_being_added() {
    let content = Content::new(9081, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let known = session.add(&lab, &server.url("/known.bin"), json!({})).await;
        session.until_state(known.id, DownloadState::Completed).await;
        let asked_before = server.requests().len();

        let urls = json!([
            server.url("/a.bin"),
            "ftp://someone:hunter2@files.example/secret-path/b.bin",
            server.url("/a.bin"),
            server.url("/known.bin"),
            "   ",
            server.url("/c.bin"),
        ]);

        // Only checked: every address is judged, nothing is put on record, nobody is told,
        // and no server is asked anything.
        let checked: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({})), "check_only": true }),
            )
            .await;
        assert_eq!(
            outcomes(&checked),
            [
                "accepted",
                "url_invalid",
                "conflict",
                "conflict naming 1",
                "url_invalid",
                "accepted",
            ]
        );
        // A refusal repeats nothing of the address it refuses.
        let BatchItem::Refused { error } = &checked.items[1] else {
            panic!("{:?}", checked.items[1]);
        };
        assert_eq!(error.message, "only http and https addresses are accepted");
        let BatchItem::Refused { error } = &checked.items[2] else {
            panic!("{:?}", checked.items[2]);
        };
        assert_eq!(error.message, "the address is in this request more than once");
        assert_eq!(session.list().await.len(), 1);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
        assert_eq!(server.requests().len(), asked_before);

        // Not only checked: the same answers, and what was accepted is added.
        let added: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({})) }),
            )
            .await;
        assert_eq!(
            outcomes(&added),
            [
                "added as 2",
                "url_invalid",
                "conflict",
                "conflict naming 1",
                "url_invalid",
                "added as 3",
            ]
        );
        session.until_all(&[2, 3], DownloadState::Completed).await;
        assert_eq!(lab.files(), ["a.bin", "c.bin", "known.bin"]);
        for name in ["a.bin", "c.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
        }

        // A folder that is not there: every address is refused by itself, for that.
        let missing = lab.downloads().join("not-there");
        let nowhere: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({
                    "urls": [server.url("/d.bin"), server.url("/e.bin")],
                    "options": { "folder": missing.to_str().unwrap() },
                }),
            )
            .await;
        assert_eq!(outcomes(&nowhere), ["path_invalid", "path_invalid"]);

        // A batch that starts paused: on record, and nothing begins.
        let asked_before = server.requests().len();
        let paused: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({
                    "urls": [server.url("/p1.bin"), server.url("/p2.bin")],
                    "options": lab.options(json!({ "start_paused": true, "priority": "low" })),
                }),
            )
            .await;
        let rows = all_added(&paused);
        assert!(
            rows.iter()
                .all(|row| row.state == DownloadState::Paused && row.priority == Priority::Low)
        );
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [Heard::Added(rows[0].clone()), Heard::Added(rows[1].clone())]
        );
        assert_eq!(server.requests().len(), asked_before);

        // A name and a digest are for one file; a batch has between one address and a thousand.
        for params in [
            json!({ "urls": [server.url("/x.bin"), server.url("/y.bin")], "options": lab.options(json!({ "file_name": "one.bin" })) }),
            json!({ "urls": [], "options": lab.options(json!({})) }),
            json!({ "urls": vec![server.url("/z.bin"); 1001], "options": lab.options(json!({})) }),
        ] {
            let error = session.refused(method::DOWNLOADS_ADD_BATCH, params).await;
            assert_eq!(error.code, ErrorCode::BadRequest);
        }
        assert_eq!(session.list().await.len(), 5);
    });
    host.shutdown();
}

#[test]
fn what_a_download_cannot_be_given_is_refused_and_nothing_is_put_on_record() {
    let lab = Lab::new();
    let host = lab.start();
    // Nothing listens there, and nothing is asked: every request is refused before that.
    let url = "http://127.0.0.1:9/never.bin";
    let a_file = lab.downloads().join("a-file");
    std::fs::write(&a_file, b"not a folder").unwrap();
    let missing = lab.downloads().join("not-there");

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let folder = lab.folder();
        for (options, code, said) in [
            // No folder, and the settings name none either: nothing is guessed. (Where the
            // settings name one, the download goes there: see the tests of the settings.)
            (
                None,
                ErrorCode::PathInvalid,
                "the download has no folder to go into",
            ),
            (
                Some(json!({})),
                ErrorCode::PathInvalid,
                "the download has no folder to go into",
            ),
            (
                Some(json!({ "folder": "downloads" })),
                ErrorCode::PathInvalid,
                "options.folder must be an absolute path",
            ),
            (
                Some(json!({ "folder": missing.to_str().unwrap() })),
                ErrorCode::PathInvalid,
                "the destination folder does not exist",
            ),
            (
                Some(json!({ "folder": a_file.to_str().unwrap() })),
                ErrorCode::PathInvalid,
                "the destination is not a folder",
            ),
            // The text of a checksum file is read since step 9 of Phase 5A; until then it
            // was refused as `unsupported`. One in which no digest can be read is refused,
            // and so is one that holds no line for the file.
            (
                Some(json!({ "folder": folder, "checksum_text": "0123  never.bin\n" })),
                ErrorCode::BadRequest,
                "options.checksum_text holds no digest that can be read",
            ),
            (
                Some(json!({
                    "folder": folder,
                    "checksum_text": format!("{0}  a.bin\n{0}  b.bin\n", "ab".repeat(32)),
                })),
                ErrorCode::BadRequest,
                "options.checksum_text holds no line for this file",
            ),
            (
                Some(json!({ "folder": folder, "digest": "sha-256:0123" })),
                ErrorCode::BadRequest,
                "options.digest must be the name of an algorithm, a colon and its digest in hexadecimal",
            ),
            (
                Some(json!({ "folder": folder, "digest": format!("sha-384:{}", "ab".repeat(48)) })),
                ErrorCode::BadRequest,
                "the algorithms are sha-512, sha-256, sha-1, md5, crc32c and crc32",
            ),
            (
                Some(json!({ "folder": folder, "file_name": "..." })),
                ErrorCode::PathInvalid,
                "options.file_name holds nothing that can be the name of a file",
            ),
            (
                Some(json!({ "folder": folder, "max_connections": 0 })),
                ErrorCode::BadRequest,
                "options.max_connections must be at least 1",
            ),
            (
                Some(json!({ "folder": folder, "credentials": { "user": "", "password": "" } })),
                ErrorCode::BadRequest,
                "options.credentials must name a user or a password",
            ),
        ] {
            let params = match &options {
                Some(options) => json!({ "url": url, "options": options }),
                None => json!({ "url": url }),
            };
            let error = session.refused(method::DOWNLOADS_ADD, params).await;
            assert_eq!(error.code, code, "{options:?}: {}", error.message);
            assert!(error.message.contains(said), "{options:?}: {}", error.message);
        }
        // An address the engine does not take, with a good folder. What is said of it repeats
        // nothing of it.
        for (address, said) in [
            (
                "ftp://someone:hunter2@files.example/a.bin",
                "only http and https addresses are accepted",
            ),
            ("hunter2", "the address cannot be read"),
            ("https://", "the address cannot be read"),
        ] {
            let params = json!({ "url": address, "options": lab.options(json!({})) });
            let error = session.refused(method::DOWNLOADS_ADD, params).await;
            assert_eq!(error.code, ErrorCode::UrlInvalid, "{address}");
            assert!(error.message.starts_with(said), "{}", error.message);
            assert!(!error.message.contains("hunter2"), "{}", error.message);
        }

        assert_eq!(session.list().await, []);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
    });
    host.shutdown();
    assert!(!lab.anything_on_the_disk_holds("hunter2"));
}

/// `carol:pa55word-7f3a`, as a server is sent it.
const CAROL: &str = "Basic Y2Fyb2w6cGE1NXdvcmQtN2YzYQ==";

/// A server that has `content` under every path for whoever sends `wanted`, and asks everybody
/// else for a user and a password.
fn private_server(content: Content, wanted: &'static str) -> TestServer {
    let file = FileResource::new(content);
    TestServer::start(move |request| {
        if request.header("authorization") != Some(wanted) {
            return Reply::empty(401).with_header("WWW-Authenticate", "Basic realm=\"files\"");
        }
        file.respond(request)
    })
}

#[test]
fn a_user_and_a_password_go_to_the_server_and_nowhere_else() {
    let content = Content::new(9090, 150 * KIB);
    let server = private_server(content, CAROL);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let right = json!({ "user": "carol", "password": "pa55word-7f3a" });
        let mut heard = Vec::new();

        // Given with the request.
        let given = session
            .add(&lab, &server.url("/given.bin"), json!({ "credentials": right }))
            .await;
        heard.extend(session.until_state(given.id, DownloadState::Completed).await);

        // Written into the address: they are taken out before anything is put on record.
        let address = server
            .url("/written.bin")
            .replace("http://", "http://carol:pa55word-7f3a@");
        let written = session.add(&lab, &address, json!({})).await;
        assert_eq!(written.url, server.url("/written.bin"));
        heard.extend(session.until_state(written.id, DownloadState::Completed).await);

        // Both: what the request gives goes before what the address says.
        let address = server
            .url("/both.bin")
            .replace("http://", "http://carol:not-the-password@");
        let both = session.add(&lab, &address, json!({ "credentials": right })).await;
        heard.extend(session.until_state(both.id, DownloadState::Completed).await);

        // Neither: the download waits for them, and says so.
        let none = session.add(&lab, &server.url("/none.bin"), json!({})).await;
        let waiting = session.until_state(none.id, DownloadState::NeedsAttention).await;
        let row = last_row(&waiting);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::AuthRequired), Some(AttentionKind::Credentials))
        );
        // The question follows the row that says the download waits.
        assert_eq!(
            session.hear_within(PATIENCE).await,
            Some(Heard::Attention(AttentionRequired {
                id: none.id,
                kind: AttentionKind::Credentials,
                answers: vec![AnswerKind::Credentials],
            }))
        );
        heard.extend(waiting);
        // Starting it is no answer to that question.
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [none.id] }))
            .await;
        assert_eq!(
            started.refused[0].error,
            ErrorBody::conflict(format!("download {} waits for an answer", none.id))
        );

        for name in ["given.bin", "written.bin", "both.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
            let requests = requests_for(&server, &format!("/{name}"));
            assert!(!requests.is_empty());
            assert!(
                requests
                    .iter()
                    .all(|request| request.header("authorization") == Some(CAROL)),
                "{name}"
            );
        }
        assert!(
            requests_for(&server, "/none.bin")
                .iter()
                .all(|request| request.header("authorization").is_none())
        );

        // Nothing that was answered or told says who, or with what.
        let mut said = format!("{heard:?} {:?}", session.list().await);
        for id in [given.id, written.id, both.id, none.id] {
            said.push_str(&format!("{:?}", session.get(id).await));
        }
        for secret in ["carol", "pa55word", "not-the-password", "Y2Fyb2w6"] {
            assert!(!said.contains(secret), "{secret} was said: {said}");
        }
    });
    host.shutdown();

    // And nothing on the disk holds either: not the database, and nothing beside it.
    for secret in [
        "carol",
        "pa55word-7f3a",
        "not-the-password",
        "Y2Fyb2w6cGE1NXdvcmQtN2YzYQ",
    ] {
        assert!(!lab.anything_on_the_disk_holds(secret), "{secret} is on the disk");
    }
}

#[test]
fn a_download_that_waits_for_the_user_says_what_for_and_what_it_can_be_answered() {
    let content = Content::new(9100, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();
    std::fs::write(lab.downloads().join("taken.bin"), b"here before").unwrap();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // A file of that name is there, and the download was not told what to do about it.
        let added = session.add(&lab, &server.url("/taken.bin"), json!({})).await;
        let id = added.id;
        let heard = session.until_state(id, DownloadState::NeedsAttention).await;
        let row = last_row(&heard);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::FsExists), Some(AttentionKind::FileExists))
        );
        assert_eq!(
            session.hear_within(PATIENCE).await,
            Some(Heard::Attention(AttentionRequired {
                id,
                kind: AttentionKind::FileExists,
                answers: vec![AnswerKind::Rename, AnswerKind::Overwrite, AnswerKind::Skip],
            }))
        );
        // It is said once.
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
        let detail = session.get(id).await;
        assert!(detail.error_detail.is_some());
        let last = detail.history.last().unwrap();
        assert_eq!(
            (last.kind, last.state, last.error, last.attention),
            (
                HistoryKind::State,
                Some(DownloadState::NeedsAttention),
                Some(ErrorCode::FsExists),
                Some(AttentionKind::FileExists)
            )
        );

        // None of the four commands is an answer to that question.
        for method_name in [
            method::DOWNLOADS_START,
            method::DOWNLOADS_RESUME,
            method::DOWNLOADS_PAUSE,
            method::DOWNLOADS_STOP,
        ] {
            let refused: IdsResult = session.ok(method_name, json!({ "ids": [id] })).await;
            assert_eq!(
                refused.refused[0].error,
                ErrorBody::conflict(format!("download {id} waits for an answer")),
                "{method_name}"
            );
        }
        // Nor is an answer that belongs to another question. (What each answer does has its
        // tests at the end of this file.)
        let error = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": id, "answer": { "kind": "try_again" } }),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "download {id} waits under `file_exists`, which does not take the answer `try_again`"
            ))
        );

        // It can always be removed. The file that was there is not the download's.
        let removed: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [id], "delete_file": true }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![id], vec![]));
        assert_eq!(lab.files(), ["taken.bin"]);
        assert_eq!(
            std::fs::read(lab.downloads().join("taken.bin")).unwrap(),
            b"here before"
        );
    });
    host.shutdown();
}

#[test]
fn starting_a_download_whose_address_has_expired_asks_the_address_again() {
    let content = Content::new(9101, 400 * KIB);
    let file = FileResource::new(content);
    let renewed = Arc::new(AtomicBool::new(false));
    let is_renewed = Arc::clone(&renewed);
    // The address works for two requests. Then it has expired, until it is renewed.
    let server = TestServer::start(move |request| {
        if request.index >= 2 && !is_renewed.load(Ordering::SeqCst) {
            return Reply::web_page(403, "This link has expired.");
        }
        file.respond(request)
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session.add(&lab, &server.url("/signed.bin"), json!({})).await;
        let id = added.id;
        let heard = session.until_state(id, DownloadState::NeedsAttention).await;
        let row = last_row(&heard);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::UrlExpired), Some(AttentionKind::UrlExpired))
        );
        assert_eq!(
            session.hear_within(PATIENCE).await,
            Some(Heard::Attention(AttentionRequired {
                id,
                kind: AttentionKind::UrlExpired,
                answers: vec![AnswerKind::TryAgain],
            }))
        );
        // What it had fetched is kept, and the page that came with the refusal is nowhere.
        let detail = session.get(id).await;
        assert_eq!(detail.download.downloaded_size, 2 * SPAN);
        assert!(detail.partial_path.is_some());
        assert_eq!(lab.files().len(), 1);

        // Resuming is not for it. Starting it is the answer "try again".
        let resumed: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [id] })).await;
        assert_eq!(
            taken_and_refused(&resumed),
            (vec![], vec![(id, ErrorCode::Conflict)])
        );
        let asked_before = server.requests().len();
        renewed.store(true, Ordering::SeqCst);
        let started: IdsResult = session.ok(method::DOWNLOADS_START, json!({ "ids": [id] })).await;
        assert_eq!(taken_and_refused(&started), (vec![id], vec![]));

        let heard = session.until_state(id, DownloadState::Completed).await;
        // Queued again, it waits for nothing and says no reason any more.
        let Heard::Updated(queued) = &heard[0] else {
            panic!("{:?}", heard[0]);
        };
        assert_eq!(
            (queued.state, queued.error, queued.attention),
            (DownloadState::Queued, None, None)
        );
        assert_eq!(
            states_of(&heard, id),
            [
                DownloadState::Queued,
                DownloadState::Connecting,
                DownloadState::Downloading,
                DownloadState::Verifying,
                DownloadState::Completed
            ]
        );
        assert_file_is(&lab.downloads().join("signed.bin"), content);
        assert_eq!(lab.files(), ["signed.bin"]);
        // It went on from what it held.
        let asked: Vec<u64> = server.requests()[asked_before..]
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert!(asked.iter().all(|from| *from >= 2 * SPAN), "{asked:?}");
    });
    host.shutdown();
}

#[test]
fn the_numbers_of_a_download_reach_the_sessions_that_ask_for_them_and_no_other() {
    // A second and three quarters.
    let content = Content::new(9110, 448 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut rows = Session::connect(&host, &["downloads"]).await;
        let mut numbers = Session::connect(&host, &["progress"]).await;
        let mut nothing = Session::connect(&host, &[]).await;

        let added = rows.add(&lab, &server.url("/watched.bin"), json!({})).await;
        let started = Instant::now();

        // Three messages: at four a second they take three quarters of a second.
        let mut count = 0;
        let heard = numbers
            .until("three messages of numbers", |_| {
                count += 1;
                count == 3
            })
            .await;
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(600),
            "three messages in {elapsed:?}"
        );
        let mut before = 0;
        for message in &heard {
            // A session that asked for the numbers alone is told nothing else.
            let Heard::Numbers(said) = message else {
                panic!("{message:?}");
            };
            assert_eq!(said.rows.len(), 1, "{said:?}");
            let row = said.rows[0];
            assert_eq!(row.id(), added.id);
            // One connection carries the file. The first message may still find the download
            // connecting, with no byte and no connection to its name: the numbers are read one
            // interval after the add, and the first answer's claim of the file, with its write
            // of the record, took longer than that on the macOS runner (the tenth dispatch).
            // Once a byte has arrived, the connection is counted.
            assert!(
                row.connections() == 1 || (row.bytes_done() == 0 && row.connections() == 0),
                "{row:?}"
            );
            assert!(row.bytes_done() >= before && row.bytes_done() < content.len());
            before = row.bytes_done();
            assert!(said.t >= added.added_at);
        }
        assert!(before > 0);

        // It asks no longer: after what was on its way, it is told nothing more.
        let left: TopicsResult = numbers
            .ok(method::EVENTS_UNSUBSCRIBE, json!({ "topics": ["progress"] }))
            .await;
        assert_eq!(left.topics, []);
        numbers.hear_for(Duration::from_millis(100)).await;
        assert_eq!(numbers.hear_for(Duration::from_millis(600)).await, []);

        // The session that follows the downloads is told of each state, and no numbers.
        let heard = rows.until_state(added.id, DownloadState::Completed).await;
        assert!(heard.iter().all(|event| event.row().is_some()), "{heard:#?}");
        // And one that follows nothing is told nothing.
        assert_eq!(nothing.hear_for(Duration::from_millis(100)).await, []);
        assert_file_is(&lab.downloads().join("watched.bin"), content);
    });
    host.shutdown();
}

#[test]
fn a_preflight_says_what_the_server_says_and_puts_nothing_on_record() {
    let content = Content::new(9120, 700 * KIB);
    let mut file = FileResource::new(content);
    file.content_type = Some("application/pdf".to_owned());
    file.content_disposition = Some("attachment; filename=\"Quarterly report.pdf\"".to_owned());
    let server = TestServer::start(move |request| match request.path() {
        "/latest" => Reply::redirect(302, "/files/report.pdf?token=abc"),
        "/files/report.pdf" => file.respond(request),
        _ => Reply::web_page(404, "There is no such file."),
    });
    // A server that takes its time before it answers.
    let slow_file = FileResource::new(content);
    let slow = TestServer::start_with(
        Options::new().limits(Limits::none().answering_after(Duration::from_millis(700))),
        move |request| slow_file.respond(request),
    );
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let found: ProbeResult = session
            .ok(
                method::DOWNLOADS_PROBE,
                json!({ "url": server.url("/latest?from=mail") }),
            )
            .await;
        assert_eq!(found.file_name, "Quarterly report.pdf");
        assert!(!found.hides_an_executable);
        assert_eq!(found.total_size, Some(content.len()));
        assert_eq!(found.content_type.as_deref(), Some("application/pdf"));
        assert!(found.claims_ranges);
        // Where the redirects ended, without the query that led there: that there was one is
        // all that is said of it.
        assert_eq!(
            found.final_url,
            format!("{}?\u{2026}", server.url("/files/report.pdf"))
        );
        assert_eq!(found.redirects, 1);

        // What a server refuses, and what is no address: said in the code a download would
        // stop with.
        let error = session
            .refused(method::DOWNLOADS_PROBE, json!({ "url": server.url("/gone.bin") }))
            .await;
        assert_eq!(error.code, ErrorCode::Http404);
        let error = session
            .refused(
                method::DOWNLOADS_PROBE,
                json!({ "url": "ftp://someone:hunter2@files.example/a.bin" }),
            )
            .await;
        assert_eq!(error.code, ErrorCode::UrlInvalid);
        assert_eq!(error.message, "only http and https addresses are accepted");

        // A preflight waits for its server beside everything else: a request that comes
        // after it is answered before it.
        let preflight = async {
            let found: ProbeResult = session
                .ok(method::DOWNLOADS_PROBE, json!({ "url": slow.url("/slow.bin") }))
                .await;
            (found, Instant::now())
        };
        let list = async {
            // Sent a moment later, so that it is behind the preflight for sure.
            tokio::time::sleep(Duration::from_millis(50)).await;
            (session.list().await, Instant::now())
        };
        let ((found, preflight_answered), (rows, list_answered)) = tokio::join!(preflight, list);
        assert!(list_answered < preflight_answered);
        assert_eq!(found.file_name, "slow.bin");

        // Nothing was put on record, nothing is in the folder, and nobody was told anything.
        assert_eq!(rows, []);
        assert_eq!(session.list().await, []);
        assert_eq!(lab.files(), Vec::<String>::new());
        assert_eq!(session.hear_for(Duration::from_millis(100)).await, []);
    });
    host.shutdown();
}

/// `downloads.fetch_checksum` (docs/roadmap.md, D85; Phase 6, subphase 6G): the text of a
/// checksum file, fetched for the dialog as one `GET` by the rules of a download's first request,
/// read to its end where that lies within the length the text of a checksum file may have
/// (`limits::CHECKSUM_TEXT_BYTES`), and refused cleanly otherwise: a length the server states
/// beyond it, a body that goes on beyond it without a stated length, an answer that is no text
/// (not UTF-8, or with a NUL byte in it), and what the server refuses. Nothing is put on record,
/// nothing is written, and the text is kept nowhere; what is fetched is what a download added
/// with it is compared against.
#[test]
fn a_checksum_file_is_fetched_for_the_dialog_whole_or_refused_and_nothing_is_put_on_record() {
    use DigestAlgorithm::Sha256;

    // A word that only the fetched text holds, in a comment: it must be nowhere afterwards.
    const COMMENT: &str = "canary-fetched-6g1d";
    let log = Log::of_this_program();
    let iso = Content::new(9125, 150 * KIB);
    let file = FileResource::new(iso);
    let list = format!("# {COMMENT}\n{}  ubuntu.iso\n", digest_in(iso, Sha256).hex());
    // The longest text there may be, to the byte: sixteen characters, 4,096 times.
    let longest = "0123456789abcdef".repeat(4096);
    assert_eq!(longest.len(), 64 * 1024);
    let (served_list, served_longest) = (list.clone(), longest.clone());
    let server = TestServer::start(move |request| match request.path() {
        "/latest/SHA256SUMS" => Reply::redirect(302, "/release/SHA256SUMS?mirror=2"),
        "/release/SHA256SUMS" => Reply::bytes(200, served_list.clone().into_bytes())
            .with_header("Content-Type", "text/plain; charset=utf-8"),
        "/release/ubuntu.iso" => file.respond(request),
        "/longest" => Reply::bytes(200, served_longest.clone().into_bytes()),
        // One byte more than the longest, with its length stated.
        "/stated-too-long" => Reply::bytes(200, format!("{served_longest}x").into_bytes()),
        // Well beyond the longest, in chunks: no length is stated before the body.
        "/chunked-too-long" => Reply::bytes(200, "0123456789abcdef".repeat(5000).into_bytes()).chunked(),
        "/binary" => Reply::bytes(200, vec![0xff, 0xfe, 0x00, 0x01, b'P', b'K'])
            .with_header("Content-Type", "application/octet-stream"),
        "/with-a-nul" => Reply::bytes(200, b"abc\0def\n".to_vec()),
        _ => Reply::web_page(404, "There is no such file."),
    });
    let lab = Lab::new();
    let host = lab.start();

    let said = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let fetch_checksum = |url: String| json!({ "url": url });

        // The text, whole and as the server has it, from where the redirects led.
        let fetched: ChecksumText = session
            .ok(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/latest/SHA256SUMS")),
            )
            .await;
        assert_eq!(fetched.text, list);
        // To the byte of the longest text there may be.
        let whole: ChecksumText = session
            .ok(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/longest")),
            )
            .await;
        assert_eq!(whole.text, longest);

        // A length the server states beyond the longest is refused before the body is read;
        // a body that goes on beyond it is refused where it does.
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/stated-too-long")),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::new(
                ErrorCode::SizeLimit,
                "the checksum file is longer than the text of one may be: 65537 bytes were seen"
            )
        );
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/chunked-too-long")),
            )
            .await;
        assert_eq!(error.code, ErrorCode::SizeLimit);
        assert!(
            error
                .message
                .starts_with("the checksum file is longer than the text of one may be: "),
            "{}",
            error.message
        );
        // What is no text is refused as what arrived, not as a text that reads wrong.
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/binary")),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::new(
                ErrorCode::HttpError,
                "the answer is no text: it is not UTF-8, and a checksum file is"
            )
        );
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/with-a-nul")),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::new(
                ErrorCode::HttpError,
                "the answer is no text: it holds a NUL byte, and a checksum file does not"
            )
        );
        // What the server refuses, and what is no address: said in the code a download would
        // stop with.
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum(server.url("/release/MD5SUMS")),
            )
            .await;
        assert_eq!(error.code, ErrorCode::Http404);
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                fetch_checksum("ftp://someone:hunter2@files.example/SHA256SUMS".to_owned()),
            )
            .await;
        assert_eq!(error.code, ErrorCode::UrlInvalid);
        assert_eq!(error.message, "only http and https addresses are accepted");

        // Every fetch was one `GET` for the whole file, the redirect followed; nothing was put
        // on record, nothing is in the folder, and nobody was told anything.
        let fetches = server.requests();
        assert_eq!(fetches.len(), 8, "{fetches:?}");
        assert!(fetches.iter().all(|request| request.method == "GET"));
        assert!(fetches.iter().all(|request| request.header("range").is_none()));
        assert_eq!(requests_for(&server, "/release/SHA256SUMS").len(), 1);
        assert_eq!(session.list().await, []);
        assert_eq!(lab.files(), Vec::<String>::new());
        assert_eq!(session.hear_for(Duration::from_millis(100)).await, []);

        // What was fetched is what a download added with it is compared against.
        let added = session
            .add(
                &lab,
                &server.url("/release/ubuntu.iso"),
                json!({ "checksum_text": fetched.text }),
            )
            .await;
        let done = last_row(&session.until_state(added.id, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("ubuntu.iso"), iso);
        assert_eq!(lab.files(), ["ubuntu.iso"]);
        server.assert_downloads_only();
        session.given()
    });
    host.shutdown();

    // The text went nowhere but to whoever asked for it: its comment is in no file of the
    // application and in no line of the log, while the digest it stated is on record.
    assert!(said.contains(COMMENT));
    assert!(lab.anything_on_the_disk_holds(&digest_in(iso, Sha256).hex()));
    assert!(
        !lab.anything_on_the_disk_holds(COMMENT),
        "{COMMENT} is on the disk"
    );
    assert!(log.lines_with(COMMENT).is_empty(), "{COMMENT} is in the log");
}

/// Puts the engine of the lab back into the mode of an engine that is told nothing, between
/// two runs of a host. The mode is a setting since step 8 of Phase 5A and outlasts the run it
/// was set in; a test that used one mode to arrange its first run and wants its second run as
/// an engine starts it says so here.
fn the_next_run_is_balanced_again(lab: &Lab) {
    let database = storage::Database::open(&lab.paths().database_file()).unwrap();
    run(async {
        let balanced = SettingsPatch {
            general: None,
            engine: Some(EngineSettingsPatch {
                mode: Some(ResourceMode::Balanced),
                ..EngineSettingsPatch::default()
            }),
            interface: None,
            browser: None,
            media: None,
        };
        database.update_settings(balanced).await.unwrap();
    });
    database.close();
}

/// Writes to the database of the lab between two runs of a host: what only a run that ended
/// without warning leaves on record.
fn between_runs(lab: &Lab, patches: Vec<(i64, storage::DownloadPatch)>) {
    let database = storage::Database::open(&lab.paths().database_file()).unwrap();
    run(async {
        let written = database
            .update_downloads(patches, storage::Durability::Full)
            .await
            .unwrap();
        assert!(written.iter().all(Option::is_some));
    });
    database.close();
}

#[test]
fn what_was_paused_or_stopped_stays_so_after_a_restart_and_what_was_complete_stays_complete() {
    let content = Content::new(9130, 384 * KIB);
    let slow = slow_server(content);
    let quick = server(content);
    let lab = Lab::new();

    // The first run: one download completes, one is paused and one stopped with part of their
    // files.
    let host = lab.start();
    let before = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let complete = session.add(&lab, &quick.url("/complete.bin"), json!({})).await;
        session.until_state(complete.id, DownloadState::Completed).await;
        let paused = session.add(&lab, &slow.url("/paused.bin"), json!({})).await;
        let stopped = session.add(&lab, &slow.url("/stopped.bin"), json!({})).await;
        session
            .until_all(&[paused.id, stopped.id], DownloadState::Downloading)
            .await;
        eventually("pieces of both files to arrive", || {
            slow.bytes_served() >= 4 * SPAN
        })
        .await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [paused.id] }))
            .await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_STOP, json!({ "ids": [stopped.id] }))
            .await;
        session
            .until_each(&[
                (paused.id, DownloadState::Paused),
                (stopped.id, DownloadState::Stopped),
            ])
            .await;
        session.list().await
    });
    host.shutdown();
    // The database was closed: its write-ahead log is gone.
    assert_eq!(lab.write_ahead_log(), 0);
    let asked_before = slow.requests().len();

    // The second run finds everything as it was, and starts nothing by itself.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(session.list().await, before);
        assert_eq!(
            session.states().await,
            BTreeMap::from([
                (1, DownloadState::Completed),
                (2, DownloadState::Paused),
                (3, DownloadState::Stopped)
            ])
        );
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(slow.requests().len(), asked_before);

        // Each goes on when it is told to, from what it holds.
        let _: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": [2] })).await;
        let _: IdsResult = session.ok(method::DOWNLOADS_START, json!({ "ids": [3] })).await;
        session.until_all(&[2, 3], DownloadState::Completed).await;
        for name in ["complete.bin", "paused.bin", "stopped.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
        }
        assert_eq!(lab.files(), ["complete.bin", "paused.bin", "stopped.bin"]);
        let asked: Vec<u64> = slow.requests()[asked_before..]
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert!(asked.iter().all(|from| *from >= SPAN), "{asked:?}");
    });
    host.shutdown();
}

/// When download `id` last entered `state`, by its history.
async fn last_entered(session: &Session, id: u64, state: DownloadState) -> u64 {
    session
        .get(id)
        .await
        .history
        .iter()
        .rev()
        .find(|entry: &&HistoryEntry| entry.state == Some(state))
        .unwrap_or_else(|| panic!("download {id} was never {state}"))
        .at
}

#[test]
fn after_a_start_the_downloads_of_the_run_before_are_taken_up_in_their_order() {
    // Two and a half seconds for a whole file.
    let content = Content::new(9140, 640 * KIB);
    let other = Content::new(9141, 640 * KIB);
    let slow = slow_server(content);
    let quick = server(content);
    let lab = Lab::new();

    // The first run leaves five downloads behind.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // 1 will have been at work when the run ended in order: queued again, with part of
        // its file.
        let requeued = session.add(&lab, &slow.url("/requeued.bin"), json!({})).await;
        // 2 holds its whole file, which was checked against a digest that was not the file's:
        // it waits for the user to say what is to be done with it.
        let whole = session
            .add(
                &lab,
                &quick.url("/whole.bin"),
                json!({ "digest": digest_of(other) }),
            )
            .await;
        let heard = session.until_state(whole.id, DownloadState::NeedsAttention).await;
        let waiting = last_row(&heard);
        assert_eq!(
            (waiting.error, waiting.attention, waiting.downloaded_size),
            (
                Some(ErrorCode::HashMismatch),
                Some(AttentionKind::DigestMismatch),
                content.len()
            )
        );
        // 3 is paused with part of its file: at least the first piece of it, whole.
        let interrupted = session.add(&lab, &slow.url("/interrupted.bin"), json!({})).await;
        session
            .until_state(interrupted.id, DownloadState::Downloading)
            .await;
        eventually("pieces of both files to arrive", || {
            slow.bytes_served() >= 4 * SPAN && a_piece_has_arrived(&slow, "/interrupted.bin")
        })
        .await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [interrupted.id] }))
            .await;
        let paused = session.until_state(interrupted.id, DownloadState::Paused).await;
        assert!(
            last_row(&paused).downloaded_size >= SPAN,
            "the download was paused before a piece of its file had arrived: {:?}",
            last_row(&paused)
        );
        // 4 and 5 wait for a place that is not free: one place, and the first download has it.
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let high = session
            .add(&lab, &slow.url("/high.bin"), json!({ "priority": "high" }))
            .await;
        let low = session
            .add(&lab, &slow.url("/low.bin"), json!({ "priority": "low" }))
            .await;
        assert_eq!(
            [requeued.id, whole.id, interrupted.id, high.id, low.id],
            [1, 2, 3, 4, 5]
        );
        assert_eq!(
            session.states().await,
            BTreeMap::from([
                (1, DownloadState::Downloading),
                (2, DownloadState::NeedsAttention),
                (3, DownloadState::Paused),
                (4, DownloadState::Queued),
                (5, DownloadState::Queued),
            ])
        );
    });
    // The host ends: the download at work is ended in order and queued again.
    host.shutdown();
    assert_eq!(lab.write_ahead_log(), 0);

    // What a run that ended without warning would have left of two of them: 3 was fetching,
    // and its record says so, with nothing about a stop in order; 2 was finishing its file,
    // against the digest the file has, and nothing had come of the check yet.
    let right = digest_of(content);
    between_runs(
        &lab,
        vec![
            (
                3,
                storage::DownloadPatch::new()
                    .status(DownloadState::Downloading)
                    .clean_stop(false, None),
            ),
            (
                2,
                storage::DownloadPatch::new()
                    .status(DownloadState::Verifying)
                    .error(None)
                    .attention(None)
                    .integrity(IntegrityLevel::Pending)
                    .actual_digest(None)
                    .expected_digest(Some((right.as_str(), DigestOrigin::User))),
            ),
        ],
    );
    let asked_before = slow.requests().len();
    let asked_of_the_other = quick.requests().len();

    // The second run, in the Balanced mode: three places. The first run was in Economy when it
    // ended, and an engine starts in the mode its settings hold: they are told Balanced again.
    the_next_run_is_balanced_again(&lab);
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &["downloads"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Balanced));
        // Everything that was to run is taken up without a word from anybody.
        let everyone = [1, 2, 3, 4, 5];
        let deadline = Instant::now() + PATIENCE;
        loop {
            let states = session.states().await;
            if states.values().all(|state| *state == DownloadState::Completed) {
                break;
            }
            assert!(Instant::now() < deadline, "{states:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        for name in [
            "requeued.bin",
            "whole.bin",
            "interrupted.bin",
            "high.bin",
            "low.bin",
        ] {
            assert_file_is(&lab.downloads().join(name), content);
        }
        assert_eq!(lab.files().len(), everyone.len());

        // The order, by the history of each.
        let mut began = BTreeMap::new();
        let mut ended = BTreeMap::new();
        for id in everyone {
            let first_state = if id == 2 {
                DownloadState::Verifying
            } else {
                DownloadState::Connecting
            };
            began.insert(id, last_entered(&session, id, first_state).await);
            ended.insert(id, last_entered(&session, id, DownloadState::Completed).await);
        }
        // The one whose file was only to be finished, the one of the highest priority, and of
        // the two of normal priority the one that was at work when its run ended: they had
        // the three places from the start. The other of normal priority, which only waited,
        // was given the place the first of them freed. Its number is the lower one: it was not
        // the order of the numbers that decided.
        assert!(began[&1] >= ended[&2], "{began:?} {ended:?}");
        for id in [2, 4, 3] {
            assert!(began[&id] <= began[&1], "{began:?} {ended:?}");
        }
        // And the one of low priority came after it, when another place was free.
        let first_end = [ended[&1], ended[&3], ended[&4]].into_iter().min().unwrap();
        assert!(
            began[&5] >= began[&1] && began[&5] >= first_end,
            "{began:?} {ended:?}"
        );

        // The file that was only to be finished was finished from what was on the disk: its
        // server was asked nothing.
        assert_eq!(quick.requests().len(), asked_of_the_other);
        let whole = session.get(2).await;
        assert_eq!(whole.download.integrity, IntegrityLevel::HashVerified);
        // The others went on from what they held.
        for path in ["/requeued.bin", "/interrupted.bin"] {
            let asked: Vec<u64> = slow.requests()[asked_before..]
                .iter()
                .filter(|request| request.path() == path)
                .map(|request| request.range().unwrap().0)
                .collect();
            assert!(
                !asked.is_empty() && asked.iter().all(|from| *from >= SPAN),
                "{path}: {asked:?}"
            );
        }
    });
    host.shutdown();
}

#[test]
fn an_engine_that_is_told_to_shut_down_ends_its_downloads_in_order_and_closes_its_database() {
    let content = Content::new(9150, 448 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();

    let host = lab.start();
    let ended = host.ended();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let urls: Vec<String> = (1..=4)
            .map(|number| server.url(&format!("/file-{number}.bin")))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({ "max_connections": 1 })) }),
            )
            .await;
        assert_eq!(all_added(&batch).len(), 4);
        // Three at work, one waits.
        session.until_all(&[1, 2, 3], DownloadState::Downloading).await;
        eventually("pieces of the three files to arrive", || {
            server.bytes_served() >= 6 * SPAN
        })
        .await;
        assert!(!*ended.borrow());

        let answer: ShutdownResult = session
            .ok(method::ENGINE_SHUTDOWN, json!({ "mode": "pause_all" }))
            .await;
        assert_eq!(answer.mode, ShutdownMode::PauseAll);

        // Each download that was at work is queued again, and says so.
        let heard = session.until_all(&[1, 2, 3], DownloadState::Queued).await;
        assert!(
            heard
                .iter()
                .all(|event| event.row().is_some_and(|row| row.id <= 3)),
            "{heard:#?}"
        );
        // Then the engine has ended, and says so to whoever hosts it.
        let mut ended = ended.clone();
        tokio::time::timeout(PATIENCE, ended.wait_for(|ended| *ended))
            .await
            .expect("the engine ends in time")
            .unwrap();
        // The database is closed.
        assert_eq!(lab.write_ahead_log(), 0);

        // From here on it answers nothing: not this client, and not a new one.
        let response = session
            .call(method::DOWNLOADS_LIST, json!({ "length": 10 }))
            .await;
        let error = response.error.unwrap();
        assert_eq!(error.code, ErrorCode::EngineUnavailable);
        assert!(error.retryable);
        let late = host.connect();
        let hello = late
            .request(RequestEnvelope::new(
                1,
                method::ENGINE_HELLO,
                json!({ "protocols": [1], "client": { "role": "ui", "name": "late", "version": "0" } }),
            ))
            .await;
        assert_eq!(hello.error.unwrap().code, ErrorCode::EngineUnavailable);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
    });
    // Nothing is left for the host to wait for.
    let began = Instant::now();
    host.shutdown();
    assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    let asked_before = server.requests().len();

    // The next run takes all four up, and each of the three goes on from what it held.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &["downloads"]).await;
        let deadline = Instant::now() + PATIENCE;
        loop {
            let states = session.states().await;
            if states.values().all(|state| *state == DownloadState::Completed) {
                break;
            }
            assert!(Instant::now() < deadline, "{states:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        for number in 1..=4 {
            assert_file_is(&lab.downloads().join(format!("file-{number}.bin")), content);
        }
        for number in 1..=3 {
            let path = format!("/file-{number}.bin");
            let asked: Vec<u64> = server.requests()[asked_before..]
                .iter()
                .filter(|request| request.path() == path)
                .map(|request| request.range().unwrap().0)
                .collect();
            assert!(
                !asked.is_empty() && asked.iter().all(|from| *from >= SPAN),
                "{path}: {asked:?}"
            );
        }
    });
    host.shutdown();
}

#[test]
fn an_engine_that_is_to_shut_down_when_idle_lets_its_downloads_come_to_their_end_first() {
    // A second for each file.
    let content = Content::new(9160, 256 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();

    let host = lab.start();
    let ended = host.ended();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // One place: the second download waits for it. A third is paused, and waits for
        // nothing.
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let first = session.add(&lab, &server.url("/first.bin"), json!({})).await;
        let second = session.add(&lab, &server.url("/second.bin"), json!({})).await;
        let paused = session
            .add(&lab, &server.url("/paused.bin"), json!({ "start_paused": true }))
            .await;
        session.until_state(first.id, DownloadState::Downloading).await;

        let answer: ShutdownResult = session
            .ok(method::ENGINE_SHUTDOWN, json!({ "mode": "when_idle" }))
            .await;
        assert_eq!(answer.mode, ShutdownMode::WhenIdle);

        // The engine goes on: it answers, and gives the place that becomes free.
        assert!(!*ended.borrow());
        assert_eq!(
            session.states().await,
            BTreeMap::from([
                (first.id, DownloadState::Downloading),
                (second.id, DownloadState::Queued),
                (paused.id, DownloadState::Paused),
            ])
        );
        let heard = session
            .until_all(&[first.id, second.id], DownloadState::Completed)
            .await;
        let (most, order) = places_given(&heard);
        assert_eq!((most, order), (1, vec![first.id, second.id]));

        // Nothing is at work and nothing waits for a place: it has ended. The download that
        // is paused did not hold it up.
        let mut ended = ended.clone();
        tokio::time::timeout(PATIENCE, ended.wait_for(|ended| *ended))
            .await
            .expect("the engine ends in time")
            .unwrap();
        assert_eq!(lab.write_ahead_log(), 0);
        let response = session
            .call(method::DOWNLOADS_LIST, json!({ "length": 10 }))
            .await;
        assert_eq!(response.error.unwrap().code, ErrorCode::EngineUnavailable);
        assert_file_is(&lab.downloads().join("first.bin"), content);
        assert_file_is(&lab.downloads().join("second.bin"), content);
    });
    host.shutdown();

    // On record: two complete, and the third as it was.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(
            session.states().await,
            BTreeMap::from([
                (1, DownloadState::Completed),
                (2, DownloadState::Completed),
                (3, DownloadState::Paused),
            ])
        );
    });
    host.shutdown();
}

#[test]
fn a_data_folder_has_one_engine_at_a_time() {
    let content = Content::new(9170, 64 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    // A second one on the same folder ends before it has opened anything.
    match ServiceHost::start(lab.config()) {
        Err(HostError::Lock(LockError::InUse(folder))) => assert_eq!(folder, lab.paths().data_dir),
        Err(other) => panic!("{other}"),
        Ok(_) => panic!("a second engine was started on the data folder of the first"),
    }
    // The first is not disturbed by it.
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session.add(&lab, &server.url("/still.bin"), json!({})).await;
        session.until_state(added.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("still.bin"), content);
    });
    host.shutdown();

    // When it has ended, the folder is free.
    let next = lab.start();
    run(async {
        let session = Session::connect(&next, &[]).await;
        assert_eq!(session.list().await.len(), 1);
    });
    next.shutdown();
}

#[test]
fn a_client_that_does_not_read_its_events_is_told_how_many_it_lost_and_loses_nothing_else() {
    /// How many events the engine keeps for a client that does not read them.
    const KEPT: u64 = 4096;
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut reader = Session::connect(&host, &["downloads"]).await;
        let mut sleeper = Session::connect(&host, &["downloads"]).await;

        // Five thousand downloads, a thousand with each request. They start paused: nothing
        // is asked of the address, at which nothing listens.
        let mut told = Vec::new();
        for batch in 0..5 {
            let urls: Vec<String> = (0..1000)
                .map(|number| format!("http://127.0.0.1:9/batch-{batch}/file-{number}.bin"))
                .collect();
            let added: AddBatchResult = reader
                .ok(
                    method::DOWNLOADS_ADD_BATCH,
                    json!({ "urls": urls, "options": lab.options(json!({ "start_paused": true })) }),
                )
                .await;
            assert_eq!(all_added(&added).len(), 1000);
            // This client reads what it is told between its requests.
            let mut count = 0;
            told.extend(
                reader
                    .until("a thousand downloads", |_| {
                        count += 1;
                        count == 1000
                    })
                    .await,
            );
        }
        // It was told of every one, in the order in which they were put on record.
        let ids: Vec<u64> = told
            .iter()
            .map(|event| match event {
                Heard::Added(row) => row.id,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(ids, (1..=5000).collect::<Vec<u64>>());

        // The other one read nothing all the while. It has what the engine keeps for a
        // client, the oldest first: 4,096 events as they happened, each the download of its
        // number.
        for expected in 1..=KEPT {
            match sleeper.hear_within(PATIENCE).await {
                Some(Heard::Added(row)) => assert_eq!(row.id, expected),
                other => panic!("in the place of download {expected}: {other:?}"),
            }
        }
        // The rest it was not sent, and since Phase 5B it is told so: in the place where they
        // would have stood, how many they were (docs/api.md, section 1.7). Every event that
        // was made for it is accounted for: 4,096 and 904 are 5,000.
        assert_eq!(
            sleeper.hear_within(PATIENCE).await,
            Some(Heard::Lost(5000 - KEPT))
        );
        assert_eq!(sleeper.hear_for(Duration::from_millis(300)).await, []);
        // The one that read lost nothing, and was told of no loss.
        assert_eq!(reader.told_so_far(), []);

        // What the client shows is out of date from that place on, so it reads again: the
        // counts say what is on record, the downloads it was not told of among it.
        let counts: DownloadCounts = sleeper.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!((counts.all, counts.paused), (5000, 5000));

        // It has lost events and nothing else: it is answered, and told what happens next.
        let list: ListResult = sleeper
            .ok(
                method::DOWNLOADS_LIST,
                json!({ "length": 1, "order": "descending" }),
            )
            .await;
        assert_eq!((list.matching, list.rows[0].id), (5000, 5000));
        let removed: IdsResult = sleeper
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [5000], "delete_file": false }),
            )
            .await;
        assert_eq!(taken_and_refused(&removed), (vec![5000], vec![]));
        let next = sleeper.hear_within(PATIENCE).await;
        assert!(
            matches!(&next, Some(Heard::Removed(row)) if row.id == 5000),
            "{next:?}"
        );
    });
    host.shutdown();
}

// ---------------------------------------------------------------------------------------------
// Waiting for the user: `downloads.resolve` and `downloads.refresh_url`
// (docs/phase-5a-plan.md, section 4.5, and step 6 of its section 5)
// ---------------------------------------------------------------------------------------------

/// An answer of `kind` as a request carries it.
fn answer_of(kind: AnswerKind) -> Value {
    match kind {
        AnswerKind::Credentials => {
            json!({ "kind": "credentials", "user": "carol", "password": "pa55word-7f3a" })
        }
        other => json!({ "kind": other.as_str() }),
    }
}

/// The failure a download that waits under `kind` has on record, where the engine left it.
const fn code_of(kind: AttentionKind) -> ErrorCode {
    match kind {
        AttentionKind::UrlExpired => ErrorCode::UrlExpired,
        AttentionKind::Credentials => ErrorCode::AuthRequired,
        AttentionKind::FileExists => ErrorCode::FsExists,
        AttentionKind::DiskFull => ErrorCode::DiskFull,
        AttentionKind::SourceChanged => ErrorCode::SourceChanged,
        AttentionKind::PrivateTarget => ErrorCode::UrlBlocked,
        AttentionKind::ProxySetting => ErrorCode::ProxySetting,
        AttentionKind::CannotContinue => ErrorCode::PartMissing,
        AttentionKind::DigestMismatch => ErrorCode::HashMismatch,
    }
}

/// A record as a download leaves it that waits under `kind`.
fn waiting_under(kind: AttentionKind) -> storage::DownloadPatch {
    storage::DownloadPatch::new()
        .status(DownloadState::NeedsAttention)
        .attention(Some(kind))
        .error(Some((code_of(kind), "left by the run before")))
}

/// What the history of a download says of the answers it was given: what it waited for, and
/// the answer.
fn answers_in(detail: &DownloadDetail) -> Vec<(AttentionKind, AnswerKind)> {
    detail
        .history
        .iter()
        .filter(|entry| entry.kind == HistoryKind::Answered)
        .map(|entry| (entry.attention.unwrap(), entry.answer.unwrap()))
        .collect()
}

/// The kinds of the entries of a history, without the changes of state.
fn occasions_in(detail: &DownloadDetail) -> Vec<HistoryKind> {
    detail
        .history
        .iter()
        .map(|entry| entry.kind)
        .filter(|kind| *kind != HistoryKind::State)
        .collect()
}

#[test]
fn an_answer_that_does_not_belong_to_what_a_download_waits_for_is_refused_and_changes_nothing() {
    let lab = Lab::new();
    // Nothing listens there, and nothing is asked: every download here is at rest.
    let url = |name: &str| format!("http://127.0.0.1:9/{name}.bin");

    // One download for each kind of wait, and three that wait for nothing. They are put on
    // record paused, and the record of each is then written as a run leaves a download that
    // waits under its kind.
    let host = lab.start();
    let (ids, paused, proxied) = run(async {
        let session = Session::connect(&host, &[]).await;
        let mut ids = Vec::new();
        for kind in AttentionKind::ALL {
            let added = session
                .add(&lab, &url(kind.as_str()), json!({ "start_paused": true }))
                .await;
            ids.push((*kind, added.id));
        }
        let paused = session
            .add(&lab, &url("paused"), json!({ "start_paused": true }))
            .await;
        let proxied = session
            .add(&lab, &url("proxied"), json!({ "start_paused": true }))
            .await;
        (ids, paused.id, proxied.id)
    });
    host.shutdown();
    let mut patches: Vec<(i64, storage::DownloadPatch)> = ids
        .iter()
        .map(|(kind, id)| (i64::try_from(*id).unwrap(), waiting_under(*kind)))
        .collect();
    // A proxy on the way asked for a sign-in: the same kind of wait, for another party.
    patches.push((
        i64::try_from(proxied).unwrap(),
        storage::DownloadPatch::new()
            .status(DownloadState::NeedsAttention)
            .attention(Some(AttentionKind::Credentials))
            .error(Some((
                ErrorCode::ProxyAuthRequired,
                "the proxy asks for a sign-in",
            ))),
    ));
    between_runs(&lab, patches);

    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let before = session.list().await;
        assert_eq!(before.len(), AttentionKind::ALL.len() + 2);

        // Every answer the vocabulary has, to every kind of wait: the ones that do not belong
        // are refused, each as a conflict that says what the download waits for.
        let mut refused = 0;
        for (kind, id) in &ids {
            for answer in AnswerKind::ALL {
                if kind.takes(*answer) {
                    continue;
                }
                let error = session
                    .refused(
                        method::DOWNLOADS_RESOLVE,
                        json!({ "id": id, "answer": answer_of(*answer) }),
                    )
                    .await;
                assert_eq!(
                    error,
                    ErrorBody::conflict(format!(
                        "download {id} waits under `{kind}`, which does not take the answer `{answer}`"
                    )),
                    "{kind} answered with {answer}"
                );
                refused += 1;
            }
        }
        // Nine kinds, eight answers, and twelve places where an answer belongs.
        assert_eq!(refused, 9 * 8 - 12);

        // A download that waits for nothing has nothing to be answered, whatever is said.
        for answer in AnswerKind::ALL {
            let error = session
                .refused(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": paused, "answer": answer_of(*answer) }),
                )
                .await;
            assert_eq!(
                error,
                ErrorBody::conflict(format!("download {paused} waits for no answer")),
                "{answer}"
            );
        }
        // One that is not on record is not found.
        let error = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": 999, "answer": { "kind": "try_again" } }),
            )
            .await;
        assert_eq!(error, ErrorBody::not_found(999));
        // What a proxy asks for is asked of every download that goes through it: it is a
        // setting of the engine, and no answer to one download.
        let error = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": proxied, "answer": answer_of(AnswerKind::Credentials) }),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "download {proxied} waits for the sign-in of a proxy, which is a setting of the engine \
                 and no answer to one download"
            ))
        );

        // An answer that is no answer of the protocol, or says more than its kind takes, is
        // refused before anybody looks at the download; nothing of it is repeated.
        for answer in [
            json!({ "kind": "shrug" }),
            json!({ "kind": "try_again", "password": "pa55word-7f3a" }),
            json!({ "kind": "credentials", "user": "carol" }),
            json!({ "kind": "rename", "to": "other.bin" }),
        ] {
            let error = session
                .refused(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": ids[0].1, "answer": answer }),
                )
                .await;
            assert_eq!(error.code, ErrorCode::BadRequest, "{answer}");
            assert!(!error.message.contains("pa55word") && !error.message.contains("carol"));
        }

        // Nothing was changed by any of it, and nobody was told anything.
        assert_eq!(session.list().await, before);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
        for (_, id) in &ids {
            assert_eq!(answers_in(&session.get(*id).await), []);
        }
    });
    host.shutdown();
    assert!(!lab.anything_on_the_disk_holds("pa55word"));
}

#[test]
fn a_download_that_is_told_to_try_again_asks_again_with_what_it_holds() {
    let content = Content::new(9200, 400 * KIB);
    let file = FileResource::new(content);
    let renewed = Arc::new(AtomicBool::new(false));
    let is_renewed = Arc::clone(&renewed);
    // The address of one file works for two requests. Then it has expired, until it is renewed.
    let server = TestServer::start(move |request| {
        if request.path() == "/signed.bin" && request.index >= 2 && !is_renewed.load(Ordering::SeqCst) {
            return Reply::web_page(403, "This link has expired.");
        }
        file.respond(request)
    });
    let lab = Lab::new();

    // Two downloads that a run before left waiting: for room on the disk, and for a proxy
    // setting that could be followed. Nothing of their files was fetched.
    let host = lab.start();
    let (no_room, no_way) = run(async {
        let session = Session::connect(&host, &[]).await;
        let no_room = session
            .add(&lab, &server.url("/no-room.bin"), json!({ "start_paused": true }))
            .await;
        let no_way = session
            .add(&lab, &server.url("/no-way.bin"), json!({ "start_paused": true }))
            .await;
        (no_room.id, no_way.id)
    });
    host.shutdown();
    between_runs(
        &lab,
        vec![
            (
                i64::try_from(no_room).unwrap(),
                waiting_under(AttentionKind::DiskFull),
            ),
            (
                i64::try_from(no_way).unwrap(),
                waiting_under(AttentionKind::ProxySetting),
            ),
        ],
    );

    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // A third whose address expires while it is fetched.
        let signed = session.add(&lab, &server.url("/signed.bin"), json!({})).await.id;
        session.until_state(signed, DownloadState::NeedsAttention).await;
        assert_eq!(session.get(signed).await.download.downloaded_size, 2 * SPAN);
        session.told_so_far();
        let asked_before = requests_for(&server, "/signed.bin").len();
        renewed.store(true, Ordering::SeqCst);

        for (id, kind) in [
            (signed, AttentionKind::UrlExpired),
            (no_room, AttentionKind::DiskFull),
            (no_way, AttentionKind::ProxySetting),
        ] {
            let row: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": id, "answer": { "kind": "try_again" } }),
                )
                .await;
            // The answer is the row as the answer left it: it waits for a place, and for
            // nothing else.
            assert_eq!(
                (row.id, row.state, row.error, row.attention),
                (id, DownloadState::Queued, None, None),
                "{kind}"
            );
        }
        session
            .until_all(&[signed, no_room, no_way], DownloadState::Completed)
            .await;
        for name in ["signed.bin", "no-room.bin", "no-way.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
        }
        // The one that held part of its file went on from it.
        let asked: Vec<u64> = requests_for(&server, "/signed.bin")[asked_before..]
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert!(
            !asked.is_empty() && asked.iter().all(|from| *from >= 2 * SPAN),
            "{asked:?}"
        );

        // The history of each says what it waited for and what it was answered.
        for (id, kind) in [
            (signed, AttentionKind::UrlExpired),
            (no_room, AttentionKind::DiskFull),
            (no_way, AttentionKind::ProxySetting),
        ] {
            let detail = session.get(id).await;
            assert_eq!(answers_in(&detail), [(kind, AnswerKind::TryAgain)], "{kind}");
        }
        // Of the one that went on from what it held it also says that, and how much; and of
        // each that its file was checked when it was whole.
        let detail = session.get(signed).await;
        assert_eq!(
            occasions_in(&detail),
            [
                HistoryKind::Added,
                HistoryKind::Answered,
                HistoryKind::TakenUp,
                HistoryKind::Verified
            ]
        );
        let taken_up = detail
            .history
            .iter()
            .find(|entry| entry.kind == HistoryKind::TakenUp)
            .unwrap();
        assert_eq!(taken_up.bytes, Some(2 * SPAN));
        let verified = detail
            .history
            .iter()
            .rev()
            .find(|entry| entry.kind == HistoryKind::Verified);
        assert_eq!(verified.unwrap().integrity, Some(IntegrityLevel::SizeVerified));
        // An answer comes before the state it leads to.
        let answered = detail
            .history
            .iter()
            .position(|entry| entry.kind == HistoryKind::Answered)
            .unwrap();
        assert_eq!(detail.history[answered + 1].state, Some(DownloadState::Queued));
        // A download that is complete waits for nothing any more.
        let error = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": signed, "answer": { "kind": "try_again" } }),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!("download {signed} waits for no answer"))
        );
    });
    host.shutdown();
}

#[test]
fn a_user_and_a_password_are_the_answer_to_a_server_that_asks_for_them() {
    let content = Content::new(9201, 150 * KIB);
    let server = private_server(content, CAROL);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let id = session.add(&lab, &server.url("/locked.bin"), json!({})).await.id;
        let mut heard = session.until_state(id, DownloadState::NeedsAttention).await;
        assert_eq!(last_row(&heard).attention, Some(AttentionKind::Credentials));

        // A password that is not the server's: the download asks with it, is turned away, and
        // waits again.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": id, "answer": { "kind": "credentials", "user": "carol", "password": "not-the-password" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        heard.extend(session.until_state(id, DownloadState::NeedsAttention).await);
        assert_eq!(last_row(&heard).error, Some(ErrorCode::AuthRequired));
        // It is asked again, as every time a download begins to wait.
        let asked = session
            .until("the question", |heard| matches!(heard, Heard::Attention(_)))
            .await;
        assert_eq!(
            asked.last(),
            Some(&Heard::Attention(AttentionRequired {
                id,
                kind: AttentionKind::Credentials,
                answers: vec![AnswerKind::Credentials],
            }))
        );

        // The right ones.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": id, "answer": answer_of(AnswerKind::Credentials) }),
            )
            .await;
        heard.extend(session.until_state(id, DownloadState::Completed).await);
        assert_file_is(&lab.downloads().join("locked.bin"), content);
        // The server was sent what the user gave, last of all the user's second answer.
        let requests = requests_for(&server, "/locked.bin");
        assert_eq!(requests.last().unwrap().header("authorization"), Some(CAROL));
        assert_eq!(requests[0].header("authorization"), None);

        // Nothing that was answered or told says who, or with what; the history says that an
        // answer was given, twice, and no more.
        let detail = session.get(id).await;
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::Credentials, AnswerKind::Credentials); 2]
        );
        let said = format!("{heard:?} {detail:?} {:?}", session.list().await);
        for secret in ["carol", "pa55word", "not-the-password", "Y2Fyb2w6"] {
            assert!(!said.contains(secret), "{secret} was said: {said}");
        }
    });
    host.shutdown();
    for secret in [
        "carol",
        "pa55word-7f3a",
        "not-the-password",
        "Y2Fyb2w6cGE1NXdvcmQtN2YzYQ",
    ] {
        assert!(!lab.anything_on_the_disk_holds(secret), "{secret} is on the disk");
    }
}

#[test]
fn a_file_of_the_same_name_is_answered_by_rename_overwrite_or_skip() {
    let content = Content::new(9202, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();
    for name in ["renamed.bin", "replaced.bin", "left.bin"] {
        std::fs::write(lab.downloads().join(name), b"here before").unwrap();
    }

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["renamed.bin", "replaced.bin", "left.bin"] {
            let id = session
                .add(&lab, &server.url(&format!("/{name}")), json!({}))
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            assert_eq!(
                last_row(&heard).attention,
                Some(AttentionKind::FileExists),
                "{name}"
            );
            ids.push(id);
        }
        let [renamed, replaced, left] = ids[..] else {
            panic!("three downloads");
        };
        session.told_so_far();
        let asked_before = server.requests().len();

        // Rename: the file that was there stays, and the download's gets a free name.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": renamed, "answer": { "kind": "rename" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        let done = last_row(&session.until_state(renamed, DownloadState::Completed).await);
        let new_name = done.file_name.unwrap();
        assert_ne!(new_name, "renamed.bin");
        assert_file_is(&lab.downloads().join(&new_name), content);
        assert_eq!(
            std::fs::read(lab.downloads().join("renamed.bin")).unwrap(),
            b"here before"
        );
        assert_eq!(session.get(renamed).await.conflict_policy, ConflictPolicy::Rename);

        // Overwrite: the download's file takes the place of the one that was there.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": replaced, "answer": { "kind": "overwrite" } }),
            )
            .await;
        session.until_state(replaced, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("replaced.bin"), content);
        assert_eq!(
            session.get(replaced).await.conflict_policy,
            ConflictPolicy::Overwrite
        );

        // Skip: the file that was there is left, and the download is at rest. Nothing is asked
        // of the server for it.
        let asked_for_the_two = server.requests().len();
        assert!(asked_for_the_two > asked_before);
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": left, "answer": { "kind": "skip" } }),
            )
            .await;
        assert_eq!(
            (row.state, row.error, row.attention),
            (DownloadState::Stopped, None, None)
        );
        let heard = session.until_state(left, DownloadState::Stopped).await;
        assert_eq!(states_of(&heard, left), [DownloadState::Stopped]);
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(server.requests().len(), asked_for_the_two);
        assert_eq!(
            std::fs::read(lab.downloads().join("left.bin")).unwrap(),
            b"here before"
        );
        assert_eq!(session.get(left).await.conflict_policy, ConflictPolicy::Skip);

        let mut files = vec![
            "left.bin".to_owned(),
            new_name,
            "renamed.bin".to_owned(),
            "replaced.bin".to_owned(),
        ];
        files.sort();
        assert_eq!(lab.files(), files);
        for (id, answer) in [
            (renamed, AnswerKind::Rename),
            (replaced, AnswerKind::Overwrite),
            (left, AnswerKind::Skip),
        ] {
            assert_eq!(
                answers_in(&session.get(id).await),
                [(AttentionKind::FileExists, answer)]
            );
        }
    });
    host.shutdown();
}

#[test]
fn a_download_that_cannot_go_on_with_what_it_has_starts_over_when_it_is_told_to() {
    let first = Content::new(9203, 6 * SPAN);
    let second = Content::new(9204, 6 * SPAN);
    let changed = Arc::new(AtomicBool::new(false));
    let has_changed = Arc::clone(&changed);
    let old = FileResource::new(first);
    // The file that takes its place has other bytes, another tag and a later date. (Another tag
    // alone, with the size and the date as they were, is what a second machine of the same
    // server sends for the same file, and the engine does not read it as a change:
    // docs/download-engine.md, section 7.)
    let mut new = FileResource::new(second);
    new.last_modified = Some("Wed, 02 Dec 2026 08:30:00 GMT".to_owned());
    // One file is replaced by the other after its third piece has been asked for. A second file
    // is sent slowly, and stays what it is.
    let server = TestServer::start(move |request| {
        if request.path() == "/replaced.bin" {
            if request.index >= 3 {
                has_changed.store(true, Ordering::SeqCst);
            }
            return if has_changed.load(Ordering::SeqCst) {
                new.respond(request)
            } else {
                old.respond(request)
            };
        }
        old.respond(request).throttled(SLOW)
    });
    let lab = Lab::new();
    // A file that has changed is not begun again by this engine: it asks at once.
    let mut config = lab.config();
    config.engine.max_restarts = 0;
    let host = ServiceHost::start(config).unwrap();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;

        // --- The file on the server is another one ----------------------------------------------
        let replaced = session
            .add(
                &lab,
                &server.url("/replaced.bin"),
                json!({ "max_connections": 1 }),
            )
            .await
            .id;
        let heard = session.until_state(replaced, DownloadState::NeedsAttention).await;
        let row = last_row(&heard);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::SourceChanged), Some(AttentionKind::SourceChanged))
        );
        assert!(row.downloaded_size > 0);
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": replaced, "answer": { "kind": "start_over" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        session.until_state(replaced, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("replaced.bin"), second);
        let detail = session.get(replaced).await;
        assert_eq!(detail.generation, 1);
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::SourceChanged, AnswerKind::StartOver)]
        );
        // Begun again because the user said so: the entry names no failure.
        let begun_again: Vec<Option<ErrorCode>> = detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::StartedOver)
            .map(|entry| entry.error)
            .collect();
        assert_eq!(begun_again, [None]);

        // --- The partial file is gone ----------------------------------------------------------
        let gone = session.add(&lab, &server.url("/gone.bin"), json!({})).await.id;
        session.until_state(gone, DownloadState::Downloading).await;
        eventually("a piece of the file", || {
            requests_for(&server, "/gone.bin").len() >= 2
        })
        .await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [gone] }))
            .await;
        session.until_state(gone, DownloadState::Paused).await;
        let partial = session.get(gone).await.partial_path.unwrap();
        std::fs::remove_file(&partial).unwrap();
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [gone] }))
            .await;
        let heard = session.until_state(gone, DownloadState::NeedsAttention).await;
        let row = last_row(&heard);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::PartMissing), Some(AttentionKind::CannotContinue))
        );
        assert_eq!(
            session
                .until("the question", |heard| matches!(heard, Heard::Attention(_)))
                .await
                .last(),
            Some(&Heard::Attention(AttentionRequired {
                id: gone,
                kind: AttentionKind::CannotContinue,
                answers: vec![AnswerKind::StartOver],
            }))
        );
        // Starting it is no answer to that: it would find the same.
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [gone] }))
            .await;
        assert_eq!(
            taken_and_refused(&started),
            (vec![], vec![(gone, ErrorCode::Conflict)])
        );
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": gone, "answer": { "kind": "start_over" } }),
            )
            .await;
        session.until_state(gone, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("gone.bin"), first);
        let detail = session.get(gone).await;
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::CannotContinue, AnswerKind::StartOver)]
        );
        assert_eq!(lab.files(), ["gone.bin", "replaced.bin"]);
    });
    host.shutdown();
}

#[test]
fn a_download_from_a_page_reaches_the_local_network_only_when_the_user_allows_it() {
    let content = Content::new(9205, 100 * KIB);
    let server = server(content);
    let lab = Lab::new();
    // Two downloads as the browser's bridge will hand them over (Phase 7): their addresses were
    // found on pages. Until then such a record is written by nobody but a test.
    lab.start().shutdown();
    let database = storage::Database::open(&lab.paths().database_file()).unwrap();
    let ids = run(async {
        let captured = |name: &str| storage::NewDownload {
            url: server.url(&format!("/{name}")),
            wanted_name: None,
            name_from_address: None,
            destination: lab.folder(),
            requested_by: storage::RequestedBy::Captured,
            referrer: None,
            conflict_policy: ConflictPolicy::Ask,
            expected_digest: None,
            size_cap: None,
            max_connections: None,
            speed_limit: None,
            priority: Priority::Normal,
            paused: false,
            queue: None,
            category: None,
            browser: None,
            source_kind: storage::SourceKind::Http,
        };
        let rows = database
            .add_downloads(vec![captured("allowed.bin"), captured("not-allowed.bin")])
            .await
            .unwrap();
        [rows[0].id, rows[1].id].map(|id| u64::try_from(id).unwrap())
    });
    database.close();
    let [allowed, not_allowed] = ids;

    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // Both were taken up at the start, and neither was let through.
        let deadline = Instant::now() + PATIENCE;
        loop {
            let states = session.states().await;
            if ids
                .iter()
                .all(|id| states.get(id) == Some(&DownloadState::NeedsAttention))
            {
                break;
            }
            assert!(Instant::now() < deadline, "the two never waited: {states:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        for id in ids {
            let detail = session.get(id).await;
            assert_eq!(
                (detail.download.error, detail.download.attention),
                (Some(ErrorCode::UrlBlocked), Some(AttentionKind::PrivateTarget))
            );
            assert!(!detail.private_allowed);
        }
        assert!(server.requests().is_empty());

        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": allowed, "answer": { "kind": "allow_private" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        session.until_state(allowed, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("allowed.bin"), content);
        let detail = session.get(allowed).await;
        assert!(detail.private_allowed);
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::PrivateTarget, AnswerKind::AllowPrivate)]
        );

        // The word was for that one download. The other still waits, and was sent nowhere.
        let other = session.get(not_allowed).await;
        assert_eq!(other.download.state, DownloadState::NeedsAttention);
        assert!(!other.private_allowed);
        assert!(
            server
                .requests()
                .iter()
                .all(|request| request.path() == "/allowed.bin")
        );
    });
    host.shutdown();
}

#[test]
fn an_answer_that_waits_with_a_download_for_its_place_survives_the_engines_end() {
    // Phase 11, subphase 11D (docs/roadmap.md, section 2.1, row 7; docs/database.md, section
    // 3.10): what the user answered is on record with the download that waits for its place,
    // and the start that takes the download up does as the answer says.
    let wrong = Content::new(9208, 200 * KIB);
    let right = Content::new(9209, 200 * KIB);
    let published = Arc::new(AtomicBool::new(false));
    let is_published = Arc::clone(&published);
    let (first, second) = (FileResource::new(wrong), FileResource::new(right));
    let server = TestServer::start(move |request| {
        if is_published.load(Ordering::SeqCst) {
            second.respond(request)
        } else {
            first.respond(request)
        }
    });
    let lab = Lab::new();
    let database = lab.paths().database_file();

    let host = lab.start();
    let (kept, over) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["kept.iso", "over.iso"] {
            let id = session
                .add(
                    &lab,
                    &server.url(&format!("/{name}")),
                    json!({ "digest": digest_of(right) }),
                )
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            assert_eq!(last_row(&heard).attention, Some(AttentionKind::DigestMismatch));
            ids.push(id);
        }
        let [kept, over] = ids[..] else {
            panic!("two downloads");
        };
        // The queue is idle: an answered download waits in its line for a place.
        let _: IdsResult = session.ok(method::QUEUES_STOP, json!({ "ids": [1] })).await;
        for (id, answer) in [(kept, "keep_anyway"), (over, "start_over")] {
            let row: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": id, "answer": { "kind": answer } }),
                )
                .await;
            assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            session.states().await,
            BTreeMap::from([(kept, DownloadState::Queued), (over, DownloadState::Queued)])
        );
        (kept, over)
    });
    // The engine ends with the two waiting. The answers are on record with them.
    host.shutdown();
    let answers = |held: &Held| -> Vec<(i64, Option<storage::WaitingAnswer>)> {
        held.downloads
            .iter()
            .map(|(record, _)| (record.row.id, record.row.waiting_answer))
            .collect()
    };
    assert_eq!(
        answers(&held_by(&database)),
        [
            (i64::try_from(kept).unwrap(), Some(storage::WaitingAnswer::Keep)),
            (
                i64::try_from(over).unwrap(),
                Some(storage::WaitingAnswer::StartOver)
            ),
        ]
    );

    // The next start finds them waiting still; the file the digest is of is published by now.
    // Started, the queue takes them up as the answers say: the one is kept as it is, without a
    // word to the server; the other is fetched again from its first byte, and matches.
    published.store(true, Ordering::SeqCst);
    let asked_before = server.requests().len();
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(
            session.states().await,
            BTreeMap::from([(kept, DownloadState::Queued), (over, DownloadState::Queued)])
        );
        let _: IdsResult = session.ok(method::QUEUES_START, json!({ "ids": [1] })).await;
        let done = last_row(&session.until_state(kept, DownloadState::Completed).await);
        assert_eq!(
            (done.integrity, done.error, done.attention),
            (IntegrityLevel::Mismatch, None, None)
        );
        let done = last_row(&session.until_state(over, DownloadState::Completed).await);
        assert_eq!(
            (done.integrity, done.error, done.attention),
            (IntegrityLevel::HashVerified, None, None)
        );
    });
    host.shutdown();
    assert_file_is(&lab.downloads().join("kept.iso"), wrong);
    assert_file_is(&lab.downloads().join("over.iso"), right);
    let asked_since: Vec<String> = server.requests()[asked_before..]
        .iter()
        .map(|request| request.path().to_owned())
        .collect();
    assert!(
        !asked_since.is_empty() && asked_since.iter().all(|path| path == "/over.iso"),
        "{asked_since:?}"
    );
    // Taken up, the answers are done with: nothing waits on record any more.
    assert_eq!(
        answers(&held_by(&database)),
        [
            (i64::try_from(kept).unwrap(), None),
            (i64::try_from(over).unwrap(), None)
        ]
    );
}

#[test]
fn a_file_whose_digest_does_not_match_is_downloaded_again_or_kept_as_the_user_says() {
    let wrong = Content::new(9206, 200 * KIB);
    let right = Content::new(9207, 200 * KIB);
    let published = Arc::new(AtomicBool::new(false));
    let is_published = Arc::clone(&published);
    let (first, second) = (FileResource::new(wrong), FileResource::new(right));
    // The file the digest is of is put there later.
    let server = TestServer::start(move |request| {
        if is_published.load(Ordering::SeqCst) {
            second.respond(request)
        } else {
            first.respond(request)
        }
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["kept.iso", "again.iso", "mistyped.iso"] {
            let id = session
                .add(
                    &lab,
                    &server.url(&format!("/{name}")),
                    json!({ "digest": digest_of(right) }),
                )
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            let row = last_row(&heard);
            assert_eq!(
                (row.error, row.attention, row.integrity),
                (
                    Some(ErrorCode::HashMismatch),
                    Some(AttentionKind::DigestMismatch),
                    IntegrityLevel::Mismatch
                ),
                "{name}"
            );
            assert_eq!(row.downloaded_size, wrong.len());
            ids.push(id);
        }
        let [kept, again, mistyped] = ids[..] else {
            panic!("three downloads");
        };
        // None of the files has its name: they are partial files, each with every byte.
        assert!(
            lab.files().iter().all(|name| name.ends_with(".dlmpart")),
            "{:?}",
            lab.files()
        );
        let detail = session.get(kept).await;
        assert_eq!(detail.computed_digest, Some(digest_of(wrong)));
        assert_eq!(detail.reference_digest.unwrap().digest, digest_of(right));
        session.told_so_far();
        let asked_before = server.requests().len();

        // Kept anyway: the file gets its name as it is, no server is asked anything, and the
        // download is complete and on record as kept against a mismatch.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": kept, "answer": { "kind": "keep_anyway" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        let done = last_row(&session.until_state(kept, DownloadState::Completed).await);
        assert_eq!(
            (done.integrity, done.error, done.attention),
            (IntegrityLevel::Mismatch, None, None)
        );
        assert_file_is(&lab.downloads().join("kept.iso"), wrong);
        assert_eq!(server.requests().len(), asked_before);
        let detail = session.get(kept).await;
        assert_eq!(detail.computed_digest, Some(digest_of(wrong)));
        assert_eq!(detail.reference_digest.as_ref().unwrap().digest, digest_of(right));
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::DigestMismatch, AnswerKind::KeepAnyway)]
        );
        // Checked once, and found not to match; it was not checked again to be kept.
        let checks: Vec<Option<IntegrityLevel>> = detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::Verified)
            .map(|entry| entry.integrity)
            .collect();
        assert_eq!(checks, [Some(IntegrityLevel::Mismatch)]);

        // A digest that was typed wrongly, and is corrected while the download waits: the file
        // is to have the digest it has. Since step 9 of Phase 5A the digest that is given is
        // itself the answer (docs/roadmap.md, D63): the download leaves its wait at once, the
        // file is read again, and it is complete as the file that was asked for. Until then
        // the download went on waiting, and was told to keep the file to the same end. No
        // server is asked anything, and nothing on record says of two equal digests that they
        // differ.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": mistyped, "digest": digest_of(wrong) }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        let done = last_row(&session.until_state(mistyped, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("mistyped.iso"), wrong);
        assert_eq!(server.requests().len(), asked_before);
        // It waits for no answer any more.
        let refused = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": mistyped, "answer": { "kind": "keep_anyway" } }),
            )
            .await;
        assert_eq!(refused.code, ErrorCode::Conflict);
        let detail = session.get(mistyped).await;
        assert_eq!(detail.computed_digest, Some(digest_of(wrong)));
        assert_eq!(detail.reference_digest.as_ref().unwrap().digest, digest_of(wrong));
        let checks: Vec<Option<IntegrityLevel>> = detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::Verified)
            .map(|entry| entry.integrity)
            .collect();
        assert_eq!(
            checks,
            [Some(IntegrityLevel::Mismatch), Some(IntegrityLevel::HashVerified)]
        );

        // Downloaded again, now that the publisher has put the right file there.
        published.store(true, Ordering::SeqCst);
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": again, "answer": { "kind": "start_over" } }),
            )
            .await;
        let done = last_row(&session.until_state(again, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("again.iso"), right);
        let detail = session.get(again).await;
        assert_eq!(detail.computed_digest, Some(digest_of(right)));
        assert_eq!(detail.generation, 1);
        let checks: Vec<Option<IntegrityLevel>> = detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::Verified)
            .map(|entry| entry.integrity)
            .collect();
        assert_eq!(
            checks,
            [Some(IntegrityLevel::Mismatch), Some(IntegrityLevel::HashVerified)]
        );
        assert_eq!(lab.files(), ["again.iso", "kept.iso", "mistyped.iso"]);
    });
    host.shutdown();
}

#[test]
fn a_download_whose_address_has_expired_goes_on_from_a_new_one_with_what_it_holds() {
    let content = Content::new(9210, 6 * SPAN);
    let other = Content::new(9211, 6 * SPAN);
    let (same, another) = (FileResource::new(content), FileResource::new(other));
    // Every address under `/old/` works for two requests and has expired then. `/new/` has the
    // same file; `/other/` has another one.
    let asked_of_old = Arc::new(std::sync::Mutex::new(BTreeMap::<String, u32>::new()));
    let counts = Arc::clone(&asked_of_old);
    let server = TestServer::start(move |request| {
        let path = request.path().to_owned();
        if path.starts_with("/old/") {
            let mut counts = counts.lock().unwrap();
            let count = counts.entry(path).or_insert(0);
            *count += 1;
            if *count > 2 {
                return Reply::web_page(403, "This link has expired.");
            }
            return same.respond(request);
        }
        if path.starts_with("/other/") {
            return another.respond(request);
        }
        same.respond(request)
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["same.bin", "another.bin"] {
            let id = session
                .add(
                    &lab,
                    &server.url(&format!("/old/{name}?signature=old")),
                    json!({}),
                )
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            assert_eq!(
                last_row(&heard).attention,
                Some(AttentionKind::UrlExpired),
                "{name}"
            );
            assert_eq!(session.get(id).await.download.downloaded_size, 2 * SPAN);
            ids.push(id);
        }
        let [same_file, another_file] = ids[..] else {
            panic!("two downloads");
        };
        session.told_so_far();

        // --- The new address has the same file -------------------------------------------------
        let new_url = server.url("/new/same.bin?signature=fresh");
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": same_file, "url": new_url }),
            )
            .await;
        // The row has the new address, and the download waits for a place and for nothing else.
        assert_eq!(
            (row.url.as_str(), row.state, row.error, row.attention),
            (new_url.as_str(), DownloadState::Queued, None, None)
        );
        let heard = session.until_state(same_file, DownloadState::Completed).await;
        assert!(
            !heard
                .iter()
                .any(|heard| heard.says(same_file, DownloadState::NeedsAttention))
        );
        assert_file_is(&lab.downloads().join("same.bin"), content);
        // It went on from what it held: nothing it had was asked of the new address.
        let asked: Vec<u64> = requests_for(&server, "/new/same.bin")
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert!(
            !asked.is_empty() && asked.iter().all(|from| *from >= 2 * SPAN),
            "{asked:?}"
        );
        let detail = session.get(same_file).await;
        assert_eq!(detail.generation, 0);
        assert_eq!(detail.download.url, new_url);
        // Where the file came from in the end, without what follows the question mark.
        assert_eq!(
            detail.final_url,
            Some(format!("{}?…", server.url("/new/same.bin")))
        );
        assert_eq!(
            occasions_in(&detail),
            [
                HistoryKind::Added,
                HistoryKind::NewAddress,
                HistoryKind::TakenUp,
                HistoryKind::Verified
            ]
        );
        // The history holds no address.
        let said = format!("{:?}", detail.history);
        assert!(
            !said.contains("signature") && !said.contains("same.bin"),
            "{said}"
        );
        // It is found by the address it has now, and not by the one it had.
        let again = session
            .refused(
                method::DOWNLOADS_ADD,
                json!({ "url": new_url, "options": lab.options(json!({})) }),
            )
            .await;
        assert_eq!(again.code, ErrorCode::Conflict);

        // --- The new address has another file --------------------------------------------------
        let other_url = server.url("/other/another.bin");
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": another_file, "url": other_url }),
            )
            .await;
        assert_eq!(
            (row.url.as_str(), row.state),
            (other_url.as_str(), DownloadState::Queued)
        );
        // The file there is not shown to be the one it holds part of. It does not start over
        // by itself: it asks, and holds what it held.
        let heard = session
            .until_state(another_file, DownloadState::NeedsAttention)
            .await;
        let waiting = last_row(&heard);
        assert_eq!(
            (waiting.error, waiting.attention, waiting.downloaded_size),
            (
                Some(ErrorCode::SourceChanged),
                Some(AttentionKind::SourceChanged),
                2 * SPAN
            )
        );
        assert_eq!(session.get(another_file).await.generation, 0);
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": another_file, "answer": { "kind": "start_over" } }),
            )
            .await;
        session.until_state(another_file, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("another.bin"), other);
        let detail = session.get(another_file).await;
        assert_eq!(detail.generation, 1);
        assert_eq!(
            occasions_in(&detail),
            [
                HistoryKind::Added,
                HistoryKind::NewAddress,
                HistoryKind::TakenUp,
                HistoryKind::Answered,
                HistoryKind::StartedOver,
                HistoryKind::Verified
            ]
        );
        assert_eq!(lab.files(), ["another.bin", "same.bin"]);
    });
    host.shutdown();
}

#[test]
fn a_new_address_is_for_a_download_at_rest_and_leaves_it_where_the_user_put_it() {
    let content = Content::new(9212, 6 * SPAN);
    let slow = slow_server(content);
    let quick = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let complete = session.add(&lab, &quick.url("/complete.bin"), json!({})).await.id;
        session.until_state(complete, DownloadState::Completed).await;
        let at_work = session.add(&lab, &slow.url("/at-work.bin"), json!({})).await.id;
        session.until_state(at_work, DownloadState::Downloading).await;
        let paused = session
            .add(&lab, &slow.url("/paused.bin"), json!({ "start_paused": true }))
            .await
            .id;
        // That the last of them was added is the last thing said so far. It is waited for: an
        // answer can be here before the event that says the same.
        session
            .until(
                "the paused download to be told of as added",
                |heard| matches!(heard, Heard::Added(row) if row.id == paused),
            )
            .await;
        session.told_so_far();
        let before = session.list().await;

        // Not for a download that is complete, nor for one at work; not for one that is not
        // on record; and not with what is no address. What refuses an address repeats nothing
        // of it.
        for (id, url, code, said) in [
            (
                complete,
                quick.url("/else.bin"),
                ErrorCode::Conflict,
                "is complete",
            ),
            (at_work, quick.url("/else.bin"), ErrorCode::Conflict, "is at work"),
            (999, quick.url("/else.bin"), ErrorCode::NotFound, ""),
            (
                paused,
                "ftp://carol:hunter2@files.example/a.bin".to_owned(),
                ErrorCode::UrlInvalid,
                "only http and https addresses are accepted",
            ),
            (
                paused,
                "hunter2".to_owned(),
                ErrorCode::UrlInvalid,
                "the address cannot be read",
            ),
        ] {
            let error = session
                .refused(method::DOWNLOADS_REFRESH_URL, json!({ "id": id, "url": url }))
                .await;
            assert_eq!(error.code, code, "{id}: {}", error.message);
            assert!(error.message.contains(said), "{}", error.message);
            assert!(!error.message.contains("hunter2"), "{}", error.message);
        }
        assert_eq!(session.list().await, before);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // A paused download takes the address and stays paused: the user put it there.
        let new_url = quick.url("/moved/paused.bin");
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": paused, "url": new_url }),
            )
            .await;
        assert_eq!(
            (row.url.as_str(), row.state),
            (new_url.as_str(), DownloadState::Paused)
        );
        let heard = session.hear_within(PATIENCE).await;
        assert!(
            matches!(&heard, Some(Heard::Updated(row)) if row.id == paused && row.url == new_url),
            "{heard:?}"
        );
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
        // Resumed, it asks the new address and no other.
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [paused] }))
            .await;
        session.until_state(paused, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("paused.bin"), content);
        assert!(requests_for(&slow, "/paused.bin").is_empty());
        assert!(!requests_for(&quick, "/moved/paused.bin").is_empty());

        // The one at work is given a new address once it is at rest: stopped, it stays stopped.
        let _: IdsResult = session
            .ok(method::DOWNLOADS_STOP, json!({ "ids": [at_work] }))
            .await;
        session.until_state(at_work, DownloadState::Stopped).await;
        let held = session.get(at_work).await.download.downloaded_size;
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": at_work, "url": quick.url("/moved/at-work.bin") }),
            )
            .await;
        assert_eq!(row.state, DownloadState::Stopped);
        let _: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [at_work] }))
            .await;
        session.until_state(at_work, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("at-work.bin"), content);
        // The same file is there, so what was fetched was kept.
        let asked: Vec<u64> = requests_for(&quick, "/moved/at-work.bin")
            .iter()
            .map(|request| request.range().unwrap().0)
            .collect();
        assert!(
            asked.iter().all(|from| *from >= held.min(SPAN)),
            "{asked:?}, held {held}"
        );
        assert_eq!(session.get(at_work).await.generation, 0);
    });
    host.shutdown();
    assert!(!lab.anything_on_the_disk_holds("hunter2"));
}

#[test]
fn a_user_and_a_password_stay_with_the_party_they_were_given_for() {
    let content = Content::new(9213, 6 * SPAN);
    let file = FileResource::new(content);
    // A server that wants a sign-in, and each of whose addresses expires after it has answered
    // two requests with the file.
    let answered = Arc::new(std::sync::Mutex::new(BTreeMap::<String, u32>::new()));
    let counts = Arc::clone(&answered);
    let first = TestServer::start(move |request| {
        if request.header("authorization") != Some(CAROL) {
            return Reply::empty(401).with_header("WWW-Authenticate", "Basic realm=\"files\"");
        }
        let mut counts = counts.lock().unwrap();
        let count = counts.entry(request.path().to_owned()).or_insert(0);
        *count += 1;
        if *count > 2 {
            return Reply::web_page(403, "This link has expired.");
        }
        file.respond(request)
    });
    // Another party, which asks for nothing; and a third, which wants the same sign-in.
    let open = server(content);
    let locked = private_server(content, CAROL);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let credentials = json!({ "credentials": { "user": "carol", "password": "pa55word-7f3a" } });
        let mut ids = Vec::new();
        for name in ["to-open.bin", "to-locked.bin"] {
            let id = session
                .add(&lab, &first.url(&format!("/{name}")), credentials.clone())
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            assert_eq!(
                last_row(&heard).attention,
                Some(AttentionKind::UrlExpired),
                "{name}"
            );
            ids.push(id);
        }
        let [to_open, to_locked] = ids[..] else {
            panic!("two downloads");
        };

        // A new address at another party, with no sign-in in it: what was given for the first
        // party is not sent there.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": to_open, "url": open.url("/to-open.bin") }),
            )
            .await;
        session.until_state(to_open, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("to-open.bin"), content);
        let requests = open.requests();
        assert!(!requests.is_empty());
        assert!(
            requests
                .iter()
                .all(|request| request.header("authorization").is_none()),
            "the sign-in of one party was sent to another"
        );

        // A new address with a sign-in written into it: it is taken out before the address is
        // put on record, and goes to the party of that address.
        let with_sign_in = locked
            .url("/to-locked.bin")
            .replace("http://", "http://carol:pa55word-7f3a@");
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": to_locked, "url": with_sign_in }),
            )
            .await;
        assert_eq!(row.url, locked.url("/to-locked.bin"));
        session.until_state(to_locked, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("to-locked.bin"), content);
        assert!(
            locked
                .requests()
                .iter()
                .all(|request| request.header("authorization") == Some(CAROL))
        );
        let said = format!("{:?} {:?}", session.list().await, session.get(to_locked).await);
        for secret in ["carol", "pa55word", "Y2Fyb2w6"] {
            assert!(!said.contains(secret), "{secret} was said: {said}");
        }
    });
    host.shutdown();
    for secret in ["carol", "pa55word-7f3a", "Y2Fyb2w6cGE1NXdvcmQtN2YzYQ"] {
        assert!(!lab.anything_on_the_disk_holds(secret), "{secret} is on the disk");
    }
}

/// Until Phase 11, subphase 11D, this test was named
/// `an_answer_the_record_holds_outlasts_the_engine_and_one_it_does_not_is_asked_for_again`,
/// and showed that the answer "start over" was kept in memory alone and lost with the engine's
/// end, so that the download was asked again (docs/roadmap.md, section 2.1, row 7). Since 11D
/// the answer is on record (`downloads.waiting_answer`, migration 11; docs/database.md,
/// section 3.10): both answers outlast the engine, and neither download is asked again.
#[test]
fn an_answer_given_while_a_download_waits_for_its_place_outlasts_the_engine_whether_the_record_held_it_before_or_holds_it_since()
 {
    let content = Content::new(9214, 100 * KIB);
    let quick = server(content);
    let piece_by_piece = Content::new(9215, 8 * SPAN);
    let slow = slow_server(piece_by_piece);
    let long = slow_server(Content::new(9216, 60 * SPAN));
    let lab = Lab::new();
    std::fs::write(lab.downloads().join("taken.bin"), b"here before").unwrap();

    // The first run. Two downloads wait for the user: one because a file of its name is there,
    // one because its partial file is gone. Both are answered while the one place of the
    // engine is taken, so that neither has had its turn when the engine ends.
    let host = lab.start();
    let (taken, gone, occupying) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let taken = session.add(&lab, &quick.url("/taken.bin"), json!({})).await.id;
        session.until_state(taken, DownloadState::NeedsAttention).await;
        let gone = session.add(&lab, &slow.url("/gone.bin"), json!({})).await.id;
        session.until_state(gone, DownloadState::Downloading).await;
        eventually("a piece of the file", || slow.bytes_served() >= SPAN).await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [gone] }))
            .await;
        session.until_state(gone, DownloadState::Paused).await;
        std::fs::remove_file(session.get(gone).await.partial_path.unwrap()).unwrap();
        let _: IdsResult = session
            .ok(method::DOWNLOADS_RESUME, json!({ "ids": [gone] }))
            .await;
        session.until_state(gone, DownloadState::NeedsAttention).await;

        // One place, and a long download in it.
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let occupying = session.add(&lab, &long.url("/long.bin"), json!({})).await.id;
        session.until_state(occupying, DownloadState::Downloading).await;
        session.told_so_far();

        for (id, answer) in [(taken, "rename"), (gone, "start_over")] {
            let row: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": id, "answer": { "kind": answer } }),
                )
                .await;
            assert_eq!(row.state, DownloadState::Queued, "{answer}");
        }
        // Both wait for the place, and neither gets it.
        let heard = session.hear_for(Duration::from_millis(300)).await;
        assert_eq!(states_of(&heard, taken), [DownloadState::Queued]);
        assert_eq!(states_of(&heard, gone), [DownloadState::Queued]);
        (taken, gone, occupying)
    });
    host.shutdown();

    // The two answers are on record with the downloads that wait: the policy for a file of
    // the same name as the conflict policy, as since Phase 5A, and that the file is to start
    // over as the answer the download waits with, since 11D.
    let database = lab.paths().database_file();
    let answers_on_record: Vec<(i64, ConflictPolicy, Option<storage::WaitingAnswer>)> = held_by(&database)
        .downloads
        .iter()
        .map(|(record, _)| {
            (
                record.row.id,
                record.row.conflict_policy,
                record.row.waiting_answer,
            )
        })
        .collect();
    assert_eq!(
        answers_on_record,
        [
            (i64::try_from(taken).unwrap(), ConflictPolicy::Rename, None),
            (
                i64::try_from(gone).unwrap(),
                ConflictPolicy::Ask,
                Some(storage::WaitingAnswer::StartOver)
            ),
            (i64::try_from(occupying).unwrap(), ConflictPolicy::Ask, None),
        ]
    );
    let asked_of_the_slow_server = slow.requests().len();

    // The second run takes up what waited, with what is on record of it: both complete, and
    // neither is asked again.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &["downloads"]).await;
        let deadline = Instant::now() + PATIENCE;
        let states = loop {
            let states = session.states().await;
            if states.get(&taken) == Some(&DownloadState::Completed)
                && states.get(&gone) == Some(&DownloadState::Completed)
            {
                break states;
            }
            assert!(
                Instant::now() < deadline,
                "the two never came to rest: {states:?}"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert_eq!(states.len(), 3);

        // The policy for a file of the same name was written when the answer was given: the
        // download went on under it, and was not asked again.
        let detail = session.get(taken).await;
        assert_eq!(detail.conflict_policy, ConflictPolicy::Rename);
        let name = detail.download.file_name.clone().unwrap();
        assert_ne!(name, "taken.bin");
        assert_file_is(&lab.downloads().join(&name), content);
        assert_eq!(
            std::fs::read(lab.downloads().join("taken.bin")).unwrap(),
            b"here before"
        );
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::FileExists, AnswerKind::Rename)]
        );

        // That a file is to start over was on record with the download, and this engine took
        // it up as answered: the file was fetched from its first byte, and the user was not
        // asked again. Until 11D the answer was in no record, the engine found what the first
        // had found, and asked again; the history then held the answer twice.
        let detail = session.get(gone).await;
        assert_eq!((detail.download.error, detail.download.attention), (None, None));
        assert_file_is(&lab.downloads().join("gone.bin"), piece_by_piece);
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::CannotContinue, AnswerKind::StartOver)]
        );
        assert!(slow.requests().len() > asked_of_the_slow_server);

        let _: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [occupying], "delete_file": false }),
            )
            .await;
    });
    host.shutdown();
    // Taken up, the answer is done with: nothing waits on record any more.
    assert!(
        held_by(&database)
            .downloads
            .iter()
            .all(|(record, _)| record.row.waiting_answer.is_none())
    );
}

// ---------------------------------------------------------------------------------------------
// Stored credentials (docs/phase-5a-plan.md, section 4.6, and section 8, checks 2 to 4)
// ---------------------------------------------------------------------------------------------

// Values that exist nowhere but in these tests, so that finding one anywhere says where it went.
const SECRET_USER: &str = "canary-user-3e9b";
const SECRET_PASSWORD: &str = "canary-password-81c6";
const OTHER_USER: &str = "canary-user-b7d2";
const OTHER_PASSWORD: &str = "canary-password-04fa";
const WRONG_PASSWORD: &str = "canary-not-it-5d1c";

/// A user and a password as a server is sent them.
fn sign_in(user: &str, password: &str) -> String {
    format!("Basic {}", base64(format!("{user}:{password}").as_bytes()))
}

/// What a user and a password could be found as: each by itself, and the two as a server is
/// sent them.
fn written_forms(user: &str, password: &str) -> Vec<String> {
    let together = base64(format!("{user}:{password}").as_bytes());
    vec![
        user.to_owned(),
        password.to_owned(),
        together.trim_end_matches('=').to_owned(),
    ]
}

/// What a key could be found as in a text: its bytes in hexadecimal, in base64, and as a list
/// of numbers.
fn written_forms_of_a_key(key: &[u8]) -> Vec<String> {
    let hexadecimal: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
    vec![
        hexadecimal.to_uppercase(),
        hexadecimal,
        base64(key).trim_end_matches('=').to_owned(),
        format!("{key:?}"),
    ]
}

/// A server that has `content` under every path for whoever sends `wanted`, and asks everybody
/// else for a user and a password. A slow one sends [`SLOW`] bytes a second on each connection.
fn locked_server(content: Content, wanted: String, slow: bool) -> TestServer {
    let file = FileResource::new(content);
    let options = if slow {
        Options::new().limits(Limits::none().per_connection(SLOW))
    } else {
        Options::new()
    };
    TestServer::start_with(options, move |request| {
        if request.header("authorization") != Some(wanted.as_str()) {
            return Reply::empty(401).with_header("WWW-Authenticate", "Basic realm=\"files\"");
        }
        file.respond(request)
    })
}

/// Keeps the key in the memory of the test, as the store of a system keeps it for its user:
/// outside the folders of the application.
#[derive(Default)]
struct MemoryKeeper {
    keeping: Mutex<Keeping>,
}

#[derive(Default)]
struct Keeping {
    holds: Holds,
    /// How many keys were handed over to be kept.
    taken: usize,
    /// Nothing can be kept, as on a disk that is full.
    fails: bool,
}

#[derive(Default, Clone, Copy)]
enum Holds {
    #[default]
    Nothing,
    Key([u8; SecretKey::LENGTH]),
    /// What is kept was sealed for somebody else.
    Unopenable,
}

impl MemoryKeeper {
    /// A keeper that has a place for a key and can keep none.
    fn failing() -> Self {
        let keeper = Self::default();
        keeper.keeping.lock().unwrap().fails = true;
        keeper
    }

    /// The key that is kept.
    fn key(&self) -> Option<[u8; SecretKey::LENGTH]> {
        match self.keeping.lock().unwrap().holds {
            Holds::Key(key) => Some(key),
            Holds::Nothing | Holds::Unopenable => None,
        }
    }

    /// How many keys the engine has handed over to be kept.
    fn taken(&self) -> usize {
        self.keeping.lock().unwrap().taken
    }

    /// From now on something else is kept, as after the key was lost, replaced or sealed for
    /// another user.
    fn now_holds(&self, holds: Holds) {
        self.keeping.lock().unwrap().holds = holds;
    }
}

impl KeyKeeper for MemoryKeeper {
    fn kept(&self) -> Kept {
        match self.keeping.lock().unwrap().holds {
            Holds::Nothing => Kept::Nothing,
            Holds::Key(key) => Kept::Key(SecretKey::from_bytes(&key).unwrap()),
            Holds::Unopenable => Kept::Unopenable("it was sealed for another user".to_owned()),
        }
    }

    fn keep(&self, key: &SecretKey) -> Result<(), KeepError> {
        let mut keeping = self.keeping.lock().unwrap();
        if keeping.fails {
            return Err(KeepError::new("the disk is full"));
        }
        keeping.holds = Holds::Key(*key.expose());
        keeping.taken += 1;
        Ok(())
    }
}

/// What this program logs: every line of every level, more than the log file of the product
/// holds, which begins at `info`.
///
/// There is one for the whole program, as there is one log of a program: the tests of this
/// file run beside each other, and each looks for values that only it uses.
#[derive(Default)]
struct Log {
    lines: Mutex<Vec<String>>,
}

/// The fields of one event or span, written out as a log line writes them.
struct Line(String);

impl tracing::field::Visit for Line {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

impl Log {
    /// The log of this program. The first test that asks starts it.
    fn of_this_program() -> &'static Self {
        static LOG: OnceLock<&'static Log> = OnceLock::new();
        LOG.get_or_init(|| {
            let log: &'static Log = Box::leak(Box::default());
            tracing::subscriber::set_global_default(Forwarded(log))
                .expect("nothing else in this program reads the log");
            log
        })
    }

    fn read(&self, line: Line) {
        self.lines.lock().unwrap().push(line.0);
    }

    /// The lines that hold `text`.
    fn lines_with(&self, text: &str) -> Vec<String> {
        let lines = self.lines.lock().unwrap();
        lines.iter().filter(|line| line.contains(text)).cloned().collect()
    }

    /// How many lines were logged so far.
    fn length(&self) -> usize {
        self.lines.lock().unwrap().len()
    }
}

/// The subscriber that hands every line to the log of the program.
struct Forwarded(&'static Log);

impl tracing::Subscriber for Forwarded {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let mut line = Line(format!("span {}", span.metadata().name()));
        span.record(&mut line);
        self.0.read(line);
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        let mut line = Line("span".to_owned());
        values.record(&mut line);
        self.0.read(line);
    }

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let metadata = event.metadata();
        let mut line = Line(format!("{} {}", metadata.level(), metadata.target()));
        event.record(&mut line);
        self.0.read(line);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// Checks 2 and 4 of the plan's privacy checks: none of `secrets` and none of `keys` is in a
/// file of the application's folders, the snapshots of its database among them, in a line of
/// the program's log, or in anything a session was answered or told (`said`). The host of the
/// lab has ended. On Linux, where the program keeps the key itself in the key file (D164,
/// point 6), that one file is left out of the search for the keys and looked at by itself: it
/// holds one of the keys as it is, and nothing else, and the user alone may read it; every
/// other file of the application's own folders, its data, state and cache (the database, its
/// log and its snapshots, the lock, what else the engine wrote there), and the log of the
/// program are searched as on every system. The downloads folder of the lab lies beside those
/// folders and is not searched, there as on every system.
fn assert_they_are_nowhere(lab: &Lab, said: &[String], secrets: &[String], keys: &[[u8; SecretKey::LENGTH]]) {
    let log = Log::of_this_program();
    // What is searched is there to be searched: a database, lines of a log, answers. And a
    // snapshot of the database as the run left it, with whatever is stored at this moment: it is
    // made here, as the next start of the engine would make it a day later, and lies with the
    // snapshots the starts of the test made, which are searched with every other file.
    assert!(lab.paths().database_file().is_file());
    let snapshot = snapshot_as_the_next_day_would(lab);
    assert!(snapshot.starts_with(&lab.paths().data_dir) && snapshot.is_file());
    assert!(log.length() > 0, "nothing was logged");
    assert!(
        said.iter().all(|said| !said.is_empty()),
        "a session was told nothing"
    );

    let key_file = KeyFile::new(lab.paths().key_file());
    let the_file_that_holds_the_key = if KeyFile::HOLDS_THE_KEY && key_file.path().is_file() {
        assert_eq!(key_file.mode().unwrap(), Some(0o600), "the mode of the key file");
        let held = std::fs::read(key_file.path()).unwrap();
        assert!(
            keys.iter().any(|key| held == key),
            "the key file holds something that is no key of this test ({} bytes)",
            held.len()
        );
        Some(key_file.path())
    } else {
        None
    };
    let mut texts: Vec<(String, String)> = secrets
        .iter()
        .map(|secret| (secret.clone(), secret.clone()))
        .collect();
    for (number, key) in keys.iter().enumerate() {
        assert!(
            !lab.anything_on_the_disk_but_one_file_holds_bytes(the_file_that_holds_the_key, key),
            "key {number} is on the disk"
        );
        // A key is not printed by a test that fails either.
        let forms = [
            "in capitals",
            "in hexadecimal",
            "in base64",
            "as a list of numbers",
        ];
        texts.extend(
            written_forms_of_a_key(key)
                .into_iter()
                .zip(forms)
                .map(|(text, form)| (text, format!("key {number} {form}"))),
        );
    }
    for (text, name) in &texts {
        assert!(!lab.anything_on_the_disk_holds(text), "{name} is on the disk");
        assert!(log.lines_with(text).is_empty(), "{name} is in the log");
        for said in said {
            let lines: Vec<&str> = said.lines().filter(|line| line.contains(text.as_str())).collect();
            assert!(lines.is_empty(), "{name} was answered or told");
        }
    }
}

/// What is stored of users and passwords in the database of `lab`, opened under `key` as the
/// next run of the engine opens it: each with the number of its download, in their order. The
/// host of the lab has ended.
fn stored_under(lab: &Lab, key: &[u8; SecretKey::LENGTH]) -> Vec<(u64, String, String)> {
    run(async {
        let database = storage::Database::open(&lab.paths().database_file()).unwrap();
        database.use_key(&SecretKey::from_bytes(key).unwrap()).unwrap();
        let found = database.open_download_secrets().await.unwrap();
        assert!(
            found.removed.is_empty(),
            "what is stored for {:?} does not open under the key that is kept",
            found.removed
        );
        let stored = found
            .opened
            .iter()
            .map(|(id, secret)| {
                (
                    u64::try_from(*id).unwrap(),
                    secret.credentials.user.clone(),
                    secret.credentials.password.clone(),
                )
            })
            .collect();
        database.close();
        stored
    })
}

/// The downloads that have a sealed secret in the database of `lab`, whatever it is sealed
/// under. They are removed by the asking: for the end of a test, when the host has ended.
fn sealed_secrets_left(lab: &Lab) -> Vec<i64> {
    run(async {
        let database = storage::Database::open(&lab.paths().database_file()).unwrap();
        let forgotten = database.forget_secrets().await.unwrap();
        database.close();
        forgotten.downloads
    })
}

/// Waits until download `id` is on record in `state`, and gives its row. For a session that
/// was not there when the download got to it.
async fn comes_to(session: &Session, id: u64, state: DownloadState) -> DownloadSummary {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let rows = session.list().await;
        let row = rows.iter().find(|row| row.id == id);
        if let Some(row) = row
            && row.state == state
        {
            return row.clone();
        }
        assert!(
            Instant::now() < deadline,
            "download {id} did not come to {state}: {row:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn credentials_kept(session: &Session) -> Option<bool> {
    let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
    info.credentials_kept
}

async fn resume(session: &Session, ids: &[u64]) {
    let resumed: IdsResult = session.ok(method::DOWNLOADS_RESUME, json!({ "ids": ids })).await;
    assert_eq!(resumed.accepted, ids);
}

#[test]
fn stored_credentials_take_a_download_through_a_restart_and_are_nowhere_in_plain_text() {
    Log::of_this_program();
    let wanted = sign_in(SECRET_USER, SECRET_PASSWORD);
    let content = Content::new(9300, 24 * SPAN);
    let server = locked_server(content, wanted.clone(), true);
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let secrets = written_forms(SECRET_USER, SECRET_PASSWORD);

    // The first run: three downloads, of which two have a user and a password.
    let host = lab.start_with(keeper.clone());
    let (given, written, plain, said_in_the_first_run) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(credentials_kept(&session).await, Some(true));
        // No key is made before there is something to seal under it.
        assert_eq!(keeper.taken(), 0);

        // Given with the request, to a download that starts at once.
        let credentials = json!({ "user": SECRET_USER, "password": SECRET_PASSWORD });
        let given = session
            .add(
                &lab,
                &server.url("/given.bin"),
                json!({ "credentials": credentials, "max_connections": 2 }),
            )
            .await
            .id;
        assert_eq!(keeper.taken(), 1);
        // Written into the address, of a download that waits to be resumed.
        let address = server
            .url("/written.bin")
            .replace("http://", &format!("http://{SECRET_USER}:{SECRET_PASSWORD}@"));
        let written = session.add(&lab, &address, json!({ "start_paused": true })).await;
        assert_eq!(written.url, server.url("/written.bin"));
        // Neither: nothing is stored for it.
        let plain = session
            .add(&lab, &server.url("/plain.bin"), json!({ "start_paused": true }))
            .await
            .id;
        // One key seals them all.
        assert_eq!(keeper.taken(), 1);
        for (id, stored) in [(given, true), (written.id, true), (plain, false)] {
            assert_eq!(session.get(id).await.credentials_stored, stored, "download {id}");
        }

        session.until_state(given, DownloadState::Downloading).await;
        eventually("a part of the file", || server.bytes_served() >= 4 * SPAN).await;
        // While the engine is at work, with the log of the database beside it: the address
        // of the download is there to be found, and its user and password are not.
        assert!(lab.write_ahead_log() > 0);
        assert!(lab.the_database_or_its_log_holds("/given.bin"));
        for secret in &secrets {
            assert!(
                !lab.the_database_or_its_log_holds(secret),
                "{secret} is in the database"
            );
        }
        (given, written.id, plain, session.given())
    });
    // The engine ends in the middle of the download.
    host.shutdown();
    let key = keeper.key().unwrap();
    assert!(!lab.downloads().join("given.bin").exists());
    let asked_in_the_first_run = requests_for(&server, "/given.bin").len();
    // What is stored opens under the key that is kept, as what was given.
    assert_eq!(
        stored_under(&lab, &key),
        [
            (given, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned()),
            (written, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned()),
        ]
    );
    assert_they_are_nowhere(&lab, &[said_in_the_first_run], &secrets, &[key]);

    // The second run, of an engine that is given the key as it was kept.
    let host = lab.start_with(keeper.clone());
    let said_in_the_second_run = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(credentials_kept(&session).await, Some(true));

        // The download that was at work is taken up by itself, asks with what was stored, and
        // is never turned away.
        comes_to(&session, given, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("given.bin"), content);
        let requests = requests_for(&server, "/given.bin");
        assert!(requests.len() > asked_in_the_first_run);
        assert!(
            requests
                .iter()
                .all(|request| request.header("authorization") == Some(wanted.as_str()))
        );
        let detail = session.get(given).await;
        assert!(
            detail
                .history
                .iter()
                .all(|entry| entry.state != Some(DownloadState::NeedsAttention)),
            "{:?}",
            detail.history
        );
        // What was stored for it went with the write that says it is complete.
        assert!(!detail.credentials_stored);

        // The one whose user and password were written into its address has them still.
        assert!(session.get(written).await.credentials_stored);
        resume(&session, &[written]).await;
        session.until_state(written, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("written.bin"), content);
        assert!(
            requests_for(&server, "/written.bin")
                .iter()
                .all(|request| request.header("authorization") == Some(wanted.as_str()))
        );
        assert!(!session.get(written).await.credentials_stored);

        // The one that was given none asks for them.
        resume(&session, &[plain]).await;
        let waiting = session.until_state(plain, DownloadState::NeedsAttention).await;
        assert_eq!(last_row(&waiting).attention, Some(AttentionKind::Credentials));
        assert!(
            requests_for(&server, "/plain.bin")
                .iter()
                .all(|request| request.header("authorization").is_none())
        );
        // No further key was made.
        assert_eq!(keeper.taken(), 1);
        session.given()
    });
    host.shutdown();

    assert_eq!(keeper.key(), Some(key));
    assert_they_are_nowhere(&lab, &[said_in_the_second_run], &secrets, &[key]);
    // Both downloads are complete, and nothing is stored for either any more.
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
}

#[test]
fn where_the_key_is_gone_what_was_stored_goes_too_and_the_download_asks_again() {
    Log::of_this_program();
    let wanted = sign_in(SECRET_USER, SECRET_PASSWORD);
    let secrets = written_forms(SECRET_USER, SECRET_PASSWORD);
    let another_key = [0x6b; SecretKey::LENGTH];

    // The key is lost; what is kept cannot be opened by this user; another key is kept.
    for (case, holds, keys_made) in [
        ("the key is gone", Holds::Nothing, 2),
        ("the key cannot be opened", Holds::Unopenable, 2),
        ("another key is kept", Holds::Key(another_key), 1),
    ] {
        let content = Content::new(9310, 24 * SPAN);
        let server = locked_server(content, wanted.clone(), true);
        let lab = Lab::new();
        let keeper = Arc::new(MemoryKeeper::default());

        // The first run stores a user and a password and ends in the middle of the download.
        let host = lab.start_with(keeper.clone());
        let (id, said_in_the_first_run) = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            let credentials = json!({ "user": SECRET_USER, "password": SECRET_PASSWORD });
            let id = session
                .add(
                    &lab,
                    &server.url("/file.bin"),
                    json!({ "credentials": credentials, "max_connections": 2 }),
                )
                .await
                .id;
            session.until_state(id, DownloadState::Downloading).await;
            eventually("a part of the file", || server.bytes_served() >= 4 * SPAN).await;
            (id, session.given())
        });
        host.shutdown();
        let first_key = keeper.key().unwrap();
        assert_eq!(
            stored_under(&lab, &first_key),
            [(id, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned())],
            "{case}"
        );

        keeper.now_holds(holds);
        let host = lab.start_with(keeper.clone());
        let said_in_the_second_run = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            // There is a place for a key still: credentials are kept from the next one on.
            assert_eq!(credentials_kept(&session).await, Some(true), "{case}");

            // The download is taken up, without a user and a password, and its server asks.
            let row = comes_to(&session, id, DownloadState::NeedsAttention).await;
            assert_eq!(
                (row.error, row.attention),
                (Some(ErrorCode::AuthRequired), Some(AttentionKind::Credentials)),
                "{case}"
            );
            // Nothing is lost but the secret: what was fetched is kept.
            assert!(row.downloaded_size > 0, "{case}");
            assert!(!session.get(id).await.credentials_stored, "{case}");

            // The answer is stored again: under a new key where there was none to use.
            let answered: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": id, "answer": {
                        "kind": "credentials", "user": SECRET_USER, "password": SECRET_PASSWORD,
                    } }),
                )
                .await;
            assert_eq!(answered.state, DownloadState::Queued, "{case}");
            assert_eq!(keeper.taken(), keys_made, "{case}");
            session.until_state(id, DownloadState::Completed).await;
            assert_file_is(&lab.downloads().join("file.bin"), content);
            session.given()
        });
        host.shutdown();

        // The key that seals now is the one that is kept now.
        let key_now = keeper.key().unwrap();
        match holds {
            Holds::Key(kept) => assert_eq!(key_now, kept, "{case}"),
            Holds::Nothing | Holds::Unopenable => assert_ne!(key_now, first_key, "{case}"),
        }
        assert_they_are_nowhere(
            &lab,
            &[said_in_the_first_run, said_in_the_second_run],
            &secrets,
            &[first_key, key_now],
        );
        assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new(), "{case}");
    }
}

#[test]
fn where_no_key_can_be_kept_a_user_and_a_password_live_for_the_run_and_the_engine_says_so() {
    Log::of_this_program();
    let wanted = sign_in(SECRET_USER, SECRET_PASSWORD);
    let secrets = written_forms(SECRET_USER, SECRET_PASSWORD);

    // A system without a store, which macOS and Linux are in this phase; and a store that
    // cannot keep what it is handed.
    for has_a_store in [false, true] {
        let content = Content::new(9320, 24 * SPAN);
        let server = locked_server(content, wanted.clone(), true);
        let lab = Lab::new();
        let keeper = Arc::new(MemoryKeeper::failing());
        let start = || {
            if has_a_store {
                lab.start_with(keeper.clone())
            } else {
                lab.start_with(Arc::new(NoStore))
            }
        };

        let host = start();
        let (id, said_in_the_first_run) = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            // A store that has not failed yet is a store.
            assert_eq!(credentials_kept(&session).await, Some(has_a_store));
            let credentials = json!({ "user": SECRET_USER, "password": SECRET_PASSWORD });
            let id = session
                .add(
                    &lab,
                    &server.url("/file.bin"),
                    json!({ "credentials": credentials, "max_connections": 2 }),
                )
                .await
                .id;
            // Nothing is stored, and the engine says that nothing is kept.
            assert!(!session.get(id).await.credentials_stored);
            assert_eq!(credentials_kept(&session).await, Some(false));
            // The download has them all the same, for as long as this engine runs.
            session.until_state(id, DownloadState::Downloading).await;
            eventually("a part of the file", || server.bytes_served() >= 4 * SPAN).await;
            assert!(
                requests_for(&server, "/file.bin")
                    .iter()
                    .all(|request| request.header("authorization") == Some(wanted.as_str()))
            );
            (id, session.given())
        });
        host.shutdown();
        assert_eq!(keeper.taken(), 0);
        assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
        let asked_in_the_first_run = server.requests().len();

        // The next engine knows no user and no password: the download asks.
        let host = start();
        let said_in_the_second_run = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            let row = comes_to(&session, id, DownloadState::NeedsAttention).await;
            assert_eq!(row.attention, Some(AttentionKind::Credentials));
            assert!(
                server.requests()[asked_in_the_first_run..]
                    .iter()
                    .all(|request| request.header("authorization").is_none())
            );
            let _: DownloadSummary = session
                .ok(
                    method::DOWNLOADS_RESOLVE,
                    json!({ "id": id, "answer": {
                        "kind": "credentials", "user": SECRET_USER, "password": SECRET_PASSWORD,
                    } }),
                )
                .await;
            assert!(!session.get(id).await.credentials_stored);
            session.until_state(id, DownloadState::Completed).await;
            assert_file_is(&lab.downloads().join("file.bin"), content);
            session.given()
        });
        host.shutdown();

        assert_they_are_nowhere(
            &lab,
            &[said_in_the_first_run, said_in_the_second_run],
            &secrets,
            &[],
        );
        assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
    }
}

#[test]
fn what_is_stored_follows_the_answer_and_the_address_of_its_download() {
    Log::of_this_program();
    let content = Content::new(9330, 24 * SPAN);
    // The party the downloads are added for, which wants a sign-in; a second, which asks for
    // nothing; and a third, which wants another sign-in.
    let first = locked_server(content, sign_in(SECRET_USER, SECRET_PASSWORD), true);
    let open = server(content);
    let third = locked_server(content, sign_in(OTHER_USER, OTHER_PASSWORD), false);
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let mut secrets = written_forms(SECRET_USER, SECRET_PASSWORD);
    secrets.extend(written_forms(OTHER_USER, OTHER_PASSWORD));
    secrets.extend(written_forms(SECRET_USER, WRONG_PASSWORD));

    let host = lab.start_with(keeper.clone());
    let (answered, moved, same, signed, said_in_the_first_run) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let right = json!({ "user": SECRET_USER, "password": SECRET_PASSWORD });
        let waits = json!({ "credentials": right, "start_paused": true });

        // A password that is not the server's is stored as it was given; the answer that
        // follows takes its place.
        let wrong = json!({ "user": SECRET_USER, "password": WRONG_PASSWORD });
        let answered = session
            .add(
                &lab,
                &first.url("/answered.bin"),
                json!({ "credentials": wrong, "max_connections": 1 }),
            )
            .await
            .id;
        let waiting = session.until_state(answered, DownloadState::NeedsAttention).await;
        assert_eq!(last_row(&waiting).attention, Some(AttentionKind::Credentials));
        assert!(session.get(answered).await.credentials_stored);
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": answered, "answer": {
                    "kind": "credentials", "user": SECRET_USER, "password": SECRET_PASSWORD,
                } }),
            )
            .await;
        session.until_state(answered, DownloadState::Downloading).await;

        // Four that wait to be resumed, each with the sign-in of the first party.
        let mut ids = Vec::new();
        for name in ["moved.bin", "same.bin", "signed.bin", "removed.bin"] {
            let id = session
                .add(&lab, &first.url(&format!("/{name}")), waits.clone())
                .await
                .id;
            assert!(session.get(id).await.credentials_stored, "{name}");
            ids.push(id);
        }
        let [moved, same, signed, removed] = ids[..] else {
            panic!("four downloads");
        };

        // A new address at another party, which names no user: what was stored was given for
        // the first party, and goes.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": moved, "url": open.url("/moved.bin") }),
            )
            .await;
        assert!(!session.get(moved).await.credentials_stored);
        // A new address at the same party: what was stored stays.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": same, "url": first.url("/same-again.bin") }),
            )
            .await;
        assert!(session.get(same).await.credentials_stored);
        // A new address with a user and a password written into it: they are taken out of
        // the address, and take the place of what was stored.
        let with_sign_in = third
            .url("/signed.bin")
            .replace("http://", &format!("http://{OTHER_USER}:{OTHER_PASSWORD}@"));
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_REFRESH_URL,
                json!({ "id": signed, "url": with_sign_in }),
            )
            .await;
        assert_eq!(row.url, third.url("/signed.bin"));
        assert!(session.get(signed).await.credentials_stored);
        // A download that is removed takes what was stored for it with it.
        let gone: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [removed], "delete_file": false }),
            )
            .await;
        assert_eq!(gone.accepted, [removed]);

        eventually("a part of the file", || first.bytes_served() >= 2 * SPAN).await;
        (answered, moved, same, signed, session.given())
    });
    host.shutdown();
    let key = keeper.key().unwrap();
    assert_eq!(keeper.taken(), 1);
    assert_eq!(
        stored_under(&lab, &key),
        [
            (answered, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned()),
            (same, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned()),
            (signed, OTHER_USER.to_owned(), OTHER_PASSWORD.to_owned()),
        ]
    );

    // The next engine has what is stored, and no more.
    let host = lab.start_with(keeper.clone());
    let said_in_the_second_run = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        comes_to(&session, answered, DownloadState::Completed).await;
        resume(&session, &[moved, same, signed]).await;
        session
            .until_all(&[moved, same, signed], DownloadState::Completed)
            .await;
        for name in ["answered.bin", "moved.bin", "same-again.bin", "signed.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
        }
        session.given()
    });
    host.shutdown();

    // The second party was sent no sign-in, in either run; the first and the third each their own.
    let unsigned = open.requests();
    assert!(!unsigned.is_empty());
    assert!(
        unsigned
            .iter()
            .all(|request| request.header("authorization").is_none()),
        "the sign-in of one party was sent to another"
    );
    let right = sign_in(SECRET_USER, SECRET_PASSWORD);
    for path in ["/same-again.bin", "/answered.bin"] {
        let requests = requests_for(&first, path);
        // The one request with the password that was not the server's was the first.
        let from = usize::from(path == "/answered.bin");
        assert!(requests.len() > from, "{path}");
        assert!(
            requests[from..]
                .iter()
                .all(|request| request.header("authorization") == Some(right.as_str())),
            "{path}"
        );
    }
    let other = sign_in(OTHER_USER, OTHER_PASSWORD);
    let signed_requests = third.requests();
    assert!(!signed_requests.is_empty());
    assert!(
        signed_requests
            .iter()
            .all(|request| request.header("authorization") == Some(other.as_str()))
    );

    assert_they_are_nowhere(
        &lab,
        &[said_in_the_first_run, said_in_the_second_run],
        &secrets,
        &[key],
    );
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
}

#[test]
fn a_host_that_is_told_nothing_has_the_system_keep_the_key_in_the_data_folder() {
    Log::of_this_program();
    let wanted = sign_in(SECRET_USER, SECRET_PASSWORD);
    let secrets = written_forms(SECRET_USER, SECRET_PASSWORD);
    // Long enough to be interrupted twice: six seconds on its two connections.
    let content = Content::new(9340, 48 * SPAN);
    let server = locked_server(content, wanted.clone(), true);
    let lab = Lab::new();
    let key_file = lab.paths().key_file();
    // The key as this user of this machine is handed it, by the system itself.
    let key_that_is_kept = || match KeyFile::new(&key_file).load() {
        KeptKey::Key(key) => <[u8; SecretKey::LENGTH]>::try_from(key.as_slice()).unwrap(),
        other => panic!("no key is kept: {other:?}"),
    };
    let credentials = json!({ "user": SECRET_USER, "password": SECRET_PASSWORD });
    let answer = json!({ "kind": "credentials", "user": SECRET_USER, "password": SECRET_PASSWORD });

    // The first run, of a host as the product starts it.
    let host = lab.start();
    let (id, said_in_the_first_run) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(credentials_kept(&session).await, Some(KeyFile::HAS_A_STORE));
        // Nothing is kept before there is something to seal.
        assert!(!key_file.exists());
        let id = session
            .add(
                &lab,
                &server.url("/file.bin"),
                json!({ "credentials": credentials, "max_connections": 2 }),
            )
            .await
            .id;
        assert_eq!(session.get(id).await.credentials_stored, KeyFile::HAS_A_STORE);
        session.until_state(id, DownloadState::Downloading).await;
        eventually("a part of the file", || server.bytes_served() >= 4 * SPAN).await;
        (id, session.given())
    });
    host.shutdown();
    // The key is a file of the data folder where the system seals one, and no file anywhere
    // where it does not.
    assert_eq!(key_file.exists(), KeyFile::HAS_A_STORE);
    assert_eq!(key_file.parent(), Some(lab.paths().data_dir.as_path()));

    if !KeyFile::HAS_A_STORE {
        // As where nobody keeps a key: the next engine knows no user and no password.
        let host = lab.start();
        let said_in_the_second_run = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            let row = comes_to(&session, id, DownloadState::NeedsAttention).await;
            assert_eq!(row.attention, Some(AttentionKind::Credentials));
            let _: DownloadSummary = session
                .ok(method::DOWNLOADS_RESOLVE, json!({ "id": id, "answer": answer }))
                .await;
            session.until_state(id, DownloadState::Completed).await;
            assert_file_is(&lab.downloads().join("file.bin"), content);
            session.given()
        });
        host.shutdown();
        assert!(!key_file.exists());
        assert_they_are_nowhere(
            &lab,
            &[said_in_the_first_run, said_in_the_second_run],
            &secrets,
            &[],
        );
        return;
    }

    // What the file holds is the key as the system sealed it: the key itself is in no file. On
    // Linux the file holds the key itself, for the user alone to read (D164, point 6), and it
    // is in no other file; `assert_they_are_nowhere` looks at the file by itself there.
    let first_key = key_that_is_kept();
    if KeyFile::HOLDS_THE_KEY {
        assert_eq!(std::fs::read(&key_file).unwrap(), first_key);
        assert_eq!(KeyFile::new(&key_file).mode().unwrap(), Some(0o600));
    } else {
        let sealed = std::fs::read(&key_file).unwrap();
        assert!(!sealed.windows(first_key.len()).any(|window| window == first_key));
    }
    assert_eq!(
        stored_under(&lab, &first_key),
        [(id, SECRET_USER.to_owned(), SECRET_PASSWORD.to_owned())]
    );
    assert_they_are_nowhere(&lab, &[said_in_the_first_run], &secrets, &[first_key]);

    // The second run reads the file, is handed the key, and goes on without asking. It ends
    // in the middle once more.
    let asked_so_far = server.requests().len();
    let host = lab.start();
    let said_in_the_second_run = run(async {
        let session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(credentials_kept(&session).await, Some(true));
        let served_so_far = server.bytes_served();
        eventually("a further part of the file", || {
            server.bytes_served() >= served_so_far + 2 * SPAN
        })
        .await;
        let detail = session.get(id).await;
        assert!(detail.credentials_stored);
        assert!(
            detail
                .history
                .iter()
                .all(|entry| entry.state != Some(DownloadState::NeedsAttention)),
            "{:?}",
            detail.history
        );
        session.given()
    });
    host.shutdown();
    assert!(
        server.requests()[asked_so_far..]
            .iter()
            .all(|request| request.header("authorization") == Some(wanted.as_str()))
    );
    assert_eq!(key_that_is_kept(), first_key);

    // The file is damaged: what it holds opens for nobody (on Linux, it is of no length a key
    // has). The third run lets go of what was stored, the download asks, and the answer is
    // sealed under a new key, which takes the place of the file.
    let damaged = b"this is no key that Windows sealed for anybody";
    std::fs::write(&key_file, damaged).unwrap();
    let host = lab.start();
    let said_in_the_third_run = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(credentials_kept(&session).await, Some(true));
        let row = comes_to(&session, id, DownloadState::NeedsAttention).await;
        assert_eq!(row.attention, Some(AttentionKind::Credentials));
        assert!(!session.get(id).await.credentials_stored);
        // The file is left as it is until there is a key to put in its place.
        assert_eq!(std::fs::read(&key_file).unwrap(), damaged);

        let _: DownloadSummary = session
            .ok(method::DOWNLOADS_RESOLVE, json!({ "id": id, "answer": answer }))
            .await;
        assert!(session.get(id).await.credentials_stored);
        session.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("file.bin"), content);
        session.given()
    });
    host.shutdown();
    let second_key = key_that_is_kept();
    assert_ne!(second_key, first_key);
    assert_they_are_nowhere(
        &lab,
        &[said_in_the_second_run, said_in_the_third_run],
        &secrets,
        &[first_key, second_key],
    );
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());

    // The file is gone: a fourth run finds a place for a key and no key, and keeps none
    // until there is something to seal.
    std::fs::remove_file(&key_file).unwrap();
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(credentials_kept(&session).await, Some(true));
    });
    host.shutdown();
    assert!(!key_file.exists());
}

// ---------------------------------------------------------------------------------------------
// The settings of the engine (docs/phase-5a-plan.md, section 4.8; step 8 of the phase)
// ---------------------------------------------------------------------------------------------

/// The settings of an engine of these tests that has been told nothing: the host of a lab
/// gives its engine no proxy ([`Lab::config`]).
fn settings_at_first() -> Settings {
    Settings {
        general: GeneralSettings::default(),
        engine: Some(EngineSettings {
            mode: ResourceMode::Balanced,
            download_folder: None,
            proxy: ProxyChoice::None,
            changed_source: ChangedSource::StartOver,
            max_active_downloads: None,
            max_connections_per_download: None,
            history: HistoryRetention {
                days: 30,
                entries: 10_000,
            },
            snapshots: true,
            background: false,
            speed_limit: None,
        }),
        interface: None,
        in_force: None,
        // The rules of the browser's bridge since Phase 7, subphase 7D: on, and open.
        browser: Some(BrowserSettings::default()),
        // The settings of the media manager since Phase 8, subphase 8C: not acknowledged, the
        // first runtime found, the best file.
        media: Some(MediaSettings::default()),
    }
}

async fn settings_of(session: &Session) -> Settings {
    session.ok(method::SETTINGS_GET, Value::Null).await
}

/// Changes settings of the engine, and gives them as they are afterwards.
async fn set(session: &Session, engine: Value) -> EngineSettings {
    let settings: Settings = session
        .ok(method::SETTINGS_SET, json!({ "engine": engine }))
        .await;
    settings
        .engine
        .expect("an engine that runs downloads says its settings")
}

/// Why a change to the settings of the engine was refused that has to be.
async fn not_set(session: &Session, engine: Value) -> ErrorBody {
    session
        .refused(method::SETTINGS_SET, json!({ "engine": engine }))
        .await
}

#[test]
fn the_settings_of_the_engine_are_said_changed_and_kept_for_the_next_run() {
    let lab = Lab::new();
    let folder = lab.folder();
    let host = lab.start();

    let left = run(async {
        let mut session = Session::connect(&host, &["settings"]).await;
        // An engine that has been told nothing says what it does.
        assert_eq!(settings_of(&session).await, settings_at_first());

        // Everything at once, with a setting of the window beside it.
        let patch = json!({
            "general": { "theme": "dark" },
            "engine": {
                "mode": "economy",
                "download_folder": folder,
                "proxy": {
                    "kind": "named",
                    "address": "HTTP://Proxy.Example:3128/",
                    "exceptions": "localhost; *.Example.org 10.0.0.0/8"
                },
                "changed_source": "ask",
                "max_active_downloads": 2,
                "max_connections_per_download": 4,
                "history": { "days": 7, "entries": 500 },
                "snapshots": false,
                "background": true
            }
        });
        let changed: Settings = session.ok(method::SETTINGS_SET, patch).await;
        let expected = Settings {
            general: GeneralSettings {
                theme: Theme::Dark,
                ..GeneralSettings::default()
            },
            engine: Some(EngineSettings {
                mode: ResourceMode::Economy,
                download_folder: Some(folder.clone()),
                // As the engine reads them: the proxy by its kind, host and port, and the list
                // as the engine writes one.
                proxy: ProxyChoice::Named {
                    address: "http://proxy.example:3128".to_owned(),
                    exceptions: "localhost, *.example.org, 10.0.0.0/8".to_owned(),
                    credentials_stored: false,
                },
                changed_source: ChangedSource::Ask,
                max_active_downloads: Some(2),
                max_connections_per_download: Some(4),
                history: HistoryRetention {
                    days: 7,
                    entries: 500,
                },
                snapshots: false,
                background: true,
                speed_limit: None,
            }),
            interface: None,
            in_force: None,
            browser: Some(BrowserSettings::default()),
            media: Some(MediaSettings::default()),
        };
        assert_eq!(changed, expected);
        // Whoever follows the settings is told the mode, as `engine.set_mode` tells it, and
        // then the settings as they are: once, and nothing else.
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [
                Heard::Mode(ResourceMode::Economy),
                Heard::Settings(expected.clone())
            ]
        );
        assert_eq!(settings_of(&session).await, expected);
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Economy));

        // A patch names what is to change, and the rest stays: a setting of the window alone,
        // and one of the engine alone.
        let changed: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "general": { "close_button": "quit" } }),
            )
            .await;
        let mut expected = expected;
        expected.general.close_button = CloseButton::Quit;
        assert_eq!(changed, expected);
        let of_the_engine = set(&session, json!({ "max_active_downloads": 1 })).await;
        expected.engine.as_mut().unwrap().max_active_downloads = Some(1);
        assert_eq!(Some(&of_the_engine), expected.engine.as_ref());
        let told = session.hear_for(Duration::from_millis(300)).await;
        assert_eq!(told.len(), 2, "{told:#?}");
        assert_eq!(told[1], Heard::Settings(expected.clone()));

        // `engine.set_mode` sets the same setting, and says both.
        let mode: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "performance" }))
            .await;
        assert_eq!(mode.mode, ResourceMode::Performance);
        expected.engine.as_mut().unwrap().mode = ResourceMode::Performance;
        assert_eq!(settings_of(&session).await, expected);
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [
                Heard::Mode(ResourceMode::Performance),
                Heard::Settings(expected.clone())
            ]
        );
        // The mode it is in already, by either way: by the settings it is a request like any
        // other and is told as one; nobody is told of a mode that has not changed.
        let again = set(&session, json!({ "mode": "performance" })).await;
        assert_eq!(Some(&again), expected.engine.as_ref());
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [Heard::Settings(expected.clone())]
        );

        // What is taken away is named, and is what an engine does that is told nothing.
        let cleared = set(
            &session,
            json!({ "clear": ["download_folder", "max_active_downloads", "max_connections_per_download"] }),
        )
        .await;
        {
            let engine = expected.engine.as_mut().unwrap();
            engine.download_folder = None;
            engine.max_active_downloads = None;
            engine.max_connections_per_download = None;
        }
        assert_eq!(Some(&cleared), expected.engine.as_ref());
        expected
    });
    host.shutdown();

    // The next run is in the mode and under the settings that were left, before anybody says
    // a word: whoever asks about the engine at once is told that mode.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &["settings"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Performance));
        assert_eq!(settings_of(&session).await, left);
    });
    host.shutdown();
}

#[test]
fn what_the_settings_of_the_engine_cannot_be_given_is_refused_and_nothing_is_changed() {
    let lab = Lab::new();
    let a_file = lab.downloads().join("a-file");
    std::fs::write(&a_file, b"not a folder").unwrap();
    let missing = lab.downloads().join("not-there");
    let host = lab.start();
    let named = |more: Value| {
        let mut proxy = json!({ "kind": "named", "address": "http://proxy.example:3128" });
        for (field, value) in more.as_object().unwrap() {
            proxy[field] = value.clone();
        }
        json!({ "proxy": proxy })
    };

    run(async {
        let mut session = Session::connect(&host, &["settings", "downloads"]).await;
        for (engine, code, said) in [
            // A folder: absolute, there, and a folder.
            (
                json!({ "download_folder": "downloads" }),
                ErrorCode::PathInvalid,
                "engine.download_folder must be an absolute path",
            ),
            (
                json!({ "download_folder": missing.to_str().unwrap() }),
                ErrorCode::PathInvalid,
                "engine.download_folder: the destination folder does not exist",
            ),
            (
                json!({ "download_folder": a_file.to_str().unwrap() }),
                ErrorCode::PathInvalid,
                "engine.download_folder: the destination is not a folder",
            ),
            // A proxy: its kind, its host and its port, and nothing behind them.
            (
                named(json!({ "address": "proxy.example:3128" })),
                ErrorCode::BadRequest,
                "engine.proxy.address: the address of a proxy begins with its kind: http://, https:// or socks5://",
            ),
            (
                named(json!({ "address": "ftp://proxy.example:21" })),
                ErrorCode::BadRequest,
                "engine.proxy.address: `ftp` is not a kind of proxy the engine can use: it uses http, https and socks5",
            ),
            (
                named(json!({ "address": "http://proxy.example" })),
                ErrorCode::BadRequest,
                "engine.proxy.address: the address of the proxy names no port",
            ),
            (
                named(json!({ "address": "http://proxy.example:0" })),
                ErrorCode::BadRequest,
                "engine.proxy.address: the port of the proxy is a number from 1 to 65535",
            ),
            (
                named(json!({ "address": "http://someone:hunter2@proxy.example:3128/path?q=hunter2" })),
                ErrorCode::BadRequest,
                "engine.proxy.address: the address of a proxy ends with its port",
            ),
            // The hosts that are reached without it: each an entry the engine reads.
            (
                named(json!({ "exceptions": "localhost, http://intranet.example" })),
                ErrorCode::BadRequest,
                "engine.proxy.exceptions: `http://intranet.example` in the list of hosts that need no proxy",
            ),
            (
                named(json!({ "exceptions": "192.168.1" })),
                ErrorCode::BadRequest,
                "engine.proxy.exceptions: `192.168.1` in the list of hosts that need no proxy",
            ),
            // A user and a password that are written into the address are given, and cannot
            // be taken away in the same breath.
            (
                json!({
                    "proxy": { "kind": "named", "address": "http://someone:hunter2@proxy.example:3128" },
                    "clear": ["proxy_credentials"]
                }),
                ErrorCode::BadRequest,
                "proxy_credentials cannot be given a value and be cleared in one request",
            ),
            // What the types and their limits refuse is refused before the engine is asked.
            (
                json!({ "max_active_downloads": 0 }),
                ErrorCode::BadRequest,
                "engine.max_active_downloads must be between 1 and 5",
            ),
            (
                json!({ "max_connections_per_download": 17 }),
                ErrorCode::BadRequest,
                "engine.max_connections_per_download must be between 1 and 16",
            ),
            (
                json!({ "history": { "days": 0, "entries": 10 } }),
                ErrorCode::BadRequest,
                "engine.history.days must be between 1 and 3650",
            ),
            (
                json!({ "mode": "turbo" }),
                ErrorCode::BadRequest,
                "invalid parameters: unknown variant",
            ),
            (
                json!({ "proxy": { "kind": "none", "address": "http://proxy.example:3128" } }),
                ErrorCode::BadRequest,
                "only a proxy of the kind `named` takes an address",
            ),
        ] {
            let error = not_set(&session, engine.clone()).await;
            assert_eq!(error.code, code, "{engine}: {}", error.message);
            assert!(error.message.contains(said), "{engine}: {}", error.message);
            assert!(!error.message.contains("hunter2"), "{}", error.message);
            assert!(!error.retryable, "{engine}");
        }

        // A request is taken as a whole or not at all: a good setting of the window, and good
        // settings of the engine, beside one that is refused.
        let error = session
            .refused(
                method::SETTINGS_SET,
                json!({
                    "general": { "theme": "dark" },
                    "engine": {
                        "mode": "economy",
                        "max_active_downloads": 1,
                        "download_folder": missing.to_str().unwrap()
                    }
                }),
            )
            .await;
        assert_eq!(error.code, ErrorCode::PathInvalid);

        // Nothing was changed by any of it, and nobody was told anything.
        assert_eq!(settings_of(&session).await, settings_at_first());
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.mode, Some(ResourceMode::Balanced));
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // The setting of the system for proxies can be followed where this build reads it, and
        // is refused where it does not: an engine that followed it there would let every
        // download wait.
        let follows = json!({ "proxy": { "kind": "system" } });
        if platform_services::proxy::system_setting_is_read() {
            assert_eq!(set(&session, follows).await.proxy, ProxyChoice::System);
            assert_eq!(
                set(&session, json!({ "proxy": { "kind": "none" } })).await.proxy,
                ProxyChoice::None
            );
        } else {
            let error = not_set(&session, follows).await;
            assert_eq!(error.code, ErrorCode::Unsupported);
            assert!(error.message.contains("engine.proxy"), "{}", error.message);
            assert_eq!(settings_of(&session).await, settings_at_first());
        }
    });
    host.shutdown();

    // And nothing of what was refused is there for the next run.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(settings_of(&session).await, settings_at_first());
    });
    host.shutdown();
    assert!(!lab.anything_on_the_disk_holds("hunter2"));
}

#[test]
fn a_download_that_names_no_folder_goes_into_the_one_of_the_settings() {
    let content = Content::new(9300, 120 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let of_the_settings = lab.other_folder();
    let folder = of_the_settings.to_str().unwrap().to_owned();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // The settings name no folder: a download has to name its own.
        let error = session
            .refused(method::DOWNLOADS_ADD, json!({ "url": server.url("/a.bin") }))
            .await;
        assert_eq!(error.code, ErrorCode::PathInvalid);

        let changed = set(&session, json!({ "download_folder": folder })).await;
        assert_eq!(changed.download_folder.as_deref(), Some(folder.as_str()));

        // Without options, and with options that name no folder: into the one of the settings.
        let plain: DownloadSummary = session
            .ok(method::DOWNLOADS_ADD, json!({ "url": server.url("/a.bin") }))
            .await;
        assert_eq!(plain.folder, folder);
        let with_options: DownloadSummary = session
            .ok(
                method::DOWNLOADS_ADD,
                json!({ "url": server.url("/b.bin"), "options": { "priority": "high" } }),
            )
            .await;
        assert_eq!(with_options.folder, folder);
        // A batch likewise.
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": [server.url("/c.bin"), server.url("/d.bin")] }),
            )
            .await;
        let of_the_batch = all_added(&batch);
        assert!(of_the_batch.iter().all(|row| row.folder == folder));
        // A folder of its own goes before the one of the settings.
        let own = session.add(&lab, &server.url("/own.bin"), json!({})).await;
        assert_eq!(own.folder, lab.folder());

        let ids: Vec<u64> = [plain.id, with_options.id, own.id]
            .into_iter()
            .chain(of_the_batch.iter().map(|row| row.id))
            .collect();
        session.until_all(&ids, DownloadState::Completed).await;
        for name in ["a.bin", "b.bin", "c.bin", "d.bin"] {
            assert_file_is(&of_the_settings.join(name), content);
        }
        assert_file_is(&lab.downloads().join("own.bin"), content);
        assert_eq!(lab.files(), ["own.bin"]);

        // The folder is looked at again when a download is added: one that is gone by then
        // refuses the download, and nothing is put on record.
        let short_lived = lab.downloads().join("short-lived");
        std::fs::create_dir(&short_lived).unwrap();
        set(
            &session,
            json!({ "download_folder": short_lived.to_str().unwrap() }),
        )
        .await;
        std::fs::remove_dir(&short_lived).unwrap();
        let error = session
            .refused(method::DOWNLOADS_ADD, json!({ "url": server.url("/e.bin") }))
            .await;
        assert_eq!(error.code, ErrorCode::PathInvalid);
        assert_eq!(error.message, "the destination folder does not exist");

        // Taken away, there is none again.
        let cleared = set(&session, json!({ "clear": ["download_folder"] })).await;
        assert_eq!(cleared.download_folder, None);
        let error = session
            .refused(method::DOWNLOADS_ADD, json!({ "url": server.url("/f.bin") }))
            .await;
        assert_eq!(error.code, ErrorCode::PathInvalid);
        assert!(
            error.message.contains("engine.download_folder"),
            "{}",
            error.message
        );
        // The five that were taken are on record, and none of those that were refused.
        assert_eq!(session.list().await.len(), 5);
    });
    host.shutdown();
}

#[test]
fn no_more_downloads_are_at_work_than_the_settings_allow() {
    // A file takes a little over half a second: three requests, a quarter of a second apart.
    let content = Content::new(9310, 160 * KIB);
    let lab = Lab::new();
    let host = lab.start();
    /// Adds `count` downloads of files of `server` under names that begin with `name`, each
    /// on one connection, and gives their numbers.
    async fn add_some(
        session: &Session,
        lab: &Lab,
        server: &TestServer,
        name: &str,
        count: usize,
    ) -> Vec<u64> {
        let urls: Vec<String> = (0..count)
            .map(|number| server.url(&format!("/{name}-{number}.bin")))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({ "max_connections": 1 })) }),
            )
            .await;
        all_added(&batch).iter().map(|row| row.id).collect()
    }

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;

        // Balanced allows three at work. The user allows two.
        let changed = set(&session, json!({ "max_active_downloads": 2 })).await;
        assert_eq!(changed.max_active_downloads, Some(2));
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "two", 6).await;
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        let (most, order) = places_given(&heard);
        assert_eq!(most, 2);
        // Places went in the order of asking, as under a ceiling of the mode.
        for (position, id) in order.iter().enumerate() {
            let asked = ids.iter().position(|known| known == id).unwrap();
            assert!(position.abs_diff(asked) < 2, "{order:?}");
        }
        // By what the server saw: two files were being asked for at once, and never three.
        assert_eq!(most_asked_for_at_once(&server.requests()), 2);

        // A ceiling of the user's own raises none of the mode: five are allowed by the user,
        // and three by Balanced.
        let changed = set(&session, json!({ "max_active_downloads": 5 })).await;
        assert_eq!(changed.max_active_downloads, Some(5));
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "three", 6).await;
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        assert_eq!(places_given(&heard).0, 3);
        assert_eq!(most_asked_for_at_once(&server.requests()), 3);
        // Under a mode that allows five it is the mode's again: the two ceilings are the
        // lower of the two, whichever that is.
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "performance" }))
            .await;
        let changed = set(&session, json!({ "max_active_downloads": 4 })).await;
        assert_eq!(
            (changed.mode, changed.max_active_downloads),
            (ResourceMode::Performance, Some(4))
        );
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "four", 8).await;
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        assert_eq!(places_given(&heard).0, 4);
        assert_eq!(most_asked_for_at_once(&server.requests()), 4);

        // A ceiling that falls takes no place away: the four that are at work go on to their
        // end, and the fifth is given a place when all of them have ended.
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "falls", 5).await;
        let mut heard = session.until_all(&ids[..4], DownloadState::Downloading).await;
        let changed = set(&session, json!({ "max_active_downloads": 1 })).await;
        assert_eq!(changed.max_active_downloads, Some(1));
        heard.extend(session.until_state(ids[4], DownloadState::Connecting).await);
        let fifth_began = heard
            .iter()
            .position(|event| event.says(ids[4], DownloadState::Connecting))
            .unwrap();
        for id in &ids[..4] {
            let states = states_of(&heard, *id);
            assert!(
                states
                    .iter()
                    .all(|state| has_a_place(*state) || *state == DownloadState::Completed),
                "download {id}: {states:?}"
            );
            assert!(
                heard[..fifth_began]
                    .iter()
                    .any(|event| event.says(*id, DownloadState::Completed)),
                "download {id} was at work when the fifth was given a place"
            );
        }
        session.until_state(ids[4], DownloadState::Completed).await;

        // One that rises gives the places that are free at once: taken away, the mode's five.
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "rises", 3).await;
        session.until_state(ids[0], DownloadState::Downloading).await;
        assert_eq!(
            session.states().await[&ids[1]],
            DownloadState::Queued,
            "one place, and the first download has it"
        );
        let cleared = set(&session, json!({ "clear": ["max_active_downloads"] })).await;
        assert_eq!(cleared.max_active_downloads, None);
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        let first_ended = heard
            .iter()
            .position(|event| event.says(ids[0], DownloadState::Completed))
            .unwrap();
        for id in &ids[1..] {
            assert!(
                heard[..first_ended]
                    .iter()
                    .any(|event| event.says(*id, DownloadState::Downloading)),
                "download {id} waited for the first to end"
            );
        }

        // What the next run is to start under: Economy has one place, and the user allows two.
        let left = set(&session, json!({ "mode": "economy", "max_active_downloads": 2 })).await;
        assert_eq!(
            (left.mode, left.max_active_downloads),
            (ResourceMode::Economy, Some(2))
        );
    });
    host.shutdown();

    // An engine starts under the ceilings its settings hold: one at work, from the first
    // download on.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "later", 3).await;
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        assert_eq!(places_given(&heard).0, 1);
        assert_eq!(most_asked_for_at_once(&server.requests()), 1);
        // And under the mode's own when the user's is the higher: Balanced, and two.
        let _ = set(&session, json!({ "mode": "balanced" })).await;
        let server = slow_server(content);
        let ids = add_some(&session, &lab, &server, "last", 4).await;
        let heard = session.until_all(&ids, DownloadState::Completed).await;
        assert_eq!(places_given(&heard).0, 2);
    });
    host.shutdown();
}

#[test]
fn no_download_has_more_connections_than_the_settings_allow() {
    let content = Content::new(9320, 4 * 1024 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let config = || {
        let mut config = lab.config();
        // Four connections from the start, and nothing that decides about them but the limits.
        config.engine.fixed_connections = Some(4);
        config.engine.smallest_segment = SPAN;
        config.engine.watch_interval = Duration::from_millis(20);
        config
    };
    /// The connections a server has open, looked at for a third of a second: the most.
    async fn most_open_for_a_while(server: &TestServer) -> usize {
        let mut most = 0;
        for _ in 0..33 {
            most = most.max(server.open_connections());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        most
    }

    let host = ServiceHost::start(config()).unwrap();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut numbers = Session::connect(&host, &["progress"]).await;
        let id = session.add(&lab, &server.url("/wide.bin"), json!({})).await.id;
        eventually("four connections", || server.open_connections() == 4).await;

        // Fewer for every download: nothing is closed for it. Each connection ends when it has
        // finished its piece, and is not replaced.
        let changed = set(&session, json!({ "max_connections_per_download": 2 })).await;
        assert_eq!(changed.max_connections_per_download, Some(2));
        eventually("two connections", || server.open_connections() == 2).await;
        assert_eq!(most_open_for_a_while(&server).await, 2);
        // The numbers of the download say the same, and its record has no number of its own.
        numbers
            .until("the numbers to say two connections", |heard| {
                matches!(heard, Heard::Numbers(said) if said.rows.iter().any(|row| row.id() == id && row.connections() == 2))
            })
            .await;
        assert_eq!(session.get(id).await.max_connections, None);

        // A number of its own below the ceiling holds. One above it does not raise the
        // ceiling: the download has as many as the settings allow.
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "max_connections": 1 }),
            )
            .await;
        eventually("one connection", || server.open_connections() == 1).await;
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "max_connections": 3 }),
            )
            .await;
        eventually("two connections again", || server.open_connections() == 2).await;
        assert_eq!(most_open_for_a_while(&server).await, 2);

        // Taken away, the download has as many as the mode allows and as it was given: three.
        let cleared = set(&session, json!({ "clear": ["max_connections_per_download"] })).await;
        assert_eq!(cleared.max_connections_per_download, None);
        eventually("three connections", || server.open_connections() == 3).await;
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": id, "clear": ["max_connections"] }),
            )
            .await;
        eventually("four connections again", || server.open_connections() == 4).await;

        session.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("wide.bin"), content);
        // Nothing was broken off and nothing was fetched twice on the way down or up.
        let coverage = server.content_coverage(content.len());
        assert!(coverage.is_exact(), "{coverage:?}");

        // What the next run is to start under.
        let left = set(&session, json!({ "max_connections_per_download": 3 })).await;
        assert_eq!(left.max_connections_per_download, Some(3));
    });
    host.shutdown();

    // An engine starts under the ceiling its settings hold: a download has three connections
    // from its first moment to its last, and never the four it would have without it.
    let smaller = Content::new(9321, 1024 * KIB);
    let later = slow_server(smaller);
    let host = ServiceHost::start(config()).unwrap();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(
            settings_of(&session)
                .await
                .engine
                .unwrap()
                .max_connections_per_download,
            Some(3)
        );
        let id = session.add(&lab, &later.url("/later.bin"), json!({})).await.id;
        session.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("later.bin"), smaller);
        assert_eq!(later.peak_connections(), 3);
    });
    host.shutdown();
}

/// A server whose every file is replaced by another one after the third request for it: other
/// bytes, another tag and a later date. A download on one connection, which asks for a file in
/// pieces, holds three pieces of the first file when it meets the second.
fn server_whose_files_change(first: Content, second: Content) -> TestServer {
    let old = FileResource::new(first);
    let mut new = FileResource::new(second);
    new.last_modified = Some("Wed, 02 Dec 2026 08:30:00 GMT".to_owned());
    let asked: Mutex<BTreeMap<String, usize>> = Mutex::default();
    TestServer::start(move |request| {
        let times = {
            let mut asked = asked.lock().unwrap();
            let times = asked.entry(request.path().to_owned()).or_insert(0);
            *times += 1;
            *times
        };
        if times > 3 {
            new.respond(request)
        } else {
            old.respond(request)
        }
    })
}

#[test]
fn a_file_that_has_changed_is_begun_again_without_a_question_or_asks_first_as_the_settings_say() {
    let first = Content::new(9330, 6 * SPAN);
    let second = Content::new(9331, 6 * SPAN);
    let server = server_whose_files_change(first, second);
    let lab = Lab::new();
    let host = lab.start();
    /// What the history of a download says of each time its file was begun again: the reason.
    fn begun_again(detail: &DownloadDetail) -> Vec<Option<ErrorCode>> {
        detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::StartedOver)
            .map(|entry| entry.error)
            .collect()
    }

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let one_connection = json!({ "max_connections": 1 });

        // An engine that is told nothing begins such a file again by itself, and says so in
        // the history of the download.
        assert_eq!(
            settings_of(&session).await.engine.unwrap().changed_source,
            ChangedSource::StartOver
        );
        let by_itself = session
            .add(&lab, &server.url("/by-itself.bin"), one_connection.clone())
            .await
            .id;
        let heard = session.until_state(by_itself, DownloadState::Completed).await;
        assert!(
            !states_of(&heard, by_itself).contains(&DownloadState::NeedsAttention),
            "{:?}",
            states_of(&heard, by_itself)
        );
        assert_file_is(&lab.downloads().join("by-itself.bin"), second);
        let detail = session.get(by_itself).await;
        assert_eq!(detail.generation, 1);
        assert_eq!(begun_again(&detail), [Some(ErrorCode::SourceChanged)]);
        assert_eq!(answers_in(&detail), []);

        // Told to ask first, it keeps what it holds and waits for the user to say.
        let changed = set(&session, json!({ "changed_source": "ask" })).await;
        assert_eq!(changed.changed_source, ChangedSource::Ask);
        let asks = session
            .add(&lab, &server.url("/asks.bin"), one_connection.clone())
            .await
            .id;
        let heard = session.until_state(asks, DownloadState::NeedsAttention).await;
        let row = last_row(&heard);
        assert_eq!(
            (row.error, row.attention),
            (Some(ErrorCode::SourceChanged), Some(AttentionKind::SourceChanged))
        );
        assert_eq!(row.downloaded_size, 3 * SPAN);
        assert_eq!(
            session
                .until("the question", |heard| matches!(heard, Heard::Attention(_)))
                .await
                .last(),
            Some(&Heard::Attention(AttentionRequired {
                id: asks,
                kind: AttentionKind::SourceChanged,
                answers: vec![AnswerKind::StartOver],
            }))
        );
        let detail = session.get(asks).await;
        assert_eq!(
            detail.generation, 0,
            "nothing was given up without the user's word"
        );
        assert_eq!(begun_again(&detail), []);
        // The partial file is there, with the three pieces of the first file in it.
        assert!(Path::new(detail.partial_path.as_deref().unwrap()).is_file());
        // Nothing more happens by itself.
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);

        // The answer is the one this kind of wait takes: to start over.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": asks, "answer": { "kind": "start_over" } }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        session.until_state(asks, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("asks.bin"), second);
        let detail = session.get(asks).await;
        assert_eq!(detail.generation, 1);
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::SourceChanged, AnswerKind::StartOver)]
        );
        // Begun again because the user said so: the entry names no failure.
        assert_eq!(begun_again(&detail), [None]);
    });
    host.shutdown();

    // The next run asks first as well: the setting is kept. Told otherwise, a download begins
    // again by itself as before.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let one_connection = json!({ "max_connections": 1 });
        let asks_too = session
            .add(&lab, &server.url("/asks-too.bin"), one_connection.clone())
            .await
            .id;
        let heard = session.until_state(asks_too, DownloadState::NeedsAttention).await;
        assert_eq!(last_row(&heard).attention, Some(AttentionKind::SourceChanged));

        let changed = set(&session, json!({ "changed_source": "start_over" })).await;
        assert_eq!(changed.changed_source, ChangedSource::StartOver);
        // The one that waits is not answered by the setting: the user was asked, and says.
        assert_eq!(session.states().await[&asks_too], DownloadState::NeedsAttention);
        let again = session
            .add(&lab, &server.url("/again.bin"), one_connection)
            .await
            .id;
        let heard = session.until_state(again, DownloadState::Completed).await;
        assert!(!states_of(&heard, again).contains(&DownloadState::NeedsAttention));
        assert_file_is(&lab.downloads().join("again.bin"), second);
        assert_eq!(session.get(again).await.generation, 1);
    });
    host.shutdown();
}

#[test]
fn how_much_of_the_history_is_kept_is_a_setting_that_a_start_puts_in_force() {
    let content = Content::new(9340, 40 * KIB);
    let server = server(content);
    let lab = Lab::new();
    /// How many entries the history of each download holds, in the order of the downloads.
    async fn entries(session: &Session, ids: &[u64]) -> Vec<usize> {
        let mut entries = Vec::new();
        for id in ids {
            entries.push(session.get(*id).await.history.len());
        }
        entries
    }

    let host = lab.start();
    let ids = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let mut ids = Vec::new();
        for name in ["/a.bin", "/b.bin", "/c.bin"] {
            let id = session.add(&lab, &server.url(name), json!({})).await.id;
            session.until_state(id, DownloadState::Completed).await;
            ids.push(id);
        }
        // Six entries for each: added, three states on the way, its check, and completed.
        assert_eq!(entries(&session, &ids).await, [6, 6, 6]);

        // The newest four are to be kept. That is a word for the next start: nothing is cut
        // while the engine runs.
        let changed = set(&session, json!({ "history": { "days": 30, "entries": 4 } })).await;
        assert_eq!(changed.history, HistoryRetention { days: 30, entries: 4 });
        assert_eq!(entries(&session, &ids).await, [6, 6, 6]);
        ids
    });
    host.shutdown();

    // The start cuts the history to what the settings say: the four entries that were written
    // last are those of the download that was completed last. The records of the downloads
    // are what they were.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(entries(&session, &ids).await, [0, 0, 4]);
        let newest = session.get(ids[2]).await;
        assert_eq!(
            newest.history.last().and_then(|entry| entry.state),
            Some(DownloadState::Completed)
        );
        let rows = session.list().await;
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.state == DownloadState::Completed));
        for name in ["a.bin", "b.bin", "c.bin"] {
            assert_file_is(&lab.downloads().join(name), content);
        }
        // None at all, from the next start on.
        let changed = set(&session, json!({ "history": { "days": 1, "entries": 0 } })).await;
        assert_eq!(changed.history.entries, 0);
        assert_eq!(entries(&session, &ids).await, [0, 0, 4]);
    });
    host.shutdown();

    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(entries(&session, &ids).await, [0, 0, 0]);
        // What happens in this run is written as always, and is cut by the next start.
        let id = session.add(&lab, &server.url("/d.bin"), json!({})).await.id;
        session.until_state(id, DownloadState::Completed).await;
        assert_eq!(session.get(id).await.history.len(), 6);
    });
    host.shutdown();
}

/// The user and the password that are stored for the proxy in the database of `lab`, opened
/// under `key` as the next run of the engine opens them. The host of the lab has ended.
fn sign_in_of_the_proxy_stored_under(lab: &Lab, key: &[u8; SecretKey::LENGTH]) -> Option<(String, String)> {
    run(async {
        let database = storage::Database::open(&lab.paths().database_file()).unwrap();
        database.use_key(&SecretKey::from_bytes(key).unwrap()).unwrap();
        let found = database
            .engine_secret(storage::EngineSecret::Proxy)
            .await
            .unwrap();
        let stored = found.map(|credentials| (credentials.user.clone(), credentials.password.clone()));
        database.close();
        stored
    })
}

/// Whether the settings say that a user and a password are stored for the proxy they name.
fn says_a_sign_in_is_stored(settings: &EngineSettings) -> bool {
    matches!(
        &settings.proxy,
        ProxyChoice::Named {
            credentials_stored: true,
            ..
        }
    )
}

/// Adds a download of the next file of `server` and waits until it has come to rest: complete,
/// or waiting for the user. Returns its number and its row then.
async fn fetch_the_next(session: &mut Session, lab: &Lab, server: &TestServer) -> (u64, DownloadSummary) {
    let number = server.requests().len() + session.list().await.len();
    let url = server.url(&format!("/file-{number}.bin"));
    let id = session.add(lab, &url, json!({})).await.id;
    let heard = session
        .until(&format!("download {id} to come to rest"), |heard| {
            heard.says(id, DownloadState::Completed) || heard.says(id, DownloadState::NeedsAttention)
        })
        .await;
    (id, last_row(&heard))
}

#[test]
fn a_proxy_that_the_settings_name_is_the_way_of_the_downloads_from_then_on() {
    let content = Content::new(9350, 200 * KIB);
    let server = server(content);
    let proxy = TestProxy::start(ProxyOptions::http());
    let lab = Lab::new();
    let named = json!({ "kind": "named", "address": proxy.url() });

    let host = lab.start();
    let asked_in_the_first_run = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // An engine that is told of no proxy goes to its sources itself.
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_eq!(proxy.connections(), 0);
        let asked_directly = server.requests().len();

        // Named in the settings, the proxy is the way of every download that starts from now
        // on: all of it goes through the proxy, and the proxy goes to the source.
        let changed = set(&session, json!({ "proxy": named })).await;
        assert_eq!(
            changed.proxy,
            ProxyChoice::Named {
                address: proxy.url(),
                exceptions: String::new(),
                credentials_stored: false,
            }
        );
        let (id, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_file_is(&lab.downloads().join(row.file_name.as_deref().unwrap()), content);
        let passages = proxy.passages();
        assert!(!passages.is_empty());
        assert!(
            passages
                .iter()
                .all(|passage| passage.asked.offered == Offered::Nothing),
            "{passages:?}"
        );
        assert_eq!(proxy.reached(), [server.address()]);
        // Every request of the download reached the server through the proxy: one for one.
        assert_eq!(passages.len(), server.requests().len() - asked_directly);
        // No record names a proxy: the way is the engine's, and not a download's.
        let detail = serde_json::to_string(&session.get(id).await).unwrap();
        assert!(!detail.contains(&proxy.port().to_string()), "{detail}");
        // The checksum file the dialog has fetched goes the same way (subphase 6G): its one
        // request passes through the proxy to the source. What this server has there is a
        // file far longer than the text of a checksum file, refused as that once the request
        // has gone the way of a download's.
        let error = session
            .refused(
                method::DOWNLOADS_FETCH_CHECKSUM,
                json!({ "url": server.url("/SHA256SUMS") }),
            )
            .await;
        assert_eq!(error.code, ErrorCode::SizeLimit);
        assert_eq!(proxy.passages().len(), passages.len() + 1);
        assert_eq!(server.requests().len(), passages.len() + asked_directly + 1);

        // The hosts of its list are reached without it.
        let with_a_list = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": proxy.url(), "exceptions": "127.0.0.1" } }),
        )
        .await;
        assert_eq!(
            with_a_list.proxy,
            ProxyChoice::Named {
                address: proxy.url(),
                exceptions: "127.0.0.1".to_owned(),
                credentials_stored: false,
            }
        );
        let asked_of_the_proxy = proxy.passages().len();
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_eq!(proxy.passages().len(), asked_of_the_proxy);

        // The list is the proxy's as a whole: named without one, it has none.
        let without_a_list = set(&session, json!({ "proxy": named })).await;
        assert_eq!(
            without_a_list.proxy,
            ProxyChoice::Named {
                address: proxy.url(),
                exceptions: String::new(),
                credentials_stored: false,
            }
        );
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert!(proxy.passages().len() > asked_of_the_proxy);

        // No proxy again.
        let none = set(&session, json!({ "proxy": { "kind": "none" } })).await;
        assert_eq!(none.proxy, ProxyChoice::None);
        let asked_of_the_proxy = proxy.passages().len();
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_eq!(proxy.passages().len(), asked_of_the_proxy);

        // And named once more, for the run that follows.
        set(&session, json!({ "proxy": named })).await;
        asked_of_the_proxy
    });
    host.shutdown();

    // The next engine goes through the proxy from its first download on, without a word.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_file_is(&lab.downloads().join(row.file_name.as_deref().unwrap()), content);
        assert!(proxy.passages().len() > asked_in_the_first_run);
    });
    host.shutdown();
    assert_eq!(proxy.reached(), [server.address()]);
    proxy.assert_downloads_only();
    server.assert_downloads_only();
}

#[test]
fn the_sign_in_of_a_proxy_is_given_through_the_settings_and_every_download_that_waited_for_it_goes_on() {
    // Values that only this test uses.
    const USER: &str = "canary-user-6a1f";
    const PASSWORD: &str = "canary-password-d93e";
    Log::of_this_program();
    let content = Content::new(9360, 150 * KIB);
    let server = server(content);
    let locked = locked_server(content, sign_in(OTHER_USER, OTHER_PASSWORD), false);
    let proxy = TestProxy::start(ProxyOptions::http().wanting(USER, PASSWORD));
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let secrets = written_forms(USER, PASSWORD);
    let named = |stored: bool| ProxyChoice::Named {
        address: proxy.url(),
        exceptions: String::new(),
        credentials_stored: stored,
    };

    let host = lab.start_with(keeper.clone());
    let said = run(async {
        let mut session = Session::connect(&host, &["downloads", "settings"]).await;
        // A download that waits for the sign-in of its server: the same kind of wait, for
        // another party, which no setting answers.
        let of_the_server = session.add(&lab, &locked.url("/locked.bin"), json!({})).await.id;
        let heard = session
            .until_state(of_the_server, DownloadState::NeedsAttention)
            .await;
        assert_eq!(last_row(&heard).error, Some(ErrorCode::AuthRequired));

        // The proxy is named, and nothing is said of a sign-in.
        let changed = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": proxy.url() } }),
        )
        .await;
        assert_eq!(changed.proxy, named(false));
        assert_eq!(
            keeper.taken(),
            0,
            "no key is made before there is a secret to seal"
        );

        // Two downloads go through it, and the proxy asks each for a sign-in: both wait.
        let first = session.add(&lab, &server.url("/first.bin"), json!({})).await.id;
        let second = session
            .add(&lab, &server.url("/second.bin"), json!({ "priority": "high" }))
            .await
            .id;
        session
            .until_each(&[
                (first, DownloadState::NeedsAttention),
                (second, DownloadState::NeedsAttention),
            ])
            .await;
        for id in [first, second] {
            let row = session.get(id).await.download;
            assert_eq!(
                (row.error, row.attention),
                (
                    Some(ErrorCode::ProxyAuthRequired),
                    Some(AttentionKind::Credentials)
                )
            );
        }
        assert_eq!(server.connections(), 0, "the proxy let nothing through");
        // What a proxy asks for is no answer to one download: it is refused as before.
        let error = session
            .refused(
                method::DOWNLOADS_RESOLVE,
                json!({
                    "id": first,
                    "answer": { "kind": "credentials", "user": USER, "password": PASSWORD }
                }),
            )
            .await;
        assert_eq!(error.code, ErrorCode::Conflict);
        assert!(
            error.message.contains("a setting of the engine"),
            "{}",
            error.message
        );
        session.told_so_far();

        // The sign-in is given where it belongs: with the proxy, through the settings.
        let changed: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "proxy": {
                    "kind": "named",
                    "address": proxy.url(),
                    "credentials": { "user": USER, "password": PASSWORD }
                } } }),
            )
            .await;
        assert_eq!(changed.engine.as_ref().unwrap().proxy, named(true));
        assert_eq!(keeper.taken(), 1, "the key was made for it, and kept");

        // Both downloads that waited for it go on without another word, each from the line.
        let heard = session
            .until_all(&[first, second], DownloadState::Completed)
            .await;
        for id in [first, second] {
            assert_eq!(states_of(&heard, id)[0], DownloadState::Queued, "download {id}");
        }
        assert!(
            heard.contains(&Heard::Settings(changed.clone())),
            "whoever follows the settings is told that a sign-in is stored: {heard:#?}"
        );
        assert_file_is(&lab.downloads().join("first.bin"), content);
        assert_file_is(&lab.downloads().join("second.bin"), content);
        // The history of each says that it was answered, and with what kind of answer.
        for id in [first, second] {
            assert_eq!(
                answers_in(&session.get(id).await),
                [(AttentionKind::Credentials, AnswerKind::Credentials)]
            );
        }
        // The one that waits for its server waits still: nobody answered it.
        assert_eq!(
            session.states().await[&of_the_server],
            DownloadState::NeedsAttention
        );
        assert_eq!(answers_in(&session.get(of_the_server).await), []);

        // The proxy was given the sign-in with everything it let through, and the source was
        // given nothing of it.
        let passages = proxy.passages();
        let let_through: Vec<_> = passages
            .iter()
            .filter(|passage| matches!(passage.outcome, test_support::Outcome::Reached(_)))
            .collect();
        assert!(!let_through.is_empty());
        for passage in let_through {
            assert_eq!(
                passage.asked.offered,
                Offered::Account {
                    user: USER.to_owned(),
                    password: PASSWORD.to_owned()
                }
            );
        }
        assert_eq!(proxy.account().not_signed_in, 2);
        for request in server.requests() {
            assert_eq!(request.header("proxy-authorization"), None);
            for (name, value) in &request.headers {
                assert!(
                    !value.contains(PASSWORD) && !value.contains(&secrets[2]),
                    "{name} carries the sign-in of the proxy to the source"
                );
            }
        }

        // `settings.get` says that the sign-in is stored. While the engine runs, with the log
        // of the database beside it, neither file holds anything of it.
        assert_eq!(settings_of(&session).await, changed);
        for secret in &secrets {
            assert!(!lab.the_database_or_its_log_holds(secret));
        }
        // What is searched is there to be searched: the address of the proxy is a setting.
        assert!(lab.the_database_or_its_log_holds(&proxy.url()));
        session.given()
    });
    host.shutdown();

    // Nothing the session was answered or told, no line of the log and no file of the
    // application holds the user, the password or the key. What is stored opens under the key
    // that is kept, and is the sign-in.
    let key = keeper.key().expect("a key is kept");
    assert_they_are_nowhere(&lab, &[said], &secrets, &[key]);
    assert_eq!(
        sign_in_of_the_proxy_stored_under(&lab, &key),
        Some((USER.to_owned(), PASSWORD.to_owned()))
    );

    // The next engine opens it and signs in from its first download on, without a word.
    let turned_away = proxy.account().not_signed_in;
    let host = lab.start_with(keeper.clone());
    let said = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        assert_eq!(settings_of(&session).await.engine.unwrap().proxy, named(true));
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_file_is(&lab.downloads().join(row.file_name.as_deref().unwrap()), content);
        assert_eq!(proxy.account().not_signed_in, turned_away);
        session.given()
    });
    host.shutdown();
    assert_eq!(keeper.taken(), 1);
    assert_they_are_nowhere(&lab, &[said], &secrets, &[key]);
    proxy.assert_downloads_only();
}

#[test]
fn the_sign_in_of_a_proxy_stays_with_its_proxy_and_goes_when_the_proxy_is_changed_or_removed() {
    // Values that only this test uses.
    const USER: &str = "canary-user-27c5";
    const PASSWORD: &str = "canary-password-f4b8";
    const NOT_THE_PASSWORD: &str = "canary-not-it-9e70";
    Log::of_this_program();
    let content = Content::new(9370, 100 * KIB);
    let server = server(content);
    let wants = TestProxy::start(ProxyOptions::http().wanting(USER, PASSWORD));
    let open = TestProxy::start(ProxyOptions::http());
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let mut secrets = written_forms(USER, PASSWORD);
    secrets.push(NOT_THE_PASSWORD.to_owned());
    let mut said = Vec::new();
    let waits_for_the_proxy = |row: &DownloadSummary| {
        (row.state, row.error, row.attention)
            == (
                DownloadState::NeedsAttention,
                Some(ErrorCode::ProxyAuthRequired),
                Some(AttentionKind::Credentials),
            )
    };

    // --- The first run: given, kept with its proxy, and taken away by name ----------------------
    let host = lab.start_with(keeper.clone());
    let waiting = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // Written into the address of the proxy, as into the address of a download: the user
        // and the password are taken out of it, and the setting holds the proxy alone.
        let written_into_it = wants.url().replace("://", &format!("://{USER}:{PASSWORD}@"));
        let given = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": written_into_it } }),
        )
        .await;
        assert_eq!(
            given.proxy,
            ProxyChoice::Named {
                address: wants.url(),
                exceptions: String::new(),
                credentials_stored: true,
            }
        );
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);

        // The same proxy is named again, with a list and without a word of a sign-in: the
        // sign-in stays, in what is stored and in what the engine asks with.
        let same = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": wants.url(), "exceptions": "files.example" } }),
        )
        .await;
        assert!(says_a_sign_in_is_stored(&same));
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        // A change that says nothing of the proxy leaves it too.
        let other_setting = set(&session, json!({ "max_active_downloads": 2 })).await;
        assert!(says_a_sign_in_is_stored(&other_setting));
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        assert_eq!(wants.account().not_signed_in, 0);

        // Taken away by name: the proxy stays the way, and its sign-in goes from what is stored
        // and from what the engine asks with.
        let taken_away = set(&session, json!({ "clear": ["proxy_credentials"] })).await;
        assert_eq!(
            taken_away.proxy,
            ProxyChoice::Named {
                address: wants.url(),
                exceptions: "files.example".to_owned(),
                credentials_stored: false,
            }
        );
        let (waiting, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert!(waits_for_the_proxy(&row), "{row:?}");
        said.push(session.given());
        waiting
    });
    host.shutdown();
    let key = keeper.key().expect("a key is kept");
    assert_eq!(sign_in_of_the_proxy_stored_under(&lab, &key), None);

    // --- The second run: given again, and gone with its proxy ----------------------------------
    let host = lab.start_with(keeper.clone());
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // The download that waited when the run before ended waits still.
        let row = comes_to(&session, waiting, DownloadState::NeedsAttention).await;
        assert!(waits_for_the_proxy(&row), "{row:?}");

        // Given again, the download goes on. What the request gives goes before what is
        // written into the address.
        let not_it = wants
            .url()
            .replace("://", &format!("://{USER}:{NOT_THE_PASSWORD}@"));
        let given = set(
            &session,
            json!({ "proxy": {
                "kind": "named",
                "address": not_it,
                "credentials": { "user": USER, "password": PASSWORD }
            } }),
        )
        .await;
        assert!(says_a_sign_in_is_stored(&given));
        session.until_state(waiting, DownloadState::Completed).await;

        // A proxy at another address is another proxy: what was given for the first is not
        // for it, and goes.
        let another = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": open.url() } }),
        )
        .await;
        assert_eq!(
            another.proxy,
            ProxyChoice::Named {
                address: open.url(),
                exceptions: String::new(),
                credentials_stored: false,
            }
        );
        let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert_eq!(row.state, DownloadState::Completed);
        let passages = open.passages();
        assert!(!passages.is_empty());
        assert!(
            passages
                .iter()
                .all(|passage| passage.asked.offered == Offered::Nothing),
            "the second proxy was offered the sign-in of the first: {passages:?}"
        );
        said.push(session.given());
    });
    host.shutdown();
    assert_eq!(keeper.key(), Some(key));
    assert_eq!(sign_in_of_the_proxy_stored_under(&lab, &key), None);

    // --- The third run: what went does not come back ------------------------------------------
    let host = lab.start_with(keeper.clone());
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // The first proxy is named again: it is asked without a sign-in, and asks for one.
        let back = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": wants.url() } }),
        )
        .await;
        assert!(!says_a_sign_in_is_stored(&back));
        let (waiting, row) = fetch_the_next(&mut session, &lab, &server).await;
        assert!(waits_for_the_proxy(&row), "{row:?}");

        // No proxy is another way, and the download that waited for the proxy goes it.
        let none = set(&session, json!({ "proxy": { "kind": "none" } })).await;
        assert_eq!(none.proxy, ProxyChoice::None);
        session.until_state(waiting, DownloadState::Completed).await;
        assert_eq!(
            answers_in(&session.get(waiting).await),
            [(AttentionKind::Credentials, AnswerKind::Credentials)]
        );
        said.push(session.given());
    });
    host.shutdown();
    assert_eq!(sign_in_of_the_proxy_stored_under(&lab, &key), None);
    assert_they_are_nowhere(&lab, &said, &secrets, &[key]);
    for name in lab.files() {
        assert_file_is(&lab.downloads().join(name), content);
    }
    wants.assert_downloads_only();
    open.assert_downloads_only();
}

#[test]
fn where_no_key_is_kept_the_sign_in_of_a_proxy_is_the_engines_for_one_run_and_is_stored_nowhere() {
    // Values that only this test uses.
    const USER: &str = "canary-user-c80d";
    const PASSWORD: &str = "canary-password-1b56";
    Log::of_this_program();
    let content = Content::new(9380, 100 * KIB);
    let secrets = written_forms(USER, PASSWORD);
    // Nobody keeps a key, as on a system without a store; or there is a place for one and
    // nothing can be kept in it, as on a disk that is full.
    let keepers: [(&str, Arc<dyn KeyKeeper>); 2] = [
        ("no store", Arc::new(NoStore)),
        ("a store that fails", Arc::new(MemoryKeeper::failing())),
    ];
    for (which, keeper) in keepers {
        let server = server(content);
        let proxy = TestProxy::start(ProxyOptions::http().wanting(USER, PASSWORD));
        let lab = Lab::new();
        let named_without_one = ProxyChoice::Named {
            address: proxy.url(),
            exceptions: String::new(),
            credentials_stored: false,
        };

        let host = lab.start_with(keeper.clone());
        let said_in_the_first_run = run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            let given = set(
                &session,
                json!({ "proxy": {
                    "kind": "named",
                    "address": proxy.url(),
                    "credentials": { "user": USER, "password": PASSWORD }
                } }),
            )
            .await;
            // The settings say what is true: nothing is stored.
            assert_eq!(given.proxy, named_without_one, "{which}");
            assert_eq!(credentials_kept(&session).await, Some(false), "{which}");

            // The engine has them all the same, for as long as it runs.
            let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
            assert_eq!(row.state, DownloadState::Completed, "{which}");
            // The same proxy is named again without a word of a sign-in: the engine goes on
            // asking with the one it holds.
            let same = set(
                &session,
                json!({ "proxy": { "kind": "named", "address": proxy.url(), "exceptions": "files.example" } }),
            )
            .await;
            assert!(!says_a_sign_in_is_stored(&same), "{which}");
            let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
            assert_eq!(row.state, DownloadState::Completed, "{which}");
            assert_eq!(proxy.account().not_signed_in, 0, "{which}");
            session.given()
        });
        host.shutdown();
        assert_they_are_nowhere(&lab, &[said_in_the_first_run], &secrets, &[]);

        // The next engine is told of the proxy by its settings, and knows no sign-in for it:
        // the proxy asks, and the download waits.
        let host = lab.start_with(keeper);
        run(async {
            let mut session = Session::connect(&host, &["downloads"]).await;
            assert_eq!(
                settings_of(&session).await.engine.unwrap().proxy,
                ProxyChoice::Named {
                    address: proxy.url(),
                    exceptions: "files.example".to_owned(),
                    credentials_stored: false,
                },
                "{which}"
            );
            let (_, row) = fetch_the_next(&mut session, &lab, &server).await;
            assert_eq!(
                (row.state, row.error),
                (DownloadState::NeedsAttention, Some(ErrorCode::ProxyAuthRequired)),
                "{which}"
            );
        });
        host.shutdown();
        proxy.assert_downloads_only();
    }
}

// ---------------------------------------------------------------------------------------------
// Digests (docs/phase-5a-plan.md, sections 2.4, 4.2 and 4.7; step 9 of the phase): what a server
// states of its file, the line of a checksum file, the digest of a completed file on request,
// and a digest that is given to a download whose file did not have the one it should have
// ---------------------------------------------------------------------------------------------

/// The digest of `content` of `algorithm`, computed as the engine computes one. The tests of
/// `segment-manager` hold that to the known answers of every algorithm.
fn digest_in(content: Content, algorithm: DigestAlgorithm) -> Digest {
    let mut hasher = Hasher::new(&[algorithm]);
    hasher.update(&content.to_vec());
    hasher.finish().pop().unwrap()
}

/// The bytes of a digest in base64, as a header of a server carries them.
fn in_a_header(digest: &Digest) -> String {
    base64(digest.as_bytes())
}

/// What is on record of the digests of a download: the one its file must have with where it
/// came from, and the one that was computed of the file.
fn digests_in(detail: &DownloadDetail) -> (Option<(String, DigestOrigin)>, Option<String>) {
    let reference = detail
        .reference_digest
        .as_ref()
        .map(|reference| (reference.digest.clone(), reference.origin));
    (reference, detail.computed_digest.clone())
}

/// What the checks of the whole file of a download came to, in order.
fn checks_in(detail: &DownloadDetail) -> Vec<Option<IntegrityLevel>> {
    detail
        .history
        .iter()
        .filter(|entry| entry.kind == HistoryKind::Verified)
        .map(|entry| entry.integrity)
        .collect()
}

/// What a session is told of a download that has just begun to wait because its file does not
/// have the digest it should have.
fn asks_about_the_digest(id: u64) -> Heard {
    Heard::Attention(AttentionRequired {
        id,
        kind: AttentionKind::DigestMismatch,
        answers: vec![AnswerKind::StartOver, AnswerKind::KeepAnyway],
    })
}

#[test]
fn a_file_is_compared_with_the_digest_its_server_states_and_a_digest_of_the_users_answers_a_mismatch() {
    use DigestAlgorithm::{Md5, Sha256};

    let sound = Content::new(9400, 200 * KIB);
    let damaged = Content::new(9401, 200 * KIB);
    // The server states the MD5 of the file it means to have, under every path. Under
    // `/damaged/` it holds another file of the same length until it is repaired; from then on
    // it has the right file there too, and states the SHA-256 of it as well.
    let stated = digest_in(sound, Md5);
    let stated_since = digest_in(sound, Sha256);
    let md5_header = format!("md5={}", in_a_header(&stated));
    let sha256_header = format!("sha-256=:{}:", in_a_header(&stated_since));
    let repaired = Arc::new(AtomicBool::new(false));
    let is_repaired = Arc::clone(&repaired);
    let (whole, broken) = (FileResource::new(sound), FileResource::new(damaged));
    let server = TestServer::start(move |request| {
        let repaired = is_repaired.load(Ordering::SeqCst);
        let reply = if request.path().starts_with("/damaged/") && !repaired {
            broken.respond(request)
        } else {
            whole.respond(request)
        };
        if !matches!(reply.status, 200 | 206) {
            return reply;
        }
        let reply = reply.with_header("x-goog-hash", &md5_header);
        if repaired {
            reply.with_header("Repr-Digest", &sha256_header)
        } else {
            reply
        }
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;

        // A file that is what its server states: it is read once more when it is whole, and is
        // complete as a file that was compared with a digest. The record says with which, and
        // that it was the server's.
        let fine = session
            .add(&lab, &server.url("/sound/report.pdf"), json!({}))
            .await
            .id;
        let heard = session.until_state(fine, DownloadState::Completed).await;
        assert!(states_of(&heard, fine).contains(&DownloadState::Verifying));
        assert_eq!(last_row(&heard).integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("report.pdf"), sound);
        let detail = session.get(fine).await;
        assert_eq!(
            digests_in(&detail),
            (
                Some((stated.to_string(), DigestOrigin::Server)),
                Some(stated.to_string())
            )
        );
        assert_eq!(checks_in(&detail), [Some(IntegrityLevel::HashVerified)]);

        // Two files that are not what the server states of them. Each has every byte and
        // waits for the user as a partial file; what is said of it names both digests, and
        // where the one came from that the file should have had.
        let of_the_damaged = digest_in(damaged, Md5);
        let mut ids = Vec::new();
        for name in ["again.iso", "retyped.iso"] {
            let id = session
                .add(&lab, &server.url(&format!("/damaged/{name}")), json!({}))
                .await
                .id;
            let heard = session.until_state(id, DownloadState::NeedsAttention).await;
            let row = last_row(&heard);
            assert_eq!(
                (row.error, row.attention, row.integrity, row.downloaded_size),
                (
                    Some(ErrorCode::HashMismatch),
                    Some(AttentionKind::DigestMismatch),
                    IntegrityLevel::Mismatch,
                    damaged.len()
                ),
                "{name}"
            );
            assert_eq!(
                session.hear_within(PATIENCE).await,
                Some(asks_about_the_digest(id)),
                "{name}"
            );
            let detail = session.get(id).await;
            assert_eq!(
                detail.error_detail,
                Some(format!(
                    "the MD5 of the file is {}, not {} as its server states",
                    of_the_damaged.hex(),
                    stated.hex()
                )),
                "{name}"
            );
            assert_eq!(
                digests_in(&detail),
                (
                    Some((stated.to_string(), DigestOrigin::Server)),
                    Some(of_the_damaged.to_string())
                ),
                "{name}"
            );
            ids.push(id);
        }
        let [again, retyped] = ids[..] else {
            panic!("two downloads");
        };
        let partial_files = lab
            .files()
            .iter()
            .filter(|name| name.ends_with(".dlmpart"))
            .count();
        assert_eq!(partial_files, 2, "{:?}", lab.files());
        session.told_so_far();
        let asked_before = server.requests().len();

        // The user has a digest of the file from its publisher, and gives it to the download
        // that waits (docs/roadmap.md, D63). It is the user's from then on, whatever the
        // server stated: the download leaves its wait, the file on the disk is read again, and
        // no server is asked anything. This one is the digest of the file the publisher has,
        // which the file on the disk is not: the download waits again, and what it says now is
        // said of the user's digest.
        let of_the_sound = digest_in(sound, Sha256);
        let on_the_disk = digest_in(damaged, Sha256);
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": retyped, "digest": of_the_sound.to_string() }),
            )
            .await;
        assert_eq!(
            (row.state, row.error, row.attention),
            (DownloadState::Queued, None, None)
        );
        let heard = session.until_state(retyped, DownloadState::NeedsAttention).await;
        let states = states_of(&heard, retyped);
        assert_eq!(states[0], DownloadState::Queued);
        assert!(
            !states.contains(&DownloadState::Connecting) && !states.contains(&DownloadState::Downloading),
            "{states:?}"
        );
        let waits_again = last_row(&heard);
        assert_eq!(
            (waits_again.error, waits_again.attention, waits_again.integrity),
            (
                Some(ErrorCode::HashMismatch),
                Some(AttentionKind::DigestMismatch),
                IntegrityLevel::Mismatch
            )
        );
        assert_eq!(
            session.hear_within(PATIENCE).await,
            Some(asks_about_the_digest(retyped))
        );
        let detail = session.get(retyped).await;
        assert_eq!(
            detail.error_detail,
            Some(format!(
                "the SHA-256 of the file is {}, not {}",
                on_the_disk.hex(),
                of_the_sound.hex()
            ))
        );
        assert_eq!(
            digests_in(&detail),
            (
                Some((of_the_sound.to_string(), DigestOrigin::User)),
                Some(on_the_disk.to_string())
            )
        );
        assert_eq!(checks_in(&detail), [Some(IntegrityLevel::Mismatch); 2]);
        assert_eq!(server.requests().len(), asked_before);

        // A digest that is taken away answers nothing (D66): the download goes on waiting for
        // one of its two answers, with nothing its file must be, and is not asked about a
        // second time.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": retyped, "clear": ["digest"] }),
            )
            .await;
        assert_eq!(row, waits_again);
        assert_eq!(
            session.hear_for(Duration::from_millis(200)).await,
            [Heard::Updated(waits_again.clone())]
        );
        assert_eq!(session.get(retyped).await.reference_digest, None);

        // The digest of the file as it is on the disk, then: the file is what the user says it
        // is to be, and the download is complete, compared with a digest of the user's.
        let row: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": retyped, "digest": on_the_disk.to_string() }),
            )
            .await;
        assert_eq!((row.state, row.attention), (DownloadState::Queued, None));
        let heard = session.until_state(retyped, DownloadState::Completed).await;
        let states = states_of(&heard, retyped);
        assert!(
            !states.contains(&DownloadState::Connecting) && !states.contains(&DownloadState::Downloading),
            "{states:?}"
        );
        assert_eq!(last_row(&heard).integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("retyped.iso"), damaged);
        assert_eq!(server.requests().len(), asked_before);
        let detail = session.get(retyped).await;
        assert_eq!(
            digests_in(&detail),
            (
                Some((on_the_disk.to_string(), DigestOrigin::User)),
                Some(on_the_disk.to_string())
            )
        );
        assert_eq!(detail.error_detail, None);
        assert_eq!(
            checks_in(&detail),
            [
                Some(IntegrityLevel::Mismatch),
                Some(IntegrityLevel::Mismatch),
                Some(IntegrityLevel::HashVerified)
            ]
        );
        // A digest that is given is no answer of the vocabulary: the history holds none.
        assert_eq!(answers_in(&detail), []);

        // The other is downloaded again, now that the server has the right file. What the
        // server stated of the file that was thrown away went with it: the file that arrives
        // is compared with what the server states now, the stronger of its two digests.
        repaired.store(true, Ordering::SeqCst);
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_RESOLVE,
                json!({ "id": again, "answer": { "kind": "start_over" } }),
            )
            .await;
        let done = last_row(&session.until_state(again, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("again.iso"), sound);
        let detail = session.get(again).await;
        assert_eq!(
            digests_in(&detail),
            (
                Some((stated_since.to_string(), DigestOrigin::Server)),
                Some(stated_since.to_string())
            )
        );
        assert_eq!(detail.generation, 1);
        assert_eq!(
            answers_in(&detail),
            [(AttentionKind::DigestMismatch, AnswerKind::StartOver)]
        );
        assert_eq!(
            checks_in(&detail),
            [Some(IntegrityLevel::Mismatch), Some(IntegrityLevel::HashVerified)]
        );
        assert_eq!(lab.files(), ["again.iso", "report.pdf", "retyped.iso"]);
        server.assert_downloads_only();
    });
    host.shutdown();
}

#[test]
fn the_text_of_a_checksum_file_gives_each_download_its_digest_when_it_is_added_and_is_kept_nowhere() {
    use DigestAlgorithm::{Md5, Sha256, Sha512};

    // Words that only this test uses, in the places of a list that say nothing of a file that
    // is downloaded here: a comment, and the line of a file nobody asks for.
    const COMMENT: &str = "canary-comment-4c1e";
    const NOT_ASKED_FOR: &str = "canary-other-file-9b3d.tar";
    let log = Log::of_this_program();
    let iso = Content::new(9410, 150 * KIB);
    let notes = Content::new(9411, 100 * KIB);
    let digest_not_asked_for = digest_in(Content::new(9412, KIB), Sha256).hex();
    let (the_iso, the_notes) = (FileResource::new(iso), FileResource::new(notes));
    // `notes.txt` is one file, and everything else the server has is the other.
    let server = TestServer::start(move |request| {
        if request.path().ends_with("/notes.txt") {
            the_notes.respond(request)
        } else {
            the_iso.respond(request)
        }
    });
    let hex = |content: Content| digest_in(content, Sha256).hex();
    let listed =
        |content: Content| Some((digest_in(content, Sha256).to_string(), DigestOrigin::ChecksumText));
    // A list as `sha256sum` writes one, with a comment in front of it. One file stands in it
    // behind a folder and with the mark of a file that was read as it is, one is a file nobody
    // asks for here, and the last line states of `wrong.iso` the digest of another file.
    let list = format!(
        "# {COMMENT}\n{}  ubuntu.iso\n{} *./docs/notes.txt\n{digest_not_asked_for}  {NOT_ASKED_FOR}\n{}  release.iso\n{}  wrong.iso\n",
        hex(iso),
        hex(notes),
        hex(iso),
        hex(notes),
    );
    let lab = Lab::new();
    let host = lab.start();

    let said = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;

        // One download: its line is the one that names the file as its address ends. What
        // that line states is on record from the moment the download is, as the digest its
        // file must have, with the word that it came from such a text.
        let by_address = session
            .add(
                &lab,
                &server.url("/pub/ubuntu.iso?mirror=3"),
                json!({ "checksum_text": list }),
            )
            .await
            .id;
        assert_eq!(digests_in(&session.get(by_address).await).0, listed(iso));
        let done = last_row(&session.until_state(by_address, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_file_is(&lab.downloads().join("ubuntu.iso"), iso);
        assert_eq!(
            digests_in(&session.get(by_address).await),
            (listed(iso), Some(digest_in(iso, Sha256).to_string()))
        );

        // Several downloads with one text: each finds its own line, and one that has none is
        // refused by itself. What the refusal says repeats nothing of the text.
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({
                    "urls": [
                        server.url("/pub/notes.txt"),
                        server.url("/pub/unlisted.bin"),
                        server.url("/pub/wrong.iso"),
                    ],
                    "options": lab.options(json!({ "checksum_text": list })),
                }),
            )
            .await;
        let [
            BatchItem::Added {
                download: in_the_list,
            },
            BatchItem::Refused { error },
            BatchItem::Added { download: wrong },
        ] = &batch.items[..]
        else {
            panic!("{:?}", batch.items);
        };
        assert_eq!(
            *error,
            ErrorBody::bad_request(
                "options.checksum_text holds no line for this file: none names the file as its \
                 address ends, or as the request names it"
            )
        );
        let (in_the_list, wrong) = (in_the_list.id, wrong.id);
        session
            .until_each(&[
                (in_the_list, DownloadState::Completed),
                (wrong, DownloadState::NeedsAttention),
            ])
            .await;
        let detail = session.get(in_the_list).await;
        assert_eq!(detail.download.integrity, IntegrityLevel::HashVerified);
        assert_eq!(digests_in(&detail).0, listed(notes));
        assert_file_is(&lab.downloads().join("notes.txt"), notes);
        // The file of `wrong.iso` has every byte and is not what its line states: the download
        // waits, and says so. Nothing says that a server stated the digest.
        let detail = session.get(wrong).await;
        assert_eq!(
            (detail.download.error, detail.download.attention),
            (Some(ErrorCode::HashMismatch), Some(AttentionKind::DigestMismatch))
        );
        assert_eq!(
            detail.error_detail,
            Some(format!(
                "the SHA-256 of the file is {}, not {}",
                hex(iso),
                hex(notes)
            ))
        );
        assert_eq!(
            digests_in(&detail),
            (listed(notes), Some(digest_in(iso, Sha256).to_string()))
        );
        // Of the one that was refused nothing is on record, and its server was not asked for
        // it.
        assert_eq!(session.list().await.len(), 3);
        assert!(requests_for(&server, "/pub/unlisted.bin").is_empty());

        // An address that does not end with the name of the file: the line is found by the
        // name the request gives the file.
        let by_name = session
            .add(
                &lab,
                &server.url("/get?id=7"),
                json!({ "checksum_text": list, "file_name": "release.iso" }),
            )
            .await
            .id;
        let done = last_row(&session.until_state(by_name, DownloadState::Completed).await);
        assert_eq!(
            (done.integrity, done.file_name.as_deref()),
            (IntegrityLevel::HashVerified, Some("release.iso"))
        );
        assert_eq!(digests_in(&session.get(by_name).await).0, listed(iso));

        // A text that states one digest and no more is for the one file of its request,
        // whatever name stands beside the digest. This one is an MD5.
        let md5 = digest_in(iso, Md5);
        let lone = format!("{}  as-its-publisher-names-it.bin\n", md5.hex());
        let alone = session
            .add(
                &lab,
                &server.url("/pub/lone.bin"),
                json!({ "checksum_text": lone }),
            )
            .await
            .id;
        let done = last_row(&session.until_state(alone, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_eq!(
            digests_in(&session.get(alone).await),
            (
                Some((md5.to_string(), DigestOrigin::ChecksumText)),
                Some(md5.to_string())
            )
        );
        // For two files it is the line of neither.
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({
                    "urls": [server.url("/pub/one.bin"), server.url("/pub/two.bin")],
                    "options": lab.options(json!({ "checksum_text": lone })),
                }),
            )
            .await;
        assert_eq!(outcomes(&batch), ["bad_request", "bad_request"]);

        // A digest that stands by itself, written with its algorithm as the protocol writes
        // one.
        let sha512 = digest_in(iso, Sha512);
        let nameless = session
            .add(
                &lab,
                &server.url("/pub/bare.bin"),
                json!({ "checksum_text": format!("{sha512}\n") }),
            )
            .await
            .id;
        let done = last_row(&session.until_state(nameless, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::HashVerified);
        assert_eq!(
            digests_in(&session.get(nameless).await),
            (
                Some((sha512.to_string(), DigestOrigin::ChecksumText)),
                Some(sha512.to_string())
            )
        );

        // Two lines that state different digests of one file: which of them the file must
        // have is not guessed.
        let twice = format!("{}  twice.bin\n{}  twice.bin\n", hex(iso), hex(notes));
        let error = session
            .refused(
                method::DOWNLOADS_ADD,
                json!({
                    "url": server.url("/pub/twice.bin"),
                    "options": lab.options(json!({ "checksum_text": twice })),
                }),
            )
            .await;
        assert_eq!(
            error,
            ErrorBody::bad_request(
                "options.checksum_text states two different SHA-256 digests for this file"
            )
        );

        assert_eq!(session.list().await.len(), 6);
        let completed: Vec<String> = lab
            .files()
            .into_iter()
            .filter(|name| !name.ends_with(".dlmpart"))
            .collect();
        assert_eq!(
            completed,
            ["bare.bin", "lone.bin", "notes.txt", "release.iso", "ubuntu.iso"]
        );
        server.assert_downloads_only();
        session.given()
    });
    host.shutdown();

    // The text went nowhere. What it says beside the lines of the files that were downloaded
    // is in no file of the application, in no line of the log, and in nothing the session was
    // answered or told. What is searched is there to be searched: the digest that was found is
    // on record, the log has lines, and the session was told things.
    assert!(lab.anything_on_the_disk_holds(&hex(iso)));
    assert!(log.length() > 0, "nothing was logged");
    assert!(said.contains(&hex(iso)));
    for word in [COMMENT, NOT_ASKED_FOR, digest_not_asked_for.as_str()] {
        assert!(!lab.anything_on_the_disk_holds(word), "{word} is on the disk");
        assert!(log.lines_with(word).is_empty(), "{word} is in the log");
        assert!(!said.contains(word), "{word} was answered or told");
    }
}

#[test]
fn the_digest_of_a_completed_file_is_computed_on_request_and_of_no_other_file() {
    let content = Content::new(9420, 150 * KIB);
    let other = Content::new(9421, 150 * KIB);
    let stated = digest_in(content, DigestAlgorithm::Md5);
    let header = format!("md5={}", in_a_header(&stated));
    let file = FileResource::new(content);
    // Under `/stated/` the server states the MD5 of its file; elsewhere it states nothing.
    let server = TestServer::start(move |request| {
        let reply = file.respond(request);
        if request.path().starts_with("/stated/") && matches!(reply.status, 200 | 206) {
            reply.with_header("x-goog-hash", &header)
        } else {
            reply
        }
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let compute = |id: u64| json!({ "id": id });
        let plain = session.add(&lab, &server.url("/plain.bin"), json!({})).await.id;
        let done = last_row(&session.until_state(plain, DownloadState::Completed).await);
        assert_eq!(done.integrity, IntegrityLevel::SizeVerified);
        let compared = session
            .add(&lab, &server.url("/stated/compared.bin"), json!({}))
            .await
            .id;
        let checked = last_row(&session.until_state(compared, DownloadState::Completed).await);
        assert_eq!(checked.integrity, IntegrityLevel::HashVerified);
        let not_begun = session
            .add(&lab, &server.url("/later.bin"), json!({ "start_paused": true }))
            .await
            .id;
        session.hear_for(Duration::from_millis(200)).await;
        let asked_before = server.requests().len();
        let path = lab.downloads().join("plain.bin");

        // A file that was compared with nothing has no digest on record: it was not read a
        // second time for one. Asked for, its SHA-256 is computed now, and is kept as what it
        // is: a value that was computed, which verifies nothing. The file is what it was,
        // checked by its size; and whoever follows the downloads is told that something of
        // this one was written.
        assert_eq!(digests_in(&session.get(plain).await), (None, None));
        let computed: ComputedDigest = session.ok(method::DOWNLOADS_COMPUTE_DIGEST, compute(plain)).await;
        assert_eq!(
            computed,
            ComputedDigest {
                id: plain,
                digest: digest_of(content)
            }
        );
        let detail = session.get(plain).await;
        assert_eq!(digests_in(&detail), (None, Some(digest_of(content))));
        assert_eq!(detail.download, done);
        assert_eq!(checks_in(&detail), [Some(IntegrityLevel::SizeVerified)]);
        assert_eq!(
            session.hear_for(Duration::from_millis(200)).await,
            [Heard::Updated(done.clone())]
        );

        // A file that was compared with a digest: its SHA-256 is computed and answered all the
        // same, and the record keeps the digest the file was compared with. Nothing is
        // written, and nobody is told anything.
        let computed: ComputedDigest = session
            .ok(method::DOWNLOADS_COMPUTE_DIGEST, compute(compared))
            .await;
        assert_eq!(computed.digest, digest_of(content));
        let detail = session.get(compared).await;
        assert_eq!(
            digests_in(&detail),
            (
                Some((stated.to_string(), DigestOrigin::Server)),
                Some(stated.to_string())
            )
        );
        assert_eq!(detail.download, checked);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // Only of a file that a download has completed, and only of a download on record.
        let error = session
            .refused(method::DOWNLOADS_COMPUTE_DIGEST, compute(not_begun))
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "download {not_begun} is `paused`: the digest of a file is computed when its \
                 download has completed it"
            ))
        );
        let error = session
            .refused(method::DOWNLOADS_COMPUTE_DIGEST, compute(99))
            .await;
        assert_eq!(error, ErrorBody::not_found(99));

        // The file was changed since, and has the length it had: it is read as it is now, and
        // what is answered and kept is what it is now. Nothing says that it is the file the
        // download left: the integrity on record is the one the download reached.
        std::fs::write(&path, other.to_vec()).unwrap();
        let computed: ComputedDigest = session.ok(method::DOWNLOADS_COMPUTE_DIGEST, compute(plain)).await;
        assert_eq!(computed.digest, digest_of(other));
        let detail = session.get(plain).await;
        assert_eq!(digests_in(&detail), (None, Some(digest_of(other))));
        assert_eq!(detail.download, done);

        // Another file has the name by now, of another length: it is not the file the download
        // left, and it is not read. The refusal says what is the matter and names no file and
        // no folder; what was kept before stays.
        std::fs::write(&path, b"this one is mine").unwrap();
        let error = session
            .refused(method::DOWNLOADS_COMPUTE_DIGEST, compute(plain))
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "the digest of the file of download {plain} is not computed: the file under the \
                 name has 16 bytes, not the {} of the file that was meant",
                content.len()
            ))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"this one is mine");
        assert_eq!(
            digests_in(&session.get(plain).await),
            (None, Some(digest_of(other)))
        );

        // A folder under the name is no file of a download.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let error = session
            .refused(method::DOWNLOADS_COMPUTE_DIGEST, compute(plain))
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "the digest of the file of download {plain} is not computed: what is under the \
                 name is not a file"
            ))
        );

        // And the user has deleted the file: there is nothing to read.
        std::fs::remove_dir(&path).unwrap();
        let error = session
            .refused(method::DOWNLOADS_COMPUTE_DIGEST, compute(plain))
            .await;
        assert_eq!(
            error,
            ErrorBody::conflict(format!(
                "the digest of the file of download {plain} is not computed: nothing is under \
                 the name any more"
            ))
        );

        // No server was asked anything for any of it, and every download is where it was.
        assert_eq!(server.requests().len(), asked_before);
        let states = session.states().await;
        assert_eq!(
            (states[&plain], states[&compared], states[&not_begun]),
            (
                DownloadState::Completed,
                DownloadState::Completed,
                DownloadState::Paused
            )
        );
    });
    host.shutdown();
}

#[test]
fn downloads_that_wait_because_their_way_could_not_be_gone_try_again_when_the_settings_name_another() {
    let content = Content::new(9430, 150 * KIB);
    let server = server(content);
    let proxy = TestProxy::start(ProxyOptions::http());
    let lab = Lab::new();
    let waits = |id: u64, kind: AttentionKind| (i64::try_from(id).unwrap(), waiting_under(kind));

    // Four downloads that are put on record and never begin.
    let host = lab.start();
    let ids = run(async {
        let session = Session::connect(&host, &[]).await;
        let mut ids = Vec::new();
        for name in ["first.bin", "second.bin", "third.bin", "expired.bin"] {
            let added = session
                .add(
                    &lab,
                    &server.url(&format!("/{name}")),
                    json!({ "start_paused": true }),
                )
                .await;
            ids.push(added.id);
        }
        ids
    });
    host.shutdown();
    let [first, second, third, expired] = ids[..] else {
        panic!("four downloads");
    };
    // Two of them are left as a run leaves a download whose way to its source could not be
    // gone: the setting of the system named a script that chooses the proxy, and this engine
    // runs no such script (docs/roadmap.md, D42). No test can put that setting on a machine,
    // so the records are written as that run writes them. A third waits for something that no
    // setting answers.
    between_runs(
        &lab,
        vec![
            waits(first, AttentionKind::ProxySetting),
            waits(second, AttentionKind::ProxySetting),
            waits(expired, AttentionKind::UrlExpired),
        ],
    );

    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let states = session.states().await;
        assert!(
            [first, second, expired]
                .iter()
                .all(|id| states[id] == DownloadState::NeedsAttention),
            "{states:?}"
        );

        // Settings that leave the way as it is answer nobody. This engine goes to its sources
        // itself, and is told to; and a ceiling is no way.
        let same = set(
            &session,
            json!({ "proxy": { "kind": "none" }, "max_active_downloads": 2 }),
        )
        .await;
        assert_eq!(same.proxy, ProxyChoice::None);
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(server.connections(), 0);

        // Another way: a proxy is named. It is the answer to both that waited for a way
        // (docs/roadmap.md, D69): each tries again without another word, and goes that way.
        let changed = set(
            &session,
            json!({ "proxy": { "kind": "named", "address": proxy.url() } }),
        )
        .await;
        assert_eq!(
            changed.proxy,
            ProxyChoice::Named {
                address: proxy.url(),
                exceptions: String::new(),
                credentials_stored: false,
            }
        );
        let heard = session
            .until_all(&[first, second], DownloadState::Completed)
            .await;
        for (id, name) in [(first, "first.bin"), (second, "second.bin")] {
            assert_eq!(states_of(&heard, id)[0], DownloadState::Queued, "{name}");
            assert_file_is(&lab.downloads().join(name), content);
            // The history of each says what it waited for, and that it was told to try again.
            assert_eq!(
                answers_in(&session.get(id).await),
                [(AttentionKind::ProxySetting, AnswerKind::TryAgain)],
                "{name}"
            );
        }
        // Every request reached the server through the proxy: one for one.
        assert_eq!(proxy.reached(), [server.address()]);
        assert_eq!(proxy.passages().len(), server.requests().len());
        // The one that waits for a new address waits still: nobody answered it. The one that
        // was paused is paused.
        let states = session.states().await;
        assert_eq!(
            (states[&expired], states[&third]),
            (DownloadState::NeedsAttention, DownloadState::Paused)
        );
        assert_eq!(answers_in(&session.get(expired).await), []);
    });
    host.shutdown();

    // The next run goes through the proxy from its start. The download that was paused is left
    // as one that waits for a way. Nothing is stored for the proxy in this run.
    between_runs(&lab, vec![waits(third, AttentionKind::ProxySetting)]);
    let host = lab.start_with(Arc::new(NoStore));
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let asked_of_the_proxy = proxy.passages().len();
        assert_eq!(session.states().await[&third], DownloadState::NeedsAttention);

        // The proxy that is the way already, named again, is the same way. So is that proxy
        // with a sign-in: who signs in is no part of where the connections go.
        set(
            &session,
            json!({ "proxy": { "kind": "named", "address": proxy.url() } }),
        )
        .await;
        set(
            &session,
            json!({ "proxy": {
                "kind": "named",
                "address": proxy.url(),
                "credentials": { "user": "carol", "password": "pa55word-7f3a" }
            } }),
        )
        .await;
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(session.states().await[&third], DownloadState::NeedsAttention);

        // With a host that is reached without it, it is another way: the download tries
        // again, and reaches its server without the proxy.
        set(
            &session,
            json!({ "proxy": { "kind": "named", "address": proxy.url(), "exceptions": "127.0.0.1" } }),
        )
        .await;
        let heard = session.until_state(third, DownloadState::Completed).await;
        assert_eq!(states_of(&heard, third)[0], DownloadState::Queued);
        assert_file_is(&lab.downloads().join("third.bin"), content);
        assert_eq!(proxy.passages().len(), asked_of_the_proxy);
        assert_eq!(
            answers_in(&session.get(third).await),
            [(AttentionKind::ProxySetting, AnswerKind::TryAgain)]
        );
        assert_eq!(session.states().await[&expired], DownloadState::NeedsAttention);
    });
    host.shutdown();
    proxy.assert_downloads_only();
    server.assert_downloads_only();
}

// ---------------------------------------------------------------------------------------------
// Snapshots of the database, and a database that is moved aside (docs/phase-5a-plan.md,
// sections 4.2, 4.3 and 4.8, and section 8, checks 2 and 7; step 10 of the phase)
// ---------------------------------------------------------------------------------------------

const DAY_IN_SECONDS: u64 = 24 * 60 * 60;

fn now_in_seconds() -> u64 {
    now_in_milliseconds() / 1000
}

/// Waits until no download has a place in the engine: the record says a download is at rest
/// a moment before the engine lets go of it and the service gives its place back, which the
/// resource monitor counts (`downloads_active`).
async fn until_nothing_is_at_work(session: &Session) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let sample: StatsSample = session.ok(method::STATS_GET, Value::Null).await;
        if sample.downloads_active == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited in vain for every download to give its place back: {sample:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// The folder the snapshots of the lab's database are kept in: beside the database, in the
/// data folder.
fn snapshots_folder(lab: &Lab) -> PathBuf {
    lab.paths().data_dir.join("snapshots")
}

/// The names of what is in `folder`, in the order of the alphabet. A folder that is not there
/// holds nothing.
fn names_in(folder: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

/// The name of the snapshot that was made at `moment`, in seconds since 1970.
fn snapshot_named(moment: u64) -> String {
    format!("snapshot-{moment}.sqlite3")
}

/// The moments the snapshots in `folder` were made at, by their names, the oldest first. What
/// has not the name of a snapshot is none: one that is still being written has another name.
fn snapshots_in(folder: &Path) -> Vec<u64> {
    let mut moments: Vec<u64> = names_in(folder)
        .iter()
        .filter_map(|name| {
            name.strip_prefix("snapshot-")?
                .strip_suffix(".sqlite3")?
                .parse()
                .ok()
        })
        .collect();
    moments.sort_unstable();
    moments
}

/// As if a day and a little had passed since the last start: every snapshot of the lab is that
/// much older. A snapshot is as old as its name says, and no test waits a day.
fn a_day_passes(lab: &Lab) {
    let folder = snapshots_folder(lab);
    for moment in snapshots_in(&folder) {
        std::fs::rename(
            folder.join(snapshot_named(moment)),
            folder.join(snapshot_named(moment - DAY_IN_SECONDS - 5)),
        )
        .unwrap();
    }
}

/// Waits until a snapshot is in `folder` that was made at `since` or later, and gives the
/// moment it was made at. A start has it made beside what the engine is asked for.
async fn snapshot_made(folder: &Path, since: u64) -> u64 {
    let mut newest = None;
    eventually("a snapshot of the database to be made", || {
        newest = snapshots_in(folder).pop().filter(|moment| *moment >= since);
        newest.is_some()
    })
    .await;
    newest.unwrap()
}

/// What a database file holds, read as the application reads its database: the version of its
/// schema, the settings, and of every download its record, the parts of its file and its
/// history.
#[derive(Debug, PartialEq)]
struct Held {
    schema: u32,
    settings: Settings,
    downloads: Vec<(storage::DownloadRecord, Vec<storage::EventRow>)>,
}

/// A copy of the database in `file`, opened in a folder of its own as the application opens
/// its database: nothing is opened, changed or made where the file lies.
fn a_copy_of(file: &Path) -> (TempDir, storage::Database) {
    let folder = scratch_dir();
    let copy = folder.path().join("copy.sqlite3");
    std::fs::copy(file, &copy).unwrap();
    let database = storage::Database::open(&copy).unwrap();
    // It is a database that was closed in order: nothing had to be checked, and nothing moved.
    assert_eq!(*database.opened(), storage::Opened::default());
    (folder, database)
}

/// What the database in `file` holds.
fn held_by(file: &Path) -> Held {
    let (_folder, database) = a_copy_of(file);
    let held = run(async {
        let mut downloads = Vec::new();
        for row in database.downloads().await.unwrap() {
            let record = database.download(row.id).await.unwrap().unwrap();
            let history = database.download_events(row.id, 1_000).await.unwrap();
            downloads.push((record, history));
        }
        Held {
            schema: database.schema_version().await.unwrap(),
            settings: database.load_settings().await.unwrap(),
            downloads,
        }
    });
    database.close();
    held
}

/// Has a snapshot made of the database of the lab as it is at this moment, as the next start of
/// its engine would a day after its last one, and gives the file. The host of the lab has ended.
fn snapshot_as_the_next_day_would(lab: &Lab) -> PathBuf {
    let folder = snapshots_folder(lab);
    let a_day_after_the_last = snapshots_in(&folder)
        .pop()
        .map_or(0, |newest| newest + DAY_IN_SECONDS + 5);
    let moment = now_in_seconds().max(a_day_after_the_last);
    let database = storage::Database::open(&lab.paths().database_file()).unwrap();
    let made = run(database.snapshot_if_due(std::time::UNIX_EPOCH + Duration::from_secs(moment))).unwrap();
    database.close();
    match made {
        storage::Snapshot::Made { path, .. } => {
            assert_eq!(path, folder.join(snapshot_named(moment)));
            path
        }
        storage::Snapshot::NotDue { newest } => panic!("no snapshot was made: {}", newest.display()),
    }
}

#[test]
fn a_start_makes_a_snapshot_of_the_database_at_most_once_a_day_and_keeps_the_three_newest() {
    let log = Log::of_this_program();
    let server = server(Content::new(9400, 64 * KIB));
    let lab = Lab::new();
    let snapshots = snapshots_folder(&lab);
    let database = lab.paths().database_file();
    assert_eq!(snapshots.parent(), database.parent());
    // What the log says of the snapshots that are made in this folder.
    let said_of_them = || -> Vec<String> {
        log.lines_with("a snapshot of the database was made")
            .into_iter()
            .filter(|line| line.contains(snapshots.to_str().unwrap()))
            .collect()
    };

    // The first start, of a database that has just been made. The snapshot is made beside what
    // the engine is asked for, and is there a moment later.
    let before = now_in_seconds();
    let host = lab.start();
    let first = run(async {
        let session = Session::connect(&host, &[]).await;
        let first = snapshot_made(&snapshots, before).await;
        eventually("the log to say that the snapshot was made", || {
            said_of_them().len() == 1
        })
        .await;
        // Something for the database to hold: downloads that wait, and settings.
        let urls: Vec<String> = (0..3)
            .map(|number| server.url(&format!("/file-{number}.bin")))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({ "start_paused": true })) }),
            )
            .await;
        assert_eq!(all_added(&batch).len(), 3);
        let _: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "general": { "theme": "dark" }, "engine": { "max_active_downloads": 2 } }),
            )
            .await;
        first
    });
    host.shutdown();
    assert!(first <= now_in_seconds());
    // One file, under the name of its moment. What it was written as has that name now.
    assert_eq!(names_in(&snapshots), [snapshot_named(first)]);
    let as_it_was_made = std::fs::read(snapshots.join(snapshot_named(first))).unwrap();

    // A second start on the same day makes none, whatever is written in that run: the one that
    // is there is as it was.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        let later = session
            .add(&lab, &server.url("/later.bin"), json!({ "start_paused": true }))
            .await;
        assert_eq!(later.id, 4);
    });
    host.shutdown();
    assert_eq!(names_in(&snapshots), [snapshot_named(first)]);
    assert_eq!(
        std::fs::read(snapshots.join(snapshot_named(first))).unwrap(),
        as_it_was_made
    );

    // A day later. Two older ones are there by then, and something that is no snapshot.
    a_day_passes(&lab);
    let yesterday = first - DAY_IN_SECONDS - 5;
    for days in [1, 2] {
        std::fs::write(
            snapshots.join(snapshot_named(yesterday - days * DAY_IN_SECONDS)),
            b"an older one",
        )
        .unwrap();
    }
    std::fs::write(snapshots.join("notes.txt"), b"mine").unwrap();
    // The database as the third start finds it: closed in order, all of it in its file.
    assert_eq!(lab.write_ahead_log(), 0);
    let as_the_start_found_it = lab.folder.path().join("as-the-third-start-found-it.sqlite3");
    std::fs::copy(&database, &as_the_start_found_it).unwrap();

    let before = now_in_seconds();
    let host = lab.start();
    let newest = run(async {
        // Nothing is asked of the engine but who it is.
        let _session = Session::connect(&host, &[]).await;
        let newest = snapshot_made(&snapshots, before).await;
        eventually("the log to say that the snapshot was made", || {
            said_of_them().len() == 2
        })
        .await;
        newest
    });
    host.shutdown();
    assert!(newest <= now_in_seconds());
    // Three are kept: the oldest of the four is gone. What is no snapshot is as it was.
    assert_eq!(
        names_in(&snapshots),
        [
            "notes.txt".to_owned(),
            snapshot_named(yesterday - DAY_IN_SECONDS),
            snapshot_named(yesterday),
            snapshot_named(newest),
        ]
    );
    assert_eq!(std::fs::read(snapshots.join("notes.txt")).unwrap(), b"mine");
    assert_eq!(
        std::fs::read(snapshots.join(snapshot_named(yesterday))).unwrap(),
        as_it_was_made
    );

    // The new one opens as a database of the application, and holds what the database held
    // when that start found it: the four downloads, their history, and the settings.
    let held = held_by(&snapshots.join(snapshot_named(newest)));
    assert_eq!(held, held_by(&as_the_start_found_it));
    assert_eq!(held.downloads.len(), 4);
    assert!(
        held.downloads
            .iter()
            .all(|(record, history)| record.row.status == DownloadState::Paused && !history.is_empty())
    );
    assert_eq!(held.settings.general.theme, Theme::Dark);
    // And the one of the first start what the database held then: nothing yet.
    let at_first = held_by(&snapshots.join(snapshot_named(yesterday)));
    assert_eq!(at_first.schema, held.schema);
    assert!(at_first.downloads.is_empty());
    assert_eq!(at_first.settings.general.theme, Theme::default());

    // The log says of each that it was made, where it is, and how many went for it; of the
    // start that made none it says nothing.
    let said = said_of_them();
    assert_eq!(said.len(), 2, "{said:#?}");
    assert!(
        said[0].starts_with("INFO ") && said[0].contains("removed=0"),
        "{}",
        said[0]
    );
    assert!(
        said[1].contains(&snapshot_named(newest)) && said[1].contains("removed=1"),
        "{}",
        said[1]
    );
}

#[test]
fn where_the_settings_say_none_no_snapshot_is_made_and_those_that_are_there_stay() {
    let lab = Lab::new();
    let snapshots = snapshots_folder(&lab);

    // An engine that is told nothing makes one at its start. Told to make none, it says so to
    // whoever asks and to whoever follows the settings, and takes nothing away.
    let before = now_in_seconds();
    let host = lab.start();
    let first = run(async {
        let mut session = Session::connect(&host, &["settings"]).await;
        assert!(settings_of(&session).await.engine.unwrap().snapshots);
        let first = snapshot_made(&snapshots, before).await;

        let changed = set(&session, json!({ "snapshots": false })).await;
        assert!(!changed.snapshots);
        let mut expected = settings_at_first();
        expected.engine.as_mut().unwrap().snapshots = false;
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [Heard::Settings(expected.clone())]
        );
        assert_eq!(settings_of(&session).await, expected);
        // It is said in the one word there is for it.
        for not_a_word in [json!("no"), json!(0), json!({ "made": false })] {
            let refused = not_set(&session, json!({ "snapshots": not_a_word })).await;
            assert_eq!(refused.code, ErrorCode::BadRequest, "{not_a_word}");
        }
        assert_eq!(settings_of(&session).await, expected);
        first
    });
    host.shutdown();
    assert_eq!(names_in(&snapshots), [snapshot_named(first)]);

    // Days later, by their names, and with more of them than are kept: no start makes one while
    // the settings say none, and none is removed.
    a_day_passes(&lab);
    let yesterday = first - DAY_IN_SECONDS - 5;
    for days in [1, 2, 3] {
        std::fs::write(
            snapshots.join(snapshot_named(yesterday - days * DAY_IN_SECONDS)),
            b"an older one",
        )
        .unwrap();
    }
    let there = names_in(&snapshots);
    assert_eq!(there.len(), 4);
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert!(!settings_of(&session).await.engine.unwrap().snapshots);
        // Something is written, behind everything the start had to write.
        let _: Settings = session
            .ok(method::SETTINGS_SET, json!({ "general": { "theme": "dark" } }))
            .await;
        assert_eq!(names_in(&snapshots), there);

        // Told to make them again, the engine makes none while it runs: a start makes them.
        let changed = set(&session, json!({ "snapshots": true })).await;
        assert!(changed.snapshots);
        let _: Settings = session
            .ok(method::SETTINGS_SET, json!({ "general": { "theme": "light" } }))
            .await;
    });
    host.shutdown();
    assert_eq!(names_in(&snapshots), there);

    // The next start makes one, and keeps three.
    let before = now_in_seconds();
    let host = lab.start();
    let newest = run(async {
        let session = Session::connect(&host, &[]).await;
        assert!(settings_of(&session).await.engine.unwrap().snapshots);
        snapshot_made(&snapshots, before).await
    });
    host.shutdown();
    assert_eq!(
        names_in(&snapshots),
        [
            snapshot_named(yesterday - DAY_IN_SECONDS),
            snapshot_named(yesterday),
            snapshot_named(newest),
        ]
    );

    // An engine whose settings said "none" before it ever started has no folder for them.
    let lab = Lab::new();
    lab.paths().create_all().unwrap();
    let database = storage::Database::open(&lab.paths().database_file()).unwrap();
    run(async {
        let none = SettingsPatch {
            general: None,
            engine: Some(EngineSettingsPatch {
                snapshots: Some(false),
                ..EngineSettingsPatch::default()
            }),
            interface: None,
            browser: None,
            media: None,
        };
        database.update_settings(none).await.unwrap();
    });
    database.close();
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert!(!settings_of(&session).await.engine.unwrap().snapshots);
        let _: Settings = session
            .ok(method::SETTINGS_SET, json!({ "general": { "theme": "dark" } }))
            .await;
    });
    host.shutdown();
    assert!(!snapshots_folder(&lab).exists());
}

/// Everything under `root`, each by its path from there with `/` between the names, a folder
/// with one behind it, in the order of the alphabet.
fn everything_under(root: &Path) -> Vec<String> {
    fn walk(folder: &Path, from_the_root: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{from_the_root}{}", entry.file_name().to_str().unwrap());
            if entry.file_type().unwrap().is_dir() {
                found.push(format!("{name}/"));
                walk(&entry.path(), &format!("{name}/"), found);
            } else {
                found.push(name);
            }
        }
    }
    let mut found = Vec::new();
    walk(root, "", &mut found);
    found.sort();
    found
}

#[test]
fn everything_a_run_of_the_service_writes_is_in_its_own_folders_or_where_a_download_goes() {
    // Check 7 of the plan's privacy checks: a snapshot stays in the data folder, and so does
    // everything else the service writes that is not a download.
    let content = Content::new(9420, 4 * SPAN);
    let wanted = sign_in(SECRET_USER, SECRET_PASSWORD);
    let locked = locked_server(content, wanted, false);
    let slow = slow_server(content);
    let lab = Lab::new();
    let root = lab.folder.path().to_path_buf();
    assert_eq!(everything_under(&root), ["downloads/"]);
    // Where a program writes that names no folder: the folder it was started in.
    let started_in = std::env::current_dir().unwrap();
    let there_before = names_in(&started_in);
    let before = now_in_seconds();

    let host = lab.start();
    let while_it_ran = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // A file that is fetched to its end, with a user and a password that are stored for
        // it meanwhile; one that is paused with part of it; and settings. The start has a
        // snapshot made beside all that.
        let done = session
            .add(
                &lab,
                &locked.url("/done.bin"),
                json!({ "credentials": { "user": SECRET_USER, "password": SECRET_PASSWORD } }),
            )
            .await;
        session.until_state(done.id, DownloadState::Completed).await;
        let part = session
            .add(
                &lab,
                &slow.url("/part.bin"),
                json!({ "credentials": { "user": OTHER_USER, "password": OTHER_PASSWORD } }),
            )
            .await;
        session.until_state(part.id, DownloadState::Downloading).await;
        eventually("a piece of the file", || a_piece_has_arrived(&slow, "/part.bin")).await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [part.id] }))
            .await;
        session.until_state(part.id, DownloadState::Paused).await;
        let _: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "general": { "theme": "dark" }, "engine": { "mode": "economy" } }),
            )
            .await;
        everything_under(&root)
    });
    host.shutdown();
    let after_it = everything_under(&root);
    // Whatever was there while it ran or is there now lies in one of the three folders of the
    // application, or is a file in the folder the downloads go to.
    let paths = lab.paths();
    let own: Vec<String> = [&paths.data_dir, &paths.logs_dir, &paths.cache_dir]
        .into_iter()
        .map(|folder| {
            let from_the_root = folder.strip_prefix(&root).unwrap();
            format!("{}/", from_the_root.to_str().unwrap().replace('\\', "/"))
        })
        .collect();
    assert_eq!(own, ["data/test.app/", "state/test.app/logs/", "cache/test.app/"]);
    for created in while_it_ran.iter().chain(&after_it) {
        // In one of them, or one of the folders that lead to it.
        let is_its_own = own.iter().any(|folder| {
            created.starts_with(folder.as_str())
                || (created.ends_with('/') && folder.starts_with(created.as_str()))
        });
        let is_of_a_download = created.starts_with("downloads/");
        assert!(
            is_its_own || is_of_a_download,
            "{created} is outside the folders of the application: {while_it_ran:#?} {after_it:#?}"
        );
    }

    // What is there when the run has ended, name by name. In the data folder: the database, the
    // lock of the folder, the snapshot of this start, and the key where the system seals one.
    let snapshot = snapshots_in(&snapshots_folder(&lab));
    assert_eq!(snapshot.len(), 1, "{after_it:#?}");
    let snapshot = snapshot[0];
    assert!(before <= snapshot && snapshot <= now_in_seconds());
    let in_the_data_folder = |file: &Path| {
        let name = file.strip_prefix(&paths.data_dir).unwrap();
        format!("data/test.app/{}", name.to_str().unwrap())
    };
    let database = in_the_data_folder(&paths.database_file());
    let mut expected = vec![
        "cache/".to_owned(),
        "cache/test.app/".to_owned(),
        "data/".to_owned(),
        "data/test.app/".to_owned(),
        database.clone(),
        "data/test.app/engine.lock".to_owned(),
        "data/test.app/snapshots/".to_owned(),
        format!("data/test.app/snapshots/{}", snapshot_named(snapshot)),
        "downloads/".to_owned(),
        "downloads/done.bin".to_owned(),
        "state/".to_owned(),
        "state/test.app/".to_owned(),
        "state/test.app/logs/".to_owned(),
    ];
    if KeyFile::HAS_A_STORE {
        expected.push(in_the_data_folder(&paths.key_file()));
    }
    expected.sort();
    // The partial file of the download that is paused lies beside the place of its file, under
    // a name with a mark of its own.
    let (of_the_partial_file, the_rest): (Vec<String>, Vec<String>) = after_it
        .iter()
        .cloned()
        .partition(|path| path.starts_with("downloads/part.bin."));
    assert_eq!(the_rest, expected, "{after_it:#?}");
    assert_eq!(of_the_partial_file.len(), 1, "{after_it:#?}");
    assert!(
        of_the_partial_file[0].ends_with(&format!(".{}", download_engine::PARTIAL_EXTENSION)),
        "{of_the_partial_file:?}"
    );
    // While the engine ran, the database had its log and its index beside it, and nothing else
    // was there that is not there now.
    let only_while_it_ran: Vec<String> = while_it_ran
        .iter()
        .filter(|path| !after_it.contains(path))
        .cloned()
        .collect();
    assert_eq!(
        only_while_it_ran,
        [format!("{database}-shm"), format!("{database}-wal")],
        "{while_it_ran:#?}"
    );
    // Nothing was written into the folder the program was started in.
    assert_eq!(names_in(&started_in), there_before);
}

#[test]
fn a_snapshot_a_start_makes_holds_what_is_stored_of_a_user_and_a_password_only_sealed() {
    // Values that only this test uses.
    const USER: &str = "canary-user-6a1e";
    const PASSWORD: &str = "canary-password-d93f";
    const PROXY_USER: &str = "canary-user-42b7";
    const PROXY_PASSWORD: &str = "canary-password-e05c";
    Log::of_this_program();
    let server = server(Content::new(9430, 64 * KIB));
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let snapshots = snapshots_folder(&lab);
    let mut secrets = written_forms(USER, PASSWORD);
    secrets.extend(written_forms(PROXY_USER, PROXY_PASSWORD));

    // The first run stores a user and a password for a download, and the sign-in of a proxy.
    let host = lab.start_with(keeper.clone());
    let (id, said_in_the_first_run) = run(async {
        let session = Session::connect(&host, &[]).await;
        let id = session
            .add(
                &lab,
                &server.url("/private.bin"),
                json!({
                    "credentials": { "user": USER, "password": PASSWORD },
                    "start_paused": true
                }),
            )
            .await
            .id;
        assert!(session.get(id).await.credentials_stored);
        let changed = set(
            &session,
            json!({ "proxy": {
                "kind": "named",
                "address": "http://proxy.example:3128",
                "credentials": { "user": PROXY_USER, "password": PROXY_PASSWORD }
            } }),
        )
        .await;
        assert!(says_a_sign_in_is_stored(&changed));
        (id, session.given())
    });
    host.shutdown();
    let key = keeper.key().expect("a key is kept");

    // The start of the next day makes a snapshot of the database as that run left it.
    a_day_passes(&lab);
    let before = now_in_seconds();
    let host = lab.start_with(keeper.clone());
    let (newest, said_in_the_second_run) = run(async {
        let session = Session::connect(&host, &[]).await;
        (snapshot_made(&snapshots, before).await, session.given())
    });
    host.shutdown();
    let snapshot = snapshots.join(snapshot_named(newest));

    // What is stored is in the snapshot: under the key that is kept it opens as what was given.
    let (_folder, copy) = a_copy_of(&snapshot);
    copy.use_key(&SecretKey::from_bytes(&key).unwrap()).unwrap();
    run(async {
        let found = copy.open_download_secrets().await.unwrap();
        assert!(found.removed.is_empty());
        let opened: Vec<(i64, &str, &str)> = found
            .opened
            .iter()
            .map(|(id, secret)| {
                (
                    *id,
                    secret.credentials.user.as_str(),
                    secret.credentials.password.as_str(),
                )
            })
            .collect();
        assert_eq!(opened, [(i64::try_from(id).unwrap(), USER, PASSWORD)]);
        let of_the_proxy = copy
            .engine_secret(storage::EngineSecret::Proxy)
            .await
            .unwrap()
            .expect("the sign-in of the proxy is in the snapshot");
        assert_eq!(
            (of_the_proxy.user.as_str(), of_the_proxy.password.as_str()),
            (PROXY_USER, PROXY_PASSWORD)
        );
    });
    copy.close();
    // And it is in no file of the snapshots as it was given, nor is the key: what the snapshot
    // holds of them is what the database holds, sealed.
    let bytes = std::fs::read(&snapshot).unwrap();
    let holds = |wanted: &[u8]| bytes.windows(wanted.len()).any(|window| window == wanted);
    assert!(holds(b"/private.bin"), "the snapshot holds the download");
    assert!(holds(b"proxy.example"), "the snapshot holds the settings");
    for secret in &secrets {
        assert!(!holds(secret.as_bytes()), "{secret} is in the snapshot");
    }
    assert!(!holds(&key), "the key is in the snapshot");
    assert_they_are_nowhere(
        &lab,
        &[said_in_the_first_run, said_in_the_second_run],
        &secrets,
        &[key],
    );
}

#[test]
fn a_damaged_database_is_moved_aside_with_its_snapshots_and_the_engine_says_so() {
    let log = Log::of_this_program();
    let content = Content::new(9410, 4 * SPAN);
    let quick = server(content);
    let slow = slow_server(content);
    let lab = Lab::new();
    let database = lab.paths().database_file();
    let log_of_the_database = PathBuf::from(format!("{}-wal", database.display()));
    let snapshots = snapshots_folder(&lab);

    // The first run leaves a database of many pages: a file that is complete, one that is
    // paused with part of it, two hundred that wait, and settings. It ends in order.
    let host = lab.start();
    let part = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let done = session.add(&lab, &quick.url("/done.bin"), json!({})).await;
        session.until_state(done.id, DownloadState::Completed).await;
        let part = session.add(&lab, &slow.url("/part.bin"), json!({})).await;
        session.until_state(part.id, DownloadState::Downloading).await;
        eventually("a piece of the file", || a_piece_has_arrived(&slow, "/part.bin")).await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [part.id] }))
            .await;
        session.until_state(part.id, DownloadState::Paused).await;
        let urls: Vec<String> = (0..200)
            .map(|number| quick.url(&format!("/waiting/{number}/{}", "p".repeat(400))))
            .collect();
        let batch: AddBatchResult = session
            .ok(
                method::DOWNLOADS_ADD_BATCH,
                json!({ "urls": urls, "options": lab.options(json!({ "start_paused": true })) }),
            )
            .await;
        assert_eq!(all_added(&batch).len(), 200);
        let _: Settings = session
            .ok(method::SETTINGS_SET, json!({ "general": { "theme": "dark" } }))
            .await;
        part.id
    });
    host.shutdown();
    assert_eq!(lab.write_ahead_log(), 0);
    let files = lab.files();
    assert_eq!(
        files.len(),
        2,
        "the file that is complete, and the part of the other: {files:?}"
    );

    // The second run begins a day later, so that its start makes a snapshot of all that. It
    // writes a little more and ends without warning: what it leaves is the database with its
    // log beside it, as the two are while it runs.
    a_day_passes(&lab);
    let before = now_in_seconds();
    let left_behind = lab.folder.path().join("left-behind");
    std::fs::create_dir(&left_behind).unwrap();
    let host = lab.start();
    let of_that_day = run(async {
        let session = Session::connect(&host, &[]).await;
        let of_that_day = snapshot_made(&snapshots, before).await;
        let last = session
            .add(
                &lab,
                &quick.url("/the-last-one.bin"),
                json!({ "start_paused": true }),
            )
            .await;
        assert_eq!(last.id, 203);
        assert!(lab.write_ahead_log() > 0);
        std::fs::copy(&database, left_behind.join("database")).unwrap();
        std::fs::copy(&log_of_the_database, left_behind.join("log")).unwrap();
        of_that_day
    });
    host.shutdown();
    let snapshots_of_the_old: Vec<String> = names_in(&snapshots);
    assert_eq!(snapshots_of_the_old.len(), 2);

    // And the file is damaged: everything behind its first page is overwritten.
    let mut bytes = std::fs::read(left_behind.join("database")).unwrap();
    assert!(
        bytes.len() > 32 * 4096,
        "the database has many pages: {}",
        bytes.len()
    );
    for byte in &mut bytes[4096..] {
        *byte = 0x5A;
    }
    std::fs::write(&database, &bytes).unwrap();
    std::fs::copy(left_behind.join("log"), &log_of_the_database).unwrap();

    // The third start finds it, moves it aside, and runs on a new one.
    let before = now_in_seconds();
    let host = lab.start();
    let aside = run(async {
        let mut session = Session::connect(&host, &["settings"]).await;
        // Whoever asks about the engine is told where the database is now.
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        let aside = info
            .database_moved_aside
            .expect("the engine says that its database was moved aside");
        // Whoever begins to follow the downloads is told, before anything else and once. Who
        // follows something else is not.
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
        let _: TopicsResult = session
            .ok(method::EVENTS_SUBSCRIBE, json!({ "topics": ["downloads"] }))
            .await;
        assert_eq!(
            session.hear_for(Duration::from_millis(300)).await,
            [Heard::MovedAside(aside.clone())]
        );
        let _: TopicsResult = session
            .ok(
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["downloads", "progress"] }),
            )
            .await;
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);

        // Nothing of the old records is in use: no download is on record, and the settings are
        // those of an engine that was told nothing.
        assert_eq!(session.list().await, []);
        assert_eq!(settings_of(&session).await, settings_at_first());
        // The engine works: a download gets the first number, and its file arrives.
        let new = session.add(&lab, &quick.url("/new.bin"), json!({})).await;
        assert_eq!(new.id, 1);
        session.until_state(new.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("new.bin"), content);
        // A client that comes later is told the same.
        let mut later = Session::connect(&host, &["downloads"]).await;
        assert_eq!(
            later.hear_for(Duration::from_millis(300)).await,
            [Heard::MovedAside(aside.clone())]
        );
        let info: EngineInfo = later.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.database_moved_aside.as_deref(), Some(aside.as_str()));
        // The new database gets a snapshot of its own at this start, although those of the old
        // one are of the same day.
        snapshot_made(&snapshots, before).await;
        PathBuf::from(aside)
    });
    host.shutdown();

    // The damaged database is in the data folder, under its name with a mark behind it.
    assert_eq!(aside.parent(), database.parent());
    let mark = aside
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix(database.file_name().unwrap().to_str().unwrap())
        .expect("the name of the database, with a mark behind it")
        .to_owned();
    assert!(mark.starts_with(".damaged-"), "{mark}");
    assert!(std::fs::metadata(&aside).unwrap().len() >= bytes.len() as u64);
    // Its snapshots went with it, under the same mark, and are as they were: the one of the
    // day it was damaged holds what was on record that morning.
    let snapshots_aside = lab.paths().data_dir.join(format!("snapshots{mark}"));
    assert_eq!(names_in(&snapshots_aside), snapshots_of_the_old);
    let kept = held_by(&snapshots_aside.join(snapshot_named(of_that_day)));
    assert_eq!(kept.downloads.len(), 202);
    assert_eq!(kept.settings.general.theme, Theme::Dark);
    let (of_the_part, _) = kept
        .downloads
        .iter()
        .find(|(record, _)| record.row.id == i64::try_from(part).unwrap())
        .unwrap();
    assert_eq!(of_the_part.row.status, DownloadState::Paused);
    assert!(of_the_part.row.downloaded_size >= SPAN && !of_the_part.segments.is_empty());
    // The new database has one snapshot, of its own.
    assert_eq!(snapshots_in(&snapshots).len(), 1);
    assert_eq!(held_by(&database).downloads.len(), 1);
    // The files of the downloads are where they were: nothing of them was touched.
    let mut files_now = files.clone();
    files_now.push("new.bin".to_owned());
    files_now.sort();
    assert_eq!(lab.files(), files_now);
    assert_file_is(&lab.downloads().join("done.bin"), content);
    // The log says it, once, as a warning, with the place the database was moved to.
    let said: Vec<String> = log
        .lines_with("the database failed its check and was moved aside")
        .into_iter()
        .filter(|line| line.contains(aside.to_str().unwrap()))
        .collect();
    assert_eq!(said.len(), 1, "{said:#?}");
    assert!(said[0].starts_with("WARN "), "{}", said[0]);

    // The start after that one finds a database that is in order, and says nothing of the kind
    // to anybody. Nothing has removed what was moved aside.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads", "settings"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.database_moved_aside, None);
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(
            session.states().await,
            BTreeMap::from([(1, DownloadState::Completed)])
        );
    });
    host.shutdown();
    assert!(aside.is_file());
    assert_eq!(names_in(&snapshots_aside), snapshots_of_the_old);
}

#[test]
fn a_snapshot_the_user_asks_for_is_put_in_the_databases_place_at_the_next_start_and_the_database_of_now_goes_aside()
 {
    // Phase 11, subphase 11D (docs/phase-11-plan.md, section 4.6; docs/api.md, section 1.31).
    let log = Log::of_this_program();
    let content = Content::new(9411, 4 * SPAN);
    let quick = server(content);
    let slow = slow_server(content);
    let lab = Lab::new();
    let database = lab.paths().database_file();
    let marker = PathBuf::from(format!("{}.restore", database.display()));
    let snapshots = snapshots_folder(&lab);

    // The first run: its start's snapshot holds nothing yet; a download completes, and the
    // theme is set. It ends in order.
    let before = now_in_seconds();
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        snapshot_made(&snapshots, before).await;
        let done = session.add(&lab, &quick.url("/done.bin"), json!({})).await;
        session.until_state(done.id, DownloadState::Completed).await;
        let _: Settings = session
            .ok(method::SETTINGS_SET, json!({ "general": { "theme": "dark" } }))
            .await;
    });
    host.shutdown();
    assert_file_is(&lab.downloads().join("done.bin"), content);

    // A day later: the second start's snapshot holds that download and the theme.
    a_day_passes(&lab);
    let of_yesterday = snapshots_in(&snapshots)[0];
    let before = now_in_seconds();
    let host = lab.start();
    let of_today = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let of_today = snapshot_made(&snapshots, before).await;

        // The list: the two, the newest first, each as its name says it and with its size,
        // neither of a database moved aside, and nothing to be put back.
        let listed: SnapshotsResult = session.ok(method::SNAPSHOTS_LIST, Value::Null).await;
        let names: Vec<&str> = listed.snapshots.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, [snapshot_named(of_today), snapshot_named(of_yesterday)]);
        for entry in &listed.snapshots {
            assert!(!entry.of_the_database_moved_aside, "{entry:?}");
            assert!(entry.bytes > 0, "{entry:?}");
            let moment = if entry.name == snapshot_named(of_today) {
                of_today
            } else {
                of_yesterday
            };
            assert_eq!(entry.made_at, moment * 1000, "{entry:?}");
        }
        assert_eq!(listed.restore_at_next_start, None);

        // A download is at work: the word is refused, and nothing is kept of it.
        let part = session.add(&lab, &slow.url("/part.bin"), json!({})).await;
        session.until_state(part.id, DownloadState::Downloading).await;
        let refused = session
            .refused(
                method::SNAPSHOTS_RESTORE,
                json!({ "name": snapshot_named(of_today) }),
            )
            .await;
        assert_eq!(refused.code, ErrorCode::Conflict, "{refused:?}");
        assert!(refused.message.contains("at work"), "{refused:?}");
        assert!(!marker.exists());
        let listed: SnapshotsResult = session.ok(method::SNAPSHOTS_LIST, Value::Null).await;
        assert_eq!(listed.restore_at_next_start, None);

        // Paused once a piece of the file is there, it is at rest with its partial file, which
        // no record of the snapshot names and which the restore must leave alone. A name is a
        // name of the list, and never a path. The name is judged before what is at work: these
        // are refused for the name whether or not the engine has let go of the download yet.
        eventually("a piece of the file", || a_piece_has_arrived(&slow, "/part.bin")).await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_PAUSE, json!({ "ids": [part.id] }))
            .await;
        session.until_state(part.id, DownloadState::Paused).await;
        assert!(
            lab.files().iter().any(|name| name.ends_with(".dlmpart")),
            "{:?}",
            lab.files()
        );
        for not_there in [
            json!({ "name": "snapshot-1.sqlite3" }),
            json!({ "name": snapshot_named(of_today), "of_the_database_moved_aside": true }),
        ] {
            let refused = session
                .refused(method::SNAPSHOTS_RESTORE, not_there.clone())
                .await;
            assert_eq!(refused.code, ErrorCode::NotFound, "{not_there}: {refused:?}");
        }
        for not_a_name in [
            json!({ "name": "" }),
            json!({ "name": "../dlm.sqlite3" }),
            json!({ "name": format!("snapshots/{}", snapshot_named(of_today)) }),
            json!({ "name": database.display().to_string() }),
        ] {
            let refused = session
                .refused(method::SNAPSHOTS_RESTORE, not_a_name.clone())
                .await;
            assert_eq!(refused.code, ErrorCode::BadRequest, "{not_a_name}: {refused:?}");
        }
        assert!(!marker.exists());

        // The record says the download is at rest a moment before the engine has let go of it
        // and its place is given back; the word is refused until then, so the test waits for
        // the place, as the page waits for the user's next try.
        until_nothing_is_at_work(&session).await;

        // The word is given, said back, said by the list, taken back, and given again.
        let asked: SnapshotsRestoreResult = session
            .ok(
                method::SNAPSHOTS_RESTORE,
                json!({ "name": snapshot_named(of_yesterday) }),
            )
            .await;
        assert_eq!(
            asked
                .restore_at_next_start
                .as_ref()
                .map(|entry| entry.name.as_str()),
            Some(snapshot_named(of_yesterday).as_str())
        );
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap().trim(),
            snapshots.join(snapshot_named(of_yesterday)).to_str().unwrap()
        );
        let listed: SnapshotsResult = session.ok(method::SNAPSHOTS_LIST, Value::Null).await;
        assert_eq!(listed.restore_at_next_start, asked.restore_at_next_start);
        let withdrawn: SnapshotsRestoreResult = session.ok(method::SNAPSHOTS_RESTORE, json!({})).await;
        assert_eq!(withdrawn.restore_at_next_start, None);
        assert!(!marker.exists());
        let listed: SnapshotsResult = session.ok(method::SNAPSHOTS_LIST, Value::Null).await;
        assert_eq!(listed.restore_at_next_start, None);
        let asked: SnapshotsRestoreResult = session
            .ok(
                method::SNAPSHOTS_RESTORE,
                json!({ "name": snapshot_named(of_today) }),
            )
            .await;
        assert_eq!(
            asked
                .restore_at_next_start
                .as_ref()
                .map(|entry| entry.name.as_str()),
            Some(snapshot_named(of_today).as_str())
        );
        // Nothing is moved while the engine runs, and the records go on: a third download.
        let later = session
            .add(&lab, &quick.url("/later.bin"), json!({ "start_paused": true }))
            .await;
        assert_eq!(later.id, 3);
        of_today
    });
    host.shutdown();
    assert!(marker.is_file());
    assert_eq!(held_by(&database).downloads.len(), 3);

    // The next start puts the snapshot of today in the database's place: the records are those
    // of that morning, the database of now is beside it under a name with the time, nothing
    // of the files was touched, and the engine says what it did.
    let before = now_in_seconds();
    let host = lab.start();
    let replaced = run(async {
        let mut session = Session::connect(&host, &["downloads", "settings"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        let restored = info
            .database_restored
            .expect("the engine says that a snapshot was put in the database's place");
        assert_eq!(
            restored.snapshot,
            snapshots.join(snapshot_named(of_today)).display().to_string()
        );
        assert_eq!(restored.problem, None);
        let replaced = PathBuf::from(restored.replaced.expect("where the database of now is"));
        assert_eq!(info.database_moved_aside, None);
        assert_eq!(session.hear_for(Duration::from_millis(300)).await, []);
        assert_eq!(
            session.states().await,
            BTreeMap::from([(1, DownloadState::Completed)])
        );
        assert_eq!(settings_of(&session).await.general.theme, Theme::Dark);
        // The list is as it was, with nothing to be put back; no snapshot is made of the same
        // day. The engine works on: a download gets the next number.
        let listed: SnapshotsResult = session.ok(method::SNAPSHOTS_LIST, Value::Null).await;
        let names: Vec<&str> = listed.snapshots.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, [snapshot_named(of_today), snapshot_named(of_yesterday)]);
        assert_eq!(listed.restore_at_next_start, None);
        let new = session.add(&lab, &quick.url("/new.bin"), json!({})).await;
        assert_eq!(new.id, 2);
        session.until_state(new.id, DownloadState::Completed).await;
        replaced
    });
    host.shutdown();
    assert!(before <= now_in_seconds());
    assert!(!marker.exists());
    assert_eq!(replaced.parent(), database.parent());
    let mark = replaced
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix(database.file_name().unwrap().to_str().unwrap())
        .expect("the name of the database, with a mark behind it")
        .to_owned();
    assert!(mark.starts_with(".replaced-"), "{mark}");
    // The database of before holds the three downloads it had; the one in use, the two of now.
    assert_eq!(held_by(&replaced).downloads.len(), 3);
    assert_eq!(held_by(&database).downloads.len(), 2);
    assert_eq!(snapshots_in(&snapshots), [of_yesterday, of_today]);
    let files = lab.files();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(files.contains(&"done.bin".to_owned()) && files.contains(&"new.bin".to_owned()));
    assert!(files.iter().any(|name| name.ends_with(".dlmpart")), "{files:?}");
    assert_file_is(&lab.downloads().join("done.bin"), content);
    // The log says it, once, with the snapshot and where the database of before is.
    let said: Vec<String> = log
        .lines_with("a snapshot was put in the database's place")
        .into_iter()
        .filter(|line| line.contains(replaced.to_str().unwrap()))
        .collect();
    assert_eq!(said.len(), 1, "{said:#?}");

    // The start after that one says nothing of it, and the one after a word for a snapshot
    // that is gone by then says why nothing was done: the database is as it was.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        assert_eq!(info.database_restored, None);
        let asked: SnapshotsRestoreResult = session
            .ok(
                method::SNAPSHOTS_RESTORE,
                json!({ "name": snapshot_named(of_yesterday) }),
            )
            .await;
        assert!(asked.restore_at_next_start.is_some());
    });
    host.shutdown();
    std::fs::remove_file(snapshots.join(snapshot_named(of_yesterday))).unwrap();
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &["downloads"]).await;
        let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
        let restored = info
            .database_restored
            .expect("the engine says what became of the word");
        assert_eq!(
            restored.snapshot,
            snapshots.join(snapshot_named(of_yesterday)).display().to_string()
        );
        assert_eq!(restored.replaced, None);
        assert!(
            restored
                .problem
                .as_deref()
                .is_some_and(|why| why.contains("not there")),
            "{restored:?}"
        );
        assert_eq!(
            session.states().await,
            BTreeMap::from([(1, DownloadState::Completed), (2, DownloadState::Completed)])
        );
    });
    host.shutdown();
    assert!(!marker.exists());
    assert!(replaced.is_file());
}

// ---------------------------------------------------------------------------------------------
// Phase 5B, step 1: the words the interface needs (docs/phase-5b-plan.md, section 4.9)
// ---------------------------------------------------------------------------------------------

#[test]
fn the_counts_of_the_downloads_are_those_of_the_list_state_by_state() {
    let content = Content::new(9101, 200 * KIB);
    let files = FileResource::new(content);
    // A server that has every file but one.
    let server = TestServer::start(move |request| {
        if request.path() == "/gone.bin" {
            Reply::web_page(404, "No such file.")
        } else {
            files.respond(request)
        }
    });
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        // Nothing on record: every state is said, and each holds nothing.
        let none: DownloadCounts = session.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!(none, DownloadCounts::default());

        // Two that complete, one that fails, three that wait paused, one that was stopped.
        let first = session.add(&lab, &server.url("/a.bin"), json!({})).await;
        let second = session.add(&lab, &server.url("/b.bin"), json!({})).await;
        session
            .until_all(&[first.id, second.id], DownloadState::Completed)
            .await;
        let gone = session.add(&lab, &server.url("/gone.bin"), json!({})).await;
        session.until_state(gone.id, DownloadState::Failed).await;
        for name in ["p1", "p2", "p3"] {
            session
                .add(
                    &lab,
                    &server.url(&format!("/{name}.bin")),
                    json!({ "start_paused": true }),
                )
                .await;
        }
        let stopped = session
            .add(&lab, &server.url("/s.bin"), json!({ "start_paused": true }))
            .await;
        let _: IdsResult = session
            .ok(method::DOWNLOADS_STOP, json!({ "ids": [stopped.id] }))
            .await;

        let counts: DownloadCounts = session.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!(
            counts,
            DownloadCounts {
                all: 7,
                completed: 2,
                failed: 1,
                paused: 3,
                stopped: 1,
                ..DownloadCounts::default()
            }
        );
        // They are the counts of the list: state by state, and in all.
        let listed = session.states().await;
        assert_eq!(listed.len() as u64, counts.all);
        for state in DownloadState::ALL {
            let in_the_list = listed.values().filter(|listed| *listed == state).count() as u64;
            assert_eq!(counts.of(*state), in_the_list, "{state}");
        }
        // And of a list that asks for the count of one group alone.
        let paused: ListResult = session
            .ok(
                method::DOWNLOADS_LIST,
                json!({ "length": 0, "states": ["paused"] }),
            )
            .await;
        assert_eq!(paused.matching, counts.paused);

        // A download that is removed is counted no more.
        let _: IdsResult = session
            .ok(
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [gone.id], "delete_file": false }),
            )
            .await;
        let counts: DownloadCounts = session.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!((counts.all, counts.failed), (6, 0));

        // The method takes no parameters, and asking changes nothing and tells nobody.
        let refused = session
            .refused(method::DOWNLOADS_COUNTS, json!({ "states": ["paused"] }))
            .await;
        assert_eq!(refused.code, ErrorCode::BadRequest);
        assert_eq!(refused.message, "this method takes no parameters");
        session.told_so_far();
        let _: DownloadCounts = session.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
    });
    host.shutdown();
}

#[test]
fn what_the_engine_noted_of_a_download_is_in_its_history_and_still_there_after_a_restart() {
    let content = Content::new(9102, 300 * KIB);
    let files = FileResource::new(content);
    // A server that states, with every answer, a digest that is none, and one of an
    // algorithm the engine does not compute.
    let server = TestServer::start(move |request| {
        let reply = files.respond(request);
        if matches!(reply.status, 200 | 206) {
            reply
                .with_header("Repr-Digest", "sha-256=:AAAA:")
                .with_header("Digest", "sha-384=AAAA")
        } else {
            reply
        }
    });
    let lab = Lab::new();
    let host = lab.start();
    // The notes of a history, each with the kind of the entry behind it.
    let notes_of = |detail: &DownloadDetail| -> Vec<(NoteKind, Option<DownloadState>)> {
        detail
            .history
            .windows(2)
            .filter_map(|pair| pair[0].note.map(|note| (note, pair[1].state)))
            .collect()
    };

    let (id, before) = run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let added = session.add(&lab, &server.url("/noted.bin"), json!({})).await;
        let heard = session.until_state(added.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("noted.bin"), content);

        let detail = session.get(added.id).await;
        // The file is as without what was stated: its size was checked, and nothing else.
        assert_eq!(detail.download.integrity, IntegrityLevel::SizeVerified);
        assert_eq!(detail.reference_digest, None);
        // The history says why no digest of the server's was used: two entries of the kind
        // `noted`, each with its word and with nothing else, in front of the state the first
        // answer led to. The second stands in front of the first's neighbour, the state.
        let noted: Vec<&HistoryEntry> = detail
            .history
            .iter()
            .filter(|entry| entry.kind == HistoryKind::Noted)
            .collect();
        assert_eq!(
            noted.iter().map(|entry| entry.note).collect::<Vec<_>>(),
            [
                Some(NoteKind::ServerDigestInvalid),
                Some(NoteKind::ServerDigestAlgorithm)
            ]
        );
        for entry in &noted {
            assert_eq!(
                (
                    entry.state,
                    entry.error,
                    entry.attention,
                    entry.answer,
                    entry.integrity,
                    entry.bytes
                ),
                (None, None, None, None, None, None)
            );
        }
        assert_eq!(
            notes_of(&detail).last(),
            Some(&(NoteKind::ServerDigestAlgorithm, Some(DownloadState::Downloading)))
        );
        // Every other entry is one of another kind, and has no note.
        assert!(
            detail
                .history
                .iter()
                .all(|entry| (entry.kind == HistoryKind::Noted) == entry.note.is_some())
        );
        // A note is no event: the session was told of the states of the download, each once,
        // as it is of a download that notes nothing.
        assert_eq!(
            states_of(&heard, added.id),
            [
                DownloadState::Connecting,
                DownloadState::Downloading,
                DownloadState::Verifying,
                DownloadState::Completed
            ]
        );
        (added.id, detail)
    });
    host.shutdown();

    // The next run of the engine reads the same history from the database.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        let after = session.get(id).await;
        assert_eq!(after.history, before.history);
        assert_eq!(notes_of(&after).len(), 2);
        // As the wire carries it: the kind, and the word of the note beside it.
        let as_sent = session
            .call(method::DOWNLOADS_GET, json!({ "id": id, "history": 200 }))
            .await
            .result
            .unwrap();
        let sent: Vec<&Value> = as_sent["history"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["kind"] == "noted")
            .collect();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0]["note"], "server_digest_invalid");
        assert_eq!(sent[1]["note"], "server_digest_algorithm");
        assert_eq!(sent[0].as_object().unwrap().len(), 3, "{}", sent[0]);
    });
    host.shutdown();
}

#[test]
fn the_detail_of_a_download_says_whether_opening_its_file_runs_it() {
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let session = Session::connect(&host, &[]).await;
        for (name, runs, hides) in [
            ("film.mkv", false, false),
            ("setup.exe", true, false),
            ("invoice.pdf.exe", true, true),
        ] {
            let added = session
                .add(
                    &lab,
                    &format!("http://127.0.0.1:9/{name}"),
                    json!({ "start_paused": true, "file_name": name }),
                )
                .await;
            let detail = session.get(added.id).await;
            assert_eq!(detail.download.file_name.as_deref(), Some(name));
            assert_eq!(
                (detail.runs_when_opened, detail.hides_an_executable),
                (runs, hides),
                "{name}"
            );
        }
        // A download whose file has no name yet is called by the name its address gives it,
        // and the two words are said of that name: they hold for the file if it keeps it.
        for (path, called, runs, hides) in [
            ("get?id=7", "get", false, false),
            ("tools/Setup.EXE?mirror=2", "Setup.EXE", true, false),
            ("photo.jpg.scr", "photo.jpg.scr", true, true),
        ] {
            let unnamed = session
                .add(
                    &lab,
                    &format!("http://127.0.0.1:9/{path}"),
                    json!({ "start_paused": true }),
                )
                .await;
            let detail = session.get(unnamed.id).await;
            assert_eq!(detail.download.file_name.as_deref(), Some(called));
            assert_eq!(
                (detail.runs_when_opened, detail.hides_an_executable),
                (runs, hides),
                "{path}"
            );
        }
    });
    host.shutdown();
}

#[test]
fn what_the_interface_remembers_is_kept_by_the_engine_and_told_like_any_setting() {
    let lab = Lab::new();
    let host = lab.start();
    let columns = vec![
        ColumnSetting {
            id: ListColumn::Name,
            width: 320,
            shown: true,
        },
        ColumnSetting {
            id: ListColumn::Speed,
            width: 90,
            shown: false,
        },
    ];
    let remembered = InterfaceSettings {
        columns: Some(columns.clone()),
        sort: Some(ListSort::Completed),
        order: Some(ListOrder::Descending),
        // Phase 6, subphase 6F: the last limit the user turned on, and whether the groups of
        // the queues are shown (docs/phase-6-plan.md, section 4.9).
        limit_last: Some(4 * 1024 * 1024),
        groups: Some(false),
    };

    run(async {
        let mut session = Session::connect(&host, &["settings"]).await;
        let other = Session::connect(&host, &[]).await;
        // Nothing is remembered at first, and the settings say nothing of it.
        let first: Settings = session.ok(method::SETTINGS_GET, Value::Null).await;
        assert_eq!(first.interface, None);
        assert_eq!(first, settings_at_first());

        let written: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "interface": {
                    "columns": [
                        { "id": "name", "width": 320, "shown": true },
                        { "id": "speed", "width": 90, "shown": false }
                    ],
                    "sort": "completed",
                    "order": "descending",
                    "limit_last": 4194304,
                    "groups": false
                } }),
            )
            .await;
        assert_eq!(written.interface, Some(remembered.clone()));
        // Nothing of the engine changed by it, and nothing of the window.
        assert_eq!(written.engine, first.engine);
        assert_eq!(written.general, first.general);
        // Whoever follows the settings is told, with all of them; and whoever asks is
        // answered the same, in this session or in another.
        assert_eq!(
            session.hear_within(PATIENCE).await,
            Some(Heard::Settings(written.clone()))
        );
        let asked: Settings = other.ok(method::SETTINGS_GET, Value::Null).await;
        assert_eq!(asked, written);

        // What a request cannot set is refused, and changes nothing.
        for (interface, said) in [
            (
                json!({ "columns": [
                    { "id": "name", "width": 100, "shown": true },
                    { "id": "name", "width": 120, "shown": true }
                ] }),
                "interface.columns names the column `name` more than once",
            ),
            (
                json!({ "columns": [{ "id": "size", "width": 39, "shown": true }] }),
                "the width of the column `size` must be between 40 and 2000",
            ),
            (
                json!({ "limit_last": 8191 }),
                "interface.limit_last must be between 8192 and 1099511627776 bytes a second",
            ),
        ] {
            let refused = session
                .refused(method::SETTINGS_SET, json!({ "interface": interface }))
                .await;
            assert_eq!(refused.code, ErrorCode::BadRequest);
            assert_eq!(refused.message, said);
        }
        let asked: Settings = session.ok(method::SETTINGS_GET, Value::Null).await;
        assert_eq!(asked, written);
        assert_eq!(session.hear_for(Duration::from_millis(200)).await, []);
    });
    host.shutdown();

    // It is there after a restart of the engine, and a list of no columns forgets the columns.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        let after: Settings = session.ok(method::SETTINGS_GET, Value::Null).await;
        assert_eq!(after.interface, Some(remembered.clone()));
        let forgotten: Settings = session
            .ok(method::SETTINGS_SET, json!({ "interface": { "columns": [] } }))
            .await;
        assert_eq!(
            forgotten.interface,
            Some(InterfaceSettings {
                columns: None,
                ..remembered.clone()
            })
        );
    });
    host.shutdown();
}

// --- The queues (docs/phase-6-plan.md, sections 4.2 and 4.7; subphase 6B) -------------------

/// The rows of a list of one queue, in the queue's order.
async fn rows_of_queue(session: &Session, queue: u64) -> Vec<DownloadSummary> {
    let list: ListResult = session
        .ok(method::DOWNLOADS_LIST, json!({ "length": 500, "queue": queue }))
        .await;
    assert_eq!(list.matching, list.rows.len() as u64);
    list.rows
}

/// The queue and the place of each row, by the number of the download.
fn placed(rows: &[DownloadSummary]) -> Vec<(u64, u64, u64)> {
    rows.iter()
        .map(|row| (row.id, row.queue.unwrap(), row.queue_position.unwrap()))
        .collect()
}

/// The queue the session is told of next, under the event named.
async fn next_queue_event(session: &mut Session, event: &str) -> Queue {
    let heard = session
        .until(event, |heard| {
            matches!(
                (event, heard),
                ("queue.added", Heard::QueueAdded(_))
                    | ("queue.updated", Heard::QueueUpdated(_))
                    | ("queue.removed", Heard::QueueRemoved(_))
            )
        })
        .await;
    match heard.last().unwrap() {
        Heard::QueueAdded(queue) | Heard::QueueUpdated(queue) | Heard::QueueRemoved(queue) => queue.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn queues_are_made_changed_started_stopped_and_removed_and_each_change_is_told() {
    let content = Content::new(9610, 8 * KIB);
    let files = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["queues", "downloads"]).await;

        // The default queue is there from the start, and holds nothing.
        let listed: QueuesResult = session.ok(method::QUEUES_LIST, json!({})).await;
        assert_eq!(listed.queues.len(), 1);
        let default = &listed.queues[0];
        assert_eq!(
            (
                default.id,
                default.name.as_str(),
                default.priority,
                default.max_active,
                default.speed_limit,
                default.enabled,
                default.running,
                default.is_default,
            ),
            (1, "Downloads", Priority::Normal, 5, None, true, true, true)
        );
        assert_eq!(default.counts, QueueCounts::default());

        // A queue is made with what the request says, and the rest as a queue is without a
        // word; everybody who follows the queues hears of it.
        let night: Queue = session
            .ok(
                method::QUEUES_CREATE,
                json!({ "name": "Night", "priority": "high", "max_active": 1, "running": false }),
            )
            .await;
        assert_eq!(
            (
                night.id,
                night.priority,
                night.max_active,
                night.speed_limit,
                night.enabled,
                night.running,
                night.is_default,
            ),
            (2, Priority::High, 1, None, true, false, false)
        );
        assert_eq!(next_queue_event(&mut session, "queue.added").await, night);
        let plain: Queue = session
            .ok(method::QUEUES_CREATE, json!({ "name": "Plain" }))
            .await;
        assert_eq!(
            (
                plain.id,
                plain.priority,
                plain.max_active,
                plain.enabled,
                plain.running
            ),
            (3, Priority::Normal, 5, true, true)
        );
        assert_eq!(next_queue_event(&mut session, "queue.added").await, plain);

        // What is refused: a name another queue has, a queue that is not there, the default
        // queue disabled, a limit below the least.
        let taken = session
            .refused(method::QUEUES_CREATE, json!({ "name": "Night" }))
            .await;
        assert_eq!(taken.code, ErrorCode::Conflict);
        assert!(taken.message.contains("Night"), "{taken:?}");
        let unknown = session
            .refused(method::QUEUES_UPDATE, json!({ "id": 99, "name": "Nobody" }))
            .await;
        assert_eq!(unknown.code, ErrorCode::NotFound);
        let default_disabled = session
            .refused(method::QUEUES_UPDATE, json!({ "id": 1, "enabled": false }))
            .await;
        assert_eq!(default_disabled.code, ErrorCode::Conflict);
        let too_slow = session
            .refused(
                method::QUEUES_CREATE,
                json!({ "name": "Slow", "speed_limit": 100 }),
            )
            .await;
        assert_eq!(too_slow.code, ErrorCode::BadRequest);

        // Downloads added into the idle queue wait for it: `queued`, held by their queue, at
        // the places they were added in. One added into the default queue, paused, is held
        // by nothing.
        let first = session
            .add(&lab, &files.url("/first.bin"), json!({ "queue": night.id }))
            .await;
        let second = session
            .add(&lab, &files.url("/second.bin"), json!({ "queue": night.id }))
            .await;
        let paused = session
            .add(&lab, &files.url("/paused.bin"), json!({ "start_paused": true }))
            .await;
        for (row, place) in [(&first, 0), (&second, 1)] {
            assert_eq!(
                (row.state, row.queue, row.queue_position, row.held_by_queue),
                (DownloadState::Queued, Some(night.id), Some(place), Some(true)),
                "{row:?}"
            );
        }
        assert_eq!(
            (
                paused.state,
                paused.queue,
                paused.queue_position,
                paused.held_by_queue
            ),
            (DownloadState::Paused, Some(1), Some(0), None)
        );
        let into_nowhere = session
            .refused(
                method::DOWNLOADS_ADD,
                json!({ "url": files.url("/nowhere.bin"), "options": lab.options(json!({ "queue": 77 })) }),
            )
            .await;
        assert_eq!(into_nowhere.code, ErrorCode::NotFound);
        // The list of the queue is in the queue's order, and the counts say what it holds.
        assert_eq!(
            placed(&rows_of_queue(&session, night.id).await),
            [(first.id, night.id, 0), (second.id, night.id, 1)]
        );
        assert!(
            rows_of_queue(&session, night.id)
                .await
                .iter()
                .all(|row| row.held_by_queue == Some(true))
        );
        let listed: QueuesResult = session.ok(method::QUEUES_LIST, json!({})).await;
        let counts: Vec<(u64, QueueCounts)> = listed
            .queues
            .iter()
            .map(|queue| (queue.id, queue.counts))
            .collect();
        assert_eq!(
            counts,
            [
                (
                    1,
                    QueueCounts {
                        waiting: 0,
                        active: 0,
                        all: 1
                    }
                ),
                (
                    night.id,
                    QueueCounts {
                        waiting: 2,
                        active: 0,
                        all: 2
                    }
                ),
                (plain.id, QueueCounts::default()),
            ]
        );
        // The rows and the groups say the same of what the queue holds back.
        session.told_so_far();

        // Changed: the name, the priority and a limit of its own, which is taken away again.
        let late: Queue = session
            .ok(
                method::QUEUES_UPDATE,
                json!({ "id": night.id, "name": "Late", "priority": "normal", "speed_limit": 65536 }),
            )
            .await;
        assert_eq!(
            (
                late.name.as_str(),
                late.priority,
                late.speed_limit,
                late.counts.waiting
            ),
            ("Late", Priority::Normal, Some(65536), 2)
        );
        assert_eq!(next_queue_event(&mut session, "queue.updated").await, late);
        let without: Queue = session
            .ok(
                method::QUEUES_UPDATE,
                json!({ "id": night.id, "clear": ["speed_limit"] }),
            )
            .await;
        assert_eq!(without.speed_limit, None);
        assert_eq!(next_queue_event(&mut session, "queue.updated").await, without);
        let both = session
            .refused(
                method::QUEUES_UPDATE,
                json!({ "id": night.id, "speed_limit": 65536, "clear": ["speed_limit"] }),
            )
            .await;
        assert_eq!(both.code, ErrorCode::BadRequest);

        // A download moved to another queue goes to its end; the row says so, and so do the
        // counts of both queues.
        let moved: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": paused.id, "queue": night.id }),
            )
            .await;
        assert_eq!(
            (
                moved.queue,
                moved.queue_position,
                moved.state,
                moved.held_by_queue
            ),
            (Some(night.id), Some(2), DownloadState::Paused, None)
        );
        // Told: the row as the write left it, and both queues with their counts, in whatever
        // order the row's write and the answer come.
        let heard = session.hear_for(Duration::from_millis(400)).await;
        assert!(
            heard.iter().any(|heard| matches!(heard, Heard::Updated(row) if row.id == paused.id && row.queue == Some(night.id) && row.queue_position == Some(2))),
            "{heard:?}"
        );
        assert!(
            heard.iter().any(
                |heard| matches!(heard, Heard::QueueUpdated(queue) if queue.id == 1 && queue.counts.all == 0)
            ),
            "{heard:?}"
        );
        assert!(
            heard.iter().any(|heard| matches!(heard, Heard::QueueUpdated(queue) if queue.id == night.id && queue.counts.all == 3)),
            "{heard:?}"
        );
        let to_nowhere = session
            .refused(method::DOWNLOADS_UPDATE, json!({ "id": paused.id, "queue": 77 }))
            .await;
        assert_eq!(to_nowhere.code, ErrorCode::NotFound);

        // Reordered: the downloads named go first, in that order; then one moved to a place.
        session.told_so_far();
        let _: ipc_protocol::Nothing = session
            .ok(
                method::QUEUES_REORDER,
                json!({ "id": night.id, "ids": [paused.id, first.id] }),
            )
            .await;
        assert_eq!(
            placed(&rows_of_queue(&session, night.id).await),
            [
                (paused.id, night.id, 0),
                (first.id, night.id, 1),
                (second.id, night.id, 2)
            ]
        );
        let heard = session.hear_for(Duration::from_millis(300)).await;
        let told: BTreeSet<(u64, u64)> = heard
            .iter()
            .filter_map(|heard| match heard {
                Heard::Updated(row) => Some((row.id, row.queue_position.unwrap())),
                _ => None,
            })
            .collect();
        assert_eq!(
            told,
            BTreeSet::from([(paused.id, 0), (first.id, 1), (second.id, 2)]),
            "{heard:?}"
        );
        let _: ipc_protocol::Nothing = session
            .ok(
                method::QUEUES_REORDER,
                json!({ "id": night.id, "move": { "download": second.id, "to": 0 } }),
            )
            .await;
        assert_eq!(
            placed(&rows_of_queue(&session, night.id).await),
            [
                (second.id, night.id, 0),
                (paused.id, night.id, 1),
                (first.id, night.id, 2)
            ]
        );
        let elsewhere = session
            .refused(method::QUEUES_REORDER, json!({ "id": 1, "ids": [first.id] }))
            .await;
        assert_eq!(elsewhere.code, ErrorCode::BadRequest);
        let nobody = session
            .refused(
                method::QUEUES_REORDER,
                json!({ "id": night.id, "move": { "download": 99, "to": 0 } }),
            )
            .await;
        assert_eq!(nobody.code, ErrorCode::NotFound);

        // Stopped and started: the one word, told of each time, and taken for a queue that is
        // where the command leads already.
        let stopped: IdsResult = session.ok(method::QUEUES_STOP, json!({ "ids": [1, 99] })).await;
        assert_eq!(
            taken_and_refused(&stopped),
            (vec![1], vec![(99, ErrorCode::NotFound)])
        );
        let told = next_queue_event(&mut session, "queue.updated").await;
        assert_eq!((told.id, told.running), (1, false));
        let again: IdsResult = session.ok(method::QUEUES_STOP, json!({ "ids": [1] })).await;
        assert_eq!(taken_and_refused(&again), (vec![1], vec![]));
        let started: IdsResult = session.ok(method::QUEUES_START, json!({ "ids": [1] })).await;
        assert_eq!(taken_and_refused(&started), (vec![1], vec![]));
        let told = next_queue_event(&mut session, "queue.updated").await;
        assert_eq!((told.id, told.running), (1, true));

        // Removed: not while it holds downloads without a word of where they go, and the
        // default never; with the word, its downloads go to the end of the other queue in
        // their order, and the other queue's counts are told.
        let holds = session
            .refused(method::QUEUES_DELETE, json!({ "id": night.id }))
            .await;
        assert_eq!(holds.code, ErrorCode::Conflict);
        assert!(holds.message.contains("3 download"), "{holds:?}");
        let to_itself = session
            .refused(
                method::QUEUES_DELETE,
                json!({ "id": night.id, "move_to": night.id }),
            )
            .await;
        assert_eq!(to_itself.code, ErrorCode::BadRequest);
        let the_default = session
            .refused(method::QUEUES_DELETE, json!({ "id": 1, "move_to": plain.id }))
            .await;
        assert_eq!(the_default.code, ErrorCode::Conflict);
        let _: ipc_protocol::Nothing = session.ok(method::QUEUES_DELETE, json!({ "id": plain.id })).await;
        assert_eq!(next_queue_event(&mut session, "queue.removed").await.id, plain.id);
        session.told_so_far();
        let _: ipc_protocol::Nothing = session
            .ok(method::QUEUES_DELETE, json!({ "id": night.id, "move_to": 1 }))
            .await;
        let heard = session
            .until(
                "the default queue's counts",
                |heard| matches!(heard, Heard::QueueUpdated(queue) if queue.id == 1),
            )
            .await;
        assert!(
            heard
                .iter()
                .any(|heard| matches!(heard, Heard::QueueRemoved(queue) if queue.id == night.id)),
            "{heard:?}"
        );
        assert_eq!(
            placed(&rows_of_queue(&session, 1).await),
            [(second.id, 1, 0), (paused.id, 1, 1), (first.id, 1, 2)]
        );
        let listed: QueuesResult = session.ok(method::QUEUES_LIST, json!({})).await;
        assert_eq!(listed.queues.len(), 1);
        let gone = session
            .refused(method::QUEUES_DELETE, json!({ "id": night.id }))
            .await;
        assert_eq!(gone.code, ErrorCode::NotFound);

        // The default queue runs: the two that waited for their queue run to their end.
        session
            .until_all(&[first.id, second.id], DownloadState::Completed)
            .await;
        assert_file_is(&lab.downloads().join("first.bin"), content);
        assert_file_is(&lab.downloads().join("second.bin"), content);
        assert_eq!(session.states().await[&paused.id], DownloadState::Paused);
    });
    host.shutdown();
}

#[test]
fn a_free_place_goes_by_the_priority_of_the_queues_before_the_priority_of_the_downloads() {
    // The first download holds the one place of the Economy mode for two seconds.
    let slow = Content::new(9620, 512 * KIB);
    let quick = Content::new(9621, 16 * KIB);
    let holder = slow_server(slow);
    let files = server(quick);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let _: ModeChanged = session
            .ok(method::ENGINE_SET_MODE, json!({ "mode": "economy" }))
            .await;
        let fast: Queue = session
            .ok(
                method::QUEUES_CREATE,
                json!({ "name": "Fast", "priority": "high" }),
            )
            .await;
        let slow_lane: Queue = session
            .ok(
                method::QUEUES_CREATE,
                json!({ "name": "Slow", "priority": "low" }),
            )
            .await;
        let first = session.add(&lab, &holder.url("/holder.bin"), json!({})).await;
        session.until_state(first.id, DownloadState::Downloading).await;

        // Added in the order that priority alone would reverse: the queue decides first, and
        // the download's own priority within it.
        let in_slow = session
            .add(
                &lab,
                &files.url("/slow-high.bin"),
                json!({ "queue": slow_lane.id, "priority": "high" }),
            )
            .await;
        let in_default_low = session
            .add(&lab, &files.url("/default-low.bin"), json!({ "priority": "low" }))
            .await;
        let in_default_high = session
            .add(
                &lab,
                &files.url("/default-high.bin"),
                json!({ "priority": "high" }),
            )
            .await;
        let in_fast = session
            .add(
                &lab,
                &files.url("/fast-low.bin"),
                json!({ "queue": fast.id, "priority": "low" }),
            )
            .await;
        let everyone = [
            first.id,
            in_slow.id,
            in_default_low.id,
            in_default_high.id,
            in_fast.id,
        ];
        let heard = session.until_all(&everyone, DownloadState::Completed).await;
        let (most, order) = places_given(&heard);
        assert_eq!(most, 1);
        assert_eq!(
            order,
            [
                first.id,
                in_fast.id,
                in_default_high.id,
                in_default_low.id,
                in_slow.id
            ]
        );
        assert_file_is(&lab.downloads().join("holder.bin"), slow);
        for name in [
            "slow-high.bin",
            "default-low.bin",
            "default-high.bin",
            "fast-low.bin",
        ] {
            assert_file_is(&lab.downloads().join(name), quick);
        }
    });
    host.shutdown();
}

#[test]
fn among_queues_of_one_priority_the_places_take_turns_and_every_queue_gets_one_first() {
    // Each file takes a little over half a second: three requests, a quarter of a second apart.
    let content = Content::new(9630, 160 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads"]).await;
        let other: Queue = session
            .ok(method::QUEUES_CREATE, json!({ "name": "Other" }))
            .await;
        // Both queues idle while the downloads are added: the places are given when both run,
        // in one giving.
        let stopped: IdsResult = session
            .ok(method::QUEUES_STOP, json!({ "ids": [1, other.id] }))
            .await;
        assert_eq!(stopped.accepted, [1, other.id]);
        let mut ours = Vec::new();
        let mut theirs = Vec::new();
        for number in 0..3 {
            let row = session
                .add(
                    &lab,
                    &server.url(&format!("/ours-{number}.bin")),
                    json!({ "max_connections": 1 }),
                )
                .await;
            assert_eq!(
                (row.state, row.held_by_queue),
                (DownloadState::Queued, Some(true))
            );
            ours.push(row.id);
            let row = session
                .add(
                    &lab,
                    &server.url(&format!("/theirs-{number}.bin")),
                    json!({ "max_connections": 1, "queue": other.id }),
                )
                .await;
            assert_eq!(
                (row.state, row.held_by_queue),
                (DownloadState::Queued, Some(true))
            );
            theirs.push(row.id);
        }
        assert!(
            session
                .hear_for(Duration::from_millis(300))
                .await
                .iter()
                .all(|heard| matches!(heard, Heard::Added(_)))
        );

        let started: IdsResult = session
            .ok(method::QUEUES_START, json!({ "ids": [1, other.id] }))
            .await;
        assert_eq!(started.accepted, [1, other.id]);
        let everyone: Vec<u64> = ours.iter().chain(&theirs).copied().collect();
        let heard = session.until_all(&everyone, DownloadState::Completed).await;
        let (most, order) = places_given(&heard);
        // Balanced: three places, given in one moment: the first queue gets one, the other
        // its one, the first a second. From then on each place that comes free goes to the
        // queue that got one the longest ago: the other's second, the first's third, the
        // other's third. Downloads that are given places in one moment say so in any order.
        assert_eq!(most, 3);
        assert_eq!(order.len(), 6, "{order:?}");
        assert_eq!(
            BTreeSet::from([order[0], order[1], order[2]]),
            BTreeSet::from([ours[0], theirs[0], ours[1]]),
            "{order:?}"
        );
        assert_eq!(
            BTreeSet::from([order[3], order[4], order[5]]),
            BTreeSet::from([theirs[1], ours[2], theirs[2]]),
            "{order:?}"
        );
        for number in 0..3 {
            assert_file_is(&lab.downloads().join(format!("ours-{number}.bin")), content);
            assert_file_is(&lab.downloads().join(format!("theirs-{number}.bin")), content);
        }
    });
    host.shutdown();
}

#[test]
fn a_stopped_queue_takes_its_downloads_out_of_their_places_and_a_start_takes_them_up_first() {
    // Two seconds for each file.
    let content = Content::new(9640, 512 * KIB);
    let server = slow_server(content);
    let lab = Lab::new();

    let host = lab.start();
    let (night_id, held_id, by_hand_id, in_default_id, by_hand_too_id) = run(async {
        let mut session = Session::connect(&host, &["downloads", "queues"]).await;
        let night: Queue = session
            .ok(method::QUEUES_CREATE, json!({ "name": "Night", "max_active": 1 }))
            .await;
        let at_work = session
            .add(&lab, &server.url("/at-work.bin"), json!({ "queue": night.id }))
            .await;
        session.until_state(at_work.id, DownloadState::Downloading).await;
        eventually("a piece of the file to arrive", || {
            a_piece_has_arrived(&server, "/at-work.bin")
        })
        .await;

        // Stopped: the download gives its place back and is `queued` again, with what it
        // holds, and its queue holds it.
        let stopped: IdsResult = session
            .ok(method::QUEUES_STOP, json!({ "ids": [night.id] }))
            .await;
        assert_eq!(stopped.accepted, [night.id]);
        let heard = session.until_state(at_work.id, DownloadState::Queued).await;
        let row = last_row(&heard);
        assert_eq!((row.held_by_queue, row.queue), (Some(true), Some(night.id)));
        assert!(row.downloaded_size > 0, "{row:?}");
        assert!(
            heard.iter().any(
                |heard| matches!(heard, Heard::QueueUpdated(queue) if queue.id == night.id && !queue.running)
            ),
            "{heard:?}"
        );
        let served_before = requests_for(&server, "/at-work.bin").len();
        assert!(session.hear_for(Duration::from_millis(500)).await.is_empty());
        assert_eq!(requests_for(&server, "/at-work.bin").len(), served_before);

        // Another download of the idle queue waits for it; started by hand, it runs, within
        // the queue's ceiling of one. The first, which stands first in the line, waits.
        let held = session
            .add(&lab, &server.url("/held.bin"), json!({ "queue": night.id }))
            .await;
        let by_hand = session
            .add(&lab, &server.url("/by-hand.bin"), json!({ "queue": night.id }))
            .await;
        assert_eq!(
            (held.held_by_queue, by_hand.held_by_queue),
            (Some(true), Some(true))
        );
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [by_hand.id] }))
            .await;
        assert_eq!(started.accepted, [by_hand.id]);
        session.until_state(by_hand.id, DownloadState::Downloading).await;
        let rows = rows_of_queue(&session, night.id).await;
        let said: Vec<(u64, DownloadState, Option<bool>)> = rows
            .iter()
            .map(|row| (row.id, row.state, row.held_by_queue))
            .collect();
        assert_eq!(
            said,
            [
                (at_work.id, DownloadState::Queued, Some(true)),
                (held.id, DownloadState::Queued, Some(true)),
                (by_hand.id, DownloadState::Downloading, None),
            ]
        );
        session.until_state(by_hand.id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("by-hand.bin"), content);
        // Nothing else of the idle queue was taken up.
        assert_eq!(session.states().await[&at_work.id], DownloadState::Queued);

        // Started again: the one that was at work is taken up first, and its file is whole in
        // the end without the saved part being fetched again.
        let in_default = session.add(&lab, &server.url("/in-default.bin"), json!({})).await;
        session
            .until_state(in_default.id, DownloadState::Downloading)
            .await;
        let started: IdsResult = session
            .ok(method::QUEUES_START, json!({ "ids": [night.id] }))
            .await;
        assert_eq!(started.accepted, [night.id]);
        let heard = session.until_state(at_work.id, DownloadState::Completed).await;
        assert!(
            heard.iter().any(
                |heard| matches!(heard, Heard::QueueUpdated(queue) if queue.id == night.id && queue.running)
            ),
            "{heard:?}"
        );
        assert_file_is(&lab.downloads().join("at-work.bin"), content);
        let (_, order) = places_given(&heard);
        assert_eq!(order.first(), Some(&at_work.id), "{order:?}");
        assert!(
            requests_for(&server, "/at-work.bin")
                .iter()
                .skip(served_before)
                .all(|request| request.range().is_some_and(|range| range.0 > 0)),
            "{:?}",
            requests_for(&server, "/at-work.bin")
        );
        // One more, put on record paused and started by hand while the queue runs: it waits
        // for the queue's one place, not for the queue, before the rest of the line.
        session.until_state(held.id, DownloadState::Downloading).await;
        let by_hand_too = session
            .add(
                &lab,
                &server.url("/by-hand-too.bin"),
                json!({ "queue": night.id, "start_paused": true }),
            )
            .await;
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [by_hand_too.id] }))
            .await;
        assert_eq!(started.accepted, [by_hand_too.id]);
        let waits = last_row(&session.until_state(by_hand_too.id, DownloadState::Queued).await);
        assert_eq!((waits.held_by_queue, waits.queue), (None, Some(night.id)));

        // The queue is stopped once more, for the next run of the engine: the download that
        // was taken up when the first had ended is `queued` again and held; and the one the
        // user started by hand is held back by the stop as well, instead of taking the place
        // the stop freed: the user's word for the queue goes before the user's earlier word
        // for a download of it (docs/roadmap.md, D110). The download of the default queue
        // runs to its end meanwhile, or has.
        let stopped: IdsResult = session
            .ok(method::QUEUES_STOP, json!({ "ids": [night.id] }))
            .await;
        assert_eq!(stopped.accepted, [night.id]);
        session.until_state(held.id, DownloadState::Queued).await;
        if session.states().await[&in_default.id] != DownloadState::Completed {
            session.until_state(in_default.id, DownloadState::Completed).await;
        }
        assert_file_is(&lab.downloads().join("in-default.bin"), content);
        assert!(session.hear_for(Duration::from_millis(500)).await.is_empty());
        let said: Vec<(u64, DownloadState, Option<bool>)> = rows_of_queue(&session, night.id)
            .await
            .iter()
            .map(|row| (row.id, row.state, row.held_by_queue))
            .collect();
        assert_eq!(
            said,
            [
                (at_work.id, DownloadState::Completed, None),
                (held.id, DownloadState::Queued, Some(true)),
                (by_hand.id, DownloadState::Completed, None),
                (by_hand_too.id, DownloadState::Queued, Some(true)),
            ]
        );
        assert!(requests_for(&server, "/by-hand-too.bin").is_empty());
        (night.id, held.id, by_hand.id, in_default.id, by_hand_too.id)
    });
    host.shutdown();

    // The next run finds the queues as they were: the idle one holds its downloads, which
    // run when the queue is started.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["downloads", "queues"]).await;
        let listed: QueuesResult = session.ok(method::QUEUES_LIST, json!({})).await;
        let night = listed.queues.iter().find(|queue| queue.id == night_id).unwrap();
        assert!(!night.running);
        assert_eq!((night.counts.waiting, night.counts.all), (2, 4));
        let states = session.states().await;
        assert_eq!(states[&held_id], DownloadState::Queued);
        assert_eq!(states[&by_hand_too_id], DownloadState::Queued);
        assert_eq!(states[&by_hand_id], DownloadState::Completed);
        assert_eq!(states[&in_default_id], DownloadState::Completed);
        let held_now: Vec<Option<bool>> = rows_of_queue(&session, night_id)
            .await
            .into_iter()
            .filter(|row| row.id == held_id || row.id == by_hand_too_id)
            .map(|row| row.held_by_queue)
            .collect();
        assert_eq!(held_now, [Some(true), Some(true)]);
        assert!(session.hear_for(Duration::from_millis(500)).await.is_empty());
        let started: IdsResult = session
            .ok(method::QUEUES_START, json!({ "ids": [night_id] }))
            .await;
        assert_eq!(started.accepted, [night_id]);
        session.until_state(held_id, DownloadState::Completed).await;
        session
            .until_state(by_hand_too_id, DownloadState::Completed)
            .await;
        assert_file_is(&lab.downloads().join("held.bin"), content);
        assert_file_is(&lab.downloads().join("by-hand-too.bin"), content);
    });
    host.shutdown();
}

// --- The limits (docs/phase-6-plan.md, section 4.4; subphase 6C) ----------------------------

/// What `engine.info` says of the limit in force.
async fn limit_in_force(session: &Session) -> Option<u64> {
    let info: EngineInfo = session.ok(method::ENGINE_INFO, Value::Null).await;
    info.speed_limit
}

#[test]
fn a_limit_for_everything_is_set_in_the_settings_and_holds_for_every_download() {
    // 384 KiB at 128 KiB/s: three seconds, where the server would give it in a moment.
    let content = Content::new(9710, 384 * KIB);
    let files = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads", "settings"]).await;
        assert_eq!(limit_in_force(&session).await, None);

        // Set: written as a setting, told to everybody who follows the settings, and in force
        // for the download that is added now.
        let written: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "speed_limit": 128 * KIB } }),
            )
            .await;
        assert_eq!(
            written.engine.as_ref().and_then(|engine| engine.speed_limit),
            Some(128 * KIB)
        );
        assert_eq!(limit_in_force(&session).await, Some(128 * KIB));
        let heard = session
            .until("the settings to be told", |heard| {
                matches!(heard, Heard::Settings(_))
            })
            .await;
        assert!(
            heard.iter().any(|heard| matches!(heard, Heard::Settings(settings) if settings.engine.as_ref().and_then(|engine| engine.speed_limit) == Some(128 * KIB))),
            "{heard:?}"
        );
        let started = Instant::now();
        let first = session.add(&lab, &files.url("/first.bin"), json!({})).await;
        assert_eq!(
            first.speed_limit, None,
            "the limit is the engine's, not the download's own"
        );
        session.until_state(first.id, DownloadState::Completed).await;
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(2700), "{took:?}");
        assert_file_is(&lab.downloads().join("first.bin"), content);

        // Too low: refused by the words, and nothing changes.
        let too_low = session
            .refused(method::SETTINGS_SET, json!({ "engine": { "speed_limit": 100 } }))
            .await;
        assert_eq!(too_low.code, ErrorCode::BadRequest);
        assert_eq!(limit_in_force(&session).await, Some(128 * KIB));

        // Taken away: the next download comes as the server sends it.
        let cleared: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "clear": ["speed_limit"] } }),
            )
            .await;
        assert_eq!(
            cleared.engine.as_ref().and_then(|engine| engine.speed_limit),
            None
        );
        assert_eq!(limit_in_force(&session).await, None);
        let started = Instant::now();
        let second = session.add(&lab, &files.url("/second.bin"), json!({})).await;
        session.until_state(second.id, DownloadState::Completed).await;
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "{:?}",
            started.elapsed()
        );
        assert_file_is(&lab.downloads().join("second.bin"), content);
    });
    host.shutdown();

    // The setting is read at a start: the limit is in force before anything is served.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(limit_in_force(&session).await, None);
        let _: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "speed_limit": 256 * KIB } }),
            )
            .await;
    });
    host.shutdown();
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert_eq!(limit_in_force(&session).await, Some(256 * KIB));
    });
    host.shutdown();
}

#[test]
fn the_limit_of_a_queue_and_the_limit_of_a_download_hold_and_change_while_it_is_at_work() {
    let content = Content::new(9720, 384 * KIB);
    let files = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut session = Session::connect(&host, &["downloads", "queues"]).await;

        // A queue with a limit of its own: its download takes three seconds for 384 KiB.
        let slow: Queue = session
            .ok(
                method::QUEUES_CREATE,
                json!({ "name": "Slow", "speed_limit": 128 * KIB }),
            )
            .await;
        assert_eq!(slow.speed_limit, Some(128 * KIB));
        let started = Instant::now();
        let in_slow = session
            .add(&lab, &files.url("/in-slow.bin"), json!({ "queue": slow.id }))
            .await;
        session.until_state(in_slow.id, DownloadState::Completed).await;
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(2700), "{took:?}");
        assert_file_is(&lab.downloads().join("in-slow.bin"), content);

        // A download with a limit of its own, in the default queue: the row says it, and it
        // holds; taken away while the download is at work, the rest comes at once.
        let big = Content::new(9721, 2 * 1024 * KIB);
        let big_server = server(big);
        let started = Instant::now();
        let own = session
            .add(
                &lab,
                &big_server.url("/own.bin"),
                json!({ "speed_limit": 128 * KIB }),
            )
            .await;
        assert_eq!(own.speed_limit, Some(128 * KIB));
        session.until_state(own.id, DownloadState::Downloading).await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let detail = session.get(own.id).await;
        assert_eq!(detail.download.speed_limit, Some(128 * KIB));
        // Under 128 KiB/s a second and a half brings at most about 200 KiB of the two
        // mebibytes.
        assert!(detail.download.downloaded_size < 512 * KIB, "{detail:?}");
        let cleared: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": own.id, "clear": ["speed_limit"] }),
            )
            .await;
        assert_eq!(cleared.speed_limit, None);
        session.until_state(own.id, DownloadState::Completed).await;
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "{:?}",
            started.elapsed()
        );
        assert_file_is(&lab.downloads().join("own.bin"), big);

        // Set while at work: a limit given to a download that is running holds from the next
        // piece. The queue's limit changed holds for its downloads at work likewise.
        let third = Content::new(9722, 2 * 1024 * KIB);
        let third_server = server(third);
        let in_slow_again = session
            .add(
                &lab,
                &third_server.url("/in-slow-again.bin"),
                json!({ "queue": slow.id }),
            )
            .await;
        session
            .until_state(in_slow_again.id, DownloadState::Downloading)
            .await;
        // The queue's limit taken away while the download is at work: it finishes at once.
        let started = Instant::now();
        let freed: Queue = session
            .ok(
                method::QUEUES_UPDATE,
                json!({ "id": slow.id, "clear": ["speed_limit"] }),
            )
            .await;
        assert_eq!(freed.speed_limit, None);
        session
            .until_state(in_slow_again.id, DownloadState::Completed)
            .await;
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
        assert_file_is(&lab.downloads().join("in-slow-again.bin"), third);

        let fourth = Content::new(9723, 2 * 1024 * KIB);
        let fourth_server = server(fourth);
        let limited_later = session
            .add(
                &lab,
                &fourth_server.url("/later.bin"),
                json!({ "start_paused": true }),
            )
            .await;
        let limited: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": limited_later.id, "speed_limit": 64 * KIB }),
            )
            .await;
        assert_eq!(limited.speed_limit, Some(64 * KIB));
        let too_low = session
            .refused(
                method::DOWNLOADS_UPDATE,
                json!({ "id": limited_later.id, "speed_limit": 1024 }),
            )
            .await;
        assert_eq!(too_low.code, ErrorCode::BadRequest);
        let started: IdsResult = session
            .ok(method::DOWNLOADS_START, json!({ "ids": [limited_later.id] }))
            .await;
        assert_eq!(started.accepted, [limited_later.id]);
        session
            .until_state(limited_later.id, DownloadState::Downloading)
            .await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        // Under 64 KiB/s, a second and a half brings about 100 KiB.
        let states = session.states().await;
        assert_eq!(states[&limited_later.id], DownloadState::Downloading);
        let detail = session.get(limited_later.id).await;
        assert!(detail.download.downloaded_size < 256 * KIB, "{detail:?}");
        let _: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": limited_later.id, "clear": ["speed_limit"] }),
            )
            .await;
        session
            .until_state(limited_later.id, DownloadState::Completed)
            .await;
        assert_file_is(&lab.downloads().join("later.bin"), fourth);
    });
    host.shutdown();
}

/// The schedules through the front door, by the clock of the machine (Phase 6, subphase 6D):
/// a start whose minute is this one is inside its window and fires at once; the hold is in
/// force beside the settings, and again after a restart inside the window; a window without
/// a stop ends when its queue has nothing left, and says what follows. What the clock and the
/// calendar do on the days the clock changes is tested in the service on a clock of the tests'
/// own, in the zones of Decision F.
#[test]
fn a_schedule_is_served_through_the_front_door_and_fires_by_the_clock_of_the_machine() {
    let content = Content::new(9712, 512 * KIB);
    let slow = slow_server(content);
    let lab = Lab::new();
    let host = lab.start();

    let (schedule, first, second) = run(async {
        let mut session = Session::connect(&host, &["queues", "downloads", "settings"]).await;
        let listed: SchedulesResult = session.ok(method::SCHEDULES_LIST, json!({})).await;
        assert!(listed.schedules.is_empty());
        assert_eq!(settings_of(&session).await.in_force, None);
        let first = session.add(&lab, &slow.url("/first.bin"), json!({})).await;
        let second = session.add(&lab, &slow.url("/second.bin"), json!({})).await;
        session
            .until_all(&[first.id, second.id], DownloadState::Downloading)
            .await;

        // This minute, by the clock of the machine, in the zone the machine is in.
        let this_minute = jiff::ZonedDateTime::now().strftime("%H:%M").to_string();
        let schedule: Schedule = session
            .ok(
                method::SCHEDULES_CREATE,
                json!({
                    "name": "Until done",
                    "start": this_minute,
                    "recurrence": { "kind": "daily" },
                    "queues": [1],
                    "on_start": { "speed_limit": 4 * MIB },
                    "on_complete": "quit_app"
                }),
            )
            .await;
        assert_eq!(schedule.start, this_minute);
        assert_eq!(schedule.stop, None);
        assert!(schedule.last_start_fired_at.is_some(), "{schedule:?}");
        assert_eq!(schedule.last_stop_fired_at, None);
        assert!(schedule.next_start.is_some());
        let in_force = Some(InForce {
            schedule: schedule.id,
            speed_limit: Some(4 * MIB),
            mode: None,
        });
        let heard = session
            .until(
                "the start to fire",
                |heard| matches!(heard, Heard::ScheduleFired(fired) if fired.what == FiredWhat::Start),
            )
            .await;
        assert!(
            heard
                .iter()
                .any(|heard| matches!(heard, Heard::ScheduleAdded(added) if added.id == schedule.id)),
            "{heard:?}"
        );
        assert!(
            heard
                .iter()
                .any(|heard| matches!(heard, Heard::Settings(settings) if settings.in_force == in_force)),
            "{heard:?}"
        );
        let Some(Heard::ScheduleFired(fired)) = heard.last() else {
            panic!("{heard:?}");
        };
        assert_eq!(fired.in_force, in_force);
        assert_eq!(fired.on_complete, None);
        // In force beside the settings, which say what the user set: no limit.
        assert_eq!(limit_in_force(&session).await, Some(4 * MIB));
        let settings = settings_of(&session).await;
        assert_eq!(settings.in_force, in_force);
        assert_eq!(settings.engine.unwrap().speed_limit, None);
        (schedule, first, second)
    });
    host.shutdown();

    // Started again inside the window: the hold is in force again, from the record, and the
    // downloads go on. When they are done the window has ended: the hold goes, and the
    // schedule says what it does then, which is the shell's to do.
    let host = lab.start();
    run(async {
        let mut session = Session::connect(&host, &["queues", "downloads", "settings"]).await;
        let in_force = Some(InForce {
            schedule: schedule.id,
            speed_limit: Some(4 * MIB),
            mode: None,
        });
        assert_eq!(settings_of(&session).await.in_force, in_force);
        assert_eq!(limit_in_force(&session).await, Some(4 * MIB));
        let listed: SchedulesResult = session.ok(method::SCHEDULES_LIST, json!({})).await;
        assert_eq!(listed.schedules.len(), 1);
        assert_eq!(
            listed.schedules[0].last_start_fired_at,
            schedule.last_start_fired_at
        );
        let heard = session
            .until(
                "the window to end",
                |heard| matches!(heard, Heard::ScheduleFired(fired) if fired.what == FiredWhat::Completed),
            )
            .await;
        for id in [first.id, second.id] {
            assert!(
                heard.iter().any(|heard| heard.says(id, DownloadState::Completed)),
                "{heard:?}"
            );
        }
        let Some(Heard::ScheduleFired(fired)) = heard.last() else {
            panic!("{heard:?}");
        };
        assert_eq!(
            *fired,
            ScheduleFired {
                id: schedule.id,
                what: FiredWhat::Completed,
                in_force: None,
                on_complete: Some(OnComplete::QuitApp),
            }
        );
        assert_eq!(limit_in_force(&session).await, None);
        assert_eq!(settings_of(&session).await.in_force, None);
        let listed: SchedulesResult = session.ok(method::SCHEDULES_LIST, json!({})).await;
        assert!(listed.schedules[0].last_stop_fired_at.is_some());
        assert_file_is(&lab.downloads().join("first.bin"), content);
        assert_file_is(&lab.downloads().join("second.bin"), content);

        // Changed, and gone, with a word to everybody who follows the queues.
        let changed: Schedule = session
            .ok(
                method::SCHEDULES_UPDATE,
                json!({ "id": schedule.id, "name": "Was until done", "enabled": false }),
            )
            .await;
        assert_eq!(
            (changed.name.as_str(), changed.enabled, changed.next_start),
            ("Was until done", false, None)
        );
        session
            .until(
                "the change to be told",
                |heard| matches!(heard, Heard::ScheduleUpdated(updated) if updated.name == "Was until done"),
            )
            .await;
        let _: ipc_protocol::Nothing = session
            .ok(method::SCHEDULES_DELETE, json!({ "id": schedule.id }))
            .await;
        session
            .until(
                "the removal to be told",
                |heard| matches!(heard, Heard::ScheduleRemoved(removed) if removed.id == schedule.id),
            )
            .await;
        let gone = session
            .refused(method::SCHEDULES_DELETE, json!({ "id": schedule.id }))
            .await;
        assert_eq!(gone.code, ErrorCode::NotFound);
    });
    host.shutdown();
}

/// The categories through the front door (Phase 6, subphase 6E): the six that come with the
/// program, and one of the user's with a folder, a rule for the name and a policy; a download
/// sorted by the ending of its address, by the name the request gives it, by the category the
/// request names, and by nothing; what the category gives a download where the request says
/// nothing; a change of category with and without bytes on the disk; the category of a probe;
/// a list by category; a category removed; and what is refused.
#[test]
fn a_download_is_sorted_into_its_category_when_it_is_added_and_takes_what_the_category_gives() {
    let content = Content::new(9811, 8 * KIB);
    let files = server(content);
    let lab = Lab::new();
    let host = lab.start();
    let elsewhere = lab.other_folder();

    run(async {
        let mut session = Session::connect(&host, &["queues", "downloads"]).await;
        // The six that come with the program, in their order, none with a folder.
        let listed: CategoriesResult = session.ok(method::CATEGORIES_LIST, json!({})).await;
        let names: Vec<&str> = listed
            .categories
            .iter()
            .map(|category| category.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["Documents", "Video", "Audio", "Images", "Archives", "Programs"]
        );
        assert!(
            listed
                .categories
                .iter()
                .all(|category| category.is_builtin && category.folder.is_none())
        );
        let video = listed.categories[1].clone();
        let images = listed.categories[3].clone();
        assert!(video.extensions.iter().any(|ending| ending == "mp4"));
        assert_eq!(video.mime_prefixes, ["video/"]);
        // One that came with the program stays.
        let kept = session
            .refused(method::CATEGORIES_DELETE, json!({ "id": video.id }))
            .await;
        assert_eq!(kept.code, ErrorCode::Conflict);
        // An ending belongs to one category.
        let taken = session
            .refused(
                method::CATEGORIES_CREATE,
                json!({ "name": "Films", "extensions": ["mp4"] }),
            )
            .await;
        assert_eq!(taken.code, ErrorCode::Conflict);
        assert!(taken.message.contains("Video"), "{taken:?}");
        // A category of the user's, with a folder, a rule and a policy; everybody who follows
        // the queues hears of it.
        let bins: Category = session
            .ok(
                method::CATEGORIES_CREATE,
                json!({
                    "name": "Binaries",
                    "folder": elsewhere.to_str().unwrap(),
                    "extensions": ["bin"],
                    "name_rule": "{date}-{host}-{stem}.{ext}",
                    "conflict_policy": "rename"
                }),
            )
            .await;
        assert_eq!((bins.id, bins.is_builtin, bins.sort_order), (7, false, 7));
        assert_eq!(bins.folder.as_deref(), elsewhere.to_str());
        session
            .until(
                "the category to be told",
                |heard| matches!(heard, Heard::CategoryAdded(added) if added.id == bins.id),
            )
            .await;

        // Downloads that name no folder go where their category says, else where the settings
        // say.
        let _: Settings = session
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let film: DownloadSummary = session
            .ok(method::DOWNLOADS_ADD, json!({ "url": files.url("/film.mp4") }))
            .await;
        assert_eq!(
            (film.category, film.folder.as_str()),
            (Some(video.id), lab.folder().as_str())
        );
        let binary: DownloadSummary = session
            .ok(method::DOWNLOADS_ADD, json!({ "url": files.url("/tool.bin") }))
            .await;
        assert_eq!(binary.category, Some(bins.id));
        assert_eq!(binary.folder.as_str(), elsewhere.to_str().unwrap());
        // The name the rule makes: the day, the host, the stem and the ending.
        let today = jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string();
        let by_rule = format!("{today}-127.0.0.1-tool.bin");
        assert_eq!(binary.file_name.as_deref(), Some(by_rule.as_str()));
        // By the name the request gives it, before the address; a name the request gives is
        // kept as it is, whatever the rule says.
        let named: DownloadSummary = session
            .ok(
                method::DOWNLOADS_ADD,
                json!({ "url": files.url("/data"), "options": { "file_name": "picture.PNG" } }),
            )
            .await;
        assert_eq!(named.category, Some(images.id));
        assert_eq!(named.file_name.as_deref(), Some("picture.PNG"));
        // By the category the request names, whatever the ending says.
        let chosen: DownloadSummary = session
            .ok(
                method::DOWNLOADS_ADD,
                json!({ "url": files.url("/clip.mp4"), "options": { "category": bins.id, "start_paused": true } }),
            )
            .await;
        assert_eq!(chosen.category, Some(bins.id));
        assert_eq!(chosen.folder.as_str(), elsewhere.to_str().unwrap());
        assert_eq!(
            chosen.file_name.as_deref(),
            Some(format!("{today}-127.0.0.1-clip.mp4").as_str())
        );
        // By nothing: no ending the categories name, and no category.
        let plain: DownloadSummary = session
            .ok(method::DOWNLOADS_ADD, json!({ "url": files.url("/README") }))
            .await;
        assert_eq!(plain.category, None);
        assert_eq!(plain.folder.as_str(), lab.folder().as_str());
        // A category that is not there refuses the request.
        let no_such = session
            .refused(
                method::DOWNLOADS_ADD,
                json!({ "url": files.url("/other.bin"), "options": { "category": 99 } }),
            )
            .await;
        assert_eq!(no_such.code, ErrorCode::NotFound);

        session
            .until_all(
                &[film.id, binary.id, named.id, plain.id],
                DownloadState::Completed,
            )
            .await;
        assert_file_is(&lab.downloads().join("film.mp4"), content);
        assert_file_is(&elsewhere.join(&by_rule), content);
        assert_file_is(&lab.downloads().join("picture.PNG"), content);
        assert_file_is(&lab.downloads().join("README"), content);

        // The probe says the category the file would be sorted into: by the ending of the
        // name it would get, else by the kind the server states.
        let probed: ProbeResult = session
            .ok(method::DOWNLOADS_PROBE, json!({ "url": files.url("/song.flac") }))
            .await;
        assert_eq!(probed.category, Some(listed.categories[2].id));
        // A list by category holds the downloads of that category and no other.
        let of_bins: ListResult = session
            .ok(
                method::DOWNLOADS_LIST,
                json!({ "length": 10, "category": bins.id }),
            )
            .await;
        let ids: Vec<u64> = of_bins.rows.iter().map(|row| row.id).collect();
        assert_eq!(ids, [binary.id, chosen.id]);

        // A change of category: the folder of the new category follows while nothing of the
        // file is on the disk, and stays where bytes are; a category taken away leaves the
        // folder as it is.
        let moved: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": chosen.id, "category": video.id }),
            )
            .await;
        assert_eq!(moved.category, Some(video.id));
        // Video has no folder: the folder stays.
        assert_eq!(moved.folder, chosen.folder);
        let back: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": plain.id, "category": bins.id }),
            )
            .await;
        // Complete, with its file on the disk: the category changes, the folder does not.
        assert_eq!(back.category, Some(bins.id));
        assert_eq!(back.folder.as_str(), lab.folder().as_str());
        let fresh: DownloadSummary = session
            .ok(
                method::DOWNLOADS_ADD,
                json!({ "url": files.url("/later.txt"), "options": { "start_paused": true } }),
            )
            .await;
        assert_eq!(fresh.category, Some(listed.categories[0].id));
        let into_bins: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": fresh.id, "category": bins.id }),
            )
            .await;
        // Nothing on the disk: the folder follows.
        assert_eq!(into_bins.category, Some(bins.id));
        assert_eq!(into_bins.folder.as_str(), elsewhere.to_str().unwrap());
        let of_none: DownloadSummary = session
            .ok(
                method::DOWNLOADS_UPDATE,
                json!({ "id": fresh.id, "clear": ["category"] }),
            )
            .await;
        assert_eq!(of_none.category, None);
        assert_eq!(of_none.folder.as_str(), elsewhere.to_str().unwrap());

        // The category changed and removed: its downloads are of none from then on, their
        // folders and files as they are.
        let renamed: Category = session
            .ok(
                method::CATEGORIES_UPDATE,
                json!({ "id": bins.id, "name": "Tools", "clear": ["name_rule"] }),
            )
            .await;
        assert_eq!((renamed.name.as_str(), renamed.name_rule), ("Tools", None));
        let _: ipc_protocol::Nothing = session
            .ok(method::CATEGORIES_DELETE, json!({ "id": bins.id }))
            .await;
        session
            .until(
                "the removal to be told",
                |heard| matches!(heard, Heard::CategoryRemoved(removed) if removed.id == bins.id),
            )
            .await;
        let after = session.list().await;
        let of_binary = after.iter().find(|row| row.id == binary.id).unwrap();
        assert_eq!(of_binary.category, None);
        assert_eq!(of_binary.folder.as_str(), elsewhere.to_str().unwrap());
        assert_file_is(&elsewhere.join(&by_rule), content);
        assert!(after.iter().all(|row| row.category != Some(bins.id)));
        let listed: CategoriesResult = session.ok(method::CATEGORIES_LIST, json!({})).await;
        assert_eq!(listed.categories.len(), 6);
    });
    host.shutdown();

    // After a restart the six are still six, and nothing is put on record twice.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        let listed: CategoriesResult = session.ok(method::CATEGORIES_LIST, json!({})).await;
        assert_eq!(listed.categories.len(), 6);
        assert!(listed.categories.iter().all(|category| category.is_builtin));
    });
    host.shutdown();
}

// ---------------------------------------------------------------------------------------------
// A capture of the browser's is answered by the engine's own first request (Phase 7, subphase
// 7F; docs/roadmap.md, D126, point 11, and D127; docs/api.md, section 1.19)
// ---------------------------------------------------------------------------------------------

impl Lab {
    /// A host for the captures of these tests: its engine takes the loopback address of the
    /// tests' server for a host of the public network, since a download a browser hands over
    /// is let through to the local network only on the user's word.
    fn start_for_captures(&self) -> ServiceHost {
        ServiceHost::start(self.config().with_public_loopback()).unwrap()
    }

    /// As [`Lab::start_for_captures`], with the key of the stored secrets kept by `keeper`.
    fn start_with_captures(&self, keeper: Arc<dyn KeyKeeper>) -> ServiceHost {
        let mut config = self.config().with_public_loopback();
        config.keeper = keeper;
        ServiceHost::start(config).unwrap()
    }

    /// Every partial file anywhere in the folders of this test: beside a destination, or in
    /// the application's own folder for them.
    fn partial_files(&self) -> Vec<PathBuf> {
        fn partial_in(folder: &Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    partial_in(&path, found);
                } else if path.extension().is_some_and(|extension| {
                    extension == download_engine::PARTIAL_EXTENSION.trim_start_matches('.')
                }) {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        partial_in(self.folder.path(), &mut found);
        found
    }
}

impl Session {
    /// Waits until as many downloads are on record as `count` says.
    async fn until_on_record(&self, what: &str, count: usize) {
        let deadline = Instant::now() + PATIENCE;
        while self.list().await.len() != count {
            assert!(Instant::now() < deadline, "waited in vain for {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// A client that came in as the browser's bridge does, with the role `browser`.
struct Bridge {
    client: InProcessClient,
    asked: Cell<u64>,
}

impl Bridge {
    async fn connect(host: &ServiceHost) -> Self {
        let bridge = Self {
            client: host.connect(),
            asked: Cell::new(0),
        };
        let hello = bridge
            .call(
                method::ENGINE_HELLO,
                json!({ "protocols": [1], "client": { "role": "browser", "name": "test", "version": "0" } }),
            )
            .await;
        assert!(hello.ok, "{hello:?}");
        bridge
    }

    async fn call(&self, method_name: &str, params: Value) -> ResponseEnvelope {
        let id = self.asked.get() + 1;
        self.asked.set(id);
        tokio::time::timeout(
            PATIENCE,
            self.client.request(RequestEnvelope::new(id, method_name, params)),
        )
        .await
        .unwrap_or_else(|_| panic!("{method_name} was not answered"))
    }

    /// Hands over one download as Edge would, and says what the engine answered and after how
    /// long.
    async fn capture(&self, item: Value) -> (CaptureResult, Duration) {
        let asked = Instant::now();
        let response = self
            .call(method::BRIDGE_CAPTURE, json!({ "browser": "edge", "item": item }))
            .await;
        let took = asked.elapsed();
        assert!(response.ok, "{response:?}");
        (serde_json::from_value(response.result.unwrap()).unwrap(), took)
    }
}

/// A download as the browser describes it: an archive of `size` bytes named `archive.zip`.
fn an_archive(url: &str, size: u64) -> Value {
    json!({
        "url": url, "filename": "archive.zip", "mime": "application/zip", "size": size, "incognito": false
    })
}

/// The longest a capture may take to be answered, with what a machine that is busy adds to the
/// engine's own wait of 1,050 ms: still within the 1,500 ms the extension waits.
const CAPTURE_ANSWERED_WITHIN: Duration = Duration::from_millis(1_450);

#[test]
fn a_capture_is_taken_once_the_engines_own_first_request_shows_the_file_and_is_told_of_only_then() {
    let content = Content::new(9701, 3 * SPAN + 11);
    let server = slow_server(content);
    let lab = Lab::new();
    let host = lab.start_for_captures();

    run(async {
        let mut ui = Session::connect(&host, &["downloads", "progress"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;
        let url = server.url("/files/archive.zip");
        let mut item = an_archive(&url, content.len());
        item["referrer"] = json!(server.url("/files/"));

        let (taken, took) = bridge.capture(item.clone()).await;
        assert!(taken.accepted, "{taken:?}");
        assert_eq!((taken.reason, taken.message), (None, None));
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
        let id = taken.download_id.unwrap();

        // The first thing anybody hears of the download is that it is there, and by then its
        // server has answered: it is past its place in the line, with the name the browser
        // determined and the browser on its record.
        let first = ui.hear_within(PATIENCE).await.unwrap();
        let Heard::Added(row) = &first else {
            panic!("the first thing heard was {first:?}");
        };
        assert_eq!(row.id, id);
        assert_ne!(row.state, DownloadState::Queued);
        assert_eq!(row.file_name.as_deref(), Some("archive.zip"));
        assert_eq!(row.folder, lab.folder());
        assert_eq!(
            row.origin,
            Some(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: None,
            })
        );
        // From there on it is a download as any other: to its end, and the file is the server's.
        ui.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("archive.zip"), content);
        assert_eq!(lab.files(), ["archive.zip"]);
        assert_eq!(lab.partial_files(), Vec::<PathBuf>::new());
        let detail = ui.get(id).await;
        assert_eq!(detail.referrer.as_deref(), Some(server.url("/files/").as_str()));

        // The first request was the transfer's own, and no request stood beside it: the file was
        // asked for in its pieces, each once, the first of them from the first byte, and what
        // the server states of a piece is the whole, which is what was held against the
        // browser's size.
        let requests = requests_for(&server, "/files/archive.zip");
        assert_eq!(requests.len(), 4, "{requests:#?}");
        assert!(requests.iter().all(|request| request.method == "GET"));
        assert_eq!(requests[0].range(), Some((0, Some(SPAN - 1))));
        assert!(server.account(content.len()).served_exactly_once);

        // The same address again is on record, and named, without a word to its server.
        let (again, _) = bridge.capture(item).await;
        assert_eq!(
            (again.accepted, again.reason, again.download_id),
            (false, Some(CaptureRefusal::AlreadyOnRecord), Some(id))
        );
        assert_eq!(requests_for(&server, "/files/archive.zip").len(), 4);
    });
    host.shutdown();
}

// Values that exist nowhere but in these tests, so that finding one anywhere says where it went.
const SESSION_COOKIE: &str = "canary-cookie-7a1e";
const OTHER_COOKIE: &str = "canary-other-cookie-90b3";
const SESSION_AGENT: &str = "Canary/159.0 (a browser; agent-2c5d)";

/// A server that has `content` under `/private/` for whoever sends the cookie `sid` with
/// `cookie`, that cookie alone, and the user agent `agent`, and turns everybody else away. It
/// sends [`SLOW`] bytes a second on each connection.
fn signed_in_server(content: Content, cookie: &str, agent: &str) -> TestServer {
    let file = FileResource::new(content);
    let wanted = format!("sid={cookie}");
    let agent = agent.to_owned();
    TestServer::start_with(
        Options::new().limits(Limits::none().per_connection(SLOW)),
        move |request| {
            if !request.path().starts_with("/private/") {
                return file.respond(request);
            }
            if request.header("cookie") != Some(wanted.as_str())
                || request.header("user-agent") != Some(agent.as_str())
            {
                return Reply::empty(403);
            }
            file.respond(request)
        },
    )
}

/// The browser's session as the extension sends it with a capture of the tests' server: the
/// cookie the private file needs, and three that no request of the download may carry: one of
/// another path, one for HTTPS alone, and one of another host.
fn the_browsers_session(item: &mut Value) {
    item["cookies"] = json!([
        { "name": "sid", "value": SESSION_COOKIE, "domain": "127.0.0.1", "host_only": true, "path": "/", "secure": false },
        { "name": "elsewhere", "value": OTHER_COOKIE, "domain": "127.0.0.1", "host_only": true, "path": "/elsewhere", "secure": false },
        { "name": "tls_only", "value": OTHER_COOKIE, "domain": "127.0.0.1", "host_only": true, "path": "/", "secure": true },
        { "name": "other_host", "value": OTHER_COOKIE, "domain": "files.example", "host_only": false, "path": "/", "secure": false },
    ]);
    item["user_agent"] = json!(SESSION_AGENT);
}

/// A session as it is stored: the number of its download, its user agent, and its cookies as
/// name and value.
type StoredSession = (u64, Option<String>, Vec<(String, String)>);

/// What is stored of the browsers' sessions in the database of `lab`, opened under `key` as the
/// next run of the engine opens it: each with the number of its download, its user agent and
/// its cookies as name and value, in the order of the numbers. The host of the lab has ended.
fn sessions_stored_under(lab: &Lab, key: &[u8; SecretKey::LENGTH]) -> Vec<StoredSession> {
    run(async {
        let database = storage::Database::open(&lab.paths().database_file()).unwrap();
        database.use_key(&SecretKey::from_bytes(key).unwrap()).unwrap();
        let found = database.open_download_secrets().await.unwrap();
        assert!(found.removed.is_empty(), "{:?} did not open", found.removed);
        let stored = found
            .opened
            .iter()
            .filter_map(|(id, secret)| {
                secret.session.as_ref().map(|session| {
                    (
                        u64::try_from(*id).unwrap(),
                        session.user_agent.clone(),
                        session
                            .cookies
                            .iter()
                            .map(|cookie| (cookie.name.clone(), cookie.value.clone()))
                            .collect(),
                    )
                })
            })
            .collect();
        database.close();
        stored
    })
}

/// The browser's session (Phase 8, subphase 8B; docs/phase-8-plan.md, section 4.2): a capture
/// that brings the browser's cookies and user agent is a download that asks its server with
/// them, cookie by cookie as the address matches them, through a restart of the engine, which
/// finds them sealed with the download; and they go with the write that says the download is
/// complete. Nothing of them is on the disk, in the log or in anything a client is told, as a
/// user and a password are nowhere (checks 2 and 4 of Phase 5A, again).
#[test]
fn a_capture_with_the_browsers_session_asks_with_it_through_a_restart_and_lets_go_of_it_at_the_end() {
    Log::of_this_program();
    let content = Content::new(9711, 64 * SPAN);
    let server = signed_in_server(content, SESSION_COOKIE, SESSION_AGENT);
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let secrets = vec![
        SESSION_COOKIE.to_owned(),
        OTHER_COOKIE.to_owned(),
        SESSION_AGENT.to_owned(),
    ];

    // The first run: the capture, taken on the server's first answer, which it gives to the
    // session alone; and the engine ends in the middle of the download.
    let host = lab.start_with_captures(keeper.clone());
    let (id, said_in_the_first_run) = run(async {
        let mut ui = Session::connect(&host, &["downloads"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        assert_eq!(credentials_kept(&ui).await, Some(true));
        assert_eq!(keeper.taken(), 0);
        let bridge = Bridge::connect(&host).await;
        let url = server.url("/private/archive.zip");
        let mut item = an_archive(&url, content.len());
        the_browsers_session(&mut item);

        let (taken, took) = bridge.capture(item).await;
        assert!(taken.accepted, "{taken:?}");
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
        let id = taken.download_id.unwrap();
        // The session was sealed with the download, under a key made for it.
        assert_eq!(keeper.taken(), 1);

        // What is told of the download says that it goes with the browser's session, and no
        // more: not what the session is.
        let first = ui.hear_within(PATIENCE).await.unwrap();
        let Heard::Added(row) = &first else {
            panic!("the first thing heard was {first:?}");
        };
        assert_eq!(row.id, id);
        assert_eq!(
            row.origin,
            Some(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: Some(true),
            })
        );
        let detail = ui.get(id).await;
        assert_eq!(detail.download.origin, row.origin);
        // No user and no password are stored for it, and the record does not say more.
        assert!(!detail.credentials_stored);
        let listed = ui.list().await;
        assert_eq!(
            listed.iter().find(|row| row.id == id).and_then(|row| row.origin),
            row.origin
        );

        // The capture was taken on the server's first answer: the download is at work already.
        assert_eq!(row.state, DownloadState::Downloading);
        eventually("a part of the file", || server.bytes_served() >= 4 * SPAN).await;
        // Every request so far carried the cookie the file needs, that one alone, and the
        // browser's user agent.
        let requests = requests_for(&server, "/private/archive.zip");
        assert!(!requests.is_empty());
        for request in &requests {
            assert_eq!(
                request.header("cookie"),
                Some(format!("sid={SESSION_COOKIE}").as_str())
            );
            assert_eq!(request.header("user-agent"), Some(SESSION_AGENT));
        }
        // While the engine is at work, with the log of the database beside it: the address of
        // the download is there to be found, and nothing of the session is.
        assert!(lab.write_ahead_log() > 0);
        assert!(lab.the_database_or_its_log_holds("/private/archive.zip"));
        for secret in &secrets {
            assert!(
                !lab.the_database_or_its_log_holds(secret),
                "{secret} is in the database"
            );
        }
        (id, ui.given())
    });
    host.shutdown();
    let key = keeper.key().unwrap();
    assert!(!lab.downloads().join("archive.zip").exists());
    let asked_in_the_first_run = requests_for(&server, "/private/archive.zip").len();
    // What is stored opens under the key that is kept, as what was given: the four cookies and
    // the user agent, with no user and no password beside them.
    assert_eq!(
        sessions_stored_under(&lab, &key),
        [(
            id,
            Some(SESSION_AGENT.to_owned()),
            vec![
                ("sid".to_owned(), SESSION_COOKIE.to_owned()),
                ("elsewhere".to_owned(), OTHER_COOKIE.to_owned()),
                ("tls_only".to_owned(), OTHER_COOKIE.to_owned()),
                ("other_host".to_owned(), OTHER_COOKIE.to_owned()),
            ]
        )]
    );
    assert_eq!(stored_under(&lab, &key), [(id, String::new(), String::new())]);
    assert_they_are_nowhere(&lab, &[said_in_the_first_run], &secrets, &[key]);

    // The second run, of an engine that is given the key as it was kept: the download that was
    // at work is taken up by itself and asks with the session as it was sealed.
    let host = lab.start_with_captures(keeper.clone());
    let said_in_the_second_run = run(async {
        let ui = Session::connect(&host, &["downloads"]).await;
        let at_work = comes_to(&ui, id, DownloadState::Downloading).await;
        assert_eq!(
            at_work.origin,
            Some(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: Some(true),
            })
        );
        comes_to(&ui, id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("archive.zip"), content);
        let requests = requests_for(&server, "/private/archive.zip");
        assert!(requests.len() > asked_in_the_first_run);
        for request in &requests {
            assert_eq!(
                request.header("cookie"),
                Some(format!("sid={SESSION_COOKIE}").as_str())
            );
            assert_eq!(request.header("user-agent"), Some(SESSION_AGENT));
        }
        // Nothing will be asked for the download again: the session went with the write that
        // says it is complete, and the row no longer says it goes with one.
        let detail = ui.get(id).await;
        assert!(!detail.credentials_stored);
        assert_eq!(
            detail.download.origin,
            Some(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: None,
            })
        );
        assert_eq!(keeper.taken(), 1);
        ui.given()
    });
    host.shutdown();
    assert_eq!(keeper.key(), Some(key));
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
    assert_they_are_nowhere(&lab, &[said_in_the_second_run], &secrets, &[key]);
}

/// Row "Paths" of `security.md` §14 (Phase 11, subphase 11F): traversal through a destination
/// the interface hands over, and a path beyond the system's limit, on the system the test runs
/// on. A folder is taken as an absolute path and as nothing else: one that is relative, one
/// that would climb, one of a drive without a root, one rooted without a drive, one with a
/// component beyond the 255 bytes every system allows, and paths beyond the limit of the
/// system (five thousand characters, beyond the 4,096 of Linux and the 1,024 of macOS; thirty-
/// two thousand, at the 32,767 of Windows) are refused as paths before anything is on record,
/// since the folder has to be there and the system cannot read it; one beyond the protocol's
/// own limit of 32 KiB, and an empty one, are refused by the protocol before the path is
/// looked at. The engine answers as before. A name is taken as its last component and nothing
/// more: every way of writing a folder into it, a drive, a share, a name Windows reserves, and
/// a name of the 255 bytes a file may have, ends as one file inside the folder; one of which no
/// name is left, and one beyond 255 bytes, are refused; and nothing is written above or beside
/// the folder. A link planted under the name, as a hard link on every system since a symbolic
/// one needs a right most Windows accounts lack, keeps the download off its target, whether
/// the policy renames the download or writes the name over.
#[test]
fn a_destination_the_interface_hands_over_is_an_absolute_folder_and_a_name_of_one_component_and_nothing_climbs()
 {
    let content = Content::new(9717, 3 * KIB);
    let server = server(content);
    let lab = Lab::new();
    let elsewhere = lab.other_folder().join("elsewhere.txt");
    std::fs::write(&elsewhere, b"must stay as it is").unwrap();
    let host = lab.start();
    // What lies around the downloads folder before anything is added: the lab's own folder,
    // and the folder above it, where a name that climbed twice would land. The latter is
    // shared with other tests, so only the names of this test are looked for there.
    let names_in = |folder: &Path| -> BTreeSet<String> {
        std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let around = lab.folder.path().to_path_buf();
    let above = around.parent().unwrap().to_path_buf();
    let around_before = names_in(&around);
    let expected = run(async {
        let mut ui = Session::connect(&host, &["downloads"]).await;

        // Folders that are no absolute path, and paths beyond the system's limit: refused as
        // paths. The protocol's own limits come first: an empty folder, and one beyond 32 KiB.
        let piece = "abcdefghijklmnopqrstuvwxyz0123456789-abcdefghijklmnopqrstuvwxyz0123456789";
        let folder_of = |characters: usize| -> String {
            let mut folder = lab.downloads();
            while folder.as_os_str().len() + piece.len() < characters {
                folder.push(piece);
            }
            folder.to_str().unwrap().to_owned()
        };
        let long_component = lab.downloads().join("x".repeat(300));
        let folders: Vec<(String, ErrorCode, &str)> = vec![
            ("../elsewhere".to_owned(), ErrorCode::PathInvalid, "absolute path"),
            (
                "downloads/../../elsewhere".to_owned(),
                ErrorCode::PathInvalid,
                "absolute path",
            ),
            ("elsewhere".to_owned(), ErrorCode::PathInvalid, "absolute path"),
            ("C:elsewhere".to_owned(), ErrorCode::PathInvalid, "absolute path"),
            (r"\elsewhere".to_owned(), ErrorCode::PathInvalid, "absolute path"),
            ("~/elsewhere".to_owned(), ErrorCode::PathInvalid, "absolute path"),
            (
                long_component.to_str().unwrap().to_owned(),
                ErrorCode::PathInvalid,
                "the destination folder",
            ),
            (folder_of(5_000), ErrorCode::PathInvalid, "the destination folder"),
            (
                folder_of(32_000),
                ErrorCode::PathInvalid,
                "the destination folder",
            ),
            (String::new(), ErrorCode::BadRequest, "must not be empty"),
            (
                folder_of(40_000),
                ErrorCode::BadRequest,
                "must not be longer than 32768 bytes",
            ),
        ];
        for (folder, code, says) in &folders {
            let refused = ui
                .refused(
                    method::DOWNLOADS_ADD,
                    json!({ "url": server.url("/climb.bin"), "options": { "folder": folder, "file_name": "climb.bin" } }),
                )
                .await;
            assert_eq!(refused.code, *code, "{} characters: {refused:?}", folder.len());
            assert!(
                refused.message.contains(says),
                "{} characters: {}",
                folder.len(),
                refused.message
            );
        }
        assert!(ui.list().await.is_empty());
        assert!(requests_for(&server, "/climb.bin").is_empty());

        // Names that would climb, name a drive or a share, or are a system's own: taken as
        // their last component, as one file inside the folder.
        let longest_name = format!("{}.bin", "n".repeat(251));
        assert_eq!(longest_name.len(), 255);
        let climbing = [
            ("../../climb-a.bin", "climb-a.bin"),
            (r"..\..\climb-b.bin", "climb-b.bin"),
            ("/etc/climb-c.bin", "climb-c.bin"),
            (r"C:\climb-d.bin", "climb-d.bin"),
            (r"\\server\share\climb-e.bin", "climb-e.bin"),
            ("sub/dir/climb-f.bin", "climb-f.bin"),
            ("C:climb-g.bin", "climb-g.bin"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("COM1.tar.gz", "_COM1.tar.gz"),
            ("climb-i.bin.", "climb-i.bin"),
            (" climb-j.bin ", "climb-j.bin"),
            (longest_name.as_str(), longest_name.as_str()),
        ];
        let mut expected: BTreeSet<String> = BTreeSet::new();
        for (index, (written, becomes)) in climbing.into_iter().enumerate() {
            let added = ui
                .add(
                    &lab,
                    &server.url(&format!("/climbing-{index}.bin")),
                    json!({ "file_name": written }),
                )
                .await;
            ui.until_state(added.id, DownloadState::Completed).await;
            let row = ui.get(added.id).await;
            assert_eq!(row.download.file_name.as_deref(), Some(becomes), "{written:?}");
            assert_file_is(&lab.downloads().join(becomes), content);
            expected.insert(becomes.to_owned());
        }
        // Names of which nothing is left are refused as paths; one beyond the 255 bytes a
        // file may have, by the protocol.
        let beyond = format!("{}.bin", "n".repeat(296));
        for (index, (nothing_left, code)) in [
            ("..", ErrorCode::PathInvalid),
            ("...", ErrorCode::PathInvalid),
            (" . ", ErrorCode::PathInvalid),
            ("/", ErrorCode::PathInvalid),
            (r"\", ErrorCode::PathInvalid),
            ("C:", ErrorCode::PathInvalid),
            ("climb-h.bin/..", ErrorCode::PathInvalid),
            ("   ", ErrorCode::PathInvalid),
            (beyond.as_str(), ErrorCode::BadRequest),
        ]
        .into_iter()
        .enumerate()
        {
            let refused = ui
                .refused(
                    method::DOWNLOADS_ADD,
                    json!({ "url": server.url(&format!("/nothing-{index}.bin")), "options": { "folder": lab.folder(), "file_name": nothing_left } }),
                )
                .await;
            assert_eq!(refused.code, code, "{nothing_left:?}: {refused:?}");
        }

        // A link planted under the name: what it points to is left as it is, whether the
        // policy renames the download or writes the name over.
        for (planted, policy, becomes) in [
            ("planted-rename.bin", "rename", "planted-rename (1).bin"),
            ("planted-overwrite.bin", "overwrite", "planted-overwrite.bin"),
        ] {
            let link = lab.downloads().join(planted);
            std::fs::hard_link(&elsewhere, &link).unwrap();
            let added = ui
                .add(
                    &lab,
                    &server.url(&format!("/{planted}")),
                    json!({ "file_name": format!("../{planted}"), "conflict_policy": policy }),
                )
                .await;
            ui.until_state(added.id, DownloadState::Completed).await;
            assert_eq!(
                ui.get(added.id).await.download.file_name.as_deref(),
                Some(becomes),
                "{policy}"
            );
            assert_file_is(&lab.downloads().join(becomes), content);
            assert_eq!(
                std::fs::read(&elsewhere).unwrap(),
                b"must stay as it is",
                "{policy}"
            );
            expected.insert(becomes.to_owned());
            if policy == "rename" {
                // The planted link is untouched, and still the other name of the file.
                assert_eq!(std::fs::read(&link).unwrap(), b"must stay as it is");
                expected.insert(planted.to_owned());
            }
        }
        let files: BTreeSet<String> = lab.files().into_iter().collect();
        assert_eq!(files, expected);
        expected
    });
    host.shutdown();
    // Nothing was written above or beside the downloads folder.
    assert_eq!(names_in(&around), around_before);
    let mut looked_for: Vec<String> = expected.into_iter().collect();
    looked_for.extend(["climb.bin", "elsewhere"].map(str::to_owned));
    for name in &looked_for {
        assert!(!above.join(name).exists(), "{name} is above the folder");
    }
}

/// Row "Secrets" of `security.md` §14, in so many words (Phase 11, subphase 11F): the database
/// inspected for the cookies of a captured download. A capture that goes with the browser's
/// session completes in one run; while the engine runs, the database and its write-ahead log
/// hold no cookie and no user agent of the session; once it has ended, no sealed row is left
/// for the download, and nothing of the session is anywhere in the application's folders (the
/// database, its log, its snapshots, the lock, what else the engine wrote), in the program's
/// log or in anything the sessions were told, in the plain, in capitals, percent-encoded or in
/// base64; the key under which the session was sealed is nowhere either.
#[test]
fn the_cookies_of_a_captured_download_are_in_no_table_no_log_and_no_snapshot_once_it_has_completed() {
    Log::of_this_program();
    let content = Content::new(9713, 8 * SPAN);
    let server = signed_in_server(content, SESSION_COOKIE, SESSION_AGENT);
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let mut forms = Vec::new();
    for secret in [SESSION_COOKIE, OTHER_COOKIE, SESSION_AGENT] {
        forms.push(secret.to_owned());
        forms.push(secret.to_ascii_uppercase());
        forms.push(base64(secret.as_bytes()));
        let encoded = percent_encoded(secret);
        if encoded != secret {
            forms.push(encoded);
        }
    }
    let host = lab.start_with_captures(keeper.clone());
    let (id, said) = run(async {
        let ui = Session::connect(&host, &["downloads"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        assert_eq!(credentials_kept(&ui).await, Some(true));
        let bridge = Bridge::connect(&host).await;
        let url = server.url("/private/archive.zip");
        let mut item = an_archive(&url, content.len());
        the_browsers_session(&mut item);
        let (taken, _) = bridge.capture(item).await;
        assert!(taken.accepted, "{taken:?}");
        let id = taken.download_id.unwrap();
        assert_eq!(keeper.taken(), 1);
        comes_to(&ui, id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("archive.zip"), content);
        // The server was asked with the one cookie the file needs: the session was used, and
        // so is there to be found if it were anywhere.
        let requests = requests_for(&server, "/private/archive.zip");
        assert!(!requests.is_empty());
        for request in &requests {
            assert_eq!(
                request.header("cookie"),
                Some(format!("sid={SESSION_COOKIE}").as_str())
            );
        }
        // While the engine runs, with the database open and its log beside it: the address of
        // the download is in the records, and nothing of the session is, in any form.
        assert!(lab.the_database_or_its_log_holds("/private/archive.zip"));
        for form in &forms {
            assert!(
                !lab.the_database_or_its_log_holds(form),
                "{form} is in the database or its log while the engine runs"
            );
        }
        let detail = ui.get(id).await;
        assert!(!detail.credentials_stored);
        assert_eq!(
            detail.download.origin,
            Some(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: None,
            })
        );
        (id, ui.given())
    });
    host.shutdown();
    // After the run: no sealed row is left for the download in the table of the secrets, and
    // every file of the application's folders, the program's log and what was told are free
    // of every form of the session, and of the key.
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
    let key = keeper.key().unwrap();
    assert!(id > 0);
    assert_they_are_nowhere(&lab, &[said], &forms, &[key]);
}

/// `text` with every byte that is not a letter, a digit or one of `-._~` written as `%XX`, as
/// an address carries it.
fn percent_encoded(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// A session that does not fit the file: cookies for another host go to the download's host as
/// little as a password would, so the server turns the engine away and the browser keeps the
/// download, with nothing on record, on the disk or sealed; and a session larger than a sealed
/// row holds (docs/database.md, section 3.4) is refused before anything is on record, and the
/// browser keeps that download too.
#[test]
fn a_session_that_does_not_fit_leaves_the_download_with_the_browser_and_nothing_stays() {
    Log::of_this_program();
    let content = Content::new(9712, 2 * SPAN);
    let server = signed_in_server(content, SESSION_COOKIE, SESSION_AGENT);
    let lab = Lab::new();
    let keeper = Arc::new(MemoryKeeper::default());
    let host = lab.start_with_captures(keeper.clone());

    let said = run(async {
        let mut ui = Session::connect(&host, &["downloads", "progress"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;
        let url = server.url("/private/archive.zip");

        // The cookie of another host: the engine asks without it, and is turned away.
        let mut item = an_archive(&url, content.len());
        item["cookies"] = json!([
            { "name": "sid", "value": SESSION_COOKIE, "domain": "files.example", "host_only": true, "path": "/", "secure": false },
        ]);
        item["user_agent"] = json!(SESSION_AGENT);
        let (left, took) = bridge.capture(item).await;
        assert_eq!(
            (left.accepted, left.reason, left.download_id),
            (false, Some(CaptureRefusal::AddressRefused), None),
            "{left:?}"
        );
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
        let requests = requests_for(&server, "/private/archive.zip");
        assert_eq!(requests.len(), 1, "{requests:#?}");
        assert_eq!(requests[0].header("cookie"), None);
        assert_eq!(requests[0].header("user-agent"), Some(SESSION_AGENT));

        // Too large to seal: eighty cookies of a path as long as the words allow.
        let mut item = an_archive(&url, content.len());
        let long_path = format!("/{}", "p".repeat(1_000));
        let cookies: Vec<Value> = (0..80)
            .map(|number| {
                json!({ "name": format!("c{number}"), "value": OTHER_COOKIE, "domain": "127.0.0.1", "host_only": true, "path": long_path, "secure": false })
            })
            .collect();
        item["cookies"] = json!(cookies);
        let (refused, took) = bridge.capture(item).await;
        assert_eq!(
            (refused.accepted, refused.reason, refused.download_id),
            (false, Some(CaptureRefusal::AddressRefused), None),
            "{refused:?}"
        );
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
        let message = refused.message.unwrap_or_default();
        assert!(message.contains("larger than can be kept"), "{message}");
        assert_eq!(requests_for(&server, "/private/archive.zip").len(), 1);

        // Nothing on record, nothing on the disk, nobody told of a download that came.
        assert_eq!(ui.list().await, Vec::<DownloadSummary>::new());
        let counts: DownloadCounts = ui.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
        assert_eq!(counts.all, 0);
        assert_eq!(lab.files(), Vec::<String>::new());
        assert_eq!(lab.partial_files(), Vec::<PathBuf>::new());
        while let Some(heard) = ui.hear_within(Duration::from_millis(200)).await {
            assert!(!matches!(heard, Heard::Added(_)), "{heard:?}");
        }
        // One key was made, for the session of the first capture, which was sealed with its
        // download and went with it when the download was taken back; the second was never
        // sealed.
        assert_eq!(keeper.taken(), 1);
        ui.given()
    });
    host.shutdown();
    assert_eq!(sealed_secrets_left(&lab), Vec::<i64>::new());
    assert!(!lab.anything_on_the_disk_holds(SESSION_COOKIE));
    assert!(!lab.anything_on_the_disk_holds(OTHER_COOKIE));
    assert!(!lab.anything_on_the_disk_holds(SESSION_AGENT));
    let log = Log::of_this_program();
    for secret in [SESSION_COOKIE, OTHER_COOKIE, SESSION_AGENT] {
        assert!(log.lines_with(secret).is_empty(), "{secret} is in the log");
        assert!(!said.contains(secret), "{secret} was answered or told");
    }
}

#[test]
fn a_capture_is_left_to_the_browser_when_its_server_does_not_give_the_engine_the_file_and_nothing_stays() {
    let content = Content::new(9702, 2 * SPAN);
    let file = FileResource::new(content);
    let server = TestServer::start(move |request| match request.path() {
        // Behind a login the engine has no session for.
        "/login/archive.zip" => Reply::empty(401).with_header("WWW-Authenticate", "Basic realm=\"files\""),
        "/forbidden/archive.zip" => Reply::empty(403),
        "/gone/archive.zip" => Reply::empty(404),
        // Started by a form's POST in the browser: a GET is not allowed.
        "/posted/archive.zip" => Reply::empty(405).with_header("Allow", "POST"),
        // The page of a single sign-on, sent as if all were well; and the way there.
        "/sso/archive.zip" => Reply::web_page(200, "Sign in to go on"),
        "/moved/archive.zip" => Reply::redirect(302, "/sso/archive.zip"),
        _ => file.respond(request),
    });
    let lab = Lab::new();
    let host = lab.start_for_captures();

    run(async {
        let mut ui = Session::connect(&host, &["downloads", "progress"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;

        for (path, stated, says) in [
            ("/login/archive.zip", content.len(), "without a word of the user"),
            ("/forbidden/archive.zip", content.len(), "did not"),
            ("/gone/archive.zip", content.len(), "did not"),
            ("/posted/archive.zip", content.len(), "did not"),
            ("/sso/archive.zip", content.len(), "with a page"),
            ("/moved/archive.zip", content.len(), "with a page"),
            // The file itself, of another size than the browser was given.
            ("/other/archive.zip", content.len() + 1, "bytes"),
        ] {
            let (left, took) = bridge.capture(an_archive(&server.url(path), stated)).await;
            assert_eq!(
                (left.accepted, left.reason, left.download_id),
                (false, Some(CaptureRefusal::AddressRefused), None),
                "{path}: {left:?}"
            );
            let message = left.message.unwrap_or_default();
            assert!(message.contains(says), "{path}: {message}");
            assert!(took < CAPTURE_ANSWERED_WITHIN, "{path}: {took:?}");

            // Nothing of it stays: no record, no file and no partial file. Nobody was told that
            // a download came, nor a state or a number of it; the one word is that it is gone,
            // for whoever read the record while it was there.
            let heard = ui
                .until(&format!("the record of {path} to go"), |heard| {
                    matches!(heard, Heard::Removed(_))
                })
                .await;
            assert_eq!(heard.len(), 1, "{path}: {heard:#?}");
            assert!(ui.list().await.is_empty(), "{path}");
            assert_eq!(lab.files(), Vec::<String>::new(), "{path}");
            assert_eq!(lab.partial_files(), Vec::<PathBuf>::new(), "{path}");
            let heard = ui.hear_for(Duration::from_millis(150)).await;
            assert_eq!(heard, [], "{path}");
            let counts: DownloadCounts = ui.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
            assert_eq!(counts.all, 0, "{path}");
        }
        // Each address was asked once by the engine, as the first request of a transfer, and
        // never again: a capture that is left is not tried a second time. The page of the
        // sign-on was asked for once for itself and once at the end of the way there.
        for (path, asked) in [
            ("/login/archive.zip", 1),
            ("/forbidden/archive.zip", 1),
            ("/gone/archive.zip", 1),
            ("/posted/archive.zip", 1),
            ("/moved/archive.zip", 1),
            ("/sso/archive.zip", 2),
        ] {
            assert_eq!(requests_for(&server, path).len(), asked, "{path}");
        }
    });
    host.shutdown();

    // After a restart there is still nothing: what was left to the browser is nowhere on record.
    let host = lab.start();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert!(session.list().await.is_empty());
    });
    host.shutdown();
}

#[test]
fn a_capture_whose_server_is_slower_than_the_wait_is_left_to_the_browser_in_time_and_taken_back() {
    let content = Content::new(9703, 2 * SPAN);
    let file = FileResource::new(content);
    // The head of the answer comes after three seconds: long after the browser has gone on.
    let server = TestServer::start(move |request| file.respond(request).delayed(Duration::from_secs(3)));
    let lab = Lab::new();
    let host = lab.start_for_captures();

    run(async {
        let mut ui = Session::connect(&host, &["downloads", "progress"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;

        // While the capture waits, its download is on record, and a list that is read then
        // leaves it out, as a look at it does: nobody has been told of it, and it may be gone
        // a moment later.
        let other = Session::connect(&host, &[]).await;
        let ((left, took), meanwhile) = tokio::join!(
            bridge.capture(an_archive(&server.url("/slow/archive.zip"), content.len())),
            async {
                eventually("the engine to ask the server", || {
                    !requests_for(&server, "/slow/archive.zip").is_empty()
                })
                .await;
                let counts: DownloadCounts = other.ok(method::DOWNLOADS_COUNTS, Value::Null).await;
                let list: ListResult = other.ok(method::DOWNLOADS_LIST, json!({ "length": 50 })).await;
                let looked = other.refused(method::DOWNLOADS_GET, json!({ "id": 1 })).await;
                (counts.all, list.rows.len(), list.matching, looked.code)
            }
        );
        assert_eq!(meanwhile, (1, 0, 0, ErrorCode::NotFound));
        assert_eq!(
            (left.accepted, left.reason),
            (false, Some(CaptureRefusal::AddressRefused))
        );
        let message = left.message.unwrap_or_default();
        assert!(
            message.contains("did not answer the engine within 1050 ms"),
            "{message}"
        );
        // Not before the wait, and in time for a browser that waits 1,500 ms.
        assert!(took >= Duration::from_millis(1_000), "{took:?}");
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");

        // The download is stopped under its request and taken off the record; the answer that
        // comes later is nobody's. The one word anybody hears is that it is gone.
        ui.until_on_record("the record to go", 0).await;
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        assert!(ui.list().await.is_empty());
        assert_eq!(lab.files(), Vec::<String>::new());
        assert_eq!(lab.partial_files(), Vec::<PathBuf>::new());
        let told = ui.told_so_far();
        assert!(matches!(told.as_slice(), [Heard::Removed(_)]), "{told:#?}");
        assert_eq!(requests_for(&server, "/slow/archive.zip").len(), 1);
    });
    host.shutdown();
}

#[test]
fn a_capture_that_finds_no_place_free_is_left_to_the_browser_and_one_whose_name_is_taken_takes_the_next() {
    let content = Content::new(9704, 3 * SPAN);
    let file = FileResource::new(content);
    // A span a second for all connections together: a download holds its place for seconds,
    // while the head of every answer comes at once.
    let server = TestServer::start_with(
        Options::new().limits(Limits::none().in_total(SPAN)),
        move |request| file.respond(request),
    );
    let lab = Lab::new();
    let host = lab.start_for_captures();

    run(async {
        let mut ui = Session::connect(&host, &["downloads"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder(), "max_active_downloads": 1 } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;

        // One download is at work, and the settings allow one.
        let typed = ui.add(&lab, &server.url("/typed/first.bin"), json!({})).await;
        ui.until_state(typed.id, DownloadState::Downloading).await;
        let (left, took) = bridge
            .capture(an_archive(&server.url("/busy/archive.zip"), content.len()))
            .await;
        assert_eq!(
            (left.accepted, left.reason),
            (false, Some(CaptureRefusal::AddressRefused))
        );
        let message = left.message.unwrap_or_default();
        assert!(message.contains("no place was free"), "{message}");
        assert!(
            took >= Duration::from_millis(1_000) && took < CAPTURE_ANSWERED_WITHIN,
            "{took:?}"
        );
        // Its server was never asked, and nothing of it is on record.
        ui.until_on_record("the record of the capture to go", 1).await;
        assert_eq!(requests_for(&server, "/busy/archive.zip"), []);
        ui.until_state(typed.id, DownloadState::Completed).await;
        assert_eq!(lab.files(), ["first.bin"]);

        // A place is free again. A file named as the capture's is there already: the capture
        // takes the next free name, as the browser would have, and asks nobody.
        std::fs::write(lab.downloads().join("archive.zip"), b"the user's own").unwrap();
        let (taken, _) = bridge
            .capture(an_archive(&server.url("/free/archive.zip"), content.len()))
            .await;
        assert!(taken.accepted, "{taken:?}");
        let id = taken.download_id.unwrap();
        let heard = ui.until_state(id, DownloadState::Completed).await;
        assert!(
            heard.iter().all(|heard| !matches!(heard, Heard::Attention(_))),
            "{heard:#?}"
        );
        let row = last_row(&heard);
        let name = row.file_name.unwrap();
        assert_ne!(name, "archive.zip");
        assert_file_is(&lab.downloads().join(&name), content);
        assert_eq!(
            std::fs::read(lab.downloads().join("archive.zip")).unwrap(),
            b"the user's own"
        );
    });
    host.shutdown();
}

/// The rule of the user for the local network (docs/roadmap.md, D127): an engine as the
/// programs are built, for which the tests' server is on the machine itself.
#[test]
fn a_capture_from_the_local_network_is_left_to_the_browser_until_the_users_rule_takes_it() {
    let content = Content::new(9706, 2 * SPAN);
    let server = server(content);
    let lab = Lab::new();
    let host = lab.start();

    run(async {
        let mut ui = Session::connect(&host, &["downloads"]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;
        let item = an_archive(&server.url("/local/archive.zip"), content.len());

        // A download that was handed over reaches the machine itself only on the user's word.
        // Nobody can give it in the second a capture has: the server is not asked, the browser
        // keeps its download, and nothing of it stays.
        let (left, took) = bridge.capture(item.clone()).await;
        assert_eq!(
            (left.accepted, left.reason, left.download_id),
            (false, Some(CaptureRefusal::AddressRefused), None)
        );
        let message = left.message.unwrap_or_default();
        assert!(message.contains("without a word of the user"), "{message}");
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
        let heard = ui
            .until("the record to go", |heard| matches!(heard, Heard::Removed(_)))
            .await;
        assert_eq!(heard.len(), 1, "{heard:#?}");
        assert!(server.requests().is_empty());
        assert_eq!(lab.files(), Vec::<String>::new());

        // The user's rule gives the word once, for the downloads the browser itself began: the
        // same capture is taken, and the file is the server's.
        let set: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "browser": { "rules": { "local_network": true } } }),
            )
            .await;
        assert!(set.browser.unwrap().rules.local_network);
        let (taken, _) = bridge.capture(item).await;
        assert!(taken.accepted, "{taken:?}");
        let id = taken.download_id.unwrap();
        ui.until_state(id, DownloadState::Completed).await;
        assert_file_is(&lab.downloads().join("archive.zip"), content);
        // No question was asked of anybody on the way.
        let on_record = ui.list().await;
        assert_eq!(on_record.len(), 1);
        assert_eq!(on_record[0].attention, None);
    });
    host.shutdown();
}

#[test]
fn an_engine_that_ends_while_a_capture_waits_leaves_the_download_to_the_browser_and_nothing_on_record() {
    let content = Content::new(9705, 2 * SPAN);
    let file = FileResource::new(content);
    let server = TestServer::start(move |request| file.respond(request).delayed(Duration::from_secs(3)));
    let lab = Lab::new();
    let host = lab.start_for_captures();

    run(async {
        let ui = Session::connect(&host, &[]).await;
        let _: Settings = ui
            .ok(
                method::SETTINGS_SET,
                json!({ "engine": { "download_folder": lab.folder() } }),
            )
            .await;
        let bridge = Bridge::connect(&host).await;
        let item = an_archive(&server.url("/slow/archive.zip"), content.len());
        // The capture waits for its server; the engine is told to end meanwhile.
        let (answer, _) = tokio::join!(bridge.capture(item), async {
            eventually("the engine to ask the server", || {
                !requests_for(&server, "/slow/archive.zip").is_empty()
            })
            .await;
            ui.call(method::ENGINE_SHUTDOWN, json!({ "mode": "pause_all" }))
                .await
        });
        let (left, took) = answer;
        assert_eq!(
            (left.accepted, left.reason),
            (false, Some(CaptureRefusal::AddressRefused))
        );
        assert!(took < CAPTURE_ANSWERED_WITHIN, "{took:?}");
    });
    host.shutdown();

    assert_eq!(lab.files(), Vec::<String>::new());
    assert_eq!(lab.partial_files(), Vec::<PathBuf>::new());
    // The next engine finds no download to take up: the browser has it.
    let host = lab.start_for_captures();
    run(async {
        let session = Session::connect(&host, &[]).await;
        assert!(session.list().await.is_empty());
        tokio::time::sleep(Duration::from_millis(300)).await;
    });
    host.shutdown();
    assert_eq!(requests_for(&server, "/slow/archive.zip").len(), 1);
}
