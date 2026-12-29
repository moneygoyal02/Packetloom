//! The download service by itself: a test stands where the router stands, hands it requests and
//! hears what it has to tell the subscribers. What only shows at that place is tested here; what
//! a client sees is tested through the front door (`tests/downloads.rs`).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use download_engine::{EngineConfig, Environment, ProxySetting};
use ipc_protocol::{
    AddOptions, AddParams, Command, DownloadState, DownloadSummary, Event, Priority, ResponseEnvelope, Role,
};
use storage::Database;
use test_support::{
    Content, FileResource, Limits, Options, TempDir, TestServer, scratch_dir, sha256_of_file,
};
use tokio::sync::{mpsc, watch};

use super::waiting::Rank;
use super::{Secrets, Setup, ToService, line_of_a_start, run};
use crate::keeping::NoStore;
use crate::router::{Responder, RouterMessage, Told};
use crate::schedules::Wall;

const KIB: u64 = 1024;
/// No test waits longer than this for something that has to happen.
const PATIENCE: Duration = Duration::from_secs(20);

/// A download that waits on record, in the default queue, at the place of its number.
fn queued(id: i64, priority: Priority) -> storage::Queued {
    storage::Queued {
        id,
        priority,
        queue_id: 1,
        queue_position: u64::try_from(id).unwrap(),
        waiting_answer: None,
    }
}

#[test]
fn after_a_start_what_was_being_finished_goes_first_and_what_was_at_work_before_what_waited() {
    let line = line_of_a_start(
        &[4, 9],
        &[7, 3],
        vec![
            queued(2, Priority::Normal),
            queued(3, Priority::Normal),
            // Being finished, and on record in another queue: it asks there.
            storage::Queued {
                queue_id: 2,
                ..queued(4, Priority::Low)
            },
            queued(5, Priority::High),
            queued(6, Priority::Low),
            queued(7, Priority::High),
            // Waiting with an answer on record (Phase 11, subphase 11D), which goes with it.
            storage::Queued {
                waiting_answer: Some(storage::WaitingAnswer::StartOver),
                ..queued(8, Priority::Normal)
            },
        ],
    );
    assert_eq!(
        line,
        [
            (4, 2, Rank::Finishing, None),
            // Being finished without a record that waits: the default queue.
            (9, 1, Rank::Finishing, None),
            // At work when the run before ended, in the order of their numbers.
            (3, 1, Rank::Normal, None),
            (7, 1, Rank::High, None),
            // Only waiting then.
            (2, 1, Rank::Normal, None),
            (5, 1, Rank::High, None),
            (6, 1, Rank::Low, None),
            (8, 1, Rank::Normal, Some(storage::WaitingAnswer::StartOver)),
        ]
    );

    // The turns that come of it in one line: by rank, and within a rank in the order above.
    let mut waiting = super::waiting::Waiting::default();
    for (id, _, rank, _) in line {
        waiting.push(id, rank, false);
    }
    let turns: Vec<u64> = std::iter::from_fn(|| waiting.pop(true).map(|next| next.id)).collect();
    assert_eq!(turns, [4, 9, 7, 5, 3, 2, 8, 6]);

    // Nothing on record: nobody asks for a place.
    assert_eq!(line_of_a_start(&[], &[], Vec::new()), []);
}

/// A download service with a test in the place of the router.
pub(super) struct Bench {
    pub(super) folder: TempDir,
    pub(super) to_service: mpsc::UnboundedSender<ToService>,
    pub(super) from_service: mpsc::UnboundedReceiver<RouterMessage>,
    ended: watch::Receiver<bool>,
    /// What the service says of the mode and the limit in force, for whoever answers
    /// `engine.info`.
    pub(super) told: watch::Receiver<Option<Told>>,
    /// What the service says of having nothing to do (Phase 7, D117).
    pub(super) idle: watch::Receiver<bool>,
    requests: u64,
}

impl Bench {
    /// Starts a service on a data folder of its own. Its engine goes directly to the servers of
    /// the test, whatever the proxy setting of this machine is.
    pub(super) fn start() -> Self {
        let folder = scratch_dir();
        std::fs::create_dir(folder.path().join("downloads")).unwrap();
        Self::start_in(folder, Arc::new(crate::schedules::SystemWall))
    }

    /// Starts a service on `folder`, which holds the records of a run before or none, with
    /// the clock and the zone of `wall`.
    pub(super) fn start_in(folder: TempDir, wall: Arc<dyn Wall>) -> Self {
        let database = Database::open(&folder.path().join("records.sqlite3")).unwrap();
        let (router, from_service) = mpsc::unbounded_channel();
        let (to_service, inbox) = mpsc::unbounded_channel();
        let (say_ended, ended) = watch::channel(false);
        let (say_mode, told) = watch::channel(None);
        let (say_idle, idle) = watch::channel(false);
        let config = EngineConfig {
            proxy: ProxySetting::Direct,
            // The engine has fresh numbers whenever the service reads them.
            progress_interval: Duration::from_millis(10),
            ..EngineConfig::default()
        };
        let setup = Setup {
            config,
            environment: Environment::system(None),
            // Nobody keeps a key for this service: a user and a password stay in memory.
            secrets: Secrets::begin(Arc::new(NoStore), &database),
            database: Arc::new(database),
            ended: say_ended,
            mode: say_mode,
            idle: say_idle,
            wall,
            tools_dir: folder.path().join("tools"),
            tool_fetcher: None,
            tool_search_path: Some(std::ffi::OsString::new()),
            thumbnails_dir: folder.path().join("thumbnails"),
        };
        tokio::spawn(run(setup, router, inbox));
        Self {
            folder,
            to_service,
            from_service,
            ended,
            told,
            idle,
            requests: 0,
        }
    }

    pub(super) fn downloads(&self) -> std::path::PathBuf {
        self.folder.path().join("downloads")
    }

    /// The timers the service has at this moment.
    pub(super) async fn timers(&mut self) -> super::Timers {
        let (answer, asked) = tokio::sync::oneshot::channel();
        assert!(self.to_service.send(ToService::Timers(answer)).is_ok());
        tokio::time::timeout(PATIENCE, asked)
            .await
            .expect("the service says its timers")
            .expect("the service answers")
    }

    pub(super) async fn ask(&mut self, command: Command) -> ResponseEnvelope {
        self.requests += 1;
        let (respond, answer) = Responder::for_a_test(self.requests);
        let asked = ToService::Command {
            command: Box::new(command),
            role: Role::Ui,
            respond,
        };
        assert!(self.to_service.send(asked).is_ok(), "the service has ended");
        tokio::time::timeout(PATIENCE, answer)
            .await
            .expect("the service answers")
            .expect("the service answers every request it takes")
    }

    /// Adds a download of `url` into the folder of the bench, and returns its row.
    pub(super) async fn add(&mut self, url: String) -> DownloadSummary {
        let options = AddOptions {
            folder: Some(self.downloads().to_str().unwrap().to_owned()),
            ..AddOptions::default()
        };
        let answer = self
            .ask(Command::DownloadsAdd(AddParams {
                url,
                options: Some(options),
            }))
            .await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value(answer.result.unwrap()).unwrap()
    }

    /// What the service tells the subscribers, up to and including the first thing of which
    /// `enough` says that it is the last.
    pub(super) async fn told_until(&mut self, mut enough: impl FnMut(&Event) -> bool) -> Vec<Event> {
        let mut told = Vec::new();
        loop {
            let message = tokio::time::timeout(PATIENCE, self.from_service.recv())
                .await
                .unwrap_or_else(|_| panic!("the service said nothing more after {told:?}"));
            match message {
                Some(RouterMessage::Publish(event)) => {
                    let last = enough(&event);
                    told.push(*event);
                    if last {
                        return told;
                    }
                }
                Some(RouterMessage::EngineEnded) | None => panic!("the service ended after {told:?}"),
                Some(_) => panic!("the service sent the router something only clients send"),
            }
        }
    }

    /// Ends the service as the host ends it, and waits until the database is closed.
    pub(super) async fn end(self) -> TempDir {
        let Self {
            folder,
            to_service,
            mut ended,
            ..
        } = self;
        assert!(to_service.send(ToService::End).is_ok());
        tokio::time::timeout(PATIENCE, ended.wait_for(|ended| *ended))
            .await
            .expect("the service ends in time")
            .expect("the service says that it has ended");
        folder
    }
}

fn completed(id: u64) -> impl FnMut(&Event) -> bool {
    move |event| matches!(event, Event::DownloadUpdated(row) if row.id == id && row.state == DownloadState::Completed)
}

fn numbers_of(told: &[Event]) -> Vec<&ipc_protocol::ProgressData> {
    told.iter()
        .filter_map(|event| match event {
            Event::DownloadProgress(numbers) => Some(numbers),
            _ => None,
        })
        .collect()
}

fn assert_file_is(path: &Path, content: Content) {
    assert_eq!(
        sha256_of_file(path).unwrap(),
        content.sha256(),
        "{} is not the file the server has",
        path.display()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_numbers_of_the_downloads_are_made_only_while_a_session_asks_for_them() {
    // Three quarters of a second for each file: time for the numbers to be read three times.
    let content = Content::new(5101, 192 * KIB);
    let file = FileResource::new(content);
    let server = TestServer::start_with(
        Options::new().limits(Limits::none().per_connection(256 * KIB)),
        move |request| file.respond(request),
    );
    let mut bench = Bench::start();

    // Nobody asks: the download runs to its end, and no numbers are made of it.
    let first = bench.add(server.url("/first.bin")).await;
    assert_eq!(first.state, DownloadState::Queued);
    let told = bench.told_until(completed(first.id)).await;
    assert!(
        matches!(told.first(), Some(Event::DownloadAdded(row)) if row.id == first.id),
        "{told:?}"
    );
    assert!(numbers_of(&told).is_empty(), "{told:?}");
    assert_file_is(&bench.downloads().join("first.bin"), content);
    // The event that says the download is complete is written before the service hears that
    // its task has ended and takes it out of the downloads at work. A session that began to
    // ask for the numbers in between would be told the last numbers of the first download
    // beside those of the second, as it is told the numbers of every download at work when
    // it begins to ask (`want_numbers`): the sixty-eighth run of the workflow saw that on
    // Windows. The service has nothing to do once the end is taken in; that is waited for.
    let mut idle = bench.idle.clone();
    tokio::time::timeout(PATIENCE, idle.wait_for(|idle| *idle))
        .await
        .expect("the service has nothing to do once the first download is complete")
        .expect("the service says whether it has nothing to do");

    // A session asks: the numbers are read at the rate of the mode, four times a second.
    assert!(bench.to_service.send(ToService::NumbersWanted(true)).is_ok());
    let started = Instant::now();
    let second = bench.add(server.url("/second.bin")).await;
    // Until it is complete, and its last numbers have been said: its count, no speed and no
    // connection.
    let (mut is_complete, mut said_the_last) = (false, false);
    let told = bench
        .told_until(|event| {
            match event {
                Event::DownloadUpdated(row) if row.id == second.id => {
                    is_complete |= row.state == DownloadState::Completed;
                }
                Event::DownloadProgress(numbers) => {
                    said_the_last |= numbers.rows.iter().any(|row| {
                        (
                            row.id(),
                            row.bytes_done(),
                            row.bytes_per_second(),
                            row.connections(),
                        ) == (second.id, content.len(), 0, 0)
                    });
                }
                _ => {}
            }
            is_complete && said_the_last
        })
        .await;
    let elapsed = started.elapsed();
    let numbers = numbers_of(&told);
    assert!(numbers.len() >= 2, "{told:?}");
    let at_most = usize::try_from(elapsed.as_millis() / 250).unwrap() + 2;
    assert!(
        numbers.len() <= at_most,
        "{} messages in {elapsed:?}: {told:?}",
        numbers.len()
    );
    let mut bytes_before = 0;
    for message in &numbers {
        // One row for the one download at work, and never a download that is not.
        assert_eq!(message.rows.len(), 1, "{message:?}");
        let row = message.rows[0];
        assert_eq!(row.id(), second.id);
        assert!(row.bytes_done() >= bytes_before, "{numbers:?}");
        bytes_before = row.bytes_done();
        assert!(message.t > 1_700_000_000_000, "{message:?}");
    }
    let last = numbers.last().unwrap().rows[0];
    assert_eq!(
        (last.bytes_done(), last.bytes_per_second(), last.connections()),
        (content.len(), 0, 0)
    );
    // While it ran it had a connection, and its count was on the way.
    assert!(
        numbers
            .iter()
            .any(|message| message.rows[0].connections() == 1 && message.rows[0].bytes_done() < content.len()),
        "{numbers:?}"
    );
    assert_file_is(&bench.downloads().join("second.bin"), content);

    // The session has gone: nothing is made any more.
    assert!(bench.to_service.send(ToService::NumbersWanted(false)).is_ok());
    let third = bench.add(server.url("/third.bin")).await;
    let told = bench.told_until(completed(third.id)).await;
    assert!(numbers_of(&told).is_empty(), "{told:?}");
    assert_file_is(&bench.downloads().join("third.bin"), content);

    bench.end().await;
}

#[test]
fn hidden_windows_discard_pending_finals_and_do_not_replay_them() {
    let mut batch = super::ProgressBatch::default();
    batch.subscribe(true);
    batch.remember(1, 11);
    assert!(batch.needs_tick(false));
    batch.subscribe(false);
    batch.remember(2, 22);
    assert!(!batch.needs_tick(true));
    batch.subscribe(true);
    assert!(!batch.needs_tick(false));
    assert!(batch.take_rows().is_empty());
    assert!(batch.needs_tick(true));
}

#[test]
fn a_superseded_or_removed_download_has_no_stale_sample_in_the_next_batch() {
    let mut batch = super::ProgressBatch::default();
    batch.subscribe(true);
    batch.remember(1, 81);
    batch.remember(2, 82);
    batch.forget(1);
    batch.forget(2);
    batch.remember(1, 3);
    assert_eq!(batch.take_rows(), [ipc_protocol::ProgressRow(1, 3, 0, 0)]);
    assert!(batch.take_rows().is_empty());
}

#[test]
fn final_samples_are_bounded_and_coalesced_by_id() {
    let mut batch = super::ProgressBatch::default();
    batch.subscribe(true);
    for id in 1..=2000 {
        batch.remember(id, 1);
    }
    batch.remember(1, 9);
    let rows = batch.take_rows();
    assert_eq!(rows.len(), super::ProgressBatch::LIMIT);
    assert!(rows.contains(&ipc_protocol::ProgressRow(1, 9, 0, 0)));
    assert!(!batch.needs_tick(false));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rapid_completions_share_the_timer_and_the_last_batch_survives_an_empty_queue() {
    let content = Content::new(5102, KIB);
    let file = FileResource::new(content);
    let server = TestServer::start_with(Options::new(), move |request| file.respond(request));
    let mut bench = Bench::start();
    let start = Instant::now();
    assert!(bench.to_service.send(ToService::NumbersWanted(true)).is_ok());
    let mut expected = std::collections::HashSet::new();
    for n in 0..24 {
        let added = bench.add(server.url(&format!("/rapid-{n}.bin"))).await;
        expected.insert(added.id);
    }
    let mut finished = expected.clone();
    let told = bench
        .told_until(|event| {
            match event {
                Event::DownloadUpdated(row) if row.state == DownloadState::Completed => {
                    finished.remove(&row.id);
                }
                Event::DownloadProgress(data) => {
                    for row in &data.rows {
                        if (row.bytes_done(), row.bytes_per_second(), row.connections())
                            == (content.len(), 0, 0)
                        {
                            expected.remove(&row.id());
                        }
                    }
                }
                _ => {}
            }
            finished.is_empty() && expected.is_empty()
        })
        .await;
    let messages = numbers_of(&told);
    assert!(messages.len() as u128 * 250 <= start.elapsed().as_millis() + 5);
    for message in messages {
        assert!(message.rows.windows(2).all(|pair| pair[0].id() < pair[1].id()));
    }
    bench.end().await;
}

/// The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1): no
/// timer of the samples while nobody follows the topic, one a second while a session does, and
/// none again after it leaves; a `stats.get` meanwhile is answered of the moment, with no
/// rate, and shortens no subscriber's second.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_samples_of_the_monitor_are_made_once_a_second_while_a_session_follows_them_and_never_otherwise()
{
    let mut bench = Bench::start();
    // At rest with nobody listening: no timer of the samples.
    assert!(!bench.timers().await.stats);
    let one_shot: ipc_protocol::StatsSample =
        serde_json::from_value(bench.ask(Command::StatsGet).await.result.unwrap()).unwrap();
    assert_eq!(one_shot.interval_ms, None);
    assert_eq!(one_shot.processor_tenths, None);
    assert_eq!(one_shot.gpu, ipc_protocol::GpuUse::Unavailable);
    assert_eq!(one_shot.downloads_active, 0);
    assert!(one_shot.worker_threads >= 1, "{one_shot:?}");
    assert!(one_shot.pool_blocks_capacity > 0 && one_shot.pool_bytes_capacity > 0);
    assert!(one_shot.is_well_formed());
    assert!(!bench.timers().await.stats);

    // A session follows the topic: a sample a second, each with its rates over the second
    // since the sample before.
    assert!(bench.to_service.send(ToService::StatsWanted(true)).is_ok());
    assert!(bench.timers().await.stats);
    let started = Instant::now();
    let mut samples = Vec::new();
    let told = bench
        .told_until(|event| {
            if let Event::Stats(sample) = event {
                samples.push(sample.clone());
            }
            samples.len() == 3
        })
        .await;
    let elapsed = started.elapsed();
    assert_eq!(told.len(), 3, "nothing but samples is said: {told:?}");
    assert!(
        elapsed >= Duration::from_millis(2_900) && elapsed < Duration::from_secs(10),
        "three samples in {elapsed:?}"
    );
    // The rates are there where the system says what they are over, and absent where it does
    // not: `platform-services` asks Windows for the processor time, the memory and the I/O of
    // the process, and Linux and macOS not yet (`system.rs`), which the sample says as it is.
    let processor_said = platform_services::system::processor_time()
        .ok()
        .flatten()
        .is_some();
    let memory_said = platform_services::system::process_memory()
        .ok()
        .flatten()
        .is_some();
    let io_said = platform_services::system::process_io().ok().flatten().is_some();
    for sample in &samples {
        assert!(sample.is_well_formed(), "{sample:?}");
        assert!(
            sample.interval_ms.is_some_and(|ms| (900..=3_000).contains(&ms)),
            "{sample:?}"
        );
        assert_eq!(sample.processor_tenths.is_some(), processor_said, "{sample:?}");
        assert_eq!(sample.processor_ms.is_some(), processor_said, "{sample:?}");
        assert_eq!(sample.private_bytes.is_some(), memory_said, "{sample:?}");
        assert_eq!(sample.private_peak_bytes.is_some(), memory_said, "{sample:?}");
        assert_eq!(sample.read_bytes.is_some(), io_said, "{sample:?}");
        assert_eq!(sample.read_bytes_per_second.is_some(), io_said, "{sample:?}");
        assert_eq!(sample.written_bytes_per_second.is_some(), io_said, "{sample:?}");
        assert!(sample.at >= one_shot.at);
    }
    // A one-shot read between the samples disturbs their second not at all.
    let between: ipc_protocol::StatsSample =
        serde_json::from_value(bench.ask(Command::StatsGet).await.result.unwrap()).unwrap();
    assert_eq!(between.interval_ms, None);
    let next = bench.told_until(|event| matches!(event, Event::Stats(_))).await;
    let Some(Event::Stats(next)) = next.last() else {
        panic!("a sample was expected");
    };
    assert!(
        next.interval_ms.is_some_and(|ms| (900..=3_000).contains(&ms)),
        "{next:?}"
    );

    // The last session leaves: the timer is gone, and nothing more is said.
    assert!(bench.to_service.send(ToService::StatsWanted(false)).is_ok());
    assert!(!bench.timers().await.stats);
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    let quiet = tokio::time::timeout(Duration::from_millis(100), bench.from_service.recv()).await;
    assert!(quiet.is_err(), "nothing is said with nobody listening");
    bench.end().await;
}
