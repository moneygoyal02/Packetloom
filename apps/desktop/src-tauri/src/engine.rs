//! The engine beside the program: how the shell finds it, starts it and reaches it (Phase 7,
//! subphase 7B; docs/phase-7-plan.md, sections 4.3 and 4.4; docs/roadmap.md, D117).
//!
//! The engine is a process of its own, `packetloom-engine run`, which serves the protocol at
//! the local endpoint (`service_host::endpoint`). The shell is a client of it like any other:
//! every session of the shell's own, and every window's, is a connection to the endpoint. When
//! nothing answers there, the shell starts the engine from beside its own executable, hands it
//! the folder of a run that keeps to one, waits for the endpoint, and connects; a second start
//! is never made while one is on its way. An engine of another version that is found there is
//! used where it can serve this shell, and the log says so; one that cannot is left alone,
//! never shut down from under its downloads, and the shell says that the engine is unavailable
//! until it is gone (D117).
//!
//! The engine outlives the shell only when the user asks for it: with the setting
//! `engine.background` on, the quit offers to leave it at work, and the shell then ends none
//! of its sessions before it goes. Otherwise the quit asks the engine to shut down in order,
//! and waits for the process it started to end. From the moment the quit begins, nothing
//! starts the engine again, whatever asks for a session meanwhile: the tray, woken by the
//! last events of the engine's shutdown, found the endpoint gone and started a second engine
//! in the ninetieth run of the workflow, which outlived the program (docs/roadmap.md, D149).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ipc_protocol::brand;
use platform_services::endpoint::{EndpointNames, endpoint_names, run_suffix};
use platform_services::processes::{self, Started};
use service_host::endpoint::RemoteClient;
use tokio::sync::Notify;

/// How long the shell waits for the endpoint of an engine it has just started.
const START_PATIENCE: Duration = Duration::from_secs(5);
/// How often it tries the endpoint meanwhile.
const START_RETRY: Duration = Duration::from_millis(100);
/// How long the quit waits for the engine process to end after it was asked to shut down: as
/// long as the engine gives its downloads to end in order (`service_host::host::SHUTDOWN_GRACE`).
const SHUTDOWN_PATIENCE: Duration = Duration::from_secs(30);

/// Where the engine is, and how it is started.
pub struct EngineLink {
    names: EndpointNames,
    /// The folder of a run that keeps to one, handed to the engine as it was handed to the shell.
    folders: Option<PathBuf>,
    /// Whether this shell may start the engine. A test that serves an engine of its own says no.
    may_start: bool,
    /// The engine process this shell started, if it started one.
    process: Mutex<Option<Started>>,
    /// Held while a session is being opened, so that one engine is started at a time.
    opening: tokio::sync::Mutex<()>,
    /// Whether the last attempt to reach the engine succeeded.
    reachable: AtomicBool,
    /// Said when a session is opened after the engine was stopped or lost: whoever follows the
    /// engine's events takes them up again.
    reached_again: Notify,
    /// Whether the user stopped the engine from the tray: it is not started again by itself,
    /// only by something that needs it.
    stopped_by_the_user: AtomicBool,
    /// Whether the program is quitting and the engine is to end with it: from then on nothing
    /// starts the engine again, whatever asks for a session, and the quit waits for the
    /// process it asked to end.
    shutting_down: AtomicBool,
    /// How often this link started the engine, for the tests of the shell.
    starts: AtomicU32,
}

impl EngineLink {
    /// The link of an ordinary run, or of a run that keeps to `folders`: the endpoint is named
    /// by the product's identifier and, for such a run, the hash of its folder, as the engine
    /// names it for the same folder.
    ///
    /// # Errors
    ///
    /// If the endpoint cannot be named: on Windows, if the user's SID cannot be read.
    pub fn for_run(folders: Option<&Path>) -> io::Result<Self> {
        let names = endpoint_names(brand::IDENTIFIER, folders.map(run_suffix).as_deref())?;
        Ok(Self::new(names, folders.map(Path::to_path_buf), true))
    }

    /// The same link, which starts nothing: for a launch that is to end an engine left at work
    /// and never to start one (`--quit --now` with no program running; Phase 12, subphase 12D).
    ///
    /// # Errors
    ///
    /// As [`EngineLink::for_run`].
    pub fn reaching(folders: Option<&Path>) -> io::Result<Self> {
        let names = endpoint_names(brand::IDENTIFIER, folders.map(run_suffix).as_deref())?;
        Ok(Self::new(names, folders.map(Path::to_path_buf), false))
    }

    /// A link to the endpoint `names`, which starts the engine when `may_start` and nothing
    /// serves there.
    pub fn new(names: EndpointNames, folders: Option<PathBuf>, may_start: bool) -> Self {
        Self {
            names,
            folders,
            may_start,
            process: Mutex::new(None),
            opening: tokio::sync::Mutex::new(()),
            reachable: AtomicBool::new(false),
            reached_again: Notify::new(),
            stopped_by_the_user: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            starts: AtomicU32::new(0),
        }
    }

    /// The names of the engine's doors.
    pub fn names(&self) -> &EndpointNames {
        &self.names
    }

    /// Whether the last attempt to reach the engine succeeded.
    pub fn is_reachable(&self) -> bool {
        self.reachable.load(Ordering::SeqCst)
    }

    /// Opens a session with the engine: a connection to its main door. Where nothing serves
    /// there, the engine is started first, if this shell may start it and is not quitting, and
    /// the session is opened when the endpoint answers. `None` where the engine could not be
    /// reached, which the log says.
    pub async fn session(&self) -> Option<RemoteClient> {
        let _one_at_a_time = self.opening.lock().await;
        match RemoteClient::connect(&self.names.main).await {
            Ok(client) => return Some(self.reached(client)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(%error, "the engine's endpoint could not be reached");
                self.reachable.store(false, Ordering::SeqCst);
                return None;
            }
        }
        if !self.may_start {
            self.reachable.store(false, Ordering::SeqCst);
            return None;
        }
        if self.is_shutting_down() {
            // The engine the quit asked to shut down is gone, or on its way: nothing starts
            // another in its place, whoever asks.
            tracing::debug!("the engine ends with the program and is not started again");
            self.reachable.store(false, Ordering::SeqCst);
            return None;
        }
        if let Err(error) = self.start() {
            tracing::error!(%error, "the engine could not be started");
            self.reachable.store(false, Ordering::SeqCst);
            return None;
        }
        let patience = Instant::now() + START_PATIENCE;
        loop {
            tokio::time::sleep(START_RETRY).await;
            match RemoteClient::connect(&self.names.main).await {
                Ok(client) => return Some(self.reached(client)),
                Err(error) => {
                    if Instant::now() >= patience {
                        tracing::error!(%error, "the engine was started and its endpoint did not answer in time");
                        self.reachable.store(false, Ordering::SeqCst);
                        return None;
                    }
                    if let Some(code) = self.process_ended() {
                        tracing::error!(?code, "the engine ended before its endpoint answered");
                        self.reachable.store(false, Ordering::SeqCst);
                        return None;
                    }
                }
            }
        }
    }

    fn reached(&self, client: RemoteClient) -> RemoteClient {
        let was_reachable = self.reachable.swap(true, Ordering::SeqCst);
        if !was_reachable {
            self.stopped_by_the_user.store(false, Ordering::SeqCst);
            // One permit, kept for a waiter that comes later: whoever waits looks at
            // `is_reachable` as well.
            self.reached_again.notify_one();
        }
        client
    }

    /// Says that the engine is gone: its sessions ended without being asked to.
    pub fn lost(&self) {
        self.reachable.store(false, Ordering::SeqCst);
    }

    /// Says that the user stopped the engine from the tray. Nothing starts it again by itself;
    /// the next session that is asked for does.
    pub fn stopped_by_the_user(&self) {
        self.stopped_by_the_user.store(true, Ordering::SeqCst);
        self.reachable.store(false, Ordering::SeqCst);
    }

    /// Whether the engine was stopped by the user and not reached since.
    pub fn is_stopped_by_the_user(&self) -> bool {
        self.stopped_by_the_user.load(Ordering::SeqCst)
    }

    /// Says that the program is quitting: from here on no session that is asked for starts
    /// the engine, whether the quit asks it to shut down or leaves it at work.
    pub fn shutting_down(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
    }

    /// Whether the program is quitting.
    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::SeqCst)
    }

    /// How often this link started the engine.
    #[cfg(test)]
    pub(crate) fn starts(&self) -> u32 {
        self.starts.load(Ordering::SeqCst)
    }

    /// Waits until a session is opened again after the engine was stopped or lost.
    pub async fn reached_again(&self) {
        self.reached_again.notified().await;
    }

    /// Starts the engine beside this program's executable, with the folder of the run where
    /// there is one, and nothing else.
    fn start(&self) -> io::Result<()> {
        // Counted as tried, whether or not the program is there to be started.
        self.starts.fetch_add(1, Ordering::SeqCst);
        let program = processes::program_beside(brand::ENGINE_PROGRAM)?;
        let mut arguments: Vec<OsString> = vec![OsString::from("run")];
        if let Some(folders) = &self.folders {
            arguments.push(OsString::from("--folders"));
            arguments.push(folders.as_os_str().to_owned());
        }
        let started = processes::start_detached(&program, &arguments)?;
        tracing::info!(process = started.id(), program = %program.display(), "the engine was started");
        *lock(&self.process) = Some(started);
        Ok(())
    }

    /// Whether the engine process this shell started has ended, and with what code.
    fn process_ended(&self) -> Option<Option<i32>> {
        lock(&self.process).as_mut().and_then(Started::has_ended)
    }

    /// The process identifier of the engine this shell started, while it runs.
    pub fn started_process(&self) -> Option<u32> {
        let mut process = lock(&self.process);
        let started = process.as_mut()?;
        if started.has_ended().is_some() {
            return None;
        }
        Some(started.id())
    }

    /// Waits for the engine to end after it was asked to shut down: for the process this
    /// shell started, until it has ended; for an engine another program started, until its
    /// endpoint answers no more. Bounded by the grace the engine gives its downloads. Returns
    /// whether it ended within that.
    ///
    /// The process waited for is the one that was asked, taken out of its place here: were
    /// another put there meanwhile, the wait would be for the wrong one (which nothing does
    /// once the quit has begun, since [`EngineLink::shutting_down`] holds every start).
    pub fn wait_for_the_end(&self) -> bool {
        let mut asked = lock(&self.process).take();
        let patience = Instant::now() + SHUTDOWN_PATIENCE;
        let ended = loop {
            let ended = match asked.as_mut() {
                Some(started) => started.has_ended().is_some(),
                None => !self.names_answer(),
            };
            if ended {
                break true;
            }
            if Instant::now() >= patience {
                tracing::warn!(
                    process = asked.as_ref().map(Started::id),
                    "the engine did not end in time after it was asked to shut down"
                );
                break false;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        self.reachable.store(false, Ordering::SeqCst);
        ended
    }

    /// Whether anything serves the main door at this moment, asked on a runtime of a moment's
    /// own: the question is asked from an ordinary thread, at the end of the program.
    fn names_answer(&self) -> bool {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return false;
        };
        let name = self.names.main.clone();
        runtime.block_on(async move {
            match RemoteClient::connect(&name).await {
                Ok(_client) => true,
                Err(_) => false,
            }
        })
    }
}

/// Locks a mutex whose data stays valid even if another thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) mod testing {
    //! An engine for the tests of the shell: a service host in a folder of the test's own,
    //! served at doors of the test's own on a thread of its own, as the engine process serves
    //! its doors. The link the tests are given reaches it and starts nothing.

    use std::path::Path;
    use std::sync::mpsc;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use service_host::endpoint::{self, Doors, Policy};
    use service_host::{HostConfig, ServiceHost};
    use tokio::sync::oneshot;

    use super::*;

    pub(crate) struct TestEngine {
        pub(crate) names: EndpointNames,
        signal: Option<oneshot::Sender<()>>,
        serving: Option<JoinHandle<()>>,
    }

    impl TestEngine {
        /// Serves an engine on the folders of `folder`, laid out as a run that keeps to it.
        pub(crate) fn start(folder: &Path) -> Self {
            let own = platform_services::paths::layout_below(folder);
            let mut config = HostConfig::new(own);
            // The folder of a test is no cloud folder, wherever the repository lies.
            config.cloud_sync_roots.clear();
            config.worker_threads = 2;
            Self::start_with(folder, config)
        }

        pub(crate) fn start_with(folder: &Path, config: HostConfig) -> Self {
            let host = ServiceHost::start(config).expect("the engine of the test starts");
            let names = endpoint_names("test.packetloom.shell", Some(&run_suffix(folder)))
                .expect("the doors of the test are named");
            let (send_signal, signal) = oneshot::channel::<()>();
            let (bound, is_bound) = mpsc::channel();
            let door_names = names.clone();
            let serving = std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("the runtime of the test's engine");
                let policy = Policy {
                    grace: Duration::from_secs(60),
                    ends_when_idle: false,
                    ..Policy::default()
                };
                let _how = runtime.block_on(async {
                    let doors = Doors::bind(&door_names).expect("the doors of the test are bound");
                    bound.send(()).expect("the test waits");
                    endpoint::serve(&host, doors, policy, async move {
                        let _ = signal.await;
                    })
                    .await
                });
                drop(runtime);
                host.shutdown();
            });
            is_bound
                .recv_timeout(Duration::from_secs(10))
                .expect("the doors of the test are bound in time");
            Self {
                names,
                signal: Some(send_signal),
                serving: Some(serving),
            }
        }

        /// A link to this engine, which starts nothing.
        pub(crate) fn link(&self) -> EngineLink {
            EngineLink::new(self.names.clone(), None, false)
        }

        /// Ends the engine, as a signal of the session ends the engine process, and waits for it.
        pub(crate) fn end(&mut self) {
            if let Some(signal) = self.signal.take() {
                let _ = signal.send(());
            }
            if let Some(serving) = self.serving.take() {
                let _ = serving.join();
            }
        }
    }

    impl Drop for TestEngine {
        fn drop(&mut self) {
            self.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use ipc_protocol::{RequestEnvelope, method};
    use serde_json::{Value, json};
    use service_host::EngineClient;

    use super::testing::TestEngine;
    use super::*;

    #[test]
    fn a_link_reaches_an_engine_that_serves_and_says_when_it_is_gone() {
        let folder = test_support::scratch_dir();
        let mut engine = TestEngine::start(folder.path());
        let link = engine.link();
        assert!(!link.is_reachable());
        tauri::async_runtime::block_on(async {
            let client = link.session().await.expect("the engine of the test answers");
            assert!(link.is_reachable());
            let hello =
                json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } });
            let answer = client
                .request(RequestEnvelope::new(1, method::ENGINE_HELLO, hello))
                .await;
            assert!(answer.ok, "{answer:?}");
            drop(client);
        });
        engine.end();
        // Nothing serves the names now, and this link may start nothing: it says so.
        tauri::async_runtime::block_on(async {
            assert!(link.session().await.is_none());
        });
        assert!(!link.is_reachable());
        assert!(link.started_process().is_none());
    }

    #[test]
    fn a_link_that_may_start_the_engine_and_finds_no_program_beside_this_one_says_so() {
        let names = endpoint_names("test.packetloom.shell", Some("0123456789ab")).unwrap();
        let link = EngineLink::new(names, None, true);
        tauri::async_runtime::block_on(async {
            // The tests' program has no engine beside it: the start fails at once, without a wait.
            let began = Instant::now();
            assert!(link.session().await.is_none());
            assert!(began.elapsed() < START_PATIENCE, "{:?}", began.elapsed());
        });
        assert!(!link.is_reachable());
        assert_eq!(link.starts(), 1);
        // Once the program quits, nothing is started, and nothing is tried.
        link.shutting_down();
        tauri::async_runtime::block_on(async {
            assert!(link.session().await.is_none());
        });
        assert_eq!(link.starts(), 1);
    }

    #[test]
    fn a_run_that_keeps_to_a_folder_names_its_endpoint_by_that_folder() {
        let scratch = test_support::scratch_dir();
        let root = scratch.path().join("a run");
        let of_the_run = EngineLink::for_run(Some(&root)).unwrap();
        let of_the_user = EngineLink::for_run(None).unwrap();
        assert_ne!(of_the_run.names(), of_the_user.names());
        assert_eq!(
            of_the_run.names(),
            &endpoint_names(brand::IDENTIFIER, Some(&run_suffix(&root))).unwrap()
        );
        assert_eq!(
            of_the_user.names(),
            &endpoint_names(brand::IDENTIFIER, None).unwrap()
        );
        assert_eq!(of_the_run.folders.as_deref(), Some(root.as_path()));
        let _ = Value::Null;
    }
}
