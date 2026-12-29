//! The engine's front door, exercised through the same client the desktop shell uses, with a real
//! database in a temporary folder.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use ipc_protocol::{
    AddUrlsResult, BridgeStatus, BrowserName, BrowserRegistration, BrowserRules, BrowserSettings,
    BrowsersResult, Capability, CaptureRefusal, CaptureResult, ChangedSource, DownloadSummary, EngineInfo,
    EngineSettings, ErrorCode, EventEnvelope, GeneralSettings, GpuUse, HelloResult, HistoryRetention,
    ListResult, MAX_SAFE_INTEGER, METHODS, MediaOffered, MediaSettings, ProxyChoice, RequestEnvelope,
    ResourceMode, ResponseEnvelope, Settings, StatsSample, Theme, Topic, TopicsResult, UrlsOffered, event,
    method,
};
use platform_services::browsers::testing::TestPlaces;
use platform_services::browsers::{Browser, Host, Registrar};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::browsers::Browsers;
use service_host::{EngineClient, HostConfig, HostError, InProcessClient, ServiceHost};
use tokio::sync::mpsc;

fn paths_in(folder: &Path) -> AppPaths {
    let identity = AppIdentity::new("test.app").unwrap();
    paths::layout_xdg(
        &folder.join("data"),
        &folder.join("state"),
        &folder.join("cache"),
        &identity,
    )
}

fn config_in(folder: &Path) -> HostConfig {
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    config
}

fn start_in(folder: &Path) -> ServiceHost {
    ServiceHost::start(config_in(folder)).unwrap()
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

async fn hello_as(client: &InProcessClient, role: &str) -> ResponseEnvelope {
    let params = json!({ "protocols": [1], "client": { "role": role, "name": "test", "version": "0" } });
    call(client, 1, method::ENGINE_HELLO, params).await
}

fn error_code(response: &ResponseEnvelope) -> ErrorCode {
    assert!(!response.ok, "expected a failure, got {response:?}");
    response.error.as_ref().unwrap().code
}

fn result_of<T: serde::de::DeserializeOwned>(response: ResponseEnvelope) -> T {
    assert!(response.ok, "expected success, got {response:?}");
    serde_json::from_value(response.result.unwrap()).unwrap()
}

async fn next_event(events: &mut mpsc::Receiver<EventEnvelope>) -> Option<EventEnvelope> {
    tokio::time::timeout(Duration::from_millis(250), events.recv())
        .await
        .ok()
        .flatten()
}

/// The next event of `name`, within a moment; events of other names on the way (a download
/// that changes its state) are passed over.
async fn event_named(events: &mut mpsc::Receiver<EventEnvelope>, name: &str) -> Option<EventEnvelope> {
    for _ in 0..50 {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .ok()
            .flatten()?;
        if event.event == name {
            return Some(event);
        }
    }
    None
}

#[test]
fn every_request_before_the_handshake_is_refused() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    run(async {
        for method_name in [method::SETTINGS_GET, method::ENGINE_INFO, "no.such.method"] {
            let response = call(&client, 9, method_name, Value::Null).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::HandshakeRequired,
                "{method_name}"
            );
            assert_eq!(response.id, 9);
        }
    });
    host.shutdown();
}

#[test]
fn the_handshake_negotiates_a_version_and_lists_what_the_engine_can_do() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    let result: HelloResult = run(async { result_of(hello_as(&client, "ui").await) });

    assert_eq!(result.protocol, 1);
    assert_eq!(result.capabilities, capabilities());
    assert_eq!(result.engine_version, env!("CARGO_PKG_VERSION"));
    host.shutdown();
}

/// The settings of an engine that has been told nothing: those of the window, and those of a
/// download engine that is told nothing too (docs/phase-5a-plan.md, section 4.8).
fn settings_at_first() -> Settings {
    let of_the_engine = EngineSettings {
        mode: ResourceMode::Balanced,
        download_folder: None,
        // The setting of the system where the engine reads it, and no proxy where it does not.
        proxy: if platform_services::proxy::system_setting_is_read() {
            ProxyChoice::System
        } else {
            ProxyChoice::None
        },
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
    };
    Settings {
        general: GeneralSettings::default(),
        engine: Some(of_the_engine),
        interface: None,
        in_force: None,
        // Capture on, every kind and size, no site left out, no private window (Phase 7,
        // subphase 7D).
        browser: Some(BrowserSettings::default()),
        // Not acknowledged, the first runtime found, the best file (Phase 8, subphase 8C).
        media: Some(MediaSettings::default()),
    }
}

/// What the engine lists among its capabilities: the settings, the downloads and, since
/// Phase 6, the queues (subphase 6B), the limits (6C), the scheduler (6D) and the categories
/// (6E).
fn capabilities() -> Vec<Capability> {
    vec![
        Capability::Settings,
        Capability::Downloads,
        Capability::Queues,
        Capability::Limits,
        Capability::Scheduler,
        Capability::Categories,
        // And since Phase 7 (subphase 7D) the browser's bridge, since Phase 8 (subphase 8B)
        // the browser's session with a capture, (subphase 8C) the tools of the media manager,
        // and (subphase 8D) the media manager itself.
        Capability::Browser,
        Capability::Session,
        Capability::Tools,
        Capability::Media,
        // And since Phase 9 (subphase 9B) the jobs of the media manager: the line, the merge
        // of a pair, the list and the cancel.
        Capability::Jobs,
        // Phase 10, subphase 10A: the resource monitor.
        Capability::Stats,
        // Phase 11, subphase 11D: the snapshots of the database, listed and put back.
        Capability::Snapshots,
    ]
}

#[test]
fn a_client_with_no_shared_version_is_refused() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    run(async {
        let params = json!({ "protocols": [2, 3], "client": { "role": "ui", "name": "t", "version": "0" } });
        let response = call(&client, 1, method::ENGINE_HELLO, params).await;
        assert_eq!(error_code(&response), ErrorCode::ProtocolUnsupported);

        let mut wrong_envelope_version = RequestEnvelope::new(2, method::ENGINE_HELLO, Value::Null);
        wrong_envelope_version.v = 2;
        assert_eq!(
            error_code(&client.request(wrong_envelope_version).await),
            ErrorCode::ProtocolUnsupported
        );

        // The refused attempts did not complete a handshake.
        assert_eq!(
            error_code(&call(&client, 3, method::SETTINGS_GET, Value::Null).await),
            ErrorCode::HandshakeRequired
        );
    });
    host.shutdown();
}

#[test]
fn malformed_requests_get_specific_errors() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    run(async {
        assert!(hello_as(&client, "ui").await.ok);

        assert_eq!(
            error_code(&hello_as(&client, "ui").await),
            ErrorCode::BadRequest,
            "second handshake"
        );
        // Until step 4 of Phase 5A this asked for `downloads.add`, which was no method then.
        assert_eq!(
            error_code(&call(&client, 2, "no.such.method", Value::Null).await),
            ErrorCode::UnknownMethod
        );
        // A method of the protocol is held to its parameters before anything else is said.
        assert_eq!(
            error_code(&call(&client, 2, method::DOWNLOADS_ADD, Value::Null).await),
            ErrorCode::BadRequest
        );
        assert_eq!(
            error_code(
                &call(
                    &client,
                    3,
                    method::SETTINGS_SET,
                    json!({ "general": { "theme": "purple" } })
                )
                .await
            ),
            ErrorCode::BadRequest
        );
        assert_eq!(
            error_code(&call(&client, 4, method::SETTINGS_SET, json!({ "unknown": true })).await),
            ErrorCode::BadRequest
        );
        assert_eq!(
            error_code(&call(&client, MAX_SAFE_INTEGER + 1, method::SETTINGS_GET, Value::Null).await),
            ErrorCode::BadRequest
        );
    });
    host.shutdown();
}

/// The methods the protocol had before the downloads came into it: the handshake, the question
/// about the engine, the settings and the subscriptions. Each has tests of its own in this
/// file. The others came with step 4 of Phase 5A, and the service that answers them is tested
/// in `tests/downloads.rs`.
const BEFORE_THE_DOWNLOADS: &[&str] = &[
    method::ENGINE_HELLO,
    method::ENGINE_INFO,
    method::SETTINGS_GET,
    method::SETTINGS_SET,
    method::EVENTS_SUBSCRIBE,
    method::EVENTS_UNSUBSCRIBE,
    // The words of the browser's bridge are the browser's alone (Phase 7, subphase 7D; the
    // media of a page since Phase 8, subphase 8G), and have a test of their own below.
    method::BRIDGE_CAPTURE,
    method::BRIDGE_ADD_URLS,
    method::BRIDGE_STATUS,
    method::BRIDGE_OFFER_MEDIA,
    // The registration with the browsers (subphase 7F) is nothing of the downloads, and has a
    // test of its own below.
    method::BROWSERS_LIST,
    method::BROWSERS_REGISTER,
    method::BROWSERS_UNREGISTER,
    // The words of Phase 8 (subphase 8A) have a test of their own below,
    // `the_words_of_phase_8_judge_their_parameters_first_and_are_the_windows_alone`, and tests
    // of the subphases that serve them (`tests/tools.rs`, `tests/media.rs`, `tests/playlists.rs`).
    method::TOOLS_LIST,
    method::TOOLS_INSTALL,
    method::TOOLS_REMOVE,
    method::TOOLS_USE_OWN,
    method::TOOLS_CHECK,
    method::MEDIA_PROBE,
    method::MEDIA_ENQUEUE,
    method::MEDIA_THUMBNAIL,
    method::MEDIA_PLAYLIST_IMPORT,
    method::MEDIA_PLAYLIST_LIST,
    method::MEDIA_PLAYLIST_ITEMS,
    method::MEDIA_PLAYLIST_SELECT,
    method::MEDIA_PLAYLIST_ENQUEUE,
    method::MEDIA_PLAYLIST_REFRESH,
    method::MEDIA_PLAYLIST_DELETE,
    // The words of Phase 9 have a test of their own below,
    // `the_words_of_phase_9_judge_their_parameters_first_and_are_the_windows_alone`.
    method::MEDIA_OPERATIONS,
    method::MEDIA_CONVERT,
    method::MEDIA_JOBS_LIST,
    method::MEDIA_JOB_CANCEL,
    // The resource monitor of Phase 10 (subphase 10A) has a test of its own below,
    // `the_monitor_is_sampled_once_for_a_request_and_once_a_second_for_whoever_follows_it`.
    method::STATS_GET,
];

/// Parameters that each of the other methods of the protocol takes.
fn parameters_of(method_name: &str) -> Value {
    match method_name {
        method::ENGINE_SET_MODE => json!({ "mode": "economy" }),
        method::ENGINE_SHUTDOWN => json!({ "mode": "pause_all" }),
        method::DOWNLOADS_PROBE | method::DOWNLOADS_ADD => json!({ "url": "https://example.org/file.iso" }),
        method::DOWNLOADS_ADD_BATCH => json!({ "urls": ["https://example.org/a"] }),
        method::DOWNLOADS_LIST => json!({ "length": 50 }),
        // The counts take no parameters.
        method::DOWNLOADS_COUNTS => Value::Null,
        method::DOWNLOADS_GET | method::DOWNLOADS_COMPUTE_DIGEST => json!({ "id": 1 }),
        method::DOWNLOADS_START
        | method::DOWNLOADS_PAUSE
        | method::DOWNLOADS_RESUME
        | method::DOWNLOADS_STOP => json!({ "ids": [1] }),
        method::DOWNLOADS_REMOVE => json!({ "ids": [1], "delete_file": false }),
        method::DOWNLOADS_UPDATE => json!({ "id": 1, "priority": "high" }),
        method::DOWNLOADS_RESOLVE => json!({ "id": 1, "answer": { "kind": "try_again" } }),
        method::DOWNLOADS_REFRESH_URL => json!({ "id": 1, "url": "https://example.org/new" }),
        // The words of Phase 6 (docs/phase-6-plan.md, section 4.7).
        method::DOWNLOADS_FETCH_CHECKSUM => json!({ "url": "https://example.org/SHA256SUMS" }),
        method::QUEUES_LIST | method::SCHEDULES_LIST | method::CATEGORIES_LIST => Value::Null,
        method::QUEUES_CREATE => json!({ "name": "Nights" }),
        method::QUEUES_UPDATE => json!({ "id": 2, "priority": "high" }),
        method::QUEUES_DELETE => json!({ "id": 2, "move_to": 1 }),
        method::QUEUES_REORDER => json!({ "id": 2, "move": { "download": 1, "to": 0 } }),
        method::QUEUES_START | method::QUEUES_STOP => json!({ "ids": [2] }),
        method::SCHEDULES_CREATE => json!({
            "name": "Nights", "start": "23:00", "recurrence": { "kind": "daily" }, "queues": [2]
        }),
        method::SCHEDULES_UPDATE => json!({ "id": 3, "enabled": false }),
        method::SCHEDULES_DELETE | method::CATEGORIES_DELETE => json!({ "id": 3 }),
        method::CATEGORIES_CREATE => json!({ "name": "Podcasts", "extensions": ["mp3"] }),
        method::CATEGORIES_UPDATE => json!({ "id": 4, "sort_order": 9 }),
        // The words of Phase 8 (docs/phase-8-plan.md, section 4.6).
        method::TOOLS_LIST | method::MEDIA_PLAYLIST_LIST => Value::Null,
        method::TOOLS_INSTALL | method::TOOLS_CHECK => json!({ "tool": "yt_dlp" }),
        method::TOOLS_REMOVE => json!({ "tool": "yt_dlp", "version": "2026.12.12" }),
        method::TOOLS_USE_OWN => json!({ "tool": "ffmpeg", "path": "D:\\Tools\\ffmpeg.exe" }),
        method::MEDIA_PROBE | method::MEDIA_PLAYLIST_IMPORT => {
            json!({ "url": "https://media.example/watch?v=1" })
        }
        method::MEDIA_ENQUEUE => json!({ "url": "https://media.example/watch?v=1", "format": "22" }),
        method::MEDIA_THUMBNAIL => json!({ "download": 1 }),
        method::MEDIA_PLAYLIST_ITEMS => json!({ "id": 3, "length": 50 }),
        method::MEDIA_PLAYLIST_SELECT => json!({ "id": 3, "selected": false }),
        method::MEDIA_PLAYLIST_ENQUEUE | method::MEDIA_PLAYLIST_REFRESH | method::MEDIA_PLAYLIST_DELETE => {
            json!({ "id": 3 })
        }
        method::BRIDGE_OFFER_MEDIA => json!({ "browser": "edge", "page": "https://media.example/page" }),
        // The words of Phase 9 (docs/phase-9-plan.md, section 4.2).
        method::MEDIA_OPERATIONS => json!({ "download": 1 }),
        method::MEDIA_CONVERT => json!({ "download": 1, "operation": "remux", "container": "mkv" }),
        method::MEDIA_JOBS_LIST => Value::Null,
        method::MEDIA_JOB_CANCEL => json!({ "id": 12 }),
        // The snapshots of Phase 11 (docs/phase-11-plan.md, section 4.6).
        method::SNAPSHOTS_LIST => Value::Null,
        method::SNAPSHOTS_RESTORE => json!({ "name": "snapshot-1796644800.sqlite3" }),
        other => panic!("{other} is not a method this test knows parameters for"),
    }
}

/// The words of Phase 9 were in the protocol before the service served them (docs/phase-9-plan.md,
/// section 5, 9A), as the words of Phase 8 were: each was refused as a method the build did not
/// serve, after its parameters and the role were judged, so that a page built against the words
/// found the engine honest. Every subphase has served its words since: the line, the merge of a
/// pair, the list and the cancel in 9B (`tests/jobs.rs`), the operations and the conversion in
/// 9C (`tests/operations.rs`), under the capability `jobs`. What stays here: each word judges
/// its parameters first, a download that is not on record is `not_found`, the browser's bridge
/// may ask none of them, and the topic of the jobs can be followed.
#[test]
fn the_words_of_phase_9_judge_their_parameters_first_and_are_the_windows_alone() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let browser = host.connect();
    let of_the_window = [
        method::MEDIA_OPERATIONS,
        method::MEDIA_CONVERT,
        method::MEDIA_JOBS_LIST,
        method::MEDIA_JOB_CANCEL,
    ];

    run(async {
        let hello: HelloResult = result_of(hello_as(&client, "ui").await);
        assert_eq!(hello.capabilities, capabilities());
        assert!(hello.capabilities.contains(&Capability::Jobs));
        assert!(hello_as(&browser, "browser").await.ok);

        for (id, method_name) in (10_u64..).zip(of_the_window) {
            // Judged for its parameters first: a request that is wrong learns of its own
            // mistake.
            let wrong = call(&client, id, method_name, json!({ "nonsense": true })).await;
            assert_eq!(error_code(&wrong), ErrorCode::BadRequest, "{method_name}");
            // The browser's bridge may ask none of them.
            let forbidden = call(&browser, id, method_name, parameters_of(method_name)).await;
            assert_eq!(
                error_code(&forbidden),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }
        // Nothing is on record: the list is empty, and the rest is `not_found`.
        let listed = call(&client, 20, method::MEDIA_JOBS_LIST, Value::Null).await;
        assert!(listed.ok, "{listed:?}");
        assert_eq!(listed.result.unwrap(), json!({ "jobs": [] }));
        for (id, method_name) in (21_u64..).zip([
            method::MEDIA_OPERATIONS,
            method::MEDIA_CONVERT,
            method::MEDIA_JOB_CANCEL,
        ]) {
            let unknown = call(&client, id, method_name, parameters_of(method_name)).await;
            assert_eq!(error_code(&unknown), ErrorCode::NotFound, "{method_name}");
        }
        // A conversion that names what its operation does not take is wrong before anything
        // is looked up (the protocol's own judgement, `ipc-protocol`).
        let wrong_operation = call(
            &client,
            30,
            method::MEDIA_CONVERT,
            json!({ "download": 1, "operation": "extract_audio", "container": "mp4" }),
        )
        .await;
        assert_eq!(error_code(&wrong_operation), ErrorCode::BadRequest);
        // The topic of the jobs can be followed, beside the others.
        let topics = call(
            &client,
            31,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["jobs", "media"] }),
        )
        .await;
        assert!(topics.ok, "the topic of Phase 9 can be followed: {topics:?}");
        assert_eq!(topics.result.unwrap(), json!({ "topics": ["media", "jobs"] }));
    });
    host.shutdown();
}

/// The words of Phase 8 were in the protocol before the service served them (docs/phase-8-plan.md,
/// section 5, 8A), as the words of Phase 6 were: each was refused as a method the build did not
/// serve, after its parameters and the role were judged, so that a page built against the words
/// found the engine honest. Every subphase has served its words since: the tools in 8C
/// (`tests/tools.rs`), the probe and the thumbnails in 8D and the transfers in 8E
/// (`tests/media.rs`), the playlists in 8F (`tests/playlists.rs`), and the media a browser
/// offers in 8G (the test of the bridge's words below). What stays here: each word judges its
/// parameters first, the browser's bridge may ask none of the words of the window, and the
/// settings of the media manager.
#[test]
fn the_words_of_phase_8_judge_their_parameters_first_and_are_the_windows_alone() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let browser = host.connect();

    run(async {
        let hello: HelloResult = result_of(hello_as(&client, "ui").await);
        assert_eq!(hello.capabilities, capabilities());
        assert!(hello.capabilities.contains(&Capability::Session));
        assert!(hello.capabilities.contains(&Capability::Tools));
        assert!(hello.capabilities.contains(&Capability::Media));
        assert!(hello_as(&browser, "browser").await.ok);
        // The tools are served (subphase 8C), the probe and the thumbnails (8D), the
        // transfers (8E) and the playlists (8F): each judges its parameters first, and the
        // browser's bridge may ask none of them.
        for (id, method_name) in (60_u64..).zip([
            method::TOOLS_LIST,
            method::TOOLS_INSTALL,
            method::TOOLS_REMOVE,
            method::TOOLS_USE_OWN,
            method::TOOLS_CHECK,
            method::MEDIA_PROBE,
            method::MEDIA_THUMBNAIL,
            method::MEDIA_ENQUEUE,
            method::MEDIA_PLAYLIST_IMPORT,
            method::MEDIA_PLAYLIST_LIST,
            method::MEDIA_PLAYLIST_ITEMS,
            method::MEDIA_PLAYLIST_SELECT,
            method::MEDIA_PLAYLIST_ENQUEUE,
            method::MEDIA_PLAYLIST_REFRESH,
            method::MEDIA_PLAYLIST_DELETE,
        ]) {
            let wrong = call(&client, id, method_name, json!({ "nonsense": true })).await;
            assert_eq!(error_code(&wrong), ErrorCode::BadRequest, "{method_name}");
            let forbidden = call(&browser, id, method_name, parameters_of(method_name)).await;
            assert_eq!(
                error_code(&forbidden),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }
        // The media a browser offers is the bridge's word alone (served since 8G).
        let not_the_windows = call(
            &client,
            41,
            method::BRIDGE_OFFER_MEDIA,
            parameters_of(method::BRIDGE_OFFER_MEDIA),
        )
        .await;
        assert_eq!(error_code(&not_the_windows), ErrorCode::ForbiddenForRole);

        // The settings of the media manager are served since subphase 8C: not acknowledged
        // at first; a patch records the acknowledgement by the engine's clock and takes it
        // back; the runtime and the policy hold at once; an empty patch changes nothing.
        let settings: Settings = result_of(call(&client, 42, method::SETTINGS_GET, Value::Null).await);
        assert_eq!(settings.media, Some(MediaSettings::default()));
        let patched: Settings = result_of(
            call(
                &client,
                43,
                method::SETTINGS_SET,
                json!({ "media": { "acknowledged": true, "js_runtime": "node", "playlist_policy": "audio_only" } }),
            )
            .await,
        );
        let media = patched.media.unwrap();
        assert!(
            media
                .acknowledged
                .is_some_and(|moment| moment > 1_700_000_000_000)
        );
        assert_eq!(media.js_runtime, ipc_protocol::JsRuntimeChoice::Node);
        assert_eq!(media.playlist_policy, ipc_protocol::PlaylistPolicy::AudioOnly);
        let nothing: Settings =
            result_of(call(&client, 44, method::SETTINGS_SET, json!({ "media": {} })).await);
        assert_eq!(nothing.media, Some(media.clone()));
        let taken_back: Settings = result_of(
            call(
                &client,
                46,
                method::SETTINGS_SET,
                json!({ "media": { "acknowledged": false } }),
            )
            .await,
        );
        assert_eq!(taken_back.media.unwrap().acknowledged, None);

        // A capture that carries the browser's session is a capture: the fields are taken by
        // the protocol, and until subphase 8B seals them, a host puts the download on record
        // without them and says nothing of a session in its row (`origin.session` left out).
        // Asked of the host with a server in `tests/downloads.rs`; here the shape alone.
        let topics = call(
            &client,
            45,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["tools", "media"] }),
        )
        .await;
        assert!(topics.ok, "the topics of Phase 8 can be followed: {topics:?}");
    });
    host.shutdown();
}

/// The methods that came with the downloads are held to the handshake, to their parameters and
/// to the role as every method is, and before anything is done.
///
/// Until step 11 of Phase 5A a host could be built without the download engine, and this was
/// asked of that one, which went on to refuse each of them as a method it did not serve. That
/// build is gone. What it was held to beside that refusal is asked of the host there is.
#[test]
fn a_method_of_the_downloads_is_held_to_the_handshake_its_parameters_and_the_role() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let browser = host.connect();

    let of_the_downloads: Vec<&str> = METHODS
        .iter()
        .map(|spec| spec.name)
        .filter(|name| !BEFORE_THE_DOWNLOADS.contains(name))
        .collect();
    // Thirty-five methods: fifteen of the downloads, the counts of Phase 5B among them, two
    // of the engine, the sixteen of Phase 6 (docs/phase-6-plan.md, section 4.7), and the two
    // of the snapshots of Phase 11 (subphase 11D; docs/phase-11-plan.md, section 4.6), which
    // the download service answers since it knows what is at work.
    assert_eq!(of_the_downloads.len(), 35, "{of_the_downloads:?}");

    run(async {
        // Before the handshake the answer is the one every request gets.
        for method_name in &of_the_downloads {
            let response = call(&client, 1, method_name, parameters_of(method_name)).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::HandshakeRequired,
                "{method_name}"
            );
        }

        assert!(hello_as(&client, "ui").await.ok);
        for (id, method_name) in (10_u64..).zip(&of_the_downloads) {
            // Parameters are judged first, so that a client learns of its own mistake.
            let response = call(&client, id, method_name, json!({ "nonsense": true })).await;
            assert_eq!(error_code(&response), ErrorCode::BadRequest, "{method_name}");
            assert_eq!(response.id, id);
        }

        // A role that may not call a method is told that, and nothing is done for it.
        assert!(hello_as(&browser, "browser").await.ok);
        for method_name in &of_the_downloads {
            let response = call(&browser, 2, method_name, parameters_of(method_name)).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }

        // Nothing of all that was done. No download is on record; the engine is in the mode it
        // began in, with the settings it began with; and asking for the end of the engine did
        // not end it.
        let list: ListResult =
            result_of(call(&client, 90, method::DOWNLOADS_LIST, json!({ "length": 50 })).await);
        assert_eq!((list.rows.len(), list.matching), (0, 0));
        let settings: Settings = result_of(call(&client, 91, method::SETTINGS_GET, Value::Null).await);
        assert_eq!(settings, settings_at_first());
    });
    host.shutdown();
}

/// The words of the browser's bridge (Phase 7, subphases 7D and 7F; docs/phase-7-plan.md,
/// section 4.7; the media of a page since Phase 8, subphase 8G, docs/phase-8-plan.md, section
/// 4.10): the browser's alone, each judged for its parameters first; a capture held to the
/// rules the user set and refused with a word of the vocabulary, and one that is past the rules
/// left to the browser where the engine's own first request does not show the file, with
/// nothing of it on record (the captures that are taken are in `tests/downloads.rs`); links,
/// and the media of a page, offered to the window, or refused where no window follows; and the
/// status, which is the rules.
#[test]
fn the_words_of_the_bridge_are_the_browsers_alone_and_a_capture_is_held_to_the_rules() {
    let folder = test_support::scratch_dir();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir(&downloads).unwrap();
    let host = start_in(folder.path());
    let ui = host.connect();
    let browser = host.connect();
    let of_the_bridge = [
        method::BRIDGE_CAPTURE,
        method::BRIDGE_ADD_URLS,
        method::BRIDGE_STATUS,
        method::BRIDGE_OFFER_MEDIA,
    ];
    let capture = |url: &str, incognito: bool| {
        json!({
            "browser": "edge",
            "item": {
                "url": url,
                "referrer": "https://example.org/downloads",
                "filename": "report.pdf",
                "mime": "application/pdf",
                "size": 4096,
                "incognito": incognito
            }
        })
    };
    let links =
        json!({ "browser": "firefox", "urls": ["https://example.org/a.zip", "https://example.org/b.zip"] });
    let media = json!({
        "browser": "edge", "page": "https://example.org/watch?v=1",
        "urls": ["https://cdn.example.org/film.mp4", "https://cdn.example.org/film.mp3"]
    });
    let parameters = |method_name: &str| match method_name {
        method::BRIDGE_CAPTURE => capture("http://127.0.0.1:1/report.pdf", false),
        method::BRIDGE_ADD_URLS => links.clone(),
        method::BRIDGE_OFFER_MEDIA => media.clone(),
        _ => Value::Null,
    };

    run(async {
        // Before the handshake, and for the roles that are not the browser's, each is refused
        // before anything is done; and the browser is judged for its parameters first.
        for method_name in of_the_bridge {
            let response = call(&browser, 1, method_name, parameters(method_name)).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::HandshakeRequired,
                "{method_name}"
            );
        }
        assert!(hello_as(&ui, "ui").await.ok);
        for method_name in of_the_bridge {
            let response = call(&ui, 2, method_name, parameters(method_name)).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }
        let hello: HelloResult = result_of(hello_as(&browser, "browser").await);
        assert!(hello.capabilities.contains(&Capability::Browser));
        for method_name in [
            method::BRIDGE_CAPTURE,
            method::BRIDGE_ADD_URLS,
            method::BRIDGE_OFFER_MEDIA,
        ] {
            let response = call(&browser, 3, method_name, json!({ "nonsense": true })).await;
            assert_eq!(error_code(&response), ErrorCode::BadRequest, "{method_name}");
        }
        let too_far = call(
            &browser,
            4,
            method::BRIDGE_CAPTURE,
            capture("ftp://example.org/a", false),
        )
        .await;
        assert_eq!(error_code(&too_far), ErrorCode::BadRequest);
        // The media of a page are judged the same way: the page an address, at most a hundred
        // addresses, each one, the protocol's optional title (which the bridge of 8G never
        // sends) within its length.
        let hundred_and_one: Vec<String> = (0..=100)
            .map(|index| format!("https://cdn.example.org/{index}.mp4"))
            .collect();
        for wrong in [
            json!({ "browser": "edge", "page": "about:blank", "urls": [] }),
            json!({ "browser": "edge", "page": "https://example.org/", "urls": hundred_and_one }),
            json!({ "browser": "edge", "page": "https://example.org/", "urls": ["blob:https://example.org/3f1c"] }),
            json!({ "browser": "edge", "page": "https://example.org/", "urls": [], "title": "t".repeat(256) }),
            json!({ "browser": "edge", "page": "https://example.org/", "urls": [], "cookies": [] }),
        ] {
            let response = call(&browser, 4, method::BRIDGE_OFFER_MEDIA, wrong.clone()).await;
            assert_eq!(error_code(&response), ErrorCode::BadRequest, "{wrong}");
        }

        // The status is the rules: on, and open, until the user sets them.
        let status: BridgeStatus = result_of(call(&browser, 5, method::BRIDGE_STATUS, Value::Null).await);
        assert_eq!(
            status,
            BridgeStatus {
                enabled: true,
                rules: BrowserRules::default()
            }
        );

        // A capture with no folder to go into is refused as the engine would refuse the
        // address: the reason, and the engine's words.
        let nowhere: CaptureResult = result_of(
            call(
                &browser,
                6,
                method::BRIDGE_CAPTURE,
                capture("http://127.0.0.1:1/report.pdf", false),
            )
            .await,
        );
        assert!(!nowhere.accepted);
        assert_eq!(nowhere.reason, Some(CaptureRefusal::AddressRefused));
        assert!(
            nowhere
                .message
                .as_deref()
                .is_some_and(|message| message.contains("no folder")),
            "{nowhere:?}"
        );

        // With a folder for downloads a capture is put on record and answered by the engine's
        // own first request: `tests/downloads.rs` has the captures that are taken, with the
        // name, the folder, the referrer and the browser on their record. This address is of
        // the machine itself, which a download that was handed over reaches only on the user's
        // word: the engine asks nobody, the browser keeps its download, and nothing of it
        // stays on record or was told to anybody.
        let folder_text = downloads.to_string_lossy().into_owned();
        let patch = json!({ "engine": { "download_folder": folder_text } });
        assert!(call(&ui, 7, method::SETTINGS_SET, patch).await.ok);
        let mut events = ui.take_events().unwrap();
        assert!(
            call(
                &ui,
                8,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["downloads", "browser"] })
            )
            .await
            .ok
        );
        let left: CaptureResult = result_of(
            call(
                &browser,
                9,
                method::BRIDGE_CAPTURE,
                capture("http://127.0.0.1:1/report.pdf", false),
            )
            .await,
        );
        assert_eq!(
            (left.accepted, left.reason, left.download_id),
            (false, Some(CaptureRefusal::AddressRefused), None)
        );
        assert!(
            left.message
                .as_deref()
                .is_some_and(|message| message.contains("without a word of the user")),
            "{left:?}"
        );

        // A download that the user added shows no origin, and is the first download anybody
        // hears of: the capture that was left came and went unheard.
        let typed: DownloadSummary = result_of(
            call(
                &ui,
                12,
                method::DOWNLOADS_ADD,
                json!({ "url": "http://127.0.0.1:1/typed.bin", "options": { "start_paused": true } }),
            )
            .await,
        );
        assert_eq!(typed.origin, None);
        let added = event_named(&mut events, "download.added").await.unwrap();
        let row: DownloadSummary = serde_json::from_value(added.data).unwrap();
        assert_eq!(row.id, typed.id);
        assert_eq!(row.folder, folder_text);

        // A private window is left to the browser until the rules take it; a site that is
        // left out, a kind that is not captured and a file that is too small the same; and
        // with capture off, everything.
        let private: CaptureResult = result_of(
            call(
                &browser,
                13,
                method::BRIDGE_CAPTURE,
                capture("https://example.org/private.pdf", true),
            )
            .await,
        );
        assert_eq!(private.reason, Some(CaptureRefusal::PrivateWindow));
        let rules = json!({ "browser": { "rules": {
            "file_types": ["pdf"], "min_size": 8192, "excluded_sites": ["left.example"], "private_windows": true
        } } });
        assert!(call(&ui, 14, method::SETTINGS_SET, rules).await.ok);
        let status: BridgeStatus = result_of(call(&browser, 15, method::BRIDGE_STATUS, Value::Null).await);
        assert_eq!(status.rules.file_types, ["pdf"]);
        assert_eq!(status.rules.min_size, Some(8192));
        assert!(status.rules.private_windows);
        for (url, incognito) in [
            ("https://cdn.left.example/report.pdf", false),
            ("https://example.org/small.pdf", false),
        ] {
            let refused: CaptureResult =
                result_of(call(&browser, 16, method::BRIDGE_CAPTURE, capture(url, incognito)).await);
            assert_eq!(refused.reason, Some(CaptureRefusal::ExcludedByRules), "{url}");
        }
        let other_kind = json!({ "browser": "chrome", "item": { "url": "https://example.org/tool.exe", "size": 100000, "incognito": false } });
        let refused: CaptureResult = result_of(call(&browser, 17, method::BRIDGE_CAPTURE, other_kind).await);
        assert_eq!(refused.reason, Some(CaptureRefusal::ExcludedByRules));
        // What the rules take now, a private window among it, is past them: it is the engine
        // that leaves this one, for its address, and no rule.
        let big_private = json!({ "browser": "chrome", "item": { "url": "http://127.0.0.1:1/big.pdf", "size": 100000, "incognito": true } });
        let past_the_rules: CaptureResult =
            result_of(call(&browser, 18, method::BRIDGE_CAPTURE, big_private).await);
        assert_eq!(
            (past_the_rules.accepted, past_the_rules.reason),
            (false, Some(CaptureRefusal::AddressRefused)),
            "{past_the_rules:?}"
        );
        assert!(
            call(
                &ui,
                19,
                method::SETTINGS_SET,
                json!({ "browser": { "enabled": false } })
            )
            .await
            .ok
        );
        let off: CaptureResult = result_of(
            call(
                &browser,
                20,
                method::BRIDGE_CAPTURE,
                capture("https://example.org/another.pdf", false),
            )
            .await,
        );
        assert_eq!(off.reason, Some(CaptureRefusal::CaptureDisabled));
        let status: BridgeStatus = result_of(call(&browser, 21, method::BRIDGE_STATUS, Value::Null).await);
        assert!(!status.enabled);

        // Links go to the window that follows the browser, as an event, and nowhere else: the
        // session of the shell follows, the links reach it, and the browser is told so; with
        // nobody following, the browser keeps them.
        let offered: AddUrlsResult =
            result_of(call(&browser, 22, method::BRIDGE_ADD_URLS, links.clone()).await);
        assert_eq!(
            offered,
            AddUrlsResult {
                accepted: true,
                reason: None
            }
        );
        let heard = event_named(&mut events, "browser.urls_offered").await.unwrap();
        let heard: UrlsOffered = serde_json::from_value(heard.data).unwrap();
        assert_eq!(heard.browser, BrowserName::Firefox);
        assert_eq!(heard.urls.len(), 2);
        // The media of a page go the same way (Phase 8, subphase 8G): the page and the
        // addresses of its media, as one event, and the browser is told so; nothing is looked
        // up and nothing is put on record. The bridge of 8G sends no title (D150), and the
        // protocol's field is none then; a page without an address of media is offered as it
        // is: the page itself is what is to be looked up.
        let offered: AddUrlsResult =
            result_of(call(&browser, 50, method::BRIDGE_OFFER_MEDIA, media.clone()).await);
        assert!(offered.accepted, "{offered:?}");
        let heard = event_named(&mut events, "browser.media_offered").await.unwrap();
        let heard: MediaOffered = serde_json::from_value(heard.data).unwrap();
        assert_eq!(
            heard,
            MediaOffered {
                browser: BrowserName::Edge,
                page: "https://example.org/watch?v=1".to_owned(),
                title: None,
                urls: vec![
                    "https://cdn.example.org/film.mp4".to_owned(),
                    "https://cdn.example.org/film.mp3".to_owned()
                ],
            }
        );
        let page_alone = json!({ "browser": "firefox", "page": "https://example.org/show", "urls": [] });
        let offered: AddUrlsResult =
            result_of(call(&browser, 51, method::BRIDGE_OFFER_MEDIA, page_alone.clone()).await);
        assert!(offered.accepted);
        let heard = event_named(&mut events, "browser.media_offered").await.unwrap();
        assert_eq!(
            heard.data,
            json!({ "browser": "firefox", "page": "https://example.org/show", "urls": [] })
        );
        assert!(
            call(
                &ui,
                23,
                method::EVENTS_UNSUBSCRIBE,
                json!({ "topics": ["browser"] })
            )
            .await
            .ok
        );
        let nobody: AddUrlsResult =
            result_of(call(&browser, 24, method::BRIDGE_ADD_URLS, links.clone()).await);
        assert_eq!(nobody.reason, Some(CaptureRefusal::NoWindow));
        let nobody: AddUrlsResult =
            result_of(call(&browser, 52, method::BRIDGE_OFFER_MEDIA, media.clone()).await);
        assert_eq!(nobody.reason, Some(CaptureRefusal::NoWindow));
        // Nothing of the links was put on record, and nothing of the captures that were left
        // stays there: the download the user added is the only one.
        let mut on_record = Vec::new();
        for attempt in 0..200_u64 {
            let list: ListResult =
                result_of(call(&ui, 25 + attempt, method::DOWNLOADS_LIST, json!({ "length": 50 })).await);
            on_record = list.rows.iter().map(|row| row.id).collect();
            if on_record.len() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(on_record, [typed.id]);
        assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 0);
    });
    host.shutdown();
}

/// The registration of the bridge with the browsers (Phase 7, subphase 7F; docs/api.md,
/// section 1.20): three words for the roles `ui` and `cli`, which say how the four browsers
/// stand, tell one that is there where the bridge's manifest is, and take that back. The
/// places are the test's own: folders of its own, and on Windows a key of its own in the
/// user's hive, so that no browser of this machine is told anything.
#[test]
fn the_bridge_is_registered_with_a_browser_that_is_there_and_the_registration_is_removed_again() {
    let folder = test_support::scratch_dir();
    let of_the_browsers = [
        method::BROWSERS_LIST,
        method::BROWSERS_REGISTER,
        method::BROWSERS_UNREGISTER,
    ];
    let parameters = |method_name: &str| match method_name {
        method::BROWSERS_LIST => Value::Null,
        _ => json!({ "browser": "edge" }),
    };

    // An engine that was given no bridge lists no browser, and registers nothing.
    let host = start_in(&folder.path().join("without"));
    let client = host.connect();
    run(async {
        assert!(hello_as(&client, "cli").await.ok);
        let none: BrowsersResult = result_of(call(&client, 2, method::BROWSERS_LIST, Value::Null).await);
        assert_eq!(
            none,
            BrowsersResult {
                browsers: Vec::new(),
                bridge: None,
                bridge_found: false,
                extensions: None
            }
        );
        for method_name in [method::BROWSERS_REGISTER, method::BROWSERS_UNREGISTER] {
            let refused = call(&client, 3, method_name, parameters(method_name)).await;
            assert_eq!(error_code(&refused), ErrorCode::Conflict, "{method_name}");
        }
    });
    host.shutdown();

    // An engine with a bridge beside it, and the user's places as the test lays them out.
    let places = TestPlaces::below(&folder.path().join("places"));
    let bridge = folder.path().join("program").join("the-bridge");
    std::fs::create_dir_all(bridge.parent().unwrap()).unwrap();
    std::fs::write(&bridge, b"a program").unwrap();
    let registrar = Registrar::new(
        Host {
            name: "in.example.tests".to_owned(),
            description: "A test".to_owned(),
            program: bridge.clone(),
            chromium_origins: vec!["chrome-extension://abcdefghijklmnopabcdefghijklmnop/".to_owned()],
            firefox_ids: vec!["tests@example.org".to_owned()],
        },
        places.places(),
    )
    .unwrap();
    let mut config = config_in(&folder.path().join("with"));
    config.browsers = Some(Browsers {
        registrar,
        extensions: Some(folder.path().join("extensions")),
    });
    let host = ServiceHost::start(config).unwrap();
    let ui = host.connect();
    let browser = host.connect();
    let stands = |stand: &BrowsersResult| -> Vec<(BrowserName, bool, bool)> {
        stand
            .browsers
            .iter()
            .map(|one| (one.browser, one.installed, one.registered))
            .collect()
    };

    run(async {
        // The words are the window's and the command line's: the browser's role speaks none.
        assert!(hello_as(&browser, "browser").await.ok);
        for method_name in of_the_browsers {
            let refused = call(&browser, 2, method_name, parameters(method_name)).await;
            assert_eq!(error_code(&refused), ErrorCode::ForbiddenForRole, "{method_name}");
        }
        assert!(hello_as(&ui, "ui").await.ok);

        // No browser is there: each is listed, none is registered, and none can be. What this
        // copy of the application would register is said.
        let stand: BrowsersResult = result_of(call(&ui, 2, method::BROWSERS_LIST, Value::Null).await);
        assert_eq!(
            stands(&stand),
            [
                (BrowserName::Chrome, false, false),
                (BrowserName::Edge, false, false),
                (BrowserName::Brave, false, false),
                (BrowserName::Firefox, false, false),
            ]
        );
        assert_eq!(stand.bridge.as_deref(), bridge.to_str());
        assert!(stand.bridge_found);
        assert_eq!(
            stand.extensions.as_deref(),
            folder.path().join("extensions").to_str()
        );
        let absent = call(&ui, 3, method::BROWSERS_REGISTER, json!({ "browser": "edge" })).await;
        assert_eq!(error_code(&absent), ErrorCode::Conflict);
        assert!(
            absent
                .error
                .unwrap()
                .message
                .contains("was not found for this user"),
            "the refusal names the reason"
        );
        // A browser the application does not know by name, and a request that names none.
        for params in [
            json!({ "browser": "other" }),
            json!({}),
            json!({ "browser": "edge", "more": 1 }),
        ] {
            let refused = call(&ui, 4, method::BROWSERS_REGISTER, params).await;
            assert_eq!(error_code(&refused), ErrorCode::BadRequest);
        }

        // Edge and Firefox are there. Edge is registered: it alone, and a second time changes
        // nothing.
        places.put_there(Browser::Edge).unwrap();
        places.put_there(Browser::Firefox).unwrap();
        for request in 5..7 {
            let stand: BrowsersResult = result_of(
                call(
                    &ui,
                    request,
                    method::BROWSERS_REGISTER,
                    json!({ "browser": "edge" }),
                )
                .await,
            );
            assert_eq!(
                stands(&stand),
                [
                    (BrowserName::Chrome, false, false),
                    (BrowserName::Edge, true, true),
                    (BrowserName::Brave, false, false),
                    (BrowserName::Firefox, true, false),
                ]
            );
            assert_eq!(
                stand.browsers[1],
                BrowserRegistration {
                    browser: BrowserName::Edge,
                    installed: true,
                    registered: true,
                    other: None
                }
            );
        }
        let listed: BrowsersResult = result_of(call(&ui, 7, method::BROWSERS_LIST, Value::Null).await);
        assert!(listed.browsers[1].registered);

        // Removed again: no browser is registered. Removing what was never registered, for a
        // browser that is not there, is no failure.
        for (request, name) in [(8, "edge"), (9, "chrome"), (10, "edge")] {
            let stand: BrowsersResult = result_of(
                call(
                    &ui,
                    request,
                    method::BROWSERS_UNREGISTER,
                    json!({ "browser": name }),
                )
                .await,
            );
            assert!(
                stand.browsers.iter().all(|one| !one.registered),
                "{name}: {stand:?}"
            );
        }

        // Without the bridge beside the application there is nothing a browser could start:
        // the list says so, and nothing is registered.
        std::fs::remove_file(&bridge).unwrap();
        let gone = call(
            &ui,
            11,
            method::BROWSERS_REGISTER,
            json!({ "browser": "firefox" }),
        )
        .await;
        assert_eq!(error_code(&gone), ErrorCode::Conflict);
        let stand: BrowsersResult = result_of(call(&ui, 12, method::BROWSERS_LIST, Value::Null).await);
        assert!(!stand.bridge_found);
        assert_eq!(stands(&stand)[3], (BrowserName::Firefox, true, false));
    });
    host.shutdown();
}

/// The words of Phase 6 were in the protocol before the service served them (docs/phase-6-plan.md,
/// section 5, 6A): each was refused as a method this build does not serve, after its parameters
/// and the role were judged, and the handshake listed no capability for them, so that a page built
/// against the words found the engine honest. The subphases that serve them took each out of
/// the list of what is not served, and put its capability into the handshake: the queues since 6B,
/// the limits since 6C, the schedules since 6D, the categories since 6E; the checksum file fetched
/// for the dialog is served since 6G, and the list is empty. What stays is that every word is
/// judged for its parameters first, and that a word no capability stands for, the checksum file,
/// is served under `downloads`. (Until 6G this test was named for the refusal, `…_are_refused_as_
/// unsupported_until_they_are_served`.)
#[test]
fn the_words_of_phase_6_are_all_served_and_judged_for_their_parameters_first() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    run(async {
        let hello: HelloResult = result_of(hello_as(&client, "ui").await);
        assert_eq!(hello.capabilities, capabilities());
        // Every capability of Phase 6 and Phase 7 is listed, the session (subphase 8B), the
        // tools (8C) and the media manager (8D) of Phase 8, the jobs (9B) of Phase 9, the
        // resource monitor (10A) of Phase 10, and the snapshots (11D) of Phase 11; thirteen
        // in all.
        assert_eq!(hello.capabilities.len(), 13);
        // The checksum file is served (subphase 6G): a request that is wrong learns of its own
        // mistake, and an address the rules refuse is refused before anything is connected to.
        // No address of a server is given here: the one that is served is the test's own
        // (`tests/downloads.rs`).
        let wrong = call(
            &client,
            10,
            method::DOWNLOADS_FETCH_CHECKSUM,
            json!({ "nonsense": true }),
        )
        .await;
        assert_eq!(error_code(&wrong), ErrorCode::BadRequest);
        let refused = call(
            &client,
            11,
            method::DOWNLOADS_FETCH_CHECKSUM,
            json!({ "url": "ftp://files.example/SHA256SUMS" }),
        )
        .await;
        assert_eq!(error_code(&refused), ErrorCode::UrlInvalid);
        // The topic of the queues can be followed.
        let subscribed = call(
            &client,
            80,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["queues"] }),
        )
        .await;
        assert_eq!(subscribed.result.unwrap(), json!({ "topics": ["queues"] }));

        // Every word of Phase 6 that a served method takes is served: a list by a category,
        // a download that is changed to one, or to none (subphase 6E; the words of the queues
        // since 6B, of the limits since 6C). A category that is not there is a refusal of its
        // own, and not of the word.
        let folder_text = folder.path().join("downloads").to_string_lossy().into_owned();
        let by_category = call(
            &client,
            100,
            method::DOWNLOADS_LIST,
            json!({ "length": 10, "category": 1 }),
        )
        .await;
        assert!(by_category.result.is_some(), "{by_category:?}");
        let no_such = call(
            &client,
            101,
            method::DOWNLOADS_UPDATE,
            json!({ "id": 1, "category": 99 }),
        )
        .await;
        assert_eq!(error_code(&no_such), ErrorCode::NotFound);
        let plain = call(&client, 200, method::DOWNLOADS_LIST, json!({ "length": 10 })).await;
        assert!(plain.result.is_some(), "{plain:?}");
        let plain = call(
            &client,
            201,
            method::DOWNLOADS_UPDATE,
            json!({ "id": 1, "clear": ["digest"] }),
        )
        .await;
        assert_eq!(error_code(&plain), ErrorCode::NotFound);
        // The queues are served: a list by the default queue, and the queues themselves.
        let by_queue = call(
            &client,
            202,
            method::DOWNLOADS_LIST,
            json!({ "length": 10, "queue": 1 }),
        )
        .await;
        assert!(by_queue.result.is_some(), "{by_queue:?}");
        let queues = call(&client, 203, method::QUEUES_LIST, json!({})).await;
        let queues = queues.result.expect("the queues are listed");
        assert_eq!(queues["queues"][0]["id"], json!(1));
        assert_eq!(queues["queues"][0]["is_default"], json!(true));
        let into_a_queue = call(
            &client,
            204,
            method::DOWNLOADS_ADD,
            json!({ "url": "http://127.0.0.1:9/a", "options": { "folder": folder_text, "queue": 7 } }),
        )
        .await;
        // A queue that is not there: the request is judged, and refused for that.
        assert_eq!(error_code(&into_a_queue), ErrorCode::NotFound);
        // The limits are served: a download that is not there is what refuses this, and not
        // the word.
        let limited = call(
            &client,
            205,
            method::DOWNLOADS_UPDATE,
            json!({ "id": 1, "speed_limit": 65536 }),
        )
        .await;
        assert_eq!(error_code(&limited), ErrorCode::NotFound);
        let cleared = call(
            &client,
            206,
            method::DOWNLOADS_UPDATE,
            json!({ "id": 1, "clear": ["speed_limit"] }),
        )
        .await;
        assert_eq!(error_code(&cleared), ErrorCode::NotFound);
    });
    host.shutdown();
}

/// With the download engine inside, every method of the protocol is served: none is refused
/// in the word for a build that does not serve it. The last one that waited for the step that
/// brought it was the digest of a completed file on request, until step 9 of Phase 5A; until
/// step 6 the answers to a download that waits and a new address for one were refused beside
/// it. Its parameters and the role are judged as those of every method are.
#[test]
fn with_the_engine_inside_every_method_of_the_protocol_is_served() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let browser = host.connect();
    let came_last = [(method::DOWNLOADS_COMPUTE_DIGEST, json!({ "id": 1 }))];

    run(async {
        let hello: HelloResult = result_of(hello_as(&client, "ui").await);
        assert_eq!(hello.capabilities, capabilities());
        for (id, (method_name, params)) in (10_u64..).zip(&came_last) {
            // Served: the answer is about the download that was named, of which there is none.
            let response = call(&client, id, method_name, params.clone()).await;
            assert_eq!(error_code(&response), ErrorCode::NotFound, "{method_name}");
            assert_eq!(response.id, id);
            let response = call(&client, id, method_name, json!({ "nonsense": true })).await;
            assert_eq!(error_code(&response), ErrorCode::BadRequest, "{method_name}");
        }
        assert!(hello_as(&browser, "browser").await.ok);
        for (method_name, params) in &came_last {
            let response = call(&browser, 2, method_name, params.clone()).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }

        // Every method of the protocol is answered by this build: none of them says that it is
        // not served.
        for spec in METHODS {
            if spec.name == method::ENGINE_HELLO {
                continue;
            }
            // Parameters no method takes: the answer is about them, and not about the build.
            let response = call(&client, 50, spec.name, json!({ "nonsense": true })).await;
            assert_ne!(error_code(&response), ErrorCode::Unsupported, "{}", spec.name);
        }
    });
    host.shutdown();
}

/// Every topic of the protocol is one the engine sends events of, and a word that is no topic
/// is a malformed request.
///
/// Until step 11 of Phase 5A a host could be built without the download engine, and that one
/// refused the topics of the downloads as ones it did not serve. That build is gone. What its
/// test asked beside that refusal is asked here: of a word that is no topic, of a request that
/// is refused, and of leaving a topic that was never joined.
#[test]
fn every_topic_of_the_protocol_can_be_followed_and_a_word_that_is_none_cannot() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let mut events = client.take_events().unwrap();

    run(async {
        assert!(hello_as(&client, "ui").await.ok);

        // Leaving a topic that was never joined is no mistake, whatever the topic.
        let left = call(
            &client,
            2,
            method::EVENTS_UNSUBSCRIBE,
            json!({ "topics": ["downloads", "progress", "settings"] }),
        )
        .await;
        assert_eq!(left.result.unwrap(), json!({ "topics": [] }));

        // A word that is no topic is a malformed request, alone and beside a topic there is
        // (`stats` was that word until Phase 10 served it).
        for topics in [json!(["monitor"]), json!(["settings", "monitor"])] {
            let response = call(
                &client,
                3,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": topics.clone() }),
            )
            .await;
            assert_eq!(error_code(&response), ErrorCode::BadRequest, "{topics}");
        }
        // The refused requests subscribed to nothing: not to the topic that was named beside
        // the word either.
        let subscribed = call(&client, 4, method::EVENTS_UNSUBSCRIBE, json!({ "topics": [] })).await;
        assert_eq!(subscribed.result.unwrap(), json!({ "topics": [] }));
        assert!(
            call(
                &client,
                5,
                method::SETTINGS_SET,
                json!({ "general": { "theme": "dark" } })
            )
            .await
            .ok
        );
        assert!(
            next_event(&mut events).await.is_none(),
            "the refused request subscribed to nothing"
        );

        // Each topic of the protocol can be followed, one by one and all at once.
        for topic in Topic::ALL {
            let follows: TopicsResult = result_of(
                call(
                    &client,
                    6,
                    method::EVENTS_SUBSCRIBE,
                    json!({ "topics": [topic.as_str()] }),
                )
                .await,
            );
            assert!(follows.topics.contains(topic), "{topic:?}: {follows:?}");
        }
        let all: Vec<&str> = Topic::ALL.iter().map(|topic| topic.as_str()).collect();
        let follows: TopicsResult =
            result_of(call(&client, 7, method::EVENTS_SUBSCRIBE, json!({ "topics": all })).await);
        let mut followed = follows.topics;
        followed.sort_by_key(|topic| topic.as_str());
        let mut every = Topic::ALL.to_vec();
        every.sort_by_key(|topic| topic.as_str());
        assert_eq!(followed, every);
    });
    host.shutdown();
}

#[test]
fn the_browser_role_cannot_read_or_change_anything() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    run(async {
        let result: HelloResult = result_of(hello_as(&client, "browser").await);
        assert_eq!(serde_json::to_value(result.role).unwrap(), json!("browser"));

        for (method_name, params) in [
            (method::SETTINGS_GET, Value::Null),
            (method::SETTINGS_SET, json!({ "general": { "theme": "dark" } })),
            (method::ENGINE_INFO, Value::Null),
            (method::EVENTS_SUBSCRIBE, json!({ "topics": ["settings"] })),
        ] {
            let response = call(&client, 5, method_name, params).await;
            assert_eq!(
                error_code(&response),
                ErrorCode::ForbiddenForRole,
                "{method_name}"
            );
        }
    });
    host.shutdown();

    // Nothing was written on the browser role's behalf.
    let reopened = start_in(folder.path());
    let observer = reopened.connect();
    let settings: Settings = run(async {
        hello_as(&observer, "ui").await;
        result_of(call(&observer, 2, method::SETTINGS_GET, Value::Null).await)
    });
    assert_eq!(settings, settings_at_first());
    reopened.shutdown();
}

#[test]
fn a_settings_change_reaches_subscribers_and_no_one_else() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let subscriber = host.connect();
    let bystander = host.connect();
    let former_subscriber = host.connect();
    let mut subscriber_events = subscriber.take_events().unwrap();
    let mut bystander_events = bystander.take_events().unwrap();
    let mut former_events = former_subscriber.take_events().unwrap();
    assert!(
        subscriber.take_events().is_none(),
        "there is one event stream per session"
    );

    run(async {
        for client in [&subscriber, &bystander, &former_subscriber] {
            assert!(hello_as(client, "ui").await.ok);
        }
        let topics = json!({ "topics": ["settings"] });
        assert!(
            call(&subscriber, 2, method::EVENTS_SUBSCRIBE, topics.clone())
                .await
                .ok
        );
        assert!(
            call(&former_subscriber, 2, method::EVENTS_SUBSCRIBE, topics.clone())
                .await
                .ok
        );
        let remaining = call(&former_subscriber, 3, method::EVENTS_UNSUBSCRIBE, topics).await;
        assert_eq!(remaining.result.unwrap(), json!({ "topics": [] }));

        let response = call(
            &bystander,
            4,
            method::SETTINGS_SET,
            json!({ "general": { "theme": "dark" } }),
        )
        .await;
        let updated: Settings = result_of(response);
        assert_eq!(updated.general.theme, Theme::Dark);

        let event = next_event(&mut subscriber_events)
            .await
            .expect("the subscriber is told");
        assert_eq!(event.event, "settings.changed");
        assert_eq!(serde_json::from_value::<Settings>(event.data).unwrap(), updated);

        assert!(
            next_event(&mut bystander_events).await.is_none(),
            "a client that never subscribed hears nothing"
        );
        assert!(
            next_event(&mut former_events).await.is_none(),
            "a client that unsubscribed hears nothing"
        );
        assert!(
            next_event(&mut subscriber_events).await.is_none(),
            "one change, one event"
        );
    });
    host.shutdown();
}

#[test]
fn an_empty_patch_changes_nothing_and_announces_nothing() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let mut events = client.take_events().unwrap();

    run(async {
        hello_as(&client, "ui").await;
        call(
            &client,
            2,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["settings"] }),
        )
        .await;

        let settings: Settings = result_of(call(&client, 3, method::SETTINGS_SET, json!({})).await);

        assert_eq!(settings, settings_at_first());
        assert!(next_event(&mut events).await.is_none());
        // A patch whose parts name nothing is as empty as one without parts.
        let patch = json!({ "general": {}, "engine": { "clear": [] } });
        let response = call(&client, 4, method::SETTINGS_SET, patch).await;
        assert_eq!(result_of::<Settings>(response), settings_at_first());
        assert!(next_event(&mut events).await.is_none());
    });
    host.shutdown();
}

#[test]
fn settings_survive_a_restart_of_the_engine() {
    let folder = test_support::scratch_dir();

    let first = start_in(folder.path());
    let client = first.connect();
    let saved: Settings = run(async {
        hello_as(&client, "ui").await;
        let patch = json!({ "general": { "theme": "light", "close_button": "quit" } });
        result_of(call(&client, 2, method::SETTINGS_SET, patch).await)
    });
    drop(client);
    first.shutdown();

    let second = start_in(folder.path());
    let client = second.connect();
    let loaded: Settings = run(async {
        hello_as(&client, "ui").await;
        result_of(call(&client, 2, method::SETTINGS_GET, Value::Null).await)
    });
    second.shutdown();

    assert_eq!(loaded, saved);
    assert_eq!(loaded.general.theme, Theme::Light);
}

#[test]
fn engine_info_reports_the_schema_and_folders_in_use() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();

    let info: EngineInfo = run(async {
        hello_as(&client, "cli").await;
        result_of(call(&client, 2, method::ENGINE_INFO, Value::Null).await)
    });
    host.shutdown();

    let expected = paths_in(folder.path());
    assert_eq!(info.schema_version, storage::LATEST_SCHEMA_VERSION);
    assert_eq!(info.protocol, 1);
    assert_eq!(info.capabilities, capabilities());
    // The engine says the mode it is in: that of an engine that was told nothing.
    assert_eq!(info.mode, Some(ResourceMode::Balanced));
    // It says whether it keeps the users and passwords of downloads for its next run: a host
    // as it starts by itself has the system keep the key, and keeps them where the system has
    // a way to.
    assert_eq!(
        info.credentials_kept,
        Some(platform_services::keys::KeyFile::HAS_A_STORE)
    );
    // A question about the engine stores nothing: no key was made for it.
    assert!(!expected.key_file().exists());
    // Its database was in order: it has nothing to say of one that was moved aside.
    assert_eq!(info.database_moved_aside, None);
    assert_eq!(Path::new(&info.paths.data_dir), expected.data_dir);
    assert_eq!(Path::new(&info.paths.database_file), expected.database_file());
    assert!(
        expected.database_file().is_file(),
        "the database is where the engine says it is"
    );
    // A host that was not told the folder the system names for downloads says none: the
    // engine asks the system for nothing of the user's by itself.
    assert_eq!(info.paths.downloads_dir, None);
    assert_eq!(HostConfig::new(paths_in(folder.path())).downloads_dir, None);
}

#[test]
fn a_host_that_was_told_the_folder_for_downloads_says_it_and_puts_nothing_there() {
    let folder = test_support::scratch_dir();
    // The folder is not there: the engine is to say it, and to do nothing else with it.
    let named = folder.path().join("the-users").join("Downloads");
    let mut config = config_in(folder.path());
    config.downloads_dir = Some(named.clone());
    let host = ServiceHost::start(config).unwrap();
    let client = host.connect();

    let (info, settings): (EngineInfo, Settings) = run(async {
        hello_as(&client, "ui").await;
        (
            result_of(call(&client, 2, method::ENGINE_INFO, Value::Null).await),
            result_of(call(&client, 3, method::SETTINGS_GET, Value::Null).await),
        )
    });
    host.shutdown();

    assert_eq!(
        info.paths.downloads_dir.as_deref().map(Path::new),
        Some(named.as_path())
    );
    // It is a proposal: it is not the folder of the settings, which stays the user's to
    // name, and nothing was created where it points.
    assert_eq!(settings, settings_at_first());
    assert_eq!(settings.engine.unwrap().download_folder, None);
    assert!(!named.exists() && !named.parent().unwrap().exists());
    // The four folders of the application are said as before.
    let expected = paths_in(folder.path());
    assert_eq!(Path::new(&info.paths.data_dir), expected.data_dir);
    assert_eq!(Path::new(&info.paths.logs_dir), expected.logs_dir);
    assert_eq!(Path::new(&info.paths.cache_dir), expected.cache_dir);
}

#[test]
fn an_engine_that_moved_its_database_aside_says_so_for_as_long_as_it_runs() {
    // A file that SQLite does not read as a database, where the database is to be: with a log
    // beside it, as a run leaves one that ended without warning, and without one. Either way
    // the engine starts (docs/roadmap.md, D72).
    for with_a_log in [true, false] {
        a_file_that_is_no_database_is_moved_aside_and_said(with_a_log);
    }
}

fn a_file_that_is_no_database_is_moved_aside_and_said(with_a_log: bool) {
    let folder = test_support::scratch_dir();
    let paths = paths_in(folder.path());
    paths.create_all().unwrap();
    let nonsense = vec![0x5A_u8; 3 * 4096];
    std::fs::write(paths.database_file(), &nonsense).unwrap();
    if with_a_log {
        std::fs::write(
            format!("{}-wal", paths.database_file().display()),
            b"what a run left behind",
        )
        .unwrap();
    }

    let host = start_in(folder.path());
    let client = host.connect();
    let (info, again, settings): (EngineInfo, EngineInfo, Settings) = run(async {
        hello_as(&client, "ui").await;
        (
            result_of(call(&client, 2, method::ENGINE_INFO, Value::Null).await),
            result_of(call(&client, 3, method::ENGINE_INFO, Value::Null).await),
            result_of(call(&client, 4, method::SETTINGS_GET, Value::Null).await),
        )
    });
    host.shutdown();

    // The engine runs, and says where the file is now: in its data folder, under the name of
    // the database with a mark behind it, with everything that was in it.
    let aside = info
        .database_moved_aside
        .clone()
        .expect("the engine says that its database was moved aside");
    let aside = Path::new(&aside);
    assert_eq!(aside.parent(), Some(paths.data_dir.as_path()));
    let name = aside.file_name().unwrap().to_str().unwrap();
    let of_the_database = paths.database_file();
    let of_the_database = of_the_database.file_name().unwrap().to_str().unwrap();
    assert!(
        name.strip_prefix(of_the_database)
            .is_some_and(|mark| mark.starts_with(".damaged-")),
        "{name}"
    );
    assert_eq!(std::fs::read(aside).unwrap(), nonsense);
    assert_eq!(again.database_moved_aside, info.database_moved_aside);
    // A new database took its place: of this schema, with the settings of a first start.
    assert_eq!(info.schema_version, storage::LATEST_SCHEMA_VERSION);
    assert_eq!(settings, settings_at_first());
    assert!(paths.database_file().is_file());

    // It is said in the run in which it happened. The next start finds a database that is in
    // order, and says nothing of the kind; what was moved aside is where it was moved to.
    let host = start_in(folder.path());
    let client = host.connect();
    let info: EngineInfo = run(async {
        hello_as(&client, "ui").await;
        result_of(call(&client, 2, method::ENGINE_INFO, Value::Null).await)
    });
    host.shutdown();
    assert_eq!(info.database_moved_aside, None);
    assert_eq!(std::fs::read(aside).unwrap(), nonsense);
}

#[test]
fn a_stopped_engine_answers_with_an_error_instead_of_hanging() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    run(async { assert!(hello_as(&client, "ui").await.ok) });

    host.shutdown();

    let response = run(call(&client, 7, method::SETTINGS_GET, Value::Null));
    assert_eq!(error_code(&response), ErrorCode::EngineUnavailable);
    assert_eq!(response.id, 7);
    assert!(response.error.unwrap().retryable);
}

#[test]
fn a_clean_shutdown_leaves_no_write_ahead_log_behind() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    run(async {
        hello_as(&client, "ui").await;
        assert!(
            call(
                &client,
                2,
                method::SETTINGS_SET,
                json!({ "general": { "theme": "dark" } })
            )
            .await
            .ok
        );
    });

    host.shutdown();

    let database = paths_in(folder.path()).database_file();
    let log = std::path::PathBuf::from(format!("{}-wal", database.display()));
    assert_eq!(
        std::fs::metadata(log).map(|metadata| metadata.len()).unwrap_or(0),
        0
    );
}

#[test]
fn the_engine_refuses_to_keep_its_database_in_a_synchronised_folder() {
    let folder = test_support::scratch_dir();
    let mut config = config_in(folder.path());
    config.cloud_sync_roots = vec![folder.path().to_path_buf()];
    let data_dir = config.paths.data_dir.clone();

    let error = ServiceHost::start(config).err().expect("start must be refused");

    assert!(matches!(error, HostError::DataFolderIsSynchronised(_)));
    assert!(
        !data_dir.exists(),
        "nothing may be created in the synchronised folder"
    );
}

#[test]
fn dropping_a_client_ends_its_session_without_disturbing_others() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let staying = host.connect();
    let mut staying_events = staying.take_events().unwrap();

    run(async {
        hello_as(&staying, "ui").await;
        call(
            &staying,
            2,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["settings"] }),
        )
        .await;

        let leaving = host.connect();
        hello_as(&leaving, "ui").await;
        call(
            &leaving,
            2,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["settings"] }),
        )
        .await;
        drop(leaving);

        assert!(
            call(
                &staying,
                3,
                method::SETTINGS_SET,
                json!({ "general": { "theme": "light" } })
            )
            .await
            .ok
        );
        assert!(next_event(&mut staying_events).await.is_some());
    });
    host.shutdown();
}

/// The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1):
/// `stats.get` is held to the handshake and to the roles of the window and the command line,
/// answers a sample of the moment with no rate, and takes no parameters; a session that
/// follows `stats` is sent one sample a second, with its rates, and nothing once it leaves.
#[test]
fn the_monitor_is_sampled_once_for_a_request_and_once_a_second_for_whoever_follows_it() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());
    let client = host.connect();
    let browser = host.connect();
    let mut events = client.take_events().unwrap();

    run(async {
        let before = call(&client, 1, method::STATS_GET, Value::Null).await;
        assert_eq!(error_code(&before), ErrorCode::HandshakeRequired);
        assert!(hello_as(&client, "ui").await.ok);
        assert!(hello_as(&browser, "browser").await.ok);
        let not_the_browsers = call(&browser, 2, method::STATS_GET, Value::Null).await;
        assert_eq!(error_code(&not_the_browsers), ErrorCode::ForbiddenForRole);
        let with_parameters = call(&client, 3, method::STATS_GET, json!({ "all": true })).await;
        assert_eq!(error_code(&with_parameters), ErrorCode::BadRequest);

        let sample: StatsSample = result_of(call(&client, 4, method::STATS_GET, Value::Null).await);
        assert_eq!(sample.interval_ms, None);
        assert_eq!(sample.processor_tenths, None);
        assert_eq!(sample.gpu, GpuUse::Unavailable);
        assert_eq!(sample.downloads_active, 0);
        assert!(sample.pool_blocks_capacity > 0);
        assert!(sample.is_well_formed(), "{sample:?}");

        // Nothing is sent to a session that does not follow the topic: a second and a half of
        // quarter-second looks find nothing.
        for _ in 0..6 {
            let unasked = next_event(&mut events).await;
            assert!(unasked.is_none(), "no sample without a subscription: {unasked:?}");
        }
        let followed = call(
            &client,
            5,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["stats"] }),
        )
        .await;
        assert_eq!(followed.result.unwrap(), json!({ "topics": ["stats"] }));
        let started = Instant::now();
        let mut samples = Vec::new();
        while samples.len() < 2 {
            let event = event_named(&mut events, event::ENGINE_STATS)
                .await
                .expect("a sample comes within a second or two");
            assert_eq!(event.event, event::ENGINE_STATS);
            let sample: StatsSample = serde_json::from_value(event.data).unwrap();
            assert!(sample.is_well_formed(), "{sample:?}");
            assert!(
                sample.interval_ms.is_some_and(|ms| (900..=3_000).contains(&ms)),
                "{sample:?}"
            );
            samples.push(sample);
        }
        assert!(
            started.elapsed() >= Duration::from_millis(1_900),
            "{:?}",
            started.elapsed()
        );
        let left = call(
            &client,
            6,
            method::EVENTS_UNSUBSCRIBE,
            json!({ "topics": ["stats"] }),
        )
        .await;
        assert_eq!(left.result.unwrap(), json!({ "topics": [] }));
        // What was on its way is let through; after that, nothing: a second and a half of
        // quarter-second looks find nothing.
        tokio::time::sleep(Duration::from_millis(1_200)).await;
        while next_event(&mut events).await.is_some() {}
        for _ in 0..6 {
            let after = next_event(&mut events).await;
            assert!(
                after.is_none(),
                "no sample after the last session left: {after:?}"
            );
        }
    });
}

/// A session that follows the monitor and goes without a word, as a client does that is
/// closed, takes the sampler with it: the router hears the disconnection as it hears an
/// unsubscription, and tells the service that nobody wants the samples (the audit of 10A, N3).
/// Seen from the front door: the next session to follow the topic is served by a timer made
/// anew, whose first sample comes a second after its subscription, with its rates over that
/// second; a timer left running would have ticked for it within the half second that is left
/// of the period it was in.
#[test]
fn a_session_that_goes_without_a_word_takes_the_sampler_with_it() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path());

    run(async {
        let leaving = host.connect();
        let mut leaving_events = leaving.take_events().unwrap();
        assert!(hello_as(&leaving, "ui").await.ok);
        let followed = call(
            &leaving,
            2,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["stats"] }),
        )
        .await;
        assert!(followed.ok, "{followed:?}");
        // Its first sample has come: the timer is a few milliseconds into its next second.
        let first = event_named(&mut leaving_events, event::ENGINE_STATS)
            .await
            .expect("a sample comes within a second or two");
        let first: StatsSample = serde_json::from_value(first.data).unwrap();
        assert!(first.interval_ms.is_some(), "{first:?}");
        drop(leaving);
        drop(leaving_events);

        // Half a second later, another session follows the topic.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let next = host.connect();
        let mut next_events = next.take_events().unwrap();
        assert!(hello_as(&next, "ui").await.ok);
        let followed = call(&next, 2, method::EVENTS_SUBSCRIBE, json!({ "topics": ["stats"] })).await;
        assert!(followed.ok, "{followed:?}");
        let subscribed = Instant::now();
        let sample = event_named(&mut next_events, event::ENGINE_STATS)
            .await
            .expect("a sample comes within a second or two");
        let waited = subscribed.elapsed();
        let sample: StatsSample = serde_json::from_value(sample.data).unwrap();
        assert!(sample.is_well_formed(), "{sample:?}");
        // A timer made anew for this session: its first sample a second after the
        // subscription, not within the half second the first session's timer had left.
        assert!(
            waited >= Duration::from_millis(900),
            "the first sample came after {waited:?}: the sampler of the session that went was still running"
        );
        assert!(
            sample.interval_ms.is_some_and(|ms| (900..=3_000).contains(&ms)),
            "{sample:?}"
        );
    });
    host.shutdown();
}
