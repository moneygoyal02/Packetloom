//! The commands the window may call. `build.rs` names them and `capabilities/main.json` grants
//! them to the main window; nothing else can reach them.
//!
//! Each one is a thin wrapper: the engine bridge is in `bridge`, the diagnostics in `diagnostics`,
//! the dialogs of the system in `picker`, the question before a quit in `shell`, and what the
//! system may be handed to open in `platform_services::opening`.

use std::path::Path;

use ipc_protocol::{DownloadDetail, DownloadState, EventEnvelope, event, method};
use platform_services::opening::Item;
use serde::Serialize;
use serde_json::Value;
use tauri::ipc::{Channel, Invoke};
use tauri::{Manager, Runtime, WebviewWindow};

use crate::diagnostics::{Moment, ProbeResult};
use crate::shell::{self, Decision, Question, ShellState, ask, handshake};
use crate::{picker, platform};

/// Every command, as Tauri is handed them: the same names as in `build.rs`, which a test below
/// holds this list to. The program and the tests use this one list, so that a test asks for
/// what the window would reach.
pub fn handler<R: Runtime>() -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        engine_request,
        engine_subscribe,
        shell_frontend_ready,
        shell_diagnostics,
        shell_report_isolation,
        shell_reload,
        shell_pick_folder,
        shell_open,
        shell_subscribe,
        shell_quit,
    ]
}

/// Carries one request envelope to the engine and returns the response envelope.
#[tauri::command]
pub async fn engine_request<R: Runtime>(window: WebviewWindow<R>, request: Value) -> Value {
    let state = window.state::<ShellState>();
    state.bridge.request(window.label(), request).await
}

/// Starts delivering the engine's events for this window on `channel`.
#[tauri::command]
pub async fn engine_subscribe<R: Runtime>(
    window: WebviewWindow<R>,
    channel: Channel<EventEnvelope>,
) -> Result<(), String> {
    let state = window.state::<ShellState>();
    let app = window.app_handle().clone();
    let sink = Box::new(move |event: EventEnvelope| {
        // Links a browser offered through its menu (Phase 7, subphase 7F), or the media of a
        // page from its popup (Phase 8, subphase 8G): the page opens its dialog for them, and
        // the window comes to the front, from the tray as well, for the user who asked for it
        // a moment ago in the browser.
        if comes_to_the_front_for(&event.event) {
            crate::window::show(&app);
        }
        channel.send(event).is_ok()
    });
    if state.bridge.subscribe(window.label(), sink).await {
        Ok(())
    } else {
        Err("the engine is not running".to_owned())
    }
}

/// Whether the window comes to the front for an event the engine sends its page: for the links a
/// browser offers and for the media of a page, which the user sent to it, and for nothing else.
fn comes_to_the_front_for(event_name: &str) -> bool {
    event_name == event::BROWSER_URLS_OFFERED || event_name == event::BROWSER_MEDIA_OFFERED
}

/// The interface has connected to the engine and shows its first real state.
#[tauri::command]
pub fn shell_frontend_ready<R: Runtime>(window: WebviewWindow<R>) {
    window.state::<ShellState>().timeline.mark(Moment::InterfaceReady);
}

#[derive(Debug, Serialize)]
pub struct ShellDiagnostics {
    /// The loopback port of a test script's listener, when this run is an isolation self-test.
    isolation_test_port: Option<u16>,
    /// An address of the machine's own beyond the loopback at which the script listens on the
    /// same port, when it named one: the page makes two of its attempts against it as well
    /// (Phase 11, subphase 11B.1; docs/roadmap.md, D167).
    isolation_test_outward: Option<std::net::Ipv4Addr>,
}

/// What this run was asked to do for diagnostics. In an ordinary run: nothing.
#[tauri::command]
pub fn shell_diagnostics<R: Runtime>(window: WebviewWindow<R>) -> ShellDiagnostics {
    let state = window.state::<ShellState>();
    ShellDiagnostics {
        isolation_test_port: state.isolation.port(),
        isolation_test_outward: state.isolation.outward(),
    }
}

/// Receives the result of the isolation self-test. Refused unless this run is such a test.
/// `bridge_reached` is what the page says of its own bridge to the shell after its attempts:
/// a page from before Phase 11, subphase 11B, says nothing of it.
#[tauri::command]
pub fn shell_report_isolation<R: Runtime>(
    window: WebviewWindow<R>,
    results: Vec<ProbeResult>,
    bridge_reached: Option<bool>,
) -> Result<(), String> {
    window
        .state::<ShellState>()
        .isolation
        .record(&results, bridge_reached)
        .map_err(|error| error.to_string())
}

/// Loads the page of this window again: a way out for a page that shows something stale, short
/// of starting the program again (docs/phase-5b-plan.md, section 4.10).
///
/// The page that is loaded begins with nothing of the page before it. Its session with the engine
/// ends as the load starts (`window`), and the new page shakes hands and reads everything anew.
/// The engine, and every download in it, goes on as if nothing had happened: it is not told.
#[tauri::command]
pub fn shell_reload<R: Runtime>(window: WebviewWindow<R>) -> Result<(), String> {
    window.reload().map_err(|error| error.to_string())
}

/// Has the user choose a folder in the system's own dialog, above this window, and answers
/// with its path, or with nothing where the user chose none (docs/phase-5b-plan.md, Decision B).
///
/// `title` is what the dialog is called, in the page's words. `start_in` is the folder the page
/// has in its field: where it is a folder that is there, the dialog opens in it. The answer is a
/// folder the user chose, and nothing else comes of the call: no file is named, opened or
/// written, and whether a download may go into the folder is the engine's to say.
///
/// # Errors
///
/// If a dialog is open already, if the dialog could not be shown, or if the path of the folder
/// is not Unicode text.
#[tauri::command]
pub async fn shell_pick_folder<R: Runtime>(
    window: WebviewWindow<R>,
    title: String,
    start_in: Option<String>,
) -> Result<Option<String>, String> {
    let state = window.state::<ShellState>();
    let Some(_open) = state.folder_dialog.begin() else {
        return Err("a folder is being chosen already".to_owned());
    };
    let (answer, mut answered) = tauri::async_runtime::channel(1);
    picker::ask(
        &window,
        picker::title_of(&title),
        picker::starting_folder(start_in.as_deref()),
        move |chosen| {
            // Nobody waits any more only if the window has gone meanwhile.
            let _gone = answer.try_send(chosen);
        },
    )
    .map_err(|error| error.to_string())?;
    match answered.recv().await.flatten() {
        Some(folder) => picker::as_text(&folder).map(Some),
        None => Ok(None),
    }
}

/// What of a download the shell is asked to open.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Its completed file.
    File,
    /// The folder it is in.
    Folder,
}

/// Has the system open the completed file of a download, or the folder a download is in
/// (docs/phase-5b-plan.md, Decision C; docs/roadmap.md, D81).
///
/// The page names a download by its number and says which of the two it means. It hands over no
/// path and no name: the shell reads the record itself, in a session of its own with the
/// engine, so that what is opened is what the engine has on record and nothing the page says.
/// The folder and the name on record are held to the checks of `platform_services::opening`,
/// and a file is opened only for a download that is completed, with the length on record.
///
/// A file whose name is one that runs when it is opened, or that hides such a name behind
/// another, is opened only when the user has said yes to a question of the system's own
/// (`picker::confirm_program`). A question that is closed opens nothing, and the page is not
/// told which it was. The checks are made again after the question.
///
/// # Errors
///
/// On a system where opening is not built; while a dialog of the system is open; if the engine
/// does not answer or has no such download; if a file is asked for and the download is not
/// completed or has no name; if the checks fail; or if the system did not take the item.
#[tauri::command]
pub async fn shell_open<R: Runtime>(
    window: WebviewWindow<R>,
    download_id: u64,
    target: Target,
) -> Result<(), String> {
    if !platform::OPEN_SUPPORTED {
        return Err("Opening is not built for this system.".into());
    }
    let state = window.state::<ShellState>();
    let _guard = state.folder_dialog.begin().ok_or("Another dialog is in use.")?;
    let client = state.bridge.connect().await.ok_or("The engine is unavailable.")?;
    handshake(&client).await.ok_or("The engine did not answer.")?;
    let params = serde_json::json!({"id":download_id,"history":0});
    let value = ask(&client, 2, method::DOWNLOADS_GET, &params)
        .await
        .ok_or("Download not found.")?;
    let detail: DownloadDetail = serde_json::from_value(value).map_err(|_| "Invalid download record.")?;
    drop(client);
    let row = detail.download;
    let folder = Path::new(&row.folder);
    let item = match target {
        Target::Folder => Item::folder(folder).map_err(|error| error.to_string())?,
        Target::File => {
            if row.state != DownloadState::Completed {
                return Err("Only a completed download can be opened.".into());
            }
            let name = row.file_name.as_deref().ok_or("No file name on record.")?;
            let item = Item::file(folder, name, row.downloaded_size).map_err(|error| error.to_string())?;
            if (detail.runs_when_opened || detail.hides_an_executable)
                && !picker::confirm_program(&window, name, detail.hides_an_executable).await
            {
                return Ok(());
            }
            item
        }
    };
    // The system is handed the item beside the threads that serve the page: it may take its time.
    tauri::async_runtime::spawn_blocking(move || item.open())
        .await
        .map_err(|_| "Opening was interrupted.")?
        .map_err(|error| error.to_string())
}

/// Opens the channel on which the shell asks the page of this window its one question: whether
/// the program is to quit while downloads are at work (`shell::request_quit`). A question that
/// waits for its answer is sent at once, so a page that was loaded again shows it too.
///
/// The answer says whether the shell opens files and folders on this system
/// (`platform::OPEN_SUPPORTED`), so that the page offers it only where it is so.
#[tauri::command]
pub fn shell_subscribe<R: Runtime>(window: WebviewWindow<R>, channel: Channel<Question>) -> bool {
    window.state::<ShellState>().subscribe_quit(channel);
    platform::OPEN_SUPPORTED
}

/// Takes the page's answer to the question the shell asked before it quits: to quit, to stay in
/// the tray, or to go back (`shell::answer_quit`). `ticket` is the number of the question.
///
/// # Errors
///
/// If the question is no longer the one that waits, each being answered once, or if the answer
/// is to stay in the tray and there is none.
#[tauri::command]
pub fn shell_quit<R: Runtime>(window: WebviewWindow<R>, ticket: u64, answer: Decision) -> Result<(), String> {
    shell::answer_quit(&window, ticket, answer)
}

#[cfg(test)]
mod tests {
    //! The commands, called the way the page calls them: through Tauri's message layer, with the
    //! real configuration and the real capability file, on Tauri's mock runtime.

    use std::path::PathBuf;

    use serde_json::json;
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder};
    use tauri::webview::InvokeRequest;
    use tauri::{App, WebviewWindowBuilder};

    use super::*;
    use crate::arguments::Launch;
    use crate::diagnostics::Clock;
    use crate::platform::BUNDLED_INTERFACE;
    use crate::shell;
    use crate::window::MAIN;

    /// A program on the mock runtime, with a folder of its own for everything it writes.
    struct Program {
        app: App<MockRuntime>,
        folder: test_support::TempDir,
    }

    impl Program {
        fn started_with(folder: test_support::TempDir, launch: &Launch) -> Self {
            let app = mock_builder()
                .invoke_handler(handler())
                .manage(ShellState::new(
                    None,
                    launch,
                    Clock::start(),
                    None,
                    Some(folder.path().join("webview")),
                ))
                .build(shell::context())
                .unwrap();
            Self { app, folder }
        }

        fn started() -> Self {
            Self::started_with(test_support::scratch_dir(), &Launch::default())
        }

        /// A program with the download engine beside it, as the built one has it since Phase 7:
        /// an engine of the test's own, served at doors of the test's own, on the folders
        /// below the folder of the test. Its engine goes directly to its sources, whatever
        /// proxy the machine of the test is set to.
        fn with_the_engine() -> Self {
            let folder = test_support::scratch_dir();
            let engine = crate::engine::testing::TestEngine::start(folder.path());
            let app = mock_builder()
                .invoke_handler(handler())
                .manage(ShellState::new(
                    Some(engine.link()),
                    &Launch::default(),
                    Clock::start(),
                    None,
                    Some(folder.path().join("webview")),
                ))
                .manage(engine)
                .build(shell::context())
                .unwrap();
            let program = Self { app, folder };
            let direct = json!({ "engine": { "proxy": { "kind": "none" } } });
            program.asked(method::SETTINGS_SET, &direct);
            program
        }

        /// What the engine answers to one request, in a session of the test's own.
        fn asked(&self, method_name: &str, params: &Value) -> Value {
            let state = self.app.state::<ShellState>();
            tauri::async_runtime::block_on(async {
                let client = state.bridge.connect().await.unwrap();
                handshake(&client).await.unwrap();
                ask(&client, 2, method_name, params).await.unwrap()
            })
        }

        /// Adds a download of `source` into the folder of the test and returns its number.
        fn added(&self, source: &str, start_paused: bool) -> u64 {
            let params = json!({
                "url": source,
                "options": { "folder": self.folder.path(), "start_paused": start_paused },
            });
            self.asked(method::DOWNLOADS_ADD, &params)["id"].as_u64().unwrap()
        }

        /// The record of a download, once it is in `state`. The test fails if it does not get
        /// there.
        fn record_in(&self, id: u64, state: DownloadState) -> DownloadDetail {
            let patience = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                let answer = self.asked(method::DOWNLOADS_GET, &json!({ "id": id, "history": 0 }));
                let detail: DownloadDetail = serde_json::from_value(answer).unwrap();
                if detail.download.state == state {
                    return detail;
                }
                assert!(
                    std::time::Instant::now() < patience,
                    "the download is {:?} and was to be {state:?}",
                    detail.download.state
                );
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }

        fn window(&self, label: &str) -> WebviewWindow<MockRuntime> {
            WebviewWindowBuilder::new(&self.app, label, tauri::WebviewUrl::default())
                // Without this, creating a window creates the application's real data folder.
                .data_directory(self.folder.path().join("webview").join(label))
                .build()
                .unwrap()
        }
    }

    /// Calls a command as a page at `origin` would. `Err` carries Tauri's refusal or the command's.
    fn call(
        window: &WebviewWindow<MockRuntime>,
        origin: &str,
        command: &str,
        arguments: Value,
    ) -> Result<Value, Value> {
        let request = InvokeRequest {
            cmd: command.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::Json(arguments),
            headers: tauri::http::HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        };
        get_ipc_response(window, request).map(|body| body.deserialize::<Value>().unwrap())
    }

    fn hello_request() -> Value {
        json!({ "request": {
            "v": 1,
            "id": 4,
            "method": "engine.hello",
            "params": { "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } },
        } })
    }

    #[test]
    fn the_main_window_reaches_the_bridge_and_gets_an_envelope_back() {
        let program = Program::started();
        let main = program.window(MAIN);

        // No engine is running in this test, so the envelope that comes back is the bridge's own
        // answer. What matters here is that the request passed the access check and was answered.
        let response = call(&main, BUNDLED_INTERFACE, "engine_request", hello_request()).unwrap();

        assert_eq!(response["id"], 4);
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "engine_unavailable");
    }

    #[test]
    fn subscribing_without_an_engine_is_an_error_not_a_silent_success() {
        let program = Program::started();
        let main = program.window(MAIN);

        let refused = call(
            &main,
            BUNDLED_INTERFACE,
            "engine_subscribe",
            json!({ "channel": "__CHANNEL__:1" }),
        );

        assert_eq!(refused, Err(json!("the engine is not running")));
    }

    #[test]
    fn a_window_other_than_the_main_one_cannot_call_any_command() {
        let program = Program::started();
        let other = program.window("other");

        for (command, arguments) in [
            ("engine_request", hello_request()),
            ("shell_diagnostics", json!({})),
            ("shell_frontend_ready", json!({})),
            ("shell_reload", json!({})),
            ("shell_open", json!({"downloadId":1,"target":"file"})),
            ("shell_subscribe", json!({"channel":"__CHANNEL__:1"})),
            ("shell_quit", json!({"ticket":1,"answer":"quit"})),
            ("shell_pick_folder", json!({ "title": "Choose a folder" })),
        ] {
            let refused = call(&other, BUNDLED_INTERFACE, command, arguments).unwrap_err();
            assert!(
                refused.to_string().contains("not allowed"),
                "{command}: {refused}"
            );
        }
    }

    #[test]
    fn a_page_from_any_other_address_cannot_call_any_command() {
        let program = Program::started();
        let main = program.window(MAIN);

        for origin in [
            "https://example.org",
            "http://localhost",
            "http://127.0.0.1:9",
            "http://127.0.0.1:1421",
            "https://127.0.0.1:1420",
        ] {
            let answer = call(&main, origin, "engine_request", hello_request());
            let refused = answer.expect_err(origin);
            assert!(refused.to_string().contains("not allowed"), "{origin}: {refused}");
        }
    }

    #[test]
    fn the_development_server_is_the_interface_only_in_a_development_build() {
        let program = Program::started();
        let main = program.window(MAIN);

        // A development build loads its page from the development server on this machine, so
        // requests from that address are the interface's own. A built program refuses them.
        let answer = call(&main, "http://127.0.0.1:1420", "engine_request", hello_request());

        assert_eq!(answer.is_ok(), tauri::is_dev(), "{answer:?}");
    }

    #[test]
    fn the_main_window_is_granted_none_of_tauris_own_commands() {
        let program = Program::started();
        let main = program.window(MAIN);

        for (command, arguments) in [
            (
                "plugin:event|emit",
                json!({ "event": "anything", "payload": null }),
            ),
            ("plugin:window|close", json!({ "label": "main" })),
            ("plugin:app|version", json!({})),
            ("plugin:path|resolve_directory", json!({ "directory": 1 })),
        ] {
            let refused = call(&main, BUNDLED_INTERFACE, command, arguments).unwrap_err();
            assert!(
                refused.to_string().contains("not allowed"),
                "{command}: {refused}"
            );
        }
    }

    #[test]
    fn an_ordinary_run_offers_no_isolation_test_and_refuses_a_report() {
        let program = Program::started();
        let main = program.window(MAIN);

        let diagnostics = call(&main, BUNDLED_INTERFACE, "shell_diagnostics", json!({})).unwrap();
        assert_eq!(
            diagnostics,
            json!({ "isolation_test_port": null, "isolation_test_outward": null })
        );

        let results = json!({ "results": [
            { "probe": "fetch", "outcome": "refused", "directive": "connect-src", "detail": "", "started_unix_ms": 1 },
        ] });
        let refused = call(&main, BUNDLED_INTERFACE, "shell_report_isolation", results).unwrap_err();
        assert!(
            refused.to_string().contains("no isolation self-test"),
            "{refused}"
        );
    }

    #[test]
    fn a_diagnostic_run_hands_out_the_port_and_writes_the_report() {
        let folder = test_support::scratch_dir();
        let report = folder.path().join("isolation.json");
        let launch = Launch {
            isolation_test_port: Some(49152),
            isolation_test_outward: Some(std::net::Ipv4Addr::new(10, 1, 0, 5)),
            isolation_report: Some(PathBuf::from(&report)),
            ..Launch::default()
        };
        let program = Program::started_with(folder, &launch);
        let main = program.window(MAIN);

        let diagnostics = call(&main, BUNDLED_INTERFACE, "shell_diagnostics", json!({})).unwrap();
        assert_eq!(
            diagnostics,
            json!({ "isolation_test_port": 49152, "isolation_test_outward": "10.1.0.5" })
        );

        let results = json!({ "results": [
            { "probe": "fetch", "outcome": "refused", "directive": "connect-src", "detail": "", "started_unix_ms": 1 },
            { "probe": "beacon", "outcome": "no-signal", "directive": null, "detail": "", "started_unix_ms": 2 },
        ], "bridgeReached": true });
        call(&main, BUNDLED_INTERFACE, "shell_report_isolation", results).unwrap();

        let written: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
        assert_eq!(written["port"], 49152);
        assert_eq!(written["outward"], "10.1.0.5");
        assert_eq!(written["results"].as_array().unwrap().len(), 2);
        assert_eq!(written["bridge_reached"], true);
        assert_eq!(written["system"], std::env::consts::OS);
        assert!(
            written["measures"]
                .as_array()
                .is_some_and(|measures| !measures.is_empty())
        );
    }

    #[test]
    fn the_main_window_may_have_its_page_loaded_again_and_no_other_page_may_ask() {
        let program = Program::started();
        let main = program.window(MAIN);

        // The runtime of the tests has no page to load. What is held here is that the command
        // exists, is granted to the page of the main window, and to that page alone;
        // `scripts/desktop-e2e.ps1` presses the button in the built program and sees the new page.
        let answer = call(&main, BUNDLED_INTERFACE, "shell_reload", json!({}));
        assert_eq!(answer, Ok(Value::Null));

        let refused = call(&main, "https://example.org", "shell_reload", json!({})).unwrap_err();
        assert!(refused.to_string().contains("not allowed"), "{refused}");
    }

    #[test]
    fn the_dialog_for_a_folder_is_for_the_page_of_the_main_window_and_is_not_shown_without_its_title() {
        let program = Program::started();
        let main = program.window(MAIN);

        // The runtime of the tests shows no dialog of the system, and this test asks for none:
        // a request without the title the dialog needs is refused before anything is shown.
        // What is held here is that the command is there and is the main page's alone;
        // `scripts/desktop-e2e.ps1` chooses a folder in the dialog of the built program.
        let incomplete = call(&main, BUNDLED_INTERFACE, "shell_pick_folder", json!({})).unwrap_err();
        assert!(incomplete.to_string().contains("title"), "{incomplete}");
        assert!(program.app.state::<ShellState>().folder_dialog.begin().is_some());

        let refused = call(
            &main,
            "https://example.org",
            "shell_pick_folder",
            json!({ "title": "Choose a folder" }),
        )
        .unwrap_err();
        assert!(refused.to_string().contains("not allowed"), "{refused}");
    }

    /// The one answer of the checks of `platform_services::opening` to whatever does not pass.
    const NOT_WHAT_IS_ON_RECORD: &str =
        "The recorded item is missing, changed or not a plain local file or folder.";

    // No test here opens anything: a file or a folder that is handed to the system is opened on
    // the machine of the test. Each call below is one the command must refuse before it gets
    // there, and the tests make sure of that before they call.

    #[test]
    fn nothing_is_opened_for_a_number_that_is_not_on_record_and_a_path_plays_no_part() {
        let program = Program::with_the_engine();
        let main = program.window(MAIN);
        // Nothing is at either place: were one of them ever taken for what is to be opened, the
        // checks would refuse it, and this test would fail without anything having been opened.
        let not_there = program.folder.path().join("not-there.exe");
        let no_folder = program.folder.path().join("no-such-folder");
        if !platform::OPEN_SUPPORTED {
            let refused = call(
                &main,
                BUNDLED_INTERFACE,
                "shell_open",
                json!({ "downloadId": 1, "target": "folder" }),
            );
            assert_eq!(refused, Err(json!("Opening is not built for this system.")));
            return;
        }

        for arguments in [
            json!({ "downloadId": 987_654, "target": "file" }),
            json!({ "downloadId": 987_654, "target": "folder" }),
            // A page that hands over a path besides is heard no differently.
            json!({ "downloadId": 987_654, "target": "file", "path": not_there }),
            json!({ "downloadId": 987_654, "target": "folder", "folder": no_folder }),
        ] {
            let refused = call(&main, BUNDLED_INTERFACE, "shell_open", arguments.clone());
            assert_eq!(refused, Err(json!("Download not found.")), "{arguments}");
        }
        // Without the number of a download the command is not reached, and there are two
        // things it opens and no third.
        for arguments in [
            json!({ "path": not_there, "target": "file" }),
            json!({ "downloadId": 987_654 }),
            json!({ "downloadId": 987_654, "target": "program" }),
            json!({ "downloadId": "987654", "target": "file" }),
        ] {
            let refused = call(&main, BUNDLED_INTERFACE, "shell_open", arguments.clone()).unwrap_err();
            assert!(
                refused.to_string().contains("invalid args"),
                "{arguments}: {refused}"
            );
        }
    }

    #[test]
    fn the_file_of_a_download_is_opened_only_once_it_is_completed_and_while_it_is_as_on_record() {
        let program = Program::with_the_engine();
        let main = program.window(MAIN);
        if !platform::OPEN_SUPPORTED {
            return;
        }
        let content = vec![7_u8; 3_000];
        let served = content.clone();
        let server =
            test_support::TestServer::start(move |_| test_support::Reply::bytes(200, served.clone()));
        let open_the_file = |id: u64| {
            call(
                &main,
                BUNDLED_INTERFACE,
                "shell_open",
                json!({ "downloadId": id, "target": "file" }),
            )
        };

        // A download that has not been fetched has no file to open.
        let paused = program.added(&server.url("/waits.bin"), true);
        let _at_rest = program.record_in(paused, DownloadState::Paused);
        assert_eq!(
            open_the_file(paused),
            Err(json!("Only a completed download can be opened."))
        );

        // One that is completed has, and the record says how long it is.
        let completed = program.added(&server.url("/fetched.bin"), false);
        let detail = program.record_in(completed, DownloadState::Completed);
        let name = detail.download.file_name.as_deref().unwrap();
        let file = Path::new(&detail.download.folder).join(name);
        assert_eq!(std::fs::read(&file).unwrap(), content);
        assert_eq!(detail.download.downloaded_size, 3_000);

        // A file of another length is not the file that was downloaded.
        let mut longer = content.clone();
        longer.push(7);
        std::fs::write(&file, &longer).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().len(), 3_001);
        assert_eq!(open_the_file(completed), Err(json!(NOT_WHAT_IS_ON_RECORD)));

        // A folder in its place is no file.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(open_the_file(completed), Err(json!(NOT_WHAT_IS_ON_RECORD)));

        // And a file that is gone is not opened, nor anything looked for in its stead.
        std::fs::remove_dir(&file).unwrap();
        assert!(!file.exists());
        assert_eq!(open_the_file(completed), Err(json!(NOT_WHAT_IS_ON_RECORD)));
    }

    #[test]
    fn the_window_comes_to_the_front_for_what_a_browser_offers_and_for_no_other_event() {
        assert!(comes_to_the_front_for(event::BROWSER_URLS_OFFERED));
        assert!(comes_to_the_front_for(event::BROWSER_MEDIA_OFFERED));
        for name in ipc_protocol::EVENTS
            .iter()
            .map(|spec| spec.name)
            .filter(|name| *name != event::BROWSER_URLS_OFFERED && *name != event::BROWSER_MEDIA_OFFERED)
        {
            assert!(!comes_to_the_front_for(name), "{name}");
        }
    }

    #[test]
    fn every_command_the_build_declares_is_one_the_window_can_reach() {
        let program = Program::started();
        let main = program.window(MAIN);

        // A command that is declared and granted but not handed to Tauri would be refused as
        // unknown; one that is handed over but not granted, as not allowed. Each is asked for
        // with no arguments: an answer or a complaint about the arguments both show that the
        // request got as far as the command.
        let declared: Vec<&str> = env!("DLM_SHELL_COMMANDS").split(',').collect();
        assert!(declared.contains(&"engine_request"), "{declared:?}");
        for command in declared {
            let answer = call(&main, BUNDLED_INTERFACE, command, json!({}));
            let said = match &answer {
                Ok(value) | Err(value) => value.to_string(),
            };
            assert!(!said.contains("not allowed"), "{command}: {said}");
            assert!(!said.contains("not found"), "{command}: {said}");
        }
    }

    #[test]
    fn the_first_interface_ready_call_writes_the_timing_report() {
        let folder = test_support::scratch_dir();
        let report = folder.path().join("timing.json");
        let launch = Launch {
            timing_report: Some(PathBuf::from(&report)),
            ..Launch::default()
        };
        let program = Program::started_with(folder, &launch);
        let main = program.window(MAIN);

        call(&main, BUNDLED_INTERFACE, "shell_frontend_ready", json!({})).unwrap();

        let written: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
        assert!(written["milliseconds"]["interface_ready"].as_f64().unwrap() >= 0.0);
    }
}
