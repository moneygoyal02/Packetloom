//! The schedules through the download service, on a clock of the tests' own (docs/phase-6-plan.md,
//! sections 4.3, 4.10 and 5, subphase 6D): a test stands where the router stands, moves the
//! clock on the wall, and hears what the service tells the subscribers. The evaluation of a
//! day in the zones of Decision F is tested with the clock alone (`crate::schedules::day`);
//! here is what a firing does.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ipc_protocol::{
    AddOptions, AddParams, Command, CreateQueueParams, CreateScheduleParams, DownloadState,
    EngineSettingsPatch, ErrorCode, Event, FiredWhat, IdParams, InForce, OnComplete, Recurrence,
    ResourceMode, Schedule, ScheduleFired, SchedulesResult, Settings, SettingsPatch, StartActions,
    UpdateScheduleParams,
};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use test_support::{Content, FileResource, Limits, Options, TempDir, TestServer, scratch_dir};

use super::tests::Bench;
use crate::router::Told;
use crate::schedules::Wall;
use crate::schedules::day::at;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * 1024;

/// The clock of the tests: it runs as the system's does, from a moment the test sets, in a
/// zone the test names.
struct TestWall {
    /// What is added to the system's clock to make the test's.
    offset: Mutex<SignedDuration>,
    zone: TimeZone,
}

impl TestWall {
    fn at(zone: &str, clock: &str) -> Arc<Self> {
        let zone = jiff::tz::db().get(zone).expect(zone);
        let wall = Self {
            offset: Mutex::new(SignedDuration::ZERO),
            zone,
        };
        wall.set(clock);
        Arc::new(wall)
    }

    /// Moves the clock to `clock`, a time of its zone with its day; it runs on from there.
    fn set(&self, clock: &str) {
        let wanted = at(&self.zone, clock);
        *self.offset.lock().unwrap() = wanted.duration_since(Timestamp::now());
    }

    /// Moves the clock on by `by`.
    fn advance(&self, by: SignedDuration) {
        let mut offset = self.offset.lock().unwrap();
        *offset = offset.checked_add(by).unwrap();
    }

    /// The instant the clock of this wall shows `clock` at, in milliseconds since 1970.
    fn moment(&self, clock: &str) -> u64 {
        u64::try_from(at(&self.zone, clock).as_millisecond()).unwrap()
    }
}

impl Wall for TestWall {
    fn now(&self) -> Timestamp {
        let offset = *self.offset.lock().unwrap();
        Timestamp::now()
            .checked_add(offset)
            .expect("a moment the clock can show")
    }

    fn zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

fn fresh_folder() -> TempDir {
    let folder = scratch_dir();
    std::fs::create_dir(folder.path().join("downloads")).unwrap();
    folder
}

/// A server whose files take a few seconds: time for a schedule to stop a queue under them.
fn slow_server(content: Content) -> TestServer {
    let file = FileResource::new(content);
    TestServer::start_with(
        Options::new().limits(Limits::none().per_connection(16 * KIB)),
        move |request| file.respond(request),
    )
}

fn daily(name: &str, start: &str, stop: Option<&str>, queues: Vec<u64>) -> CreateScheduleParams {
    CreateScheduleParams {
        name: name.to_owned(),
        start: start.to_owned(),
        stop: stop.map(str::to_owned),
        recurrence: Recurrence::Daily,
        queues,
        on_start: None,
        on_complete: None,
        enabled: None,
    }
}

fn holding(speed_limit: Option<u64>, mode: Option<ResourceMode>) -> Option<StartActions> {
    Some(StartActions { speed_limit, mode })
}

/// Whether `found` is `moment` or a few seconds after it: the clock of the tests runs on
/// from the moment it was set.
fn about(found: Option<u64>, moment: u64) -> bool {
    found.is_some_and(|found| found >= moment && found < moment + 5_000)
}

fn fired(what: FiredWhat) -> impl FnMut(&Event) -> bool {
    move |event| matches!(event, Event::ScheduleFired(fired) if fired.what == what)
}

fn fired_in(told: &[Event]) -> Vec<ScheduleFired> {
    told.iter()
        .filter_map(|event| match event {
            Event::ScheduleFired(fired) => Some(*fired),
            _ => None,
        })
        .collect()
}

fn settings_in(told: &[Event]) -> Vec<&Settings> {
    told.iter()
        .filter_map(|event| match event {
            Event::SettingsChanged(settings) => Some(settings),
            _ => None,
        })
        .collect()
}

fn running_in(told: &[Event]) -> Vec<(u64, bool)> {
    told.iter()
        .filter_map(|event| match event {
            Event::QueueUpdated(queue) => Some((queue.id, queue.running)),
            _ => None,
        })
        .collect()
}

fn modes_in(told: &[Event]) -> Vec<ResourceMode> {
    told.iter()
        .filter_map(|event| match event {
            Event::ModeChanged(changed) => Some(changed.mode),
            _ => None,
        })
        .collect()
}

impl Bench {
    async fn create_queue(&mut self, name: &str, running: bool) -> u64 {
        let answer = self
            .ask(Command::QueuesCreate(CreateQueueParams {
                name: name.to_owned(),
                priority: None,
                max_active: None,
                speed_limit: None,
                enabled: None,
                running: Some(running),
            }))
            .await;
        assert!(answer.ok, "{answer:?}");
        answer.result.unwrap()["id"].as_u64().unwrap()
    }

    async fn add_into(&mut self, url: String, queue: u64) -> u64 {
        let options = AddOptions {
            folder: Some(self.downloads().to_str().unwrap().to_owned()),
            queue: Some(queue),
            ..AddOptions::default()
        };
        let answer = self
            .ask(Command::DownloadsAdd(AddParams {
                url,
                options: Some(options),
            }))
            .await;
        assert!(answer.ok, "{answer:?}");
        answer.result.unwrap()["id"].as_u64().unwrap()
    }

    async fn create_schedule(&mut self, params: CreateScheduleParams) -> Schedule {
        let answer = self.ask(Command::SchedulesCreate(params)).await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value(answer.result.unwrap()).unwrap()
    }

    async fn update_schedule(&mut self, params: UpdateScheduleParams) -> Schedule {
        let answer = self.ask(Command::SchedulesUpdate(params)).await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value(answer.result.unwrap()).unwrap()
    }

    async fn schedules(&mut self) -> Vec<Schedule> {
        let answer = self.ask(Command::SchedulesList).await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value::<SchedulesResult>(answer.result.unwrap())
            .unwrap()
            .schedules
    }

    async fn settings(&mut self) -> Settings {
        let answer = self.ask(Command::SettingsGet).await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value(answer.result.unwrap()).unwrap()
    }

    async fn set_engine(&mut self, engine: EngineSettingsPatch) -> Settings {
        let answer = self
            .ask(Command::SettingsSet(SettingsPatch {
                general: None,
                engine: Some(engine),
                interface: None,
                browser: None,
                media: None,
            }))
            .await;
        assert!(answer.ok, "{answer:?}");
        serde_json::from_value(answer.result.unwrap()).unwrap()
    }

    /// The mode and the limit in force, as whoever answers `engine.info` is told them.
    fn in_force(&self) -> Told {
        self.told.borrow().expect("the service has said its mode")
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_inside_its_window_fires_at_once_and_holds_beside_the_settings_until_its_stop() {
    let content = Content::new(6401, 256 * KIB);
    let server = slow_server(content);
    let wall = TestWall::at("Europe/Berlin", "2027-06-10T23:30");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    // With no schedule there is no timer.
    assert_eq!(bench.timers().await.schedules, None);
    assert_eq!(
        bench.in_force(),
        Told {
            mode: ResourceMode::Balanced,
            speed_limit: None
        }
    );

    // An idle queue with a download that waits in it, held back.
    let night = bench.create_queue("Night", false).await;
    let held = bench.add_into(server.url("/night.bin"), night).await;
    let told = bench
        .told_until(|event| matches!(event, Event::DownloadAdded(row) if row.id == held))
        .await;
    assert!(matches!(told.last(), Some(Event::DownloadAdded(row)) if row.held_by_queue == Some(true)));

    // The schedule, created inside its window, fires at once: its queue runs, its download
    // starts, and its limit and its mode hold in force beside the settings.
    let schedule = bench
        .create_schedule(CreateScheduleParams {
            on_start: holding(Some(MIB), Some(ResourceMode::Economy)),
            ..daily("Nights", "23:00", Some("02:00"), vec![night])
        })
        .await;
    assert!(
        about(schedule.last_start_fired_at, wall.moment("2027-06-10T23:30")),
        "{schedule:?}"
    );
    assert_eq!(schedule.last_stop_fired_at, None);
    assert_eq!(schedule.next_start, Some(wall.moment("2027-06-11T23:00")));
    assert_eq!(schedule.next_stop, Some(wall.moment("2027-06-11T02:00")));
    assert!(schedule.enabled);
    let told = bench.told_until(fired(FiredWhat::Start)).await;
    assert!(matches!(told.first(), Some(Event::ScheduleAdded(added)) if added.id == schedule.id));
    assert_eq!(running_in(&told), [(night, true)]);
    assert_eq!(modes_in(&told), [ResourceMode::Economy]);
    let in_force = Some(InForce {
        schedule: schedule.id,
        speed_limit: Some(MIB),
        mode: Some(ResourceMode::Economy),
    });
    assert_eq!(settings_in(&told).last().unwrap().in_force, in_force);
    assert_eq!(
        fired_in(&told),
        [ScheduleFired {
            id: schedule.id,
            what: FiredWhat::Start,
            in_force,
            on_complete: None,
        }]
    );
    assert_eq!(
        bench.in_force(),
        Told {
            mode: ResourceMode::Economy,
            speed_limit: Some(MIB)
        }
    );
    // One timer, towards the stop, in a slice of at most a minute.
    let timers = bench.timers().await;
    assert!(
        timers
            .schedules
            .is_some_and(|sleep| sleep <= Duration::from_secs(60)),
        "{timers:?}"
    );
    bench
        .told_until(|event| {
            matches!(event, Event::DownloadUpdated(row) if row.id == held && row.state == DownloadState::Downloading)
        })
        .await;

    // The user changes the limit meanwhile: written and shown as the user's, while the
    // schedule's stays in force.
    let written = bench
        .set_engine(EngineSettingsPatch {
            speed_limit: Some(2 * MIB),
            ..EngineSettingsPatch::default()
        })
        .await;
    assert_eq!(written.engine.as_ref().unwrap().speed_limit, Some(2 * MIB));
    assert_eq!(written.in_force, in_force);
    assert_eq!(bench.in_force().speed_limit, Some(MIB));
    assert_eq!(bench.settings().await.in_force, in_force);

    // A second schedule whose window is open too: the one that started last holds the limit;
    // the mode, which it does not hold, stays the first's.
    let second = bench
        .create_schedule(CreateScheduleParams {
            on_start: holding(Some(512 * KIB), None),
            ..daily("Late", "23:20", Some("01:00"), vec![night])
        })
        .await;
    let told = bench.told_until(fired(FiredWhat::Start)).await;
    let both = Some(InForce {
        schedule: second.id,
        speed_limit: Some(512 * KIB),
        mode: Some(ResourceMode::Economy),
    });
    assert_eq!(fired_in(&told)[0].in_force, both);
    assert!(modes_in(&told).is_empty(), "{told:?}");
    assert_eq!(
        bench.in_force(),
        Told {
            mode: ResourceMode::Economy,
            speed_limit: Some(512 * KIB)
        }
    );

    // The second window ends: its queue is idle, its download gives its place back, and the
    // first schedule holds again. The clock is moved, and the service judges the schedules
    // when it next wakes, which a request brings about.
    wall.set("2027-06-11T01:00");
    let _ = bench.schedules().await;
    let told = bench.told_until(fired(FiredWhat::Stop)).await;
    assert_eq!(running_in(&told), [(night, false)]);
    assert_eq!(
        fired_in(&told),
        [ScheduleFired {
            id: second.id,
            what: FiredWhat::Stop,
            in_force,
            on_complete: None,
        }]
    );
    assert_eq!(bench.in_force().speed_limit, Some(MIB));
    bench
        .told_until(|event| {
            matches!(event, Event::DownloadUpdated(row) if row.id == held && row.state == DownloadState::Queued && row.held_by_queue == Some(true))
        })
        .await;

    // The first window ends: the user's settings hold alone.
    wall.set("2027-06-11T02:00");
    let _ = bench.schedules().await;
    let told = bench.told_until(fired(FiredWhat::Stop)).await;
    assert_eq!(
        fired_in(&told),
        [ScheduleFired {
            id: schedule.id,
            what: FiredWhat::Stop,
            in_force: None,
            on_complete: None,
        }]
    );
    assert_eq!(modes_in(&told), [ResourceMode::Balanced]);
    assert_eq!(settings_in(&told).last().unwrap().in_force, None);
    assert_eq!(
        bench.in_force(),
        Told {
            mode: ResourceMode::Balanced,
            speed_limit: Some(2 * MIB)
        }
    );
    // The queue was idle already: nothing of it is said again.
    assert!(running_in(&told).is_empty(), "{told:?}");

    // The record says when each fired, and when each fires next.
    let listed = bench.schedules().await;
    assert_eq!(listed.len(), 2);
    assert!(
        about(listed[0].last_start_fired_at, wall.moment("2027-06-10T23:30")),
        "{listed:?}"
    );
    assert!(
        about(listed[0].last_stop_fired_at, wall.moment("2027-06-11T02:00")),
        "{listed:?}"
    );
    assert_eq!(listed[0].next_start, Some(wall.moment("2027-06-11T23:00")));
    assert_eq!(listed[0].next_stop, Some(wall.moment("2027-06-12T02:00")));
    assert!(
        about(listed[1].last_stop_fired_at, wall.moment("2027-06-11T01:00")),
        "{listed:?}"
    );
    assert_eq!(listed[1].next_start, Some(wall.moment("2027-06-11T23:20")));
    bench.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_after_a_run_fires_what_the_record_says_is_due_and_a_window_that_passed_is_skipped() {
    let wall = TestWall::at("America/New_York", "2027-03-13T22:00");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    let night = bench.create_queue("Night", false).await;
    // 2027-03-14 is the day New York's clock goes from 02:00 to 03:00: a stop at 02:30 is at
    // 03:00 that day.
    let schedule = bench
        .create_schedule(CreateScheduleParams {
            on_start: holding(Some(MIB), None),
            ..daily("Nights", "23:00", Some("02:30"), vec![night])
        })
        .await;
    assert_eq!(schedule.last_start_fired_at, None);
    assert_eq!(schedule.next_start, Some(wall.moment("2027-03-13T23:00")));
    assert_eq!(schedule.next_stop, Some(wall.moment("2027-03-14T03:00")));
    assert!(bench.timers().await.schedules.is_some());
    let folder = bench.end().await;

    // Started again inside the window: the start fires at once, late by an hour, and the hold
    // is in force.
    wall.set("2027-03-14T00:00");
    let mut bench = Bench::start_in(folder, wall.clone());
    let told = bench.told_until(fired(FiredWhat::Start)).await;
    assert_eq!(running_in(&told), [(night, true)]);
    let in_force = Some(InForce {
        schedule: schedule.id,
        speed_limit: Some(MIB),
        mode: None,
    });
    assert_eq!(fired_in(&told)[0].in_force, in_force);
    assert_eq!(bench.in_force().speed_limit, Some(MIB));
    let folder = bench.end().await;

    // Started again inside the window, with the start on record: nothing fires again, and the
    // hold is in force again, without a word written into the settings.
    wall.set("2027-03-14T01:00");
    let mut bench = Bench::start_in(folder, wall.clone());
    assert_eq!(bench.settings().await.in_force, in_force);
    assert_eq!(bench.settings().await.engine.unwrap().speed_limit, None);
    assert_eq!(bench.in_force().speed_limit, Some(MIB));
    let listed = bench.schedules().await;
    assert!(
        about(listed[0].last_start_fired_at, wall.moment("2027-03-14T00:00")),
        "{listed:?}"
    );
    assert_eq!(listed[0].next_stop, Some(wall.moment("2027-03-14T03:00")));
    let folder = bench.end().await;

    // Started after the window ended: the stop fires at once, late, so that the hold does not
    // outlive its window.
    wall.set("2027-03-14T09:00");
    let mut bench = Bench::start_in(folder, wall.clone());
    let told = bench.told_until(fired(FiredWhat::Stop)).await;
    assert_eq!(running_in(&told), [(night, false)]);
    assert_eq!(fired_in(&told)[0].in_force, None);
    assert_eq!(bench.in_force().speed_limit, None);
    assert_eq!(bench.settings().await.in_force, None);
    let listed = bench.schedules().await;
    assert!(
        about(listed[0].last_stop_fired_at, wall.moment("2027-03-14T09:00")),
        "{listed:?}"
    );
    assert_eq!(listed[0].next_start, Some(wall.moment("2027-03-14T23:00")));
    // Nothing fires while the engine does not run: a whole window passed, and the start is
    // skipped, once, and the next one waited for.
    let folder = bench.end().await;
    wall.set("2027-03-15T12:00");
    let mut bench = Bench::start_in(folder, wall.clone());
    assert_eq!(
        bench.timers().await.skipped_starts,
        [(
            i64::try_from(schedule.id).unwrap(),
            i64::try_from(wall.moment("2027-03-14T23:00")).unwrap()
        )]
    );
    let listed = bench.schedules().await;
    assert!(
        about(listed[0].last_start_fired_at, wall.moment("2027-03-14T00:00")),
        "{listed:?}"
    );
    assert!(
        about(listed[0].last_stop_fired_at, wall.moment("2027-03-14T09:00")),
        "{listed:?}"
    );
    assert_eq!(listed[0].next_start, Some(wall.moment("2027-03-15T23:00")));
    assert!(bench.settings().await.in_force.is_none());
    bench.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_schedule_made_or_changed_after_a_window_had_ended_never_had_it_and_skips_nothing() {
    let wall = TestWall::at("Asia/Kolkata", "2027-06-10T16:06");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    let night = bench.create_queue("Night", false).await;
    // Made two minutes before its start, every day: the day before's window is nobody's, and
    // nothing is skipped; the start to wake for is today's (the fifty-fifth run of the
    // workflow saw the day before warned of).
    let soon = bench
        .create_schedule(daily("Soon", "16:08", Some("16:10"), vec![night]))
        .await;
    assert_eq!(soon.last_start_fired_at, None);
    assert_eq!(soon.next_start, Some(wall.moment("2027-06-10T16:08")));
    assert!(bench.timers().await.skipped_starts.is_empty());
    // Its times changed to a window that passed today: nobody's either.
    let changed = bench
        .update_schedule(UpdateScheduleParams {
            start: Some("10:00".to_owned()),
            stop: Some("11:00".to_owned()),
            ..UpdateScheduleParams::of(soon.id)
        })
        .await;
    assert_eq!(changed.last_start_fired_at, None);
    assert_eq!(changed.next_start, Some(wall.moment("2027-06-11T10:00")));
    assert!(bench.timers().await.skipped_starts.is_empty());
    // Changed to a window that is open now: the start is due at once, as for a schedule
    // whose start has passed today and whose window is open (docs/roadmap.md, D106, point 1).
    let open = bench
        .update_schedule(UpdateScheduleParams {
            start: Some("15:00".to_owned()),
            stop: Some("17:00".to_owned()),
            ..UpdateScheduleParams::of(soon.id)
        })
        .await;
    assert!(open.last_start_fired_at.is_some(), "{open:?}");
    let told = bench.told_until(fired(FiredWhat::Start)).await;
    assert_eq!(running_in(&told), [(night, true)]);
    assert!(bench.timers().await.skipped_starts.is_empty());
    bench.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_window_without_a_stop_ends_when_its_queues_have_nothing_left_and_says_what_follows() {
    let content = Content::new(6402, 8 * KIB);
    let file = FileResource::new(content);
    let server = TestServer::start_with(Options::new(), move |request| file.respond(request));
    let wall = TestWall::at("Asia/Kolkata", "2027-06-10T23:30");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    let night = bench.create_queue("Night", false).await;
    let held = bench.add_into(server.url("/one.bin"), night).await;
    let schedule = bench
        .create_schedule(CreateScheduleParams {
            on_start: holding(Some(MIB), None),
            on_complete: Some(OnComplete::QuitApp),
            ..daily("Until done", "23:00", None, vec![night])
        })
        .await;
    assert_eq!(schedule.next_stop, None);
    assert!(schedule.last_start_fired_at.is_some());
    // The start fires, the download runs to its end, and then the window has ended: the hold
    // goes, and the schedule says what it does then, which is the shell's to do.
    let told = bench.told_until(fired(FiredWhat::Completed)).await;
    assert!(
        told.iter().any(|event| matches!(event, Event::DownloadUpdated(row) if row.id == held && row.state == DownloadState::Completed)),
        "{told:?}"
    );
    let fired = fired_in(&told);
    assert_eq!(fired.len(), 2);
    assert_eq!(fired[0].what, FiredWhat::Start);
    assert_eq!(
        fired[1],
        ScheduleFired {
            id: schedule.id,
            what: FiredWhat::Completed,
            in_force: None,
            on_complete: Some(OnComplete::QuitApp),
        }
    );
    assert_eq!(bench.in_force().speed_limit, None);
    let listed = bench.schedules().await;
    assert!(listed[0].last_stop_fired_at.is_some());
    assert_eq!(listed[0].next_start, Some(wall.moment("2027-06-11T23:00")));
    // The queue keeps its word: nothing stopped it.
    let listed_queue = bench.ask(Command::QueuesList).await;
    let queues = listed_queue.result.unwrap();
    assert_eq!(queues["queues"][1]["running"], true);
    bench.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_schedule_that_fires_once_is_disabled_when_it_is_done_and_the_timer_wakes_in_slices() {
    // The clock stands two seconds before a minute: a schedule for that minute is two seconds
    // away, and the timer, which sleeps in slices of at most a minute, fires it on time. The
    // clock is moved to those two seconds once the service is up and the queue is there, so
    // that a machine under load (the whole workspace's tests at once) does not spend them on
    // the start and find the moment passed.
    let wall = TestWall::at("Asia/Kolkata", "2027-06-10T09:59");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    let night = bench.create_queue("Night", false).await;
    wall.set("2027-06-10T09:59");
    wall.advance(SignedDuration::from_secs(58));
    let schedule = bench
        .create_schedule(CreateScheduleParams {
            recurrence: Recurrence::Once,
            on_start: holding(None, Some(ResourceMode::Performance)),
            ..daily(
                "One morning",
                "2027-06-10T10:00",
                Some("2027-06-10T10:01"),
                vec![night],
            )
        })
        .await;
    assert_eq!(schedule.last_start_fired_at, None);
    assert_eq!(schedule.next_start, Some(wall.moment("2027-06-10T10:00")));
    let timers = bench.timers().await;
    assert!(
        timers
            .schedules
            .is_some_and(|sleep| sleep <= Duration::from_secs(3)),
        "{timers:?}"
    );
    // Nothing is asked of the service: the timer alone fires the start.
    let told = bench.told_until(fired(FiredWhat::Start)).await;
    assert_eq!(running_in(&told), [(night, true)]);
    assert_eq!(modes_in(&told), [ResourceMode::Performance]);
    assert!(wall.now() >= at(&wall.zone, "2027-06-10T10:00"));
    // Its stop a minute on: the clock is moved, and the schedule has fired for good.
    wall.set("2027-06-10T10:01");
    let _ = bench.schedules().await;
    let told = bench
        .told_until(|event| matches!(event, Event::ScheduleUpdated(updated) if !updated.enabled))
        .await;
    // The stop, and then the end of a window whose queue has nothing left to do.
    let what_fired: Vec<FiredWhat> = fired_in(&told).iter().map(|fired| fired.what).collect();
    assert_eq!(what_fired, [FiredWhat::Stop, FiredWhat::Completed]);
    assert_eq!(fired_in(&told)[1].on_complete, Some(OnComplete::None));
    assert_eq!(modes_in(&told), [ResourceMode::Balanced]);
    let listed = bench.schedules().await;
    assert!(!listed[0].enabled);
    assert_eq!(listed[0].next_start, None);
    assert_eq!(listed[0].next_stop, None);
    assert_eq!(bench.timers().await.schedules, None);

    // One whose moment passes while the engine is not running is skipped, and disabled by it.
    let missed = bench
        .create_schedule(CreateScheduleParams {
            recurrence: Recurrence::Once,
            ..daily(
                "One evening",
                "2027-06-10T20:00",
                Some("2027-06-10T21:00"),
                vec![night],
            )
        })
        .await;
    assert!(missed.enabled);
    let folder = bench.end().await;
    wall.set("2027-06-10T22:00");
    let mut bench = Bench::start_in(folder, wall.clone());
    let told = bench
        .told_until(|event| matches!(event, Event::ScheduleUpdated(updated) if updated.id == missed.id && !updated.enabled))
        .await;
    assert!(fired_in(&told).is_empty(), "{told:?}");
    let listed = bench.schedules().await;
    assert_eq!(listed[1].last_start_fired_at, None);
    assert!(!listed[1].enabled);
    assert_eq!(bench.timers().await.schedules, None);
    bench.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_schedule_cannot_be_given_is_refused_and_a_queue_that_goes_takes_itself_out_of_it() {
    let wall = TestWall::at("Asia/Kolkata", "2027-06-10T12:00");
    let mut bench = Bench::start_in(fresh_folder(), wall.clone());
    let night = bench.create_queue("Night", false).await;
    let refusals = [
        (
            CreateScheduleParams {
                on_complete: Some(OnComplete::Sleep),
                ..daily("Sleeps", "23:00", None, vec![night])
            },
            ErrorCode::Unsupported,
            "does not serve on_complete sleep",
        ),
        (
            CreateScheduleParams {
                recurrence: Recurrence::Once,
                ..daily("Passed", "2027-06-10T11:00", None, vec![night])
            },
            ErrorCode::BadRequest,
            "start has passed",
        ),
        (
            daily("Nobody", "23:00", None, vec![99]),
            ErrorCode::NotFound,
            "there is no queue 99",
        ),
    ];
    for (params, code, reason) in refusals {
        let answer = bench.ask(Command::SchedulesCreate(params)).await;
        assert!(!answer.ok, "{answer:?}");
        let error = answer.error.unwrap();
        assert_eq!(error.code, code, "{error:?}");
        assert!(error.message.contains(reason), "{error:?}");
    }
    assert!(bench.schedules().await.is_empty());

    // A time of an update is held against the other on record.
    let schedule = bench
        .create_schedule(daily("Nights", "23:00", Some("02:00"), vec![night]))
        .await;
    let answer = bench
        .ask(Command::SchedulesUpdate(UpdateScheduleParams {
            stop: Some("23:00".to_owned()),
            ..UpdateScheduleParams::of(schedule.id)
        }))
        .await;
    assert_eq!(
        answer.error.unwrap().message,
        "stop must be another time than start"
    );
    let answer = bench
        .ask(Command::SchedulesUpdate(UpdateScheduleParams {
            name: Some("Evenings".to_owned()),
            ..UpdateScheduleParams::of(schedule.id)
        }))
        .await;
    assert!(answer.ok, "{answer:?}");
    let told = bench
        .told_until(|event| matches!(event, Event::ScheduleUpdated(updated) if updated.name == "Evenings"))
        .await;
    // Nothing fired for it: its window is hours away.
    assert!(fired_in(&told).is_empty(), "{told:?}");

    // The one queue of the schedule is removed: the schedule names it no more, and is
    // disabled, and says so.
    let answer = bench
        .ask(Command::QueuesDelete(ipc_protocol::DeleteQueueParams {
            id: night,
            move_to: None,
        }))
        .await;
    assert!(answer.ok, "{answer:?}");
    let told = bench
        .told_until(|event| matches!(event, Event::ScheduleUpdated(updated) if !updated.enabled))
        .await;
    let Some(Event::ScheduleUpdated(updated)) = told.last() else {
        panic!("{told:?}");
    };
    assert!(updated.queues.is_empty());
    assert_eq!(bench.timers().await.schedules, None);

    // Gone is gone.
    let answer = bench
        .ask(Command::SchedulesDelete(IdParams { id: schedule.id }))
        .await;
    assert!(answer.ok, "{answer:?}");
    bench
        .told_until(|event| matches!(event, Event::ScheduleRemoved(removed) if removed.id == schedule.id))
        .await;
    let answer = bench
        .ask(Command::SchedulesDelete(IdParams { id: schedule.id }))
        .await;
    assert_eq!(answer.error.unwrap().code, ErrorCode::NotFound);
    assert!(bench.schedules().await.is_empty());
    bench.end().await;
}

/// Phase 7 (docs/roadmap.md, D117): the service says whether it has nothing to do, for the engine
/// process that ends by itself when nobody is connected. A schedule that is enabled is something
/// to do, and so is a download at work; a paused one is not.
#[tokio::test]
async fn the_service_says_whether_it_has_nothing_to_do() {
    let wall = TestWall::at("Europe/Berlin", "2026-03-10T09:00");
    let mut bench = Bench::start_in(fresh_folder(), wall);
    let mut idle = bench.idle.clone();
    // Nothing on record: nothing to do, once the records of the run before are sorted.
    tokio::time::timeout(Duration::from_secs(10), idle.wait_for(|idle| *idle))
        .await
        .expect("the service says it has nothing to do")
        .unwrap();

    // A schedule that is enabled keeps the engine: it may put something to work.
    let night = bench.create_queue("Night", false).await;
    let schedule = bench
        .create_schedule(daily("Tonight", "23:00", Some("23:30"), vec![night]))
        .await;
    tokio::time::timeout(Duration::from_secs(10), idle.wait_for(|idle| !*idle))
        .await
        .expect("a schedule is something to do")
        .unwrap();
    bench
        .update_schedule(UpdateScheduleParams {
            enabled: Some(false),
            ..UpdateScheduleParams::of(schedule.id)
        })
        .await;
    tokio::time::timeout(Duration::from_secs(10), idle.wait_for(|idle| *idle))
        .await
        .expect("a schedule that is disabled is nothing to do")
        .unwrap();

    // A download that waits in a queue that is idle is nothing the engine does; one at work is.
    let server = slow_server(Content::new(5, 2 * MIB));
    let waiting = bench.add_into(server.url("/night.bin"), night).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(*idle.borrow(), "a download in an idle queue is nothing to do");
    let answer = bench
        .ask(Command::QueuesStart(ipc_protocol::IdsParams { ids: vec![night] }))
        .await;
    assert!(answer.ok, "{answer:?}");
    tokio::time::timeout(Duration::from_secs(10), idle.wait_for(|idle| !*idle))
        .await
        .expect("a download at work is something to do")
        .unwrap();
    let answer = bench
        .ask(Command::DownloadsPause(ipc_protocol::IdsParams {
            ids: vec![waiting],
        }))
        .await;
    assert!(answer.ok, "{answer:?}");
    tokio::time::timeout(Duration::from_secs(10), idle.wait_for(|idle| *idle))
        .await
        .expect("a download that is paused is nothing to do")
        .unwrap();
}
