//! The tools of the media manager through the engine's front door (Phase 8, subphase 8C;
//! docs/phase-8-plan.md, section 4.4): `tools.list`, `tools.use_own`, `tools.install`,
//! `tools.remove` and `tools.check`, with the events `tools.changed` and `tools.progress`. This
//! test program, copied under a tool's name, is the tool (`test_support::fake_tool`), so its
//! `main` is its own and looks at its arguments before any check runs; the release host is a
//! fetcher of the test's own, in the place of the engine's network code.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ipc_protocol::{
    ErrorCode, EventEnvelope, JsRuntime, RequestEnvelope, ResponseEnvelope, Settings, Tool, ToolCheck,
    ToolSource, ToolsResult, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress, pin_of};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::fake_tool;
use tokio::sync::mpsc;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "the_tools_are_listed_with_their_pins_and_found_on_the_given_path",
            the_tools_are_listed_with_their_pins_and_found_on_the_given_path,
        ),
        (
            "the_users_own_copy_is_judged_kept_across_a_restart_and_forgotten",
            the_users_own_copy_is_judged_kept_across_a_restart_and_forgotten,
        ),
        (
            "a_tool_is_fetched_verified_listed_and_removed_with_the_events",
            a_tool_is_fetched_verified_listed_and_removed_with_the_events,
        ),
        (
            "one_fetch_at_a_time_and_a_check_asks_the_release_page",
            one_fetch_at_a_time_and_a_check_asks_the_release_page,
        ),
        (
            "the_runtime_of_the_settings_decides_which_copy_is_in_use",
            the_runtime_of_the_settings_decides_which_copy_is_in_use,
        ),
        (
            "ffmpeg_and_ffprobe_are_fetched_as_one_zip_into_one_folder_and_removed_together",
            ffmpeg_and_ffprobe_are_fetched_as_one_zip_into_one_folder_and_removed_together,
        ),
        (
            "a_tool_is_asked_once_a_copy_and_again_after_each_of_the_three_words",
            a_tool_is_asked_once_a_copy_and_again_after_each_of_the_three_words,
        ),
    ]);
}

fn paths_in(folder: &Path) -> AppPaths {
    let identity = AppIdentity::new("test.app").unwrap();
    paths::layout_xdg(
        &folder.join("data"),
        &folder.join("state"),
        &folder.join("cache"),
        &identity,
    )
}

/// A file the release host serves: its bytes, and the digest and the size it says of it.
type ServedFile = (Vec<u8>, String, u64);

/// The release host of the tests: what each address answers, and the bytes of a file as a
/// copy of this program, which acts as the tool once it is in place.
#[derive(Default)]
struct FakeReleaseHost {
    files: Mutex<HashMap<String, ServedFile>>,
    texts: Mutex<HashMap<String, String>>,
    redirects: Mutex<HashMap<String, Option<String>>>,
    delay: Mutex<Duration>,
    fetched: Mutex<Vec<String>>,
}

impl FakeReleaseHost {
    /// Serves this program under `address`, and says of it what the pin says: the pin's
    /// digest and size, as the release host would of the real asset.
    fn serving_this_program_as(self, address: &str, sha256: &str, size: u64) -> Self {
        let bytes = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        self.files
            .lock()
            .unwrap()
            .insert(address.to_owned(), (bytes, sha256.to_owned(), size));
        self
    }

    /// Serves `bytes` under `address`, saying of them what the pin says of the real asset:
    /// its digest and its size, as `serving_this_program_as` does for a program.
    fn serving_bytes_as(self, address: &str, bytes: Vec<u8>, sha256: &str, size: u64) -> Self {
        self.files
            .lock()
            .unwrap()
            .insert(address.to_owned(), (bytes, sha256.to_owned(), size));
        self
    }

    fn with_redirect(self, address: &str, location: Option<&str>) -> Self {
        self.redirects
            .lock()
            .unwrap()
            .insert(address.to_owned(), location.map(str::to_owned));
        self
    }

    fn with_text(self, address: &str, text: &str) -> Self {
        self.texts
            .lock()
            .unwrap()
            .insert(address.to_owned(), text.to_owned());
        self
    }

    fn delayed(self, delay: Duration) -> Self {
        *self.delay.lock().unwrap() = delay;
        self
    }
}

impl Fetcher for FakeReleaseHost {
    fn fetch_to_file<'a>(
        &'a self,
        address: &'a str,
        file: &'a Path,
        cap: u64,
        progress: OnProgress<'a>,
    ) -> FetchFuture<'a, Fetched> {
        Box::pin(async move {
            self.fetched.lock().unwrap().push(address.to_owned());
            let delay = *self.delay.lock().unwrap();
            let (bytes, sha256, size) = self
                .files
                .lock()
                .unwrap()
                .get(address)
                .cloned()
                .ok_or(FetchError::Status(404))?;
            if size > cap {
                return Err(FetchError::TooLarge { cap });
            }
            progress(size / 2);
            tokio::time::sleep(delay).await;
            std::fs::write(file, &bytes)?;
            progress(size);
            Ok(Fetched { bytes: size, sha256 })
        })
    }

    fn fetch_text<'a>(&'a self, address: &'a str, _cap: usize) -> FetchFuture<'a, String> {
        Box::pin(async move {
            self.fetched.lock().unwrap().push(address.to_owned());
            self.texts
                .lock()
                .unwrap()
                .get(address)
                .cloned()
                .ok_or(FetchError::Status(404))
        })
    }

    fn redirect_target<'a>(&'a self, address: &'a str) -> FetchFuture<'a, Option<String>> {
        Box::pin(async move {
            self.fetched.lock().unwrap().push(address.to_owned());
            self.redirects
                .lock()
                .unwrap()
                .get(address)
                .cloned()
                .ok_or(FetchError::Status(404))
        })
    }
}

fn search_path(folders: &[&Path]) -> OsString {
    let texts: Vec<String> = folders
        .iter()
        .map(|folder| folder.display().to_string())
        .collect();
    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    fake_tool::search_path(&borrowed)
}

fn start_in(folder: &Path, host: Arc<FakeReleaseHost>, path: &[&Path]) -> ServiceHost {
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    config.tool_fetcher = Some(host);
    config.tool_search_path = Some(search_path(path));
    ServiceHost::start(config).unwrap()
}

/// Drives client futures on a small runtime of the test's own, separate from the engine's.
fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

async fn call(client: &InProcessClient, id: u64, method_name: &str, params: Value) -> ResponseEnvelope {
    client
        .request(RequestEnvelope::new(id, method_name, params))
        .await
}

async fn hello(client: &InProcessClient) {
    let params = json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } });
    assert!(call(client, 1, method::ENGINE_HELLO, params).await.ok);
}

fn error_code(response: &ResponseEnvelope) -> ErrorCode {
    assert!(!response.ok, "expected a failure, got {response:?}");
    response.error.as_ref().unwrap().code
}

fn result_of<T: serde::de::DeserializeOwned>(response: ResponseEnvelope) -> T {
    assert!(response.ok, "expected success, got {response:?}");
    serde_json::from_value(response.result.unwrap()).unwrap()
}

async fn event_named(events: &mut mpsc::Receiver<EventEnvelope>, name: &str) -> Option<EventEnvelope> {
    for _ in 0..50 {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .ok()
            .flatten()?;
        if event.event == name {
            return Some(event);
        }
    }
    None
}

fn state_of(tools: &ToolsResult, tool: Tool) -> &ipc_protocol::ToolState {
    tools.tools.iter().find(|state| state.tool == tool).unwrap()
}

fn the_tools_are_listed_with_their_pins_and_found_on_the_given_path() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "node");
    fake_tool::copy_as(&bin, "ffprobe");
    let host = start_in(folder.path(), Arc::new(FakeReleaseHost::default()), &[&bin]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let tools: ToolsResult = result_of(call(&client, 2, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(tools.tools.len(), 4);
        let yt_dlp = state_of(&tools, Tool::YtDlp);
        assert!(!yt_dlp.found && yt_dlp.path.is_none() && !yt_dlp.too_old);
        assert_eq!(yt_dlp.pin.version, pin_of(Tool::YtDlp).version);
        assert_eq!(yt_dlp.pin.size, pin_of(Tool::YtDlp).size);
        assert!(yt_dlp.pin.fetchable);
        let runtime = state_of(&tools, Tool::JsRuntime);
        assert!(runtime.found);
        assert_eq!(runtime.runtime, Some(JsRuntime::Node));
        assert_eq!(runtime.version.as_deref(), Some("22.12.0"));
        assert_eq!(runtime.source, Some(ToolSource::Path));
        assert!(
            runtime
                .path
                .as_deref()
                .unwrap()
                .starts_with(&bin.display().to_string())
        );
        let ffprobe = state_of(&tools, Tool::Ffprobe);
        // Found on the path; fetchable since Phase 9 (subphase 9A), with FFmpeg.
        assert!(ffprobe.found && ffprobe.pin.fetchable);
        assert!(ffprobe.version.as_deref().unwrap().starts_with("n9.1"));
        assert!(!state_of(&tools, Tool::Ffmpeg).found);
        assert_eq!(PathBuf::from(&tools.folder), paths_in(folder.path()).tools_dir());
        // Nothing was fetched: the folder holds nothing of a tool.
        assert_eq!(tools.folder_bytes, 0);
    });
    host.shutdown();
}

fn the_users_own_copy_is_judged_kept_across_a_restart_and_forgotten() {
    let folder = test_support::scratch_dir();
    let mine = folder.path().join("mine");
    let yt_dlp = fake_tool::copy_as(&mine, "yt-dlp");
    std::fs::write(mine.join("notes.txt"), b"not a program").unwrap();
    let broken = folder.path().join("broken");
    fake_tool::copy_as(&broken, "yt-dlp");
    std::fs::write(broken.join("exit.txt"), b"2\n").unwrap();
    let host = start_in(folder.path(), Arc::new(FakeReleaseHost::default()), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let mut events = client.take_events().unwrap();
        assert!(
            call(
                &client,
                2,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["tools"] })
            )
            .await
            .ok
        );
        // Refused: a relative path, a folder, a file that is not the program, a copy that
        // does not answer.
        let relative = call(
            &client,
            3,
            method::TOOLS_USE_OWN,
            json!({ "tool": "yt_dlp", "path": "yt-dlp.exe" }),
        )
        .await;
        assert_eq!(error_code(&relative), ErrorCode::PathInvalid);
        let a_folder = call(
            &client,
            4,
            method::TOOLS_USE_OWN,
            json!({ "tool": "yt_dlp", "path": mine.display().to_string() }),
        )
        .await;
        assert_eq!(error_code(&a_folder), ErrorCode::PathInvalid);
        let not_it = call(
            &client,
            5,
            method::TOOLS_USE_OWN,
            json!({ "tool": "yt_dlp", "path": mine.join("notes.txt").display().to_string() }),
        )
        .await;
        assert_eq!(error_code(&not_it), ErrorCode::BadRequest);
        let not_answering = call(
            &client,
            6,
            method::TOOLS_USE_OWN,
            json!({ "tool": "yt_dlp", "path": broken.join(yt_dlp.file_name().unwrap().to_str().unwrap()).display().to_string() }),
        )
        .await;
        assert_eq!(error_code(&not_answering), ErrorCode::BadRequest);
        // Accepted: answered with every tool, and said to whoever follows the tools.
        let tools: ToolsResult = result_of(
            call(
                &client,
                7,
                method::TOOLS_USE_OWN,
                json!({ "tool": "yt_dlp", "path": yt_dlp.display().to_string() }),
            )
            .await,
        );
        let state = state_of(&tools, Tool::YtDlp);
        assert!(state.found);
        assert_eq!(state.source, Some(ToolSource::Own));
        assert_eq!(state.version.as_deref(), Some("2026.12.12"));
        assert_eq!(state.path.as_deref(), Some(yt_dlp.display().to_string().as_str()));
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        let said: ToolsResult = serde_json::from_value(changed.data).unwrap();
        assert_eq!(said, tools);
    });
    host.shutdown();

    // What a run ended by force would leave in the tools' temporary folder: the unpacked
    // copy of the official yt-dlp. It is swept at the next start, and counted until then.
    let temporary = paths_in(folder.path()).tools_dir().join("tmp");
    let unpacked = temporary.join("_MEI0000aad42");
    std::fs::create_dir_all(&unpacked).unwrap();
    std::fs::write(unpacked.join("python314.dll"), [1_u8; 4_096]).unwrap();

    // After a restart the copy is still the one named, and the temporary folder is empty.
    let host = start_in(folder.path(), Arc::new(FakeReleaseHost::default()), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let tools: ToolsResult = result_of(call(&client, 2, method::TOOLS_LIST, Value::Null).await);
        let state = state_of(&tools, Tool::YtDlp);
        assert_eq!(state.source, Some(ToolSource::Own));
        assert_eq!(state.path.as_deref(), Some(yt_dlp.display().to_string().as_str()));
        assert!(!unpacked.exists(), "the folder a tool left is swept at a start");
        assert!(temporary.is_dir());
        assert_eq!(tools.folder_bytes, 0, "{tools:?}");
        // Forgotten without a path.
        let tools: ToolsResult =
            result_of(call(&client, 3, method::TOOLS_USE_OWN, json!({ "tool": "yt_dlp" })).await);
        assert!(!state_of(&tools, Tool::YtDlp).found);
        let tools: ToolsResult = result_of(call(&client, 4, method::TOOLS_LIST, Value::Null).await);
        assert!(!state_of(&tools, Tool::YtDlp).found);
    });
    host.shutdown();
}

fn a_tool_is_fetched_verified_listed_and_removed_with_the_events() {
    let folder = test_support::scratch_dir();
    let pin = pin_of(Tool::YtDlp);
    let release_host =
        Arc::new(FakeReleaseHost::default().serving_this_program_as(pin.address, pin.sha256, pin.size));
    let host = start_in(folder.path(), Arc::clone(&release_host), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let mut events = client.take_events().unwrap();
        assert!(
            call(
                &client,
                2,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["tools"] })
            )
            .await
            .ok
        );
        let tools: ToolsResult =
            result_of(call(&client, 3, method::TOOLS_INSTALL, json!({ "tool": "yt_dlp" })).await);
        let state = state_of(&tools, Tool::YtDlp);
        assert!(state.found);
        assert_eq!(state.source, Some(ToolSource::Fetched));
        assert_eq!(state.version.as_deref(), Some(pin.version));
        let expected = paths_in(folder.path())
            .tools_dir()
            .join("yt_dlp")
            .join(pin.version)
            .join(pin.program);
        assert_eq!(
            state.path.as_deref(),
            Some(expected.display().to_string().as_str())
        );
        assert!(expected.is_file());
        assert!(tools.folder_bytes > 1024);
        assert_eq!(*release_host.fetched.lock().unwrap(), [pin.address]);
        // The progress came first, then the change.
        let progress = event_named(&mut events, "tools.progress").await.unwrap();
        assert_eq!(progress.data["tool"], "yt_dlp");
        assert_eq!(progress.data["version"], pin.version);
        assert_eq!(progress.data["total"], pin.size);
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        let said: ToolsResult = serde_json::from_value(changed.data).unwrap();
        assert_eq!(said, tools);
        // Fetched already: nothing is fetched again, and the tools are said again all the same.
        let again: ToolsResult =
            result_of(call(&client, 4, method::TOOLS_INSTALL, json!({ "tool": "yt_dlp" })).await);
        assert_eq!(again, tools);
        assert_eq!(release_host.fetched.lock().unwrap().len(), 1);
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        assert_eq!(changed.data["tools"][0]["found"], true);
        // A version this build does not fetch: FFmpeg's release is pinned (Phase 9, Decision
        // D), and the project's tags are no release tags.
        let ffmpeg = call(
            &client,
            5,
            method::TOOLS_INSTALL,
            json!({ "tool": "ffmpeg", "version": "9.2" }),
        )
        .await;
        assert_eq!(error_code(&ffmpeg), ErrorCode::Unsupported);
        // Removed, and said; removed again, not there.
        let removed: ToolsResult = result_of(
            call(
                &client,
                6,
                method::TOOLS_REMOVE,
                json!({ "tool": "yt_dlp", "version": pin.version }),
            )
            .await,
        );
        assert!(!state_of(&removed, Tool::YtDlp).found);
        assert!(!expected.exists());
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        assert_eq!(changed.data["tools"][0]["found"], false);
        let gone = call(
            &client,
            7,
            method::TOOLS_REMOVE,
            json!({ "tool": "yt_dlp", "version": pin.version }),
        )
        .await;
        assert_eq!(error_code(&gone), ErrorCode::NotFound);
        let not_a_version = call(
            &client,
            8,
            method::TOOLS_REMOVE,
            json!({ "tool": "yt_dlp", "version": "../x" }),
        )
        .await;
        assert_eq!(error_code(&not_a_version), ErrorCode::BadRequest);
    });
    host.shutdown();
}

fn one_fetch_at_a_time_and_a_check_asks_the_release_page() {
    let folder = test_support::scratch_dir();
    let pin = pin_of(Tool::YtDlp);
    let release_host = Arc::new(
        FakeReleaseHost::default()
            .serving_this_program_as(pin.address, pin.sha256, pin.size)
            .delayed(Duration::from_millis(600))
            .with_redirect(
                "https://github.com/yt-dlp/yt-dlp/releases/latest",
                Some("https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05"),
            )
            .with_redirect(
                "https://github.com/denoland/deno/releases/latest",
                Some("https://evil.example/x"),
            )
            .with_text(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/SHA2-256SUMS",
                "nothing of the asset here\n",
            ),
    );
    let host = start_in(folder.path(), Arc::clone(&release_host), &[]);
    let client = host.connect();
    let second = host.connect();
    run(async {
        hello(&client).await;
        hello(&second).await;
        // Two fetches at once: the second is refused while the first runs.
        let first = call(&client, 2, method::TOOLS_INSTALL, json!({ "tool": "yt_dlp" }));
        let meanwhile = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            call(&second, 2, method::TOOLS_INSTALL, json!({ "tool": "yt_dlp" })).await
        };
        let (first, meanwhile) = tokio::join!(first, meanwhile);
        assert!(first.ok, "{first:?}");
        assert_eq!(error_code(&meanwhile), ErrorCode::Conflict);
        // The check: the latest release, newer than the pin that is installed.
        let checked: ToolCheck =
            result_of(call(&client, 3, method::TOOLS_CHECK, json!({ "tool": "yt_dlp" })).await);
        assert_eq!(checked.latest, "2027.01.05");
        assert!(checked.newer);
        assert_eq!(checked.installed.as_deref(), Some(pin.version));
        // A redirect that is not the project's release page is refused before any address is
        // built from it.
        let evil = call(&client, 4, method::TOOLS_CHECK, json!({ "tool": "js_runtime" })).await;
        assert_eq!(error_code(&evil), ErrorCode::RedirectInvalid);
        assert!(
            !release_host
                .fetched
                .lock()
                .unwrap()
                .iter()
                .any(|address| address.contains("evil"))
        );
        let ffmpeg = call(&client, 5, method::TOOLS_CHECK, json!({ "tool": "ffmpeg" })).await;
        assert_eq!(error_code(&ffmpeg), ErrorCode::Unsupported);
        // A newer release whose checksum file names no digest for the asset is not fetched.
        let no_digest = call(
            &client,
            6,
            method::TOOLS_INSTALL,
            json!({ "tool": "yt_dlp", "version": "2027.01.05" }),
        )
        .await;
        assert_eq!(error_code(&no_digest), ErrorCode::HashMismatch);
        assert!(
            !release_host
                .fetched
                .lock()
                .unwrap()
                .iter()
                .any(|address| address.ends_with("2027.01.05/yt-dlp.exe"))
        );
    });
    host.shutdown();
}

fn the_runtime_of_the_settings_decides_which_copy_is_in_use() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "node");
    fake_tool::copy_as(&bin, "qjs");
    let host = start_in(folder.path(), Arc::new(FakeReleaseHost::default()), &[&bin]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let mut events = client.take_events().unwrap();
        assert!(
            call(
                &client,
                2,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["tools"] })
            )
            .await
            .ok
        );
        // Auto: Node before QuickJS.
        let tools: ToolsResult = result_of(call(&client, 3, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(state_of(&tools, Tool::JsRuntime).runtime, Some(JsRuntime::Node));
        // QuickJS chosen: that one, and the tools said to have changed.
        let settings: Settings = result_of(
            call(
                &client,
                4,
                method::SETTINGS_SET,
                json!({ "media": { "js_runtime": "quickjs" } }),
            )
            .await,
        );
        assert_eq!(
            settings.media.unwrap().js_runtime,
            ipc_protocol::JsRuntimeChoice::Quickjs
        );
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        let said: ToolsResult = serde_json::from_value(changed.data).unwrap();
        assert_eq!(state_of(&said, Tool::JsRuntime).runtime, Some(JsRuntime::Quickjs));
        assert_eq!(
            state_of(&said, Tool::JsRuntime).version.as_deref(),
            Some("0.12.0")
        );
        // Deno chosen: none is there.
        assert!(
            call(
                &client,
                5,
                method::SETTINGS_SET,
                json!({ "media": { "js_runtime": "deno" } })
            )
            .await
            .ok
        );
        let tools: ToolsResult = result_of(call(&client, 6, method::TOOLS_LIST, Value::Null).await);
        assert!(!state_of(&tools, Tool::JsRuntime).found);
    });
    host.shutdown();
}

/// FFmpeg and FFprobe through the front door (Phase 9, subphase 9A; docs/phase-9-plan.md,
/// section 4.1): one zip, the entries the pin names kept and no other, both programs found in
/// FFmpeg's folder, the install of the other the same install, the check refused as pinned,
/// and the removal of either removing both.
/// The zip of the tests for FFmpeg's pin: the kept entries under `bin/` as the real zip has
/// them (the licence at the root), the programs copies of this program, which acts as the
/// tool, the libraries a few bytes each; and `ffplay.exe`, which is not kept.
fn ffmpeg_archive_of_this_program() -> Vec<u8> {
    let pin = pin_of(Tool::Ffmpeg);
    let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let library = b"a library".to_vec();
    let mut owned: Vec<(String, Vec<u8>)> = pin
        .keep
        .iter()
        .map(|name| {
            let data = if name.ends_with(".exe") {
                program.clone()
            } else if name.ends_with(".txt") {
                b"GNU LESSER GENERAL PUBLIC LICENSE".to_vec()
            } else {
                library.clone()
            };
            let folder = if name.ends_with(".txt") { "" } else { "bin/" };
            (format!("ffmpeg-n9.1-test/{folder}{name}"), data)
        })
        .collect();
    owned.push(("ffmpeg-n9.1-test/bin/ffplay.exe".to_owned(), b"not kept".to_vec()));
    let entries: Vec<test_support::zip::Entry<'_>> = owned
        .iter()
        .map(|(name, data)| test_support::zip::Entry { name, data })
        .collect();
    test_support::zip::stored_archive(&entries)
}

fn ffmpeg_and_ffprobe_are_fetched_as_one_zip_into_one_folder_and_removed_together() {
    let folder = test_support::scratch_dir();
    let pin = pin_of(Tool::Ffmpeg);
    let archive = ffmpeg_archive_of_this_program();
    let release_host =
        Arc::new(FakeReleaseHost::default().serving_bytes_as(pin.address, archive, pin.sha256, pin.size));
    let host = start_in(folder.path(), Arc::clone(&release_host), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let mut events = client.take_events().unwrap();
        assert!(
            call(
                &client,
                2,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["tools"] })
            )
            .await
            .ok
        );
        // FFprobe asked for: the one zip fetched, both programs in place.
        let tools: ToolsResult =
            result_of(call(&client, 3, method::TOOLS_INSTALL, json!({ "tool": "ffprobe" })).await);
        let version_folder = paths_in(folder.path())
            .tools_dir()
            .join("ffmpeg")
            .join(pin.version);
        for (tool, program_name) in [(Tool::Ffmpeg, "ffmpeg.exe"), (Tool::Ffprobe, "ffprobe.exe")] {
            let state = state_of(&tools, tool);
            assert!(state.found, "{tool}");
            assert_eq!(state.source, Some(ToolSource::Fetched));
            assert_eq!(state.version.as_deref(), Some("n9.1-7-gb19b76de55-20261130"));
            assert!(!state.too_old);
            assert!(state.pin.fetchable);
            assert_eq!(
                state.path.as_deref(),
                Some(version_folder.join(program_name).display().to_string().as_str())
            );
        }
        assert!(!paths_in(folder.path()).tools_dir().join("ffprobe").exists());
        let mut names: Vec<String> = std::fs::read_dir(&version_folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let mut kept: Vec<String> = pin.keep.iter().map(|name| (*name).to_owned()).collect();
        kept.sort();
        assert_eq!(
            names, kept,
            "the kept entries and nothing else: no ffplay, no zip"
        );
        assert_eq!(*release_host.fetched.lock().unwrap(), [pin.address]);
        let progress = event_named(&mut events, "tools.progress").await.unwrap();
        assert_eq!(progress.data["tool"], "ffprobe");
        assert_eq!(progress.data["version"], pin.version);
        let changed = event_named(&mut events, "tools.changed").await.unwrap();
        let said: ToolsResult = serde_json::from_value(changed.data).unwrap();
        assert_eq!(said, tools);

        // FFmpeg asked for: the same install, nothing fetched again.
        let again: ToolsResult =
            result_of(call(&client, 4, method::TOOLS_INSTALL, json!({ "tool": "ffmpeg" })).await);
        assert_eq!(again, tools);
        assert_eq!(release_host.fetched.lock().unwrap().len(), 1);

        // The check: the release is pinned.
        for (id, tool) in [(5, "ffmpeg"), (6, "ffprobe")] {
            let checked = call(&client, id, method::TOOLS_CHECK, json!({ "tool": tool })).await;
            assert_eq!(error_code(&checked), ErrorCode::Unsupported, "{tool}");
            assert!(
                checked.error.as_ref().unwrap().message.contains("pinned"),
                "{checked:?}"
            );
        }
        assert_eq!(
            release_host.fetched.lock().unwrap().len(),
            1,
            "a check asks nothing"
        );

        // The removal of FFmpeg removes FFprobe with it; FFprobe is then not there to remove.
        let removed: ToolsResult = result_of(
            call(
                &client,
                7,
                method::TOOLS_REMOVE,
                json!({ "tool": "ffmpeg", "version": pin.version }),
            )
            .await,
        );
        assert!(!state_of(&removed, Tool::Ffmpeg).found);
        assert!(!state_of(&removed, Tool::Ffprobe).found);
        assert!(!version_folder.exists());
        let gone = call(
            &client,
            8,
            method::TOOLS_REMOVE,
            json!({ "tool": "ffprobe", "version": pin.version }),
        )
        .await;
        assert_eq!(error_code(&gone), ErrorCode::NotFound);
    });
    host.shutdown();
}

/// The version a copy says is asked once in a run of the engine, and asked again after each
/// of the three words that change a tool's copies (Phase 10, subphase 10B; docs/phase-10-plan.md,
/// section 4.2): two `tools.list` start a tool once; an install starts the fetched program
/// once, for its verification, and the listing after it no second time; `tools.use_own` has
/// the named file asked anew though it was replaced in place with the same size and the same
/// time, and forgetting the user's copy forgets the tool's other copies too; `tools.remove`
/// leaves nothing of FFmpeg and FFprobe in memory, so that programs put back under the
/// removed paths with the old times are asked, not answered from memory. The starts are
/// counted by the stand-in, which notes each in `starts.log` of the tools' temporary folder.
fn a_tool_is_asked_once_a_copy_and_again_after_each_of_the_three_words() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let mine = folder.path().join("mine");
    fake_tool::copy_as(&bin, "yt-dlp");
    let own = fake_tool::copy_as(&mine, "yt-dlp");
    std::fs::write(mine.join("says.txt"), "2026.11.11\n").unwrap();
    let pin = pin_of(Tool::Ffmpeg);
    let archive = ffmpeg_archive_of_this_program();
    let release_host =
        Arc::new(FakeReleaseHost::default().serving_bytes_as(pin.address, archive, pin.sha256, pin.size));
    let host = start_in(folder.path(), Arc::clone(&release_host), &[&bin]);
    let client = host.connect();
    let tools_folder = paths_in(folder.path()).tools_dir();
    let log = tools_folder.join("tmp").join("starts.log");
    let starts = |from: usize| -> Vec<String> {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        text.lines().skip(from).map(str::to_owned).collect()
    };
    let count = || std::fs::read_to_string(&log).unwrap_or_default().lines().count();
    run(async {
        hello(&client).await;
        // The service sweeps the tools' temporary folder as it starts, on a task of its own
        // beside the router that answered the handshake: a word the service answers is
        // waited for first, so that the log is made after the sweep and not swept with the
        // folder (the hundred-and-fourth run of the workflow, on both systems).
        let _: ipc_protocol::DownloadCounts =
            result_of(call(&client, 100, method::DOWNLOADS_COUNTS, Value::Null).await);
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(&log, "").unwrap();

        // Two listings: the copy on the path asked once.
        let listed: ToolsResult = result_of(call(&client, 2, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(state_of(&listed, Tool::YtDlp).source, Some(ToolSource::Path));
        let listed: ToolsResult = result_of(call(&client, 3, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(state_of(&listed, Tool::YtDlp).source, Some(ToolSource::Path));
        assert_eq!(starts(0), ["yt-dlp --version"]);

        // The user's own copy named: asked once as it is judged, answered from memory by the
        // listings after.
        let from = count();
        let named: ToolsResult = result_of(
            call(
                &client,
                4,
                method::TOOLS_USE_OWN,
                json!({ "tool": "yt_dlp", "path": own.display().to_string() }),
            )
            .await,
        );
        assert_eq!(
            state_of(&named, Tool::YtDlp).version.as_deref(),
            Some("2026.11.11")
        );
        let listed: ToolsResult = result_of(call(&client, 5, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(
            state_of(&listed, Tool::YtDlp).version.as_deref(),
            Some("2026.11.11")
        );
        assert_eq!(starts(from), ["yt-dlp --version"]);

        // The file replaced in place with the same size and the same time, saying another
        // version: the listing answers from memory, since the file's marks are the key;
        // named again, the copy is asked anew and says the new version.
        let kept_time = std::fs::metadata(&own).unwrap().modified().unwrap();
        let bytes = std::fs::read(&own).unwrap();
        std::fs::write(&own, &bytes).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&own)
            .unwrap()
            .set_modified(kept_time)
            .unwrap();
        std::fs::write(mine.join("says.txt"), "2026.12.24\n").unwrap();
        let from = count();
        let listed: ToolsResult = result_of(call(&client, 6, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(
            state_of(&listed, Tool::YtDlp).version.as_deref(),
            Some("2026.11.11")
        );
        assert_eq!(starts(from), Vec::<String>::new());
        let named: ToolsResult = result_of(
            call(
                &client,
                7,
                method::TOOLS_USE_OWN,
                json!({ "tool": "yt_dlp", "path": own.display().to_string() }),
            )
            .await,
        );
        assert_eq!(
            state_of(&named, Tool::YtDlp).version.as_deref(),
            Some("2026.12.24")
        );
        assert_eq!(starts(from), ["yt-dlp --version"]);

        // The user's copy forgotten: the tool's other copies are forgotten with it, and the
        // copy on the path is asked once more by the listing after.
        let from = count();
        let forgotten: ToolsResult = result_of(
            call(
                &client,
                8,
                method::TOOLS_USE_OWN,
                json!({ "tool": "yt_dlp", "path": null }),
            )
            .await,
        );
        assert_eq!(state_of(&forgotten, Tool::YtDlp).source, Some(ToolSource::Path));
        let _: ToolsResult = result_of(call(&client, 9, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(starts(from), ["yt-dlp --version"]);

        // An install: the fetched program asked once to be verified, the program fetched
        // beside it once by the listing, and nothing by the listings after.
        let from = count();
        let installed: ToolsResult =
            result_of(call(&client, 10, method::TOOLS_INSTALL, json!({ "tool": "ffprobe" })).await);
        assert!(state_of(&installed, Tool::Ffmpeg).found && state_of(&installed, Tool::Ffprobe).found);
        let _: ToolsResult = result_of(call(&client, 11, method::TOOLS_LIST, Value::Null).await);
        let _: ToolsResult = result_of(call(&client, 12, method::TOOLS_LIST, Value::Null).await);
        assert_eq!(starts(from), ["ffprobe -version", "ffmpeg -version"]);

        // The removal: nothing of the two stays in memory. Programs put back under the
        // removed paths, with the times of the removed ones (the files as they were), are
        // asked, not answered from memory.
        let version_folder = tools_folder.join("ffmpeg").join(pin.version);
        let ffmpeg = version_folder.join("ffmpeg.exe");
        let ffprobe = version_folder.join("ffprobe.exe");
        let times = (
            std::fs::metadata(&ffmpeg).unwrap().modified().unwrap(),
            std::fs::metadata(&ffprobe).unwrap().modified().unwrap(),
        );
        let removed: ToolsResult = result_of(
            call(
                &client,
                13,
                method::TOOLS_REMOVE,
                json!({ "tool": "ffmpeg", "version": pin.version }),
            )
            .await,
        );
        assert!(!state_of(&removed, Tool::Ffmpeg).found && !state_of(&removed, Tool::Ffprobe).found);
        assert!(!version_folder.exists());
        std::fs::create_dir_all(&version_folder).unwrap();
        for (path, time) in [(&ffmpeg, times.0), (&ffprobe, times.1)] {
            std::fs::copy(std::env::current_exe().unwrap(), path).unwrap();
            std::fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        }
        let from = count();
        let listed: ToolsResult = result_of(call(&client, 14, method::TOOLS_LIST, Value::Null).await);
        assert!(state_of(&listed, Tool::Ffmpeg).found && state_of(&listed, Tool::Ffprobe).found);
        assert_eq!(starts(from), ["ffmpeg -version", "ffprobe -version"]);
    });
    host.shutdown();
}
