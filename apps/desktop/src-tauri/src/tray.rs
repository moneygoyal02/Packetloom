//! The tray icon, its menu, and what the menu does without a window.
//!
//! The menu shows the window, pauses or resumes everything, turns the user's speed limit on and
//! off, starts and stops the queues, sets the mode of the engine and quits. The icon says in a
//! few words how many downloads are at work, how many wait and how many need the user. For all
//! of it the shell is a client of the engine like any other (docs/architecture.md, section 8.5;
//! docs/roadmap.md, D85): it follows the downloads' own events and no progress, so that a
//! program without a window is told nothing many times a second, and it asks the engine for the
//! counts, the queues and the limit when something has changed, and builds the menu anew when
//! what it shows has changed (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8).

use std::path::Path;

use ipc_protocol::{DownloadCounts, ListResult, Queue, QueuesResult, Settings, method};
use serde_json::{Value, json};
use service_host::endpoint::RemoteClient;
use tauri::menu::{CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

use crate::platform;
use crate::shell::{self, ShellState, ask, handshake};
use crate::window;

const SHOW: &str = "show";
const QUIT: &str = "quit";
const PAUSE: &str = "pause";
const RESUME: &str = "resume";
// The three modes are sent to the engine by these words, which are the protocol's own.
const ECONOMY: &str = "economy";
const BALANCED: &str = "balanced";
const PERFORMANCE: &str = "performance";
/// Turns the user's limit off, or the last one on again (docs/phase-6-plan.md, section 4.8).
const LIMIT: &str = "limit";
/// Shows the window, for the queues the menu has no room for.
const SETTINGS: &str = "settings";
/// A queue is started or stopped: the word, a dash and the number of the queue.
const QUEUE_START: &str = "queue-start-";
const QUEUE_STOP: &str = "queue-stop-";
/// Stops the engine, while it is one that keeps downloading after a quit (docs/roadmap.md,
/// D117): otherwise the quit is the stop, and the menu has no such entry.
const STOP_ENGINE: &str = "stop-engine";

// The text the shell itself displays: the menu of the tray, the summary on its icon (`summary`)
// and the question before a program is opened (`picker`). It moves to the translation files
// with the rest of the interface text when a second language is added.
const SHOW_LABEL: &str = "Show";
const QUIT_LABEL: &str = "Quit";
const PAUSE_LABEL: &str = "Pause all";
const RESUME_LABEL: &str = "Resume all";
const ECONOMY_LABEL: &str = "Economy";
const BALANCED_LABEL: &str = "Balanced";
const PERFORMANCE_LABEL: &str = "Performance";
const LIMIT_LABEL: &str = "Speed limit";
const LIMIT_HELD_LABEL: &str = "Speed limit (held by a schedule)";
const QUEUES_LABEL: &str = "Queues";
const SETTINGS_LABEL: &str = "Settings…";
const START_LABEL: &str = "Start";
const STOP_LABEL: &str = "Stop";
const STOP_ENGINE_LABEL: &str = "Stop engine";

/// The most queues the menu names, each with its words and its command; "Settings…" stands for
/// the rest (docs/phase-6-plan.md, section 4.8).
const MOST_QUEUES_IN_THE_MENU: usize = 10;

/// The most downloads one request of the tray names (docs/api.md: a request names at most a
/// thousand).
const MOST_IN_A_REQUEST: u64 = 1_000;
/// How many rows of the list are read at a time while the downloads for such a request are
/// gathered.
const ROWS_AT_A_TIME: u64 = 500;
/// How often the list is walked for "pause all" or "resume all" (`dispatch`).
const PASSES: u32 = 2;

/// The limit on bytes a second, as the menu shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    /// The engine runs no downloads, or does not serve limits: the menu has no entry.
    NotServed,
    /// None is in force. `last` is the one the user turned off, which the entry turns on again.
    None { last: Option<u64> },
    /// The user's own holds: the entry is ticked, and turns it off.
    Own(u64),
    /// A schedule holds one in the place of the settings: ticked, and nothing to do until the
    /// window ends.
    Held(u64),
}

/// One queue, as the menu names it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct QueueEntry {
    id: u64,
    name: String,
    running: bool,
    waiting: u64,
    active: u64,
}

/// What the menu shows of the engine. Built anew only when it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MenuContents {
    limit: Limit,
    queues: Vec<QueueEntry>,
    /// Whether the engine keeps downloading after a quit, and so can be stopped from here.
    stoppable: bool,
}

impl MenuContents {
    /// The menu of a tray that has read nothing yet: the entries that need no engine.
    const fn nothing_read() -> Self {
        Self {
            limit: Limit::NotServed,
            queues: Vec::new(),
            stoppable: false,
        }
    }

    /// What the settings and the queues the engine gave come to.
    fn of(settings: Option<&Settings>, queues: Option<&[Queue]>) -> Self {
        let limit = match settings {
            Some(Settings {
                engine: Some(engine),
                interface,
                in_force,
                ..
            }) => {
                if let Some(held) = in_force.as_ref().and_then(|held| held.speed_limit) {
                    Limit::Held(held)
                } else if let Some(own) = engine.speed_limit {
                    Limit::Own(own)
                } else {
                    Limit::None {
                        last: interface.as_ref().and_then(|interface| interface.limit_last),
                    }
                }
            }
            _ => Limit::NotServed,
        };
        let queues = queues
            .unwrap_or_default()
            .iter()
            .map(|queue| QueueEntry {
                id: queue.id,
                name: queue.name.clone(),
                running: queue.running,
                waiting: queue.counts.waiting,
                active: queue.counts.active,
            })
            .collect();
        let stoppable = settings
            .and_then(|settings| settings.engine.as_ref())
            .is_some_and(|engine| engine.background);
        Self {
            limit,
            queues,
            stoppable,
        }
    }
}

/// What the entry of a queue says of it: whether it runs, and its counts.
fn words_of(queue: &QueueEntry) -> String {
    format!(
        "{}, {} waiting, {} at work",
        if queue.running { "Running" } else { "Idle" },
        queue.waiting,
        queue.active
    )
}

/// A rate as the menu writes it: in the unit that writes it shortest.
fn rate(bytes_a_second: u64) -> String {
    const MEBIBYTE: u64 = 1024 * 1024;
    if bytes_a_second.is_multiple_of(MEBIBYTE) {
        format!("{} MiB/s", bytes_a_second / MEBIBYTE)
    } else {
        format!("{} KiB/s", bytes_a_second / 1024)
    }
}

/// The menu of the tray, for what the engine said.
fn build_menu<R: Runtime>(app: &AppHandle<R>, contents: &MenuContents) -> tauri::Result<Menu<R>> {
    let mut menu = MenuBuilder::new(app)
        .text(SHOW, SHOW_LABEL)
        .separator()
        .text(PAUSE, PAUSE_LABEL)
        .text(RESUME, RESUME_LABEL)
        .separator();
    match contents.limit {
        Limit::NotServed => {}
        Limit::None { last } => {
            let label = match last {
                Some(last) => format!("{LIMIT_LABEL} ({})", rate(last)),
                None => LIMIT_LABEL.to_owned(),
            };
            let item = CheckMenuItemBuilder::with_id(LIMIT, label)
                .checked(false)
                .enabled(last.is_some())
                .build(app)?;
            menu = menu.item(&item);
        }
        Limit::Own(own) => {
            let item = CheckMenuItemBuilder::with_id(LIMIT, format!("{LIMIT_LABEL} ({})", rate(own)))
                .checked(true)
                .build(app)?;
            menu = menu.item(&item);
        }
        Limit::Held(held) => {
            let item = CheckMenuItemBuilder::with_id(LIMIT, format!("{LIMIT_HELD_LABEL} ({})", rate(held)))
                .checked(true)
                .enabled(false)
                .build(app)?;
            menu = menu.item(&item);
        }
    }
    if !contents.queues.is_empty() {
        let mut queues = SubmenuBuilder::new(app, QUEUES_LABEL);
        for queue in contents.queues.iter().take(MOST_QUEUES_IN_THE_MENU) {
            let words = MenuItemBuilder::new(words_of(queue)).enabled(false).build(app)?;
            let (id, label) = if queue.running {
                (format!("{QUEUE_STOP}{}", queue.id), STOP_LABEL)
            } else {
                (format!("{QUEUE_START}{}", queue.id), START_LABEL)
            };
            let action = MenuItemBuilder::with_id(id, label).build(app)?;
            let entry = SubmenuBuilder::new(app, &queue.name)
                .item(&words)
                .item(&action)
                .build()?;
            queues = queues.item(&entry);
        }
        if contents.queues.len() > MOST_QUEUES_IN_THE_MENU {
            queues = queues.separator().text(SETTINGS, SETTINGS_LABEL);
        }
        let queues = queues.build()?;
        menu = menu.item(&queues);
    }
    menu = menu
        .separator()
        .text(ECONOMY, ECONOMY_LABEL)
        .text(BALANCED, BALANCED_LABEL)
        .text(PERFORMANCE, PERFORMANCE_LABEL)
        .separator();
    if contents.stoppable {
        menu = menu.text(STOP_ENGINE, STOP_ENGINE_LABEL);
    }
    menu.text(QUIT, QUIT_LABEL).build()
}

/// Adds the tray icon: the mark in white on a dark taskbar and in midnight navy on a light one,
/// read from the system when the tray is made (`platform::tray_icon`). `scratch` is a folder of the application's own, in which the icon file is
/// written on systems whose tray needs a file (Linux). The menu begins with the entries that
/// need no engine; `watch` fills in the rest once the engine has been asked.
pub fn create<R: Runtime>(app: &AppHandle<R>, tooltip: &str, scratch: Option<&Path>) -> tauri::Result<()> {
    let menu = build_menu(app, &MenuContents::nothing_read())?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(tooltip)
        .menu(&menu)
        // A left click shows the window; the menu belongs to the right button.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW | SETTINGS => window::show(app),
            QUIT => shell::request_quit(app),
            STOP_ENGINE => shell::stop_engine(app),
            // Done one after another by `commands`, beside the thread of the windows. A menu
            // that is clicked faster than the engine answers is not queued without end.
            action => {
                if is_a_command(action) {
                    let _queued = app.state::<ShellState>().actions.try_send(action.to_owned());
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::show(tray.app_handle());
            }
        });
    let (icon, is_template) = platform::tray_icon();
    tray = if is_template {
        tray.icon_templated(icon)
    } else {
        tray.icon(icon)
    };
    if let Some(scratch) = scratch {
        tray = tray.temp_dir_path(scratch);
    }
    tray.build(app)?;
    Ok(())
}

/// Whether a word of the menu is one `dispatch` does in the engine's protocol.
fn is_a_command(action: &str) -> bool {
    matches!(action, PAUSE | RESUME | ECONOMY | BALANCED | PERFORMANCE | LIMIT)
        || action.starts_with(QUEUE_START)
        || action.starts_with(QUEUE_STOP)
}

/// How many downloads are at work: every state in which the engine is doing something for a
/// download. One that is paused, waits for a place or waits for the user is not at work.
pub fn active(counts: DownloadCounts) -> u64 {
    counts.connecting + counts.downloading + counts.waiting_retry + counts.verifying + counts.processing
}

/// Asks the engine how many downloads are in each state, as request number `id` of a session
/// that has shaken hands. `None` where the engine did not answer.
pub async fn counts(client: &RemoteClient, id: u64) -> Option<DownloadCounts> {
    serde_json::from_value(ask(client, id, method::DOWNLOADS_COUNTS, &Value::Null).await?).ok()
}

/// Asks the engine for its queues, each with its counts. `None` where it did not answer, or
/// serves none.
async fn queues(client: &RemoteClient, id: u64) -> Option<Vec<Queue>> {
    let answer: QueuesResult =
        serde_json::from_value(ask(client, id, method::QUEUES_LIST, &Value::Null).await?).ok()?;
    Some(answer.queues)
}

/// Asks the engine for the settings. `None` where it did not answer.
async fn settings(client: &RemoteClient, id: u64) -> Option<Settings> {
    serde_json::from_value(ask(client, id, method::SETTINGS_GET, &Value::Null).await?).ok()
}

/// What the tray icon says of the downloads: counts, and no speed and no name.
fn summary(count: DownloadCounts) -> String {
    format!(
        "{} at work, {} queued, {} need attention",
        active(count),
        count.queued,
        count.needs_attention
    )
}

/// Keeps the summary on the tray icon, and its menu, up to date, and returns what wakes it.
///
/// Whoever follows the engine's events sends a word here when a download was added, changed its
/// state or was removed, when a queue changed, and when the settings did
/// (`shell::follow_settings`). One word waits at the most: many changes in a moment are one
/// reason to look. Woken, the task asks the engine for the counts, the queues and the settings,
/// sets the text of the icon if it is another one, builds the menu anew if what it shows is
/// other than it was, and then lets a second pass, so that the icon and the menu are written
/// once a second at the most. While nothing changes it does nothing: there is no timer.
pub fn watch<R: Runtime>(app: &AppHandle<R>) -> tauri::async_runtime::Sender<()> {
    let (wake, mut changes) = tauri::async_runtime::channel(1);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        let mut shown = MenuContents::nothing_read();
        while changes.recv().await.is_some() {
            // An engine that is not running is not started for the tray's sake: what it
            // shows stays as it was until the engine is back.
            let client = {
                let state = app.state::<ShellState>();
                if !state.bridge.engine_is_running() {
                    continue;
                }
                state.bridge.connect().await
            };
            let Some(client) = client else {
                continue;
            };
            if handshake(&client).await.is_some() {
                if let Some(count) = counts(&client, 2).await {
                    let message = summary(count);
                    if last.as_ref() != Some(&message)
                        && let Some(icon) = app.tray_by_id("main")
                    {
                        let title = window::product_name(&app);
                        if icon.set_tooltip(Some(format!("{title}: {message}"))).is_ok() {
                            last = Some(message);
                        }
                    }
                }
                let settings = settings(&client, 3).await;
                let queues = queues(&client, 4).await;
                let contents = MenuContents::of(settings.as_ref(), queues.as_deref());
                if contents != shown
                    && let Some(icon) = app.tray_by_id("main")
                {
                    match build_menu(&app, &contents) {
                        Ok(menu) => match icon.set_menu(Some(menu)) {
                            Ok(()) => shown = contents,
                            Err(error) => {
                                tracing::warn!(%error, "the menu of the tray could not be replaced")
                            }
                        },
                        Err(error) => tracing::warn!(%error, "the menu of the tray could not be built"),
                    }
                }
            }
            drop(client);
            let _delay = tauri::async_runtime::spawn_blocking(|| {
                std::thread::sleep(std::time::Duration::from_secs(1))
            })
            .await;
        }
    });
    wake
}

/// Does what the menu of the tray was clicked for, one thing after another, in sessions of the
/// shell's own with the engine: no page has a part in it, and it works with the window closed.
pub fn commands<R: Runtime>(app: &AppHandle<R>, mut input: tauri::async_runtime::Receiver<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(command) = input.recv().await {
            let Some(client) = app.state::<ShellState>().bridge.connect().await else {
                tracing::warn!(
                    command,
                    "the engine could not be reached for a command of the tray"
                );
                continue;
            };
            if dispatch(&client, &command).await.is_none() {
                tracing::warn!("tray command could not be completed");
            }
        }
    });
}

/// One command of the menu, done in the engine's protocol. `None` where the engine refused a
/// request or did not answer, or where the command is none of the menu's.
///
/// A mode is one request, and so is starting or stopping a queue. The speed limit is read and
/// then written: the user's own is taken out of the settings and remembered for the interface,
/// or the one last remembered is put back (docs/phase-6-plan.md, sections 4.8 and 4.9). To
/// pause everything, the downloads that are at work or wait for a place are named to the
/// engine, and to resume everything, those that are paused: one that was stopped stays
/// stopped. The list is read from its end in portions, twice, and no request names more than a
/// thousand downloads.
async fn dispatch(client: &RemoteClient, command: &str) -> Option<()> {
    handshake(client).await?;
    if let Some(queue) = command.strip_prefix(QUEUE_START) {
        let id: u64 = queue.parse().ok()?;
        ask(client, 2, method::QUEUES_START, &json!({"ids":[id]})).await?;
        return Some(());
    }
    if let Some(queue) = command.strip_prefix(QUEUE_STOP) {
        let id: u64 = queue.parse().ok()?;
        ask(client, 2, method::QUEUES_STOP, &json!({"ids":[id]})).await?;
        return Some(());
    }
    if command == LIMIT {
        let settings = settings(client, 2).await?;
        let patch = limit_patch(&settings)?;
        ask(client, 3, method::SETTINGS_SET, &patch).await?;
        return Some(());
    }
    let (states, method_name) = match command {
        PAUSE => (
            json!([
                "queued",
                "connecting",
                "downloading",
                "waiting_retry",
                "verifying"
            ]),
            method::DOWNLOADS_PAUSE,
        ),
        RESUME => (json!(["paused"]), method::DOWNLOADS_RESUME),
        ECONOMY | BALANCED | PERFORMANCE => {
            ask(client, 2, method::ENGINE_SET_MODE, &json!({"mode":command})).await?;
            return Some(());
        }
        _ => return None,
    };
    // From the end of the list towards its beginning: the downloads a request has dealt with
    // leave the states that are asked for, and what stood before them keeps its place. A
    // download that comes into those states meanwhile takes a place of its own and moves
    // others on by one, which can carry one of them past what is read next. So the list is
    // asked once more when it has been walked, and what is still there is named again; and
    // that is the end of it, for a download the engine will not pause stays where it is.
    let mut serial = 1;
    for _pass in 0..PASSES {
        serial += 1;
        let listed = ask(
            client,
            serial,
            method::DOWNLOADS_LIST,
            &json!({"states":states,"length":0}),
        )
        .await?;
        let mut end = listed.get("matching")?.as_u64()?;
        if end == 0 {
            break;
        }
        while end > 0 {
            let mut ids = Vec::new();
            for _ in 0..MOST_IN_A_REQUEST / ROWS_AT_A_TIME {
                let offset = end.saturating_sub(ROWS_AT_A_TIME);
                let params = json!({"states":states,"length":end-offset,"offset":offset});
                serial += 1;
                let list: ListResult =
                    serde_json::from_value(ask(client, serial, method::DOWNLOADS_LIST, &params).await?)
                        .ok()?;
                ids.extend(list.rows.into_iter().map(|row| row.id));
                end = offset;
                if end == 0 {
                    break;
                }
            }
            ids.sort_unstable();
            ids.dedup();
            if !ids.is_empty() {
                serial += 1;
                ask(client, serial, method_name, &json!({"ids":ids})).await?;
            }
        }
    }
    Some(())
}

/// What "Speed limit" writes, for the settings as they are: the user's own taken away and
/// remembered, or the last one put back. `None` where there is nothing to do: no limit was
/// ever turned on, or a schedule holds one.
fn limit_patch(settings: &Settings) -> Option<Value> {
    match MenuContents::of(Some(settings), None).limit {
        Limit::Own(own) => Some(json!({
            "interface": { "limit_last": own },
            "engine": { "clear": ["speed_limit"] }
        })),
        Limit::None { last: Some(last) } => Some(json!({ "engine": { "speed_limit": last } })),
        Limit::None { last: None } | Limit::Held(_) | Limit::NotServed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_commands_use_the_engine_without_a_page() {
        use crate::engine::testing::TestEngine;
        let folder = test_support::scratch_dir();
        let root = folder.path();
        let mut engine = TestEngine::start(root);
        let link = engine.link();
        tauri::async_runtime::block_on(async {
            let session = || async { link.session().await.expect("the engine of the test answers") };
            let reader = session().await;
            handshake(&reader).await.expect("hello");
            for mode in ["economy", "performance", "balanced"] {
                dispatch(&session().await, mode).await.expect("change mode");
                let settings = ask(&reader, 2, method::SETTINGS_GET, &Value::Null)
                    .await
                    .expect("settings");
                assert_eq!(settings["engine"]["mode"], mode);
            }
            assert!(dispatch(&session().await, "unknown").await.is_none());
            let server = test_support::TestServer::start(|_| {
                test_support::Reply::empty(404).delayed(std::time::Duration::from_secs(15))
            });
            let source = server.url("/tray.txt");
            let preferences = json!({"engine":{"proxy":{"kind":"none"}}});
            ask(&reader, 3, method::SETTINGS_SET, &preferences)
                .await
                .expect("direct test");
            let options = json!({"url":source,"options":{"folder":root,"start_paused":true}});
            let added = ask(&reader, 4, method::DOWNLOADS_ADD, &options)
                .await
                .expect("add paused");
            assert_eq!(added["state"], "paused");
            let id = added["id"].as_u64().expect("id");
            let get = json!({"id":id,"history":0});
            let record = ask(&reader, 5, method::DOWNLOADS_GET, &get)
                .await
                .expect("open lookup");
            let detail: ipc_protocol::DownloadDetail = serde_json::from_value(record).expect("detail");
            assert_eq!(detail.download.id, id);
            dispatch(&session().await, "resume").await.expect("resume");
            assert_eq!(counts(&reader, 6).await.expect("resumed").paused, 0);
            dispatch(&session().await, "pause").await.expect("pause");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let mut serial = 7;
            loop {
                if counts(&reader, serial).await.expect("counts").paused == 1 {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "pause did not reach the engine"
                );
                serial += 1;
                std::thread::sleep(std::time::Duration::from_millis(25));
            }

            // Phase 6, subphase 6F: a queue is stopped and started through the tray, and the
            // user's limit is turned off, remembered, and turned on again.
            serial += 1;
            let night = ask(&reader, serial, method::QUEUES_CREATE, &json!({"name":"Night"}))
                .await
                .expect("a queue");
            let night = night["id"].as_u64().expect("the queue's number");
            dispatch(&session().await, &format!("{QUEUE_STOP}{night}"))
                .await
                .expect("stop the queue");
            serial += 1;
            let listed = queues(&reader, serial).await.expect("the queues");
            let of_night = |listed: &[Queue]| {
                listed
                    .iter()
                    .find(|queue| queue.id == night)
                    .expect("Night")
                    .running
            };
            assert!(!of_night(&listed));
            dispatch(&session().await, &format!("{QUEUE_START}{night}"))
                .await
                .expect("start the queue");
            serial += 1;
            assert!(of_night(&queues(&reader, serial).await.expect("the queues")));
            assert!(dispatch(&session().await, "queue-start-none").await.is_none());

            // With no limit ever turned on, "Speed limit" has nothing to do.
            assert!(dispatch(&session().await, LIMIT).await.is_none());
            serial += 1;
            ask(
                &reader,
                serial,
                method::SETTINGS_SET,
                &json!({"engine":{"speed_limit":2097152}}),
            )
            .await
            .expect("a limit");
            dispatch(&session().await, LIMIT).await.expect("the limit off");
            serial += 1;
            let after = settings(&reader, serial).await.expect("settings");
            assert_eq!(after.engine.as_ref().and_then(|engine| engine.speed_limit), None);
            assert_eq!(
                after
                    .interface
                    .as_ref()
                    .and_then(|interface| interface.limit_last),
                Some(2097152)
            );
            assert_eq!(
                MenuContents::of(Some(&after), None).limit,
                Limit::None { last: Some(2097152) }
            );
            dispatch(&session().await, LIMIT)
                .await
                .expect("the limit on again");
            serial += 1;
            let again = settings(&reader, serial).await.expect("settings");
            assert_eq!(
                again.engine.as_ref().and_then(|engine| engine.speed_limit),
                Some(2097152)
            );
            assert_eq!(MenuContents::of(Some(&again), None).limit, Limit::Own(2097152));
            drop(reader);
        });
        engine.end();
    }

    #[test]
    fn the_menu_shows_the_limit_and_the_queues_as_the_engine_has_them() {
        use ipc_protocol::{EngineSettings, HistoryRetention, InForce, ProxyChoice, QueueCounts};
        let engine = EngineSettings {
            mode: ipc_protocol::ResourceMode::Balanced,
            download_folder: None,
            proxy: ProxyChoice::System,
            changed_source: ipc_protocol::ChangedSource::StartOver,
            max_active_downloads: None,
            max_connections_per_download: None,
            history: HistoryRetention::default(),
            snapshots: true,
            background: false,
            speed_limit: None,
        };
        let mut settings = Settings {
            engine: Some(engine),
            ..Settings::default()
        };
        assert_eq!(
            MenuContents::of(Some(&settings), None).limit,
            Limit::None { last: None }
        );
        assert_eq!(MenuContents::of(None, None).limit, Limit::NotServed);
        assert_eq!(
            MenuContents::of(Some(&Settings::default()), None).limit,
            Limit::NotServed,
            "an engine that runs no downloads has no limit"
        );
        settings.engine.as_mut().expect("engine").speed_limit = Some(8192);
        assert_eq!(MenuContents::of(Some(&settings), None).limit, Limit::Own(8192));
        settings.in_force = Some(InForce {
            schedule: 1,
            speed_limit: Some(4 * 1024 * 1024),
            mode: None,
        });
        assert_eq!(
            MenuContents::of(Some(&settings), None).limit,
            Limit::Held(4 * 1024 * 1024)
        );
        assert!(
            limit_patch(&settings).is_none(),
            "a held limit is not the tray's to change"
        );

        let queue = |id: u64, name: &str, running: bool, waiting: u64, active: u64| Queue {
            id,
            name: name.to_owned(),
            priority: ipc_protocol::Priority::Normal,
            max_active: 5,
            speed_limit: None,
            enabled: true,
            running,
            is_default: id == 1,
            counts: QueueCounts {
                waiting,
                active,
                all: waiting + active,
            },
        };
        let listed = [queue(1, "Downloads", true, 2, 1), queue(2, "Night", false, 3, 0)];
        let contents = MenuContents::of(Some(&settings), Some(&listed));
        assert_eq!(
            contents.queues,
            vec![
                QueueEntry {
                    id: 1,
                    name: "Downloads".to_owned(),
                    running: true,
                    waiting: 2,
                    active: 1
                },
                QueueEntry {
                    id: 2,
                    name: "Night".to_owned(),
                    running: false,
                    waiting: 3,
                    active: 0
                },
            ]
        );
        assert_eq!(words_of(&contents.queues[0]), "Running, 2 waiting, 1 at work");
        assert_eq!(words_of(&contents.queues[1]), "Idle, 3 waiting, 0 at work");
        assert_eq!(rate(8192), "8 KiB/s");
        assert_eq!(rate(4 * 1024 * 1024), "4 MiB/s");
        assert_eq!(rate(1_500_000), "1464 KiB/s");
        // The words of the menu are the commands' own, and nothing else is.
        for word in [
            PAUSE,
            RESUME,
            ECONOMY,
            BALANCED,
            PERFORMANCE,
            LIMIT,
            "queue-start-2",
            "queue-stop-1",
        ] {
            assert!(is_a_command(word), "{word}");
        }
        for word in [SHOW, QUIT, SETTINGS, STOP_ENGINE, "queue", ""] {
            assert!(!is_a_command(word), "{word}");
        }
        // "Stop engine" is in the menu only while the engine keeps downloading after a quit:
        // otherwise the quit is the stop (D117).
        assert!(!contents.stoppable);
        settings.engine.as_mut().expect("engine").background = true;
        assert!(MenuContents::of(Some(&settings), Some(&listed)).stoppable);
        assert!(!MenuContents::nothing_read().stoppable);
    }

    #[test]
    fn counts_distinguish_work_from_paused_and_queued() {
        let count = DownloadCounts {
            connecting: 1,
            downloading: 2,
            waiting_retry: 3,
            verifying: 4,
            processing: 5,
            paused: 6,
            queued: 7,
            needs_attention: 8,
            ..Default::default()
        };
        assert_eq!(active(count), 15);
        assert_eq!(summary(count), "15 at work, 7 queued, 8 need attention");
    }
}
