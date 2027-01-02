//! Starting, running and stopping the program.
//!
//! Three things the user can do are kept apart here: closing the window, quitting the program and
//! stopping the engine. Closing the window ends the window. Whether the program goes on without it
//! is the user's "close button" setting. The engine is a process of its own since Phase 7
//! (`crate::engine`): it stops when the program quits, unless the user has the program leave
//! it at work (the setting `engine.background` and the third answer of the quit's question;
//! docs/roadmap.md, D117), and the tray can stop it while the program runs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use ipc_protocol::{
    ClientInfo, CloseButton, FiredWhat, GeneralSettings, HelloParams, OnComplete, PROTOCOL_VERSION,
    RequestEnvelope, Role, ScheduleFired, Settings, Theme, Topic, TopicsParams, event, method,
};
use platform_services::AppPaths;
use serde::Serialize;
use serde_json::Value;
use service_host::EngineClient;
use service_host::endpoint::RemoteClient;
use service_host::logging::{self, LogGuard};
use tauri::{App, AppHandle, Manager, RunEvent, Runtime, WindowEvent};

use crate::arguments::{Action, Launch, REFUSED_EXIT_CODE};
use crate::bridge::Bridge;
use crate::diagnostics::{Clock, Deliveries, IsolationTest, Moment, Timeline};
use crate::engine::EngineLink;
use crate::environment::Judgement;
use crate::folders;
use crate::picker::OneDialog;
use crate::{commands, tray, window};

/// How long the shell waits before it reaches for an engine that went without being asked to,
/// and how many times it tries before it leaves the engine to whoever needs it next.
const RECONNECT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
const RECONNECT_TRIES: u32 = 5;

pub struct ShellState {
    pub bridge: Bridge,
    pub timeline: Timeline,
    pub isolation: IsolationTest,
    /// The one dialog of the system the shell shows at a time: the one for choosing a folder.
    pub folder_dialog: OneDialog,
    /// What the bridge hands to the windows, counted in a run that was asked for the count.
    deliveries: Arc<Deliveries>,
    /// The folder the system WebView keeps its own files in.
    webview_folder: Option<PathBuf>,
    /// Whether a WebDriver drives this run, on a folder of its own (`Launch::webview_is_driven`):
    /// the window then lets the driver control its WebView (`window::create`).
    webview_driven: bool,
    /// Which of the WebView's folders the window that is open started in, and when the window
    /// of each was last closed: a window that is opened while both are held starts in the one
    /// let go of longer ago (`platform::isolate`; docs/roadmap.md, D93 and section 2.1, row 24).
    webview_folders: Mutex<WebViewFolders>,
    /// The settings the shell itself acts on, as the engine last reported them.
    preferences: Mutex<GeneralSettings>,
    /// Whether the engine keeps downloading after the program is quit, as the engine last
    /// reported the setting `engine.background` (docs/roadmap.md, D117).
    background: AtomicBool,
    tray_is_present: AtomicBool,
    quitting: AtomicBool,
    checking: AtomicBool,
    pub actions: tauri::async_runtime::Sender<String>,
    action_queue: Mutex<Option<tauri::async_runtime::Receiver<String>>>,
    questions: Mutex<Questions>,
    /// Whether the page of the window was told that nobody can see it: its window is minimised
    /// (`window::follow_minimising`).
    pub(crate) page_is_hidden: AtomicBool,
    /// Keeps the log writer running. Released last, so that the final lines reach the file.
    log_guard: Mutex<Option<LogGuard>>,
}

impl ShellState {
    pub fn new(
        engine: Option<EngineLink>,
        launch: &Launch,
        clock: Clock,
        log_guard: Option<LogGuard>,
        webview_folder: Option<PathBuf>,
    ) -> Self {
        let (actions, receiver) = tauri::async_runtime::channel(8);
        let deliveries = Arc::new(Deliveries::new(clock, launch.delivery_report.clone()));
        Self {
            bridge: Bridge::new(engine, Arc::clone(&deliveries)),
            timeline: Timeline::new(clock, launch.timing_report.clone()),
            isolation: IsolationTest::new(
                launch.isolation_test_port,
                launch.isolation_test_outward,
                launch.isolation_report.clone(),
            ),
            folder_dialog: OneDialog::default(),
            deliveries,
            webview_folder,
            webview_driven: launch.webview_is_driven(),
            webview_folders: Mutex::default(),
            preferences: Mutex::new(GeneralSettings::default()),
            background: AtomicBool::new(false),
            tray_is_present: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            checking: AtomicBool::new(false),
            actions,
            action_queue: Mutex::new(Some(receiver)),
            questions: Mutex::default(),
            page_is_hidden: AtomicBool::new(false),
            log_guard: Mutex::new(log_guard),
        }
    }

    pub fn webview_folder(&self) -> Option<&Path> {
        self.webview_folder.as_deref()
    }

    /// Whether the window lets a WebDriver control its WebView: a run the driver started, with
    /// the diagnostics on, that keeps to a folder of its own (`Launch::webview_is_driven`).
    pub fn webview_is_driven(&self) -> bool {
        self.webview_driven
    }

    /// When the window of each of the WebView's folders was last closed, as far as this run
    /// has seen: for the choice of the folder a new window starts in.
    pub fn webview_let_go(&self) -> LetGo {
        LetGo {
            at: lock(&self.webview_folders).let_go_at.clone(),
        }
    }

    /// The window that is open started its WebView in `folder`.
    pub fn webview_started_in(&self, folder: PathBuf) {
        lock(&self.webview_folders).in_use = Some(folder);
    }

    /// The window is gone: its folder is the one let go of now.
    fn webview_let_go_now(&self) {
        let mut folders = lock(&self.webview_folders);
        if let Some(folder) = folders.in_use.take() {
            folders.let_go_at.insert(folder, Instant::now());
        }
    }

    /// The theme for the window frame: the user's choice, or `None` to follow the system.
    pub fn native_theme(&self) -> Option<tauri::Theme> {
        match lock(&self.preferences).theme {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        }
    }

    fn remember(&self, settings: &Settings) {
        *lock(&self.preferences) = settings.general;
        let background = settings.engine.as_ref().is_some_and(|engine| engine.background);
        self.background.store(background, Ordering::SeqCst);
    }

    /// Whether the engine keeps downloading after the program is quit, by the settings as the
    /// engine last reported them.
    pub fn engine_keeps_downloading(&self) -> bool {
        self.background.load(Ordering::SeqCst)
    }

    fn stays_in_tray(&self) -> bool {
        stays_in_tray(
            lock(&self.preferences).close_button,
            self.tray_is_present.load(Ordering::SeqCst),
            self.quitting.load(Ordering::SeqCst),
        )
    }

    /// Stops the engine, then the log writer. Blocks until the database is closed.
    fn shut_down(&self) {
        self.bridge.shut_down();
        // After the engine has stopped, which has nothing more for a window: the count is whole.
        self.deliveries.write();
        drop(lock(&self.log_guard).take());
    }
}

/// The WebView's folders as this run has used them (`ShellState::webview_folders`).
#[derive(Debug, Default)]
struct WebViewFolders {
    in_use: Option<PathBuf>,
    let_go_at: HashMap<PathBuf, Instant>,
}

/// When the window of each of the WebView's folders was last closed, for the choice of the
/// folder a new window starts in (`platform::isolate`).
#[derive(Debug, Clone, Default)]
pub struct LetGo {
    at: HashMap<PathBuf, Instant>,
}

impl LetGo {
    /// For a test: nothing let go of yet.
    #[cfg(test)]
    pub fn nothing() -> Self {
        Self::default()
    }

    /// For a test: `folder` let go of `ago` before now.
    #[cfg(test)]
    pub fn with(mut self, folder: &Path, ago: std::time::Duration) -> Self {
        let now = Instant::now();
        self.at
            .insert(folder.to_path_buf(), now.checked_sub(ago).unwrap_or(now));
        self
    }

    /// When the window of `folder` was last closed, if one was in this run.
    pub fn at(&self, folder: &Path) -> Option<Instant> {
        self.at.get(folder).copied()
    }
}

/// Whether the program goes on running once its last window has been closed.
///
/// Without a tray icon there would be no way back to a hidden program, so it quits whatever the
/// setting says.
fn stays_in_tray(close_button: CloseButton, tray_is_present: bool, quitting: bool) -> bool {
    close_button == CloseButton::Tray && tray_is_present && !quitting
}

/// Runs the program until it quits and returns its exit code.
pub fn run(launch: Launch, environment: Judgement, clock: Clock) -> ExitCode {
    // Before anything is set up, and before a running program could be handed this launch: a
    // launch that asked for what it cannot be given does nothing at all, and says so on its
    // standard error. One refusal is written to the log of the run as well (the audit of
    // subphase 11B, M-1): the one of the environment, which a program started by a double
    // click, with no console and no arguments, can meet, and would be refused in silence
    // otherwise; a refusal of an argument was typed, and is answered where it was typed.
    if let Some(refusal) = &launch.refused {
        eprintln!("{refusal}");
        if matches!(refusal, crate::arguments::Refusal::WebViewEnvironment { .. }) {
            note_the_refusal(&launch, refusal);
        }
        return ExitCode::from(REFUSED_EXIT_CODE);
    }

    let builder = tauri::Builder::default()
        // Registered first: a second launch has to be handed to the running program before
        // anything else is set up.
        .plugin(tauri_plugin_single_instance::init(
            |app, arguments, _directory| {
                second_launch(app, arguments);
            },
        ))
        .invoke_handler(commands::handler())
        .setup(move |app| {
            start(app, &launch, &environment, clock);
            Ok(())
        });

    match builder.build(context()) {
        Ok(app) => {
            let code = app.run_return(on_run_event);
            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Err(error) => {
            eprintln!("the application could not start: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The configuration, the capability files and the bundled interface, embedded at build time.
///
/// The macro is expanded here and nowhere else, so that the program and its tests use the same one.
pub fn context<R: Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

/// Reached only by the first running instance; a later launch is handled by [`second_launch`].
fn start<R: Runtime>(app: &mut App<R>, launch: &Launch, environment: &Judgement, clock: Clock) {
    let handle = app.handle().clone();
    match launch.action {
        Action::Quit => {
            // Nothing else is running, so there is nothing to quit and nothing to start.
            handle.exit(0);
            return;
        }
        Action::QuitNow => {
            // Nothing of the program is running; an engine may be, left at work by a quit that
            // kept it downloading (D117). An installer that is about to replace the programs
            // asks for its end as well: in order, its downloads paused and queued again.
            handle.exit(i32::from(end_what_is_left_at_work(launch.folders.as_deref())));
            return;
        }
        Action::Show => {}
    }

    // Where this run keeps its files: where the system says, or below the folder it was given
    // (`folders`). Nothing else in the shell asks the system for a folder of the user.
    let folders = folders::of_run(&handle.config().identifier, launch.folders.as_deref());
    let log_guard = folders.as_ref().and_then(|folders| start_logging(&folders.own));
    if launch.folders.is_some() {
        tracing::info!("this run was given a folder and keeps everything it writes below it");
    }
    // What the environment held of the WebView's variables, by name (`environment`): a refused
    // one never gets here, so what is left is kept on purpose or passes.
    if !environment.kept.is_empty() {
        tracing::info!(
            variables = ?environment.kept,
            "this run keeps variables of the WebView in its environment, as it was told to: the WebView is not the one the program starts on its own"
        );
    }
    if !environment.passed.is_empty() {
        tracing::info!(
            variables = ?environment.passed,
            "the environment holds variables of how the WebView draws, which pass"
        );
    }
    let scratch = folders.as_ref().map(|folders| folders.own.cache_dir.clone());
    let webview_folder = folders.as_ref().map(folders::RunFolders::webview);
    // The engine is a process beside this one, on the same folders (`crate::engine`): the link
    // names its endpoint by the folder of the run, as the engine does. If the engine cannot be
    // reached, the window still opens and says so.
    let engine = folders
        .as_ref()
        .and_then(|_| link_to_the_engine(launch.folders.as_deref()));

    let state = ShellState::new(engine, launch, clock, log_guard, webview_folder);
    app.manage(state);
    let state = handle.state::<ShellState>();

    match tray::create(&handle, &window::product_name(&handle), scratch.as_deref()) {
        Ok(()) => state.tray_is_present.store(true, Ordering::SeqCst),
        Err(error) => tracing::warn!(%error, "no tray icon; closing the window will quit"),
    }
    if let Some(receiver) = lock(&state.action_queue).take() {
        tray::commands(&handle, receiver);
    }
    if follow_settings(&handle) {
        state.timeline.mark(Moment::EngineReady);
    }
    window::show(&handle);
}

/// `--quit --now` with no program running: an engine left at work at the endpoint of this run
/// is asked to shut down in order and waited for (Phase 12, subphase 12D). The exit code of
/// the launch: 0 with nothing at the endpoint or an engine that ended, 1 with one that did not
/// end within the grace it gives its downloads. Said on the standard error, where an
/// installer's log reads it; this launch keeps no log of its own.
fn end_what_is_left_at_work(folders: Option<&Path>) -> u8 {
    let link = match EngineLink::reaching(folders) {
        Ok(link) => link,
        Err(error) => {
            eprintln!("packetloom: the engine's endpoint could not be named: {error}");
            return 1;
        }
    };
    match crate::bridge::end_an_engine_left_at_work(&link) {
        crate::bridge::EngineEnd::NothingServed => {
            eprintln!("packetloom: nothing was running");
            0
        }
        crate::bridge::EngineEnd::Ended => {
            eprintln!(
                "packetloom: nothing of the program was running; the engine at its endpoint was asked to end in order, and ended"
            );
            0
        }
        crate::bridge::EngineEnd::StillThere => {
            eprintln!(
                "packetloom: the engine at its endpoint was asked to end in order and did not end in time"
            );
            1
        }
    }
}

/// The link to the engine of this run, which names the endpoint by the folder the run keeps to.
fn link_to_the_engine(folders: Option<&Path>) -> Option<EngineLink> {
    match EngineLink::for_run(folders) {
        Ok(link) => {
            tracing::info!(endpoint = %link.names().main, "the engine is reached at its endpoint");
            Some(link)
        }
        Err(error) => {
            tracing::error!(%error, "the engine's endpoint could not be named");
            None
        }
    }
}

fn start_logging(folders: &AppPaths) -> Option<LogGuard> {
    match logging::init(&folders.logs_dir) {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("logging could not start: {error}");
            None
        }
    }
}

/// A refused launch, written to the log of the run it would have been, in the folder that run
/// would have kept its log in (`folders::of_run`, as `start` finds it): the one line, with the
/// time, and nothing of the environment's values. Nothing else is started; a folder that
/// cannot be found or written leaves the refusal on the standard error alone.
fn note_the_refusal(launch: &Launch, refusal: &crate::arguments::Refusal) {
    let identifier = context::<tauri::Wry>().config().identifier.clone();
    let Some(folders) = folders::of_run(&identifier, launch.folders.as_deref()) else {
        return;
    };
    let Ok(guard) = logging::init(&folders.own.logs_dir) else {
        return;
    };
    tracing::error!(%refusal, "the launch was refused, and nothing was started");
    // The guard flushes the line when it is let go of.
    drop(guard);
}

/// Reads the settings the shell itself acts on, and keeps following them; and follows the
/// schedules, for the one thing of theirs that is the shell's to do: a window that ended with
/// nothing left and says the program quits (`quit_app`; docs/api.md, section 1.15).
///
/// The shell is a client of the engine like any other: it shakes hands, subscribes and reads. The
/// first read happens before the window exists, so that the window opens in the right theme;
/// returns whether the engine answered it. Since Phase 7 the engine is a process of its own, and
/// a session can end under the shell: when the engine goes without being asked to, the shell
/// reaches for it again, starting it anew where nothing serves, and loads the page of the
/// window again, which begins from a clean handshake (`crate::engine`). An engine the user
/// stopped from the tray is not started again by itself: the shell waits until something that
/// needs the engine has started it, and takes its following up then. An engine that refuses the
/// shell's handshake (one of another protocol; D117 and D123) is left as it is and asked again
/// at every wait, with no session held open to it meanwhile, so that it may end by itself when
/// it has nothing to do; the shell starts its own the moment nothing serves the endpoint.
fn follow_settings<R: Runtime>(app: &AppHandle<R>) -> bool {
    let first = tauri::async_runtime::block_on(reach(app));
    let session = match first {
        Reached::Session(client) => Some(client),
        Reached::Refused => {
            tracing::warn!(
                "the engine at the endpoint did not take the shell's handshake or its first request: it is left as it is, and the shell reaches for the engine again every {} s, starting its own once nothing serves",
                RECONNECT_WAIT.as_secs()
            );
            None
        }
        Reached::Unreachable => {
            tracing::warn!("the engine could not be reached: the shell uses the default settings");
            return false;
        }
    };
    let ready = session.is_some();
    let updates = tray::watch(app);
    let _initial = updates.try_send(());

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut session = session;
        let mut lost_in_a_row = 0;
        let mut refused_before = session.is_none();
        loop {
            let client = match session.take() {
                Some(client) => client,
                None => match reconnect(&app, lost_in_a_row).await {
                    Reached::Session(client) => {
                        lost_in_a_row = 0;
                        refused_before = false;
                        client
                    }
                    // An engine that refuses the shell is waited out, not counted: the shell
                    // asks again at every wait, and starts its own the moment nothing serves.
                    // Said once, not at every wait.
                    Reached::Refused => {
                        lost_in_a_row = 0;
                        if !refused_before {
                            refused_before = true;
                            tracing::warn!(
                                "the engine at the endpoint did not take the shell's handshake or its first request: it is left as it is, and the shell reaches for the engine again every {} s, starting its own once nothing serves",
                                RECONNECT_WAIT.as_secs()
                            );
                        }
                        tokio::time::sleep(RECONNECT_WAIT).await;
                        continue;
                    }
                    Reached::Unreachable => {
                        lost_in_a_row += 1;
                        if lost_in_a_row >= RECONNECT_TRIES {
                            tracing::warn!(
                                "the engine could not be reached again; whatever needs it next starts it"
                            );
                            lost_in_a_row = 0;
                            wait_until_reached_again(&app).await;
                        } else {
                            tokio::time::sleep(RECONNECT_WAIT).await;
                        }
                        continue;
                    }
                },
            };
            follow(&app, &client, &updates).await;
            drop(client);
            let state = app.state::<ShellState>();
            if state.quitting.load(Ordering::SeqCst) {
                break;
            }
            // The session ended without a quit: the engine is gone, or was stopped from the
            // tray. The windows are told what they hold is stale once the engine is back.
            if let Some(link) = state.bridge.link() {
                if link.is_stopped_by_the_user() {
                    tracing::info!("the engine was stopped; the shell waits for whatever starts it again");
                    wait_until_reached_again(&app).await;
                } else {
                    link.lost();
                    tracing::warn!("the session with the engine ended; the shell reaches for it again");
                    tokio::time::sleep(RECONNECT_WAIT).await;
                }
            }
        }
    });
    ready
}

/// What reaching for the engine came to.
enum Reached {
    /// A session on which the handshake, the subscription and the first reading of the
    /// settings went through, and which is followed from here.
    Session(RemoteClient),
    /// Something serves the endpoint and did not take the shell's handshake or its first
    /// request: an engine of another protocol, for one. It is left as it is, never shut down
    /// from under its downloads (D117), and the shell holds no session with it.
    Refused,
    /// Nothing serves the endpoint and nothing could be started, or the system refused.
    Unreachable,
}

/// Opens a session with the engine, shakes hands, subscribes and reads the settings, which the
/// shell remembers. A session that was refused is dropped at once, and the link told that the
/// engine is not the shell's to use: an engine of another protocol with nothing to do ends by
/// itself only with nobody connected to it, and the shell starts its own once it is gone.
async fn reach<R: Runtime>(app: &AppHandle<R>) -> Reached {
    let state = app.state::<ShellState>();
    let Some(client) = state.bridge.connect().await else {
        return Reached::Unreachable;
    };
    match subscribe_and_read(&client).await {
        Some(settings) => {
            state.remember(&settings);
            Reached::Session(client)
        }
        None => {
            drop(client);
            if let Some(link) = state.bridge.link() {
                link.lost();
            }
            Reached::Refused
        }
    }
}

/// Follows the settings and the schedules on one session, until it ends.
async fn follow<R: Runtime>(
    app: &AppHandle<R>,
    client: &RemoteClient,
    updates: &tauri::async_runtime::Sender<()>,
) {
    let Some(mut events) = client.take_events() else {
        return;
    };
    // The numbers of this session's requests: three were made before this task began.
    let mut asked = 3;
    while let Some(announcement) = events.recv().await {
        // The tray's summary follows the downloads, and its menu the queues and the
        // settings (Phase 6, subphase 6F).
        if matches!(
            announcement.event.as_str(),
            event::DOWNLOAD_ADDED
                | event::DOWNLOAD_UPDATED
                | event::DOWNLOAD_REMOVED
                | event::QUEUE_ADDED
                | event::QUEUE_UPDATED
                | event::QUEUE_REMOVED
                | event::SETTINGS_CHANGED
                | event::EVENTS_LOST
        ) {
            let _pending = updates.try_send(());
        }
        if announcement.event == event::SCHEDULE_FIRED {
            match serde_json::from_value::<ScheduleFired>(announcement.data) {
                Ok(fired) => quit_if_a_schedule_says_so(app, &fired),
                Err(error) => tracing::warn!(%error, "a schedule event could not be read"),
            }
            continue;
        }
        let settings = match announcement.event.as_str() {
            event::SETTINGS_CHANGED => match serde_json::from_value::<Settings>(announcement.data) {
                Ok(settings) => Some(settings),
                Err(error) => {
                    tracing::warn!(%error, "a settings event could not be read");
                    None
                }
            },
            // The shell did not read its events as fast as they came, and some were
            // dropped: what it holds of the settings may be out of date, so it reads them
            // again (docs/api.md, section 1.7).
            event::EVENTS_LOST => {
                asked += 1;
                ask(client, asked, method::SETTINGS_GET, &Value::Null)
                    .await
                    .and_then(|settings| serde_json::from_value::<Settings>(settings).ok())
            }
            _ => None,
        };
        if let Some(settings) = settings {
            let state = app.state::<ShellState>();
            state.remember(&settings);
            app.set_theme(state.native_theme());
        }
    }
}

/// Reaches for the engine again after its session ended: opens a session, subscribes and
/// reads as at the start, and has the windows load their pages again, since what they hold
/// is of an engine that is gone.
async fn reconnect<R: Runtime>(app: &AppHandle<R>, tried_before: u32) -> Reached {
    let reached = reach(app).await;
    let Reached::Session(client) = reached else {
        return reached;
    };
    tracing::info!(tried_before, "the engine is reached again");
    let _ = app.run_on_main_thread({
        let app = app.clone();
        move || {
            app.set_theme(app.state::<ShellState>().native_theme());
            for window in app.webview_windows().values() {
                if let Err(error) = window.reload() {
                    tracing::warn!(%error, "a window's page could not be loaded again");
                }
            }
        }
    });
    Reached::Session(client)
}

/// Waits until a session with the engine is opened by whatever needs it: the shell reaches for
/// it itself afterwards, and loads the pages of the windows again.
async fn wait_until_reached_again<R: Runtime>(app: &AppHandle<R>) {
    let link = app.state::<ShellState>().bridge.link().cloned();
    let Some(link) = link else {
        return std::future::pending().await;
    };
    while !link.is_reachable() {
        link.reached_again().await;
    }
}

/// A schedule's window ended with nothing left for its queues to do, and the schedule says what
/// happens then. `quit_app` is the shell's to do: the program quits as `--quit` quits with
/// nothing at work, and asks nobody. The question the close button asks while downloads are at
/// work (docs/roadmap.md, D93) is for the user's hand on the window; a schedule is the user's
/// word given in advance, and a question nobody is there to answer would hold the quit for ever.
/// Downloads at work in other queues are ended in order by the engine's shutdown, as they are
/// by any quit, and go on at the next start; the engine's log counts them.
fn quit_if_a_schedule_says_so<R: Runtime>(app: &AppHandle<R>, fired: &ScheduleFired) {
    if fired.what != FiredWhat::Completed || fired.on_complete != Some(OnComplete::QuitApp) {
        return;
    }
    tracing::info!(
        schedule = fired.id,
        "a schedule's window ended with nothing left, and the schedule says the program quits"
    );
    quit(app);
}

async fn subscribe_and_read(client: &RemoteClient) -> Option<Settings> {
    let hello = handshake(client).await?;
    // An engine of another version that serves this protocol is used as it is, and said
    // (D117): the handshake has settled the protocol, and the version is a word of the log.
    let engine_version = hello["engine_version"].as_str().unwrap_or("?");
    if engine_version != env!("CARGO_PKG_VERSION") {
        tracing::warn!(
            engine = engine_version,
            program = env!("CARGO_PKG_VERSION"),
            "the engine is of another version than this program, and serves its protocol: it is used as it is"
        );
    }
    let topics = TopicsParams {
        topics: vec![Topic::Settings, Topic::Downloads, Topic::Queues],
    };
    ask(client, 2, method::EVENTS_SUBSCRIBE, &topics).await?;
    let settings = ask(client, 3, method::SETTINGS_GET, &Value::Null).await?;
    serde_json::from_value(settings).ok()
}

pub(crate) async fn handshake(client: &RemoteClient) -> Option<Value> {
    let hello = HelloParams {
        protocols: vec![PROTOCOL_VERSION],
        client: ClientInfo {
            role: Role::Ui,
            name: env!("CARGO_PKG_NAME").to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        },
    };
    ask(client, 1, method::ENGINE_HELLO, &hello).await
}

pub(crate) async fn ask<P: Serialize>(
    client: &RemoteClient,
    id: u64,
    method_name: &str,
    params: &P,
) -> Option<Value> {
    let params = serde_json::to_value(params).ok()?;
    let response = client
        .request(RequestEnvelope::new(id, method_name, params))
        .await;
    if response.ok {
        response.result
    } else {
        tracing::warn!(method = method_name, error = ?response.error, "the engine refused a request from the shell");
        None
    }
}

/// Another launch of the program was handed to this one. Its arguments say what it wanted.
///
/// The launch that was handed over waits until this returns, so nothing that takes long is done
/// here: what it wanted is done after it was told that it was heard.
fn second_launch<R: Runtime>(app: &AppHandle<R>, arguments: Vec<String>) {
    // A launch that was told to quit and found nothing running has set nothing up and is on its
    // way out (`start`): it has no window to show and nothing to quit.
    if app.try_state::<ShellState>().is_none() {
        return;
    }
    // Diagnostic arguments belong to the launch that starts the program, never to a later one.
    let launch = Launch::parse(arguments.into_iter().skip(1), false);
    match launch.action {
        Action::Quit => request_quit(app),
        Action::QuitNow => quit_now(app),
        Action::Show => show_later(app),
    }
}

/// `--quit --now` handed to the running program (Phase 12, subphase 12D; D93, point 5): the
/// program quits without its question, whatever is at work, and takes the engine down in order
/// as every quit does (`Bridge::shut_down`: every download at work paused and queued again, the
/// records whole), never leaving it at work. For an installer that replaces the programs; the
/// tray's Quit, the close button and a plain `--quit` keep the question.
fn quit_now<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<ShellState>();
    // A question that stands is answered by this word: the page's answer, should it come,
    // finds no question.
    lock(&state.questions).dismiss();
    tracing::info!("the program was asked to quit now, without the question: the engine ends with it");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        quit(&app);
    });
}

/// Brings the window to the front when the thread that runs the windows is free for it, and not
/// inside the call that asked.
///
/// A second launch is heard on the thread that runs the windows, and waits there for its answer,
/// ten seconds at the most. A window that was closed is created again on that thread, with its
/// WebView, which took 0.7 s on this project's machine at rest and, with its processors busy,
/// from five seconds to more than those ten, measured: the launch that was handed over ended
/// that much later, or gave up waiting (docs/roadmap.md, D93). From a task the request is handed
/// to the loop of the windows instead, which comes to it once the launch has its answer.
fn show_later<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        if let Err(error) = app.run_on_main_thread(move || window::show(&handle)) {
            tracing::warn!(%error, "the window could not be asked for");
        }
    });
}

/// What the page is asked before the program quits with downloads at work: under which number
/// the question stands, how many downloads are at work where the engine could say, whether
/// there is a tray to stay in, and whether the engine can be left at work (the setting
/// `engine.background`; docs/roadmap.md, D117).
#[derive(Clone, Copy, Serialize)]
pub struct Question {
    ticket: u64,
    active: Option<u64>,
    tray: bool,
    background: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Quit,
    Tray,
    Cancel,
    /// Quit, and leave the engine at work: offered when `engine.background` is on.
    Keep,
}

#[derive(Default)]
struct Questions {
    next: u64,
    waiting: Option<Question>,
    channel: Option<tauri::ipc::Channel<Question>>,
}

impl Questions {
    /// The question that stands is withdrawn: the quit that does not ask came (`quit_now`), and
    /// an answer to it, should one come from the page, finds no question.
    fn dismiss(&mut self) {
        self.waiting = None;
    }

    fn take(&mut self, ticket: u64, answer: Decision) -> Result<(), String> {
        let question = self
            .waiting
            .filter(|q| q.ticket == ticket)
            .ok_or("This question is no longer current.")?;
        if matches!(answer, Decision::Tray) && !question.tray {
            return Err("There is no tray icon.".to_owned());
        }
        if matches!(answer, Decision::Keep) && !question.background {
            return Err("The engine does not keep downloading after the program is quit.".to_owned());
        }
        self.waiting = None;
        Ok(())
    }
}

/// Lets the channel to a page go, beside the thread that runs the windows.
///
/// Letting a channel go tells its WebView so: Tauri evaluates a line of script in it. On the
/// thread that runs the windows that is done at once, in the middle of whatever that thread is
/// doing. A window that is being taken down still has its WebView at the moment the shell hears
/// of it, so a channel let go there calls into a WebView that is about to be closed. From a task
/// the line is handed to the loop of the windows, which comes to it when the window is gone and
/// tells nobody.
///
/// This was found while looking for why a window that was opened again on a busy machine took
/// many seconds to show its page, and it was not the reason: the times were the same with it
/// and without it (docs/roadmap.md, D93).
fn let_go(channel: Option<tauri::ipc::Channel<Question>>) {
    if let Some(channel) = channel {
        tauri::async_runtime::spawn(async move {
            drop(channel);
        });
    }
}

impl ShellState {
    pub fn subscribe_quit(&self, channel: tauri::ipc::Channel<Question>) {
        let mut questions = lock(&self.questions);
        // The page before this one is gone, and its channel goes: not while the questions are held.
        let before = questions.channel.replace(channel.clone());
        let waiting = questions.waiting;
        drop(questions);
        let_go(before);
        if let Some(question) = waiting {
            let _sent = channel.send(question);
        }
    }
}

pub fn answer_quit<R: Runtime>(
    window: &tauri::WebviewWindow<R>,
    ticket: u64,
    answer: Decision,
) -> Result<(), String> {
    let state = window.state::<ShellState>();
    lock(&state.questions).take(ticket, answer)?;
    match answer {
        Decision::Quit => quit(window.app_handle()),
        Decision::Keep => {
            state.bridge.keep_the_engine();
            quit(window.app_handle());
        }
        Decision::Tray => {
            // This answer is heard inside the WebView's own call to the shell. The window, and
            // the WebView with it, is closed when that call has returned, and not inside it.
            let window = window.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = window.destroy() {
                    tracing::warn!(%error, "the window could not be closed to the tray");
                }
            });
        }
        Decision::Cancel => {}
    }
    Ok(())
}

pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<ShellState>();
    if state.checking.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<ShellState>();
        // An engine that is not running is not started for the question: with no engine
        // reached, nothing is at work.
        let active = if state.bridge.engine_is_running() {
            match state.bridge.connect().await {
                Some(client) => {
                    if handshake(&client).await.is_some() {
                        tray::counts(&client, 2).await.map(tray::active)
                    } else {
                        None
                    }
                }
                None => Some(0),
            }
        } else {
            Some(0)
        };
        if active == Some(0) {
            quit(&app);
            return;
        }
        let (channel, question) = {
            let mut questions = lock(&state.questions);
            questions.next += 1;
            let question = Question {
                ticket: questions.next,
                active,
                tray: state.tray_is_present.load(Ordering::SeqCst),
                background: state.engine_keeps_downloading(),
            };
            questions.waiting = Some(question);
            (questions.channel.clone(), question)
        };
        state.checking.store(false, Ordering::SeqCst);
        if let Some(channel) = channel {
            let _sent = channel.send(question);
        }
        let handle = app.clone();
        let _shown = app.run_on_main_thread(move || window::show(&handle));
    });
}

/// Stops the engine from the tray (D117): it is asked to shut down in order, and whatever needs
/// it next starts it again. Offered only while the engine keeps downloading after a quit, since
/// otherwise the quit is the stop.
pub fn stop_engine<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<ShellState>();
        if state.bridge.stop_the_engine().await {
            tracing::info!("the engine was asked to stop from the tray");
        } else {
            tracing::warn!("the engine could not be asked to stop from the tray");
        }
    });
}

/// Quits the program: the window, the tray icon and the engine.
fn quit<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<ShellState>() {
        state.quitting.store(true, Ordering::SeqCst);
    }
    app.exit(0);
}

fn on_run_event<R: Runtime>(app: &AppHandle<R>, event: RunEvent) {
    // The state is absent only when this launch had nothing to do: `--quit` with nothing running.
    let Some(state) = app.try_state::<ShellState>() else {
        return;
    };
    match event {
        // The last window was closed.
        RunEvent::ExitRequested { code: None, api, .. } => {
            // Quit-on-close is intercepted before destruction. An explicit stay-in-tray
            // answer overrides that preference for this close only.
            if state.tray_is_present.load(Ordering::SeqCst) && !state.quitting.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
        // A window says that its size changed when it is minimised and when it is brought
        // back, and its page has to hear of both from here.
        RunEvent::WindowEvent {
            event: WindowEvent::CloseRequested { api, .. },
            ..
        } if !state.stays_in_tray() && !state.quitting.load(Ordering::SeqCst) => {
            api.prevent_close();
            request_quit(app);
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Resized(_),
            ..
        } => {
            if let Some(window) = app.get_webview_window(&label) {
                window::follow_minimising(&window, &state.page_is_hidden);
            }
        }
        // A window that is minimised loses the keys and gets them back when it is brought back:
        // macOS says nothing else of it (no change of size), so the page hears of both from
        // here, as it hears of a change of size (Phase 11, subphase 11B).
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Focused(_),
            ..
        } => {
            if let Some(window) = app.get_webview_window(&label) {
                window::follow_minimising(&window, &state.page_is_hidden);
            }
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Destroyed,
            ..
        } => {
            // The page of this window is gone, and whoever listened on its channel with it. The
            // channel is let go beside this thread: here its WebView is being taken down.
            let gone = lock(&state.questions).channel.take();
            let_go(gone);
            // Whether it had a session is nothing anybody waits to hear: a window that is gone
            // has none from here on.
            let _had_one = state.bridge.end_session(&label);
            // The window that follows it begins as one that can be seen.
            state.page_is_hidden.store(false, Ordering::SeqCst);
            // And its WebView's folder is let go of now: the next window weighs that.
            state.webview_let_go_now();
        }
        RunEvent::Exit => state.shut_down(),
        _ => {}
    }
}

/// Locks a mutex whose data stays valid even if another thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use tauri::test::mock_builder;

    use super::*;

    #[test]
    fn a_folder_let_go_of_is_told_with_its_moment_and_one_never_let_go_of_with_none() {
        let first = Path::new("webview");
        let spare = Path::new("webview-spare");
        let nothing = LetGo::nothing();
        assert_eq!(nothing.at(first), None);

        let let_go = nothing.with(first, Duration::from_secs(20));
        let after = Instant::now();
        let moment = let_go.at(first).expect("the first folder was let go of");
        assert!(moment <= after, "let go of twenty seconds before now");
        assert!(after.duration_since(moment) >= Duration::from_secs(20));
        assert!(after.duration_since(moment) < Duration::from_secs(21));
        assert_eq!(let_go.at(spare), None);

        // A moment further back than the program has been running is the start, not a panic.
        let far_back = LetGo::nothing().with(spare, Duration::from_secs(1 << 40));
        assert!(far_back.at(spare).is_some());
    }

    #[test]
    fn the_folder_a_window_took_is_the_one_let_go_of_when_the_window_goes() {
        let scratch = test_support::scratch_dir();
        let state = ShellState::new(
            None,
            &Launch::default(),
            Clock::start(),
            None,
            Some(scratch.path().join("webview")),
        );
        let folder = scratch.path().join("webview");
        assert_eq!(state.webview_let_go().at(&folder), None);

        state.webview_started_in(folder.clone());
        assert_eq!(state.webview_let_go().at(&folder), None, "held, not let go of");

        state.webview_let_go_now();
        assert!(state.webview_let_go().at(&folder).is_some());
        // Let go of once: the next word says the same, for the same folder, and nothing of another.
        state.webview_let_go_now();
        assert!(state.webview_let_go().at(&folder).is_some());
        assert_eq!(state.webview_let_go().at(&folder.join("spare")), None);
    }

    #[test]
    fn a_second_launch_that_asks_for_the_window_is_given_it() {
        let scratch = test_support::scratch_dir();
        let state = ShellState::new(
            None,
            &Launch::default(),
            Clock::start(),
            None,
            Some(scratch.path().join("webview")),
        );
        let app = mock_builder().manage(state).build(context()).unwrap();
        assert!(app.get_webview_window(window::MAIN).is_none());

        // What a launch without arguments hands over: the name it was started under.
        second_launch(app.handle(), vec!["packetloom".to_owned()]);

        // The window is made after the launch has its answer, by whoever runs the windows.
        let patience = Instant::now() + Duration::from_secs(20);
        while app.get_webview_window(window::MAIN).is_none() && Instant::now() < patience {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.get_webview_window(window::MAIN).is_some());
    }

    #[test]
    fn a_launch_that_is_handed_to_a_program_on_its_way_out_is_let_be() {
        // A program that was started to quit another, and found none, has set nothing up.
        let app = mock_builder().build(context()).unwrap();

        second_launch(app.handle(), vec!["packetloom".to_owned()]);
        second_launch(app.handle(), vec!["packetloom".to_owned(), "--quit".to_owned()]);

        assert!(app.get_webview_window(window::MAIN).is_none());
    }

    #[test]
    fn quit_requires_a_current_question_and_each_answer_is_used_once() {
        let mut questions = Questions::default();
        assert!(questions.take(1, Decision::Quit).is_err());
        questions.waiting = Some(Question {
            ticket: 2,
            active: Some(1),
            tray: false,
            background: false,
        });
        assert!(questions.take(1, Decision::Quit).is_err());
        assert!(questions.take(2, Decision::Tray).is_err());
        // The engine is not left at work unless the setting says it may be.
        assert!(questions.take(2, Decision::Keep).is_err());
        assert!(questions.take(2, Decision::Cancel).is_ok());
        assert!(questions.take(2, Decision::Quit).is_err());

        questions.waiting = Some(Question {
            ticket: 3,
            active: Some(1),
            tray: true,
            background: true,
        });
        assert!(questions.take(3, Decision::Keep).is_ok());
        assert!(questions.take(3, Decision::Keep).is_err());

        // The quit that does not ask withdraws the question that stands (Phase 12, subphase
        // 12D): an answer that comes afterwards finds none.
        questions.waiting = Some(Question {
            ticket: 4,
            active: Some(2),
            tray: true,
            background: false,
        });
        questions.dismiss();
        assert!(questions.waiting.is_none());
        assert!(questions.take(4, Decision::Quit).is_err());
    }

    #[test]
    fn the_program_stays_in_the_tray_only_when_the_setting_says_so_and_a_tray_exists() {
        assert!(stays_in_tray(CloseButton::Tray, true, false));
        assert!(!stays_in_tray(CloseButton::Quit, true, false));
        // Without a tray icon there would be no way back to the program.
        assert!(!stays_in_tray(CloseButton::Tray, false, false));
        // Quit means quit, whatever the close button is set to.
        assert!(!stays_in_tray(CloseButton::Tray, true, true));
    }
}
