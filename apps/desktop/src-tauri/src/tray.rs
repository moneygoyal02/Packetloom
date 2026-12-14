//! The tray icon, its menu, and what the menu does without a window.
//!
//! The menu shows the window, pauses or resumes everything, sets the mode of the engine and
//! quits. The icon says in a few words how many downloads are at work, how many wait and how
//! many need the user. For all of it the shell is a client of the engine like any other
//! (docs/architecture.md, section 8.5; docs/roadmap.md, D85): it follows the downloads' own
//! events and no progress, so that a program without a window is told nothing many times a
//! second, and it asks the engine for the counts when something has changed.

use std::path::Path;

use ipc_protocol::{DownloadCounts, ListResult, method};
use serde_json::{Value, json};
use service_host::InProcessClient;
use tauri::menu::MenuBuilder;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime};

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

/// The most downloads one request of the tray names (docs/api.md: a request names at most a
/// thousand).
const MOST_IN_A_REQUEST: u64 = 1_000;
/// How many rows of the list are read at a time while the downloads for such a request are
/// gathered.
const ROWS_AT_A_TIME: u64 = 500;
/// How often the list is walked for "pause all" or "resume all" (`dispatch`).
const PASSES: u32 = 2;

/// Adds the tray icon. `scratch` is a folder of the application's own, in which the icon file is
/// written on systems whose tray needs a file (Linux).
pub fn create<R: Runtime>(app: &AppHandle<R>, tooltip: &str, scratch: Option<&Path>) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app)
        .text(SHOW, SHOW_LABEL)
        .separator()
        .text(PAUSE, PAUSE_LABEL)
        .text(RESUME, RESUME_LABEL)
        .separator()
        .text(ECONOMY, ECONOMY_LABEL)
        .text(BALANCED, BALANCED_LABEL)
        .text(PERFORMANCE, PERFORMANCE_LABEL)
        .separator()
        .text(QUIT, QUIT_LABEL)
        .build()?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip(tooltip)
        .menu(&menu)
        // A left click shows the window; the menu belongs to the right button.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW => window::show(app),
            QUIT => shell::request_quit(app),
            // Done one after another by `commands`, beside the thread of the windows. A menu
            // that is clicked faster than the engine answers is not queued without end.
            action @ (PAUSE | RESUME | ECONOMY | BALANCED | PERFORMANCE) => {
                let _queued = app.state::<ShellState>().actions.try_send(action.to_owned());
            }
            _ => {}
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
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    if let Some(scratch) = scratch {
        tray = tray.temp_dir_path(scratch);
    }
    tray.build(app)?;
    Ok(())
}

/// How many downloads are at work: every state in which the engine is doing something for a
/// download. One that is paused, waits for a place or waits for the user is not at work.
pub fn active(counts: DownloadCounts) -> u64 {
    counts.connecting + counts.downloading + counts.waiting_retry + counts.verifying + counts.processing
}

/// Asks the engine how many downloads are in each state, as request number `id` of a session
/// that has shaken hands. `None` where the engine did not answer.
pub async fn counts(client: &InProcessClient, id: u64) -> Option<DownloadCounts> {
    serde_json::from_value(ask(client, id, method::DOWNLOADS_COUNTS, &Value::Null).await?).ok()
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

/// Keeps the summary on the tray icon up to date, and returns what wakes it.
///
/// Whoever follows the engine's events sends a word here when a download was added, changed its
/// state or was removed (`shell::follow_settings`). One word waits at the most: many changes
/// in a moment are one reason to look. Woken, the task asks the engine for the counts, sets
/// the text of the icon if it is another one, and then lets a second pass, so that the icon is
/// written once a second at the most. While nothing changes it does nothing: there is no timer.
pub fn watch<R: Runtime>(app: &AppHandle<R>) -> tauri::async_runtime::Sender<()> {
    let (wake, mut changes) = tauri::async_runtime::channel(1);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        while changes.recv().await.is_some() {
            let Some(client) = app.state::<ShellState>().bridge.connect() else {
                break;
            };
            if handshake(&client).await.is_some()
                && let Some(count) = counts(&client, 2).await
            {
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
            let Some(client) = app.state::<ShellState>().bridge.connect() else {
                break;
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
/// A mode is one request. To pause everything, the downloads that are at work or wait for a
/// place are named to the engine, and to resume everything, those that are paused: one that
/// was stopped stays stopped. The list is read from its end in portions, twice, and no request
/// names more than a thousand downloads.
async fn dispatch(client: &InProcessClient, command: &str) -> Option<()> {
    handshake(client).await?;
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_commands_use_the_engine_without_a_page() {
        use platform_services::{AppIdentity, paths};
        use service_host::{HostConfig, ServiceHost};
        let folder = test_support::scratch_dir();
        let root = folder.path();
        let paths = paths::layout_xdg(
            &root.join("data"),
            &root.join("state"),
            &root.join("cache"),
            &AppIdentity::new("test.app").expect("test identity"),
        );
        let mut config = HostConfig::new(paths);
        config.cloud_sync_roots.clear();
        config.worker_threads = 2;
        let engine = ServiceHost::start(config).expect("service");
        tauri::async_runtime::block_on(async {
            let reader = engine.connect();
            handshake(&reader).await.expect("hello");
            for mode in ["economy", "performance", "balanced"] {
                dispatch(&engine.connect(), mode).await.expect("change mode");
                let settings = ask(&reader, 2, method::SETTINGS_GET, &Value::Null)
                    .await
                    .expect("settings");
                assert_eq!(settings["engine"]["mode"], mode);
            }
            assert!(dispatch(&engine.connect(), "unknown").await.is_none());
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
            dispatch(&engine.connect(), "resume").await.expect("resume");
            assert_eq!(counts(&reader, 6).await.expect("resumed").paused, 0);
            dispatch(&engine.connect(), "pause").await.expect("pause");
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
        });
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
