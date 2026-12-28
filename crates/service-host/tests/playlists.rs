//! The playlists of the media manager through the engine's front door (Phase 8, subphase 8F;
//! docs/phase-8-plan.md, section 4.9): `media.playlist.import` through the stand-in for yt-dlp
//! with a flat listing beside it, the list, the items windowed, the selection, the removal; the
//! line, which probes the selected items one at a time through the same stand-in and queues
//! each under the policy, an item the engine refuses failed and passed over, the items standing
//! as their downloads end, a download removed, the line interrupted by the engine's end and
//! continued at the next start; a refresh that keeps what each item had and marks what went
//! unavailable; and the probe of the dialog served after the line's probe. This test program,
//! copied under a tool's name, is the tool (`test_support::fake_tool`), so its `main` is its
//! own.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ipc_protocol::{
    DownloadState, DownloadSummary, ErrorCode, EventEnvelope, MediaProbeResult, Playlist, PlaylistItem,
    PlaylistItemState, PlaylistItemsResult, PlaylistsResult, RequestEnvelope, ResponseEnvelope, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::fake_tool;
use tokio::sync::mpsc;

const VIDEO: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/video.json");
const PLAYLIST: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/playlist.json");

/// What the stand-in says of each item of a playlist: one item named after the address asked,
/// with a file and a format of sound alone, served by a source whose transfers are the tool's.
const ITEM: &str = r#"{
 "id": "__ID__",
 "title": "Item __ID__",
 "uploader": "Town Archive",
 "duration": 61,
 "webpage_url": "__ADDRESS__",
 "extractor": "youtube",
 "_type": "video",
 "formats": [
  {"format_id": "140", "ext": "m4a", "protocol": "https", "vcodec": "none", "acodec": "mp4a.40.2", "tbr": 129.5,
   "url": "https://r1---sn.example/videoplayback?id=140"},
  {"format_id": "18", "ext": "mp4", "protocol": "https", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2",
   "width": 640, "height": 360, "tbr": 575.5, "url": "https://r1---sn.example/videoplayback?id=18"}
 ]
}"#;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "a_playlist_is_imported_listed_windowed_selected_and_removed_and_its_words_are_gated",
            a_playlist_is_imported_listed_windowed_selected_and_removed_and_its_words_are_gated,
        ),
        (
            "the_line_queues_the_selected_items_one_at_a_time_under_the_policy_and_the_items_stand_as_their_downloads_do",
            the_line_queues_the_selected_items_one_at_a_time_under_the_policy_and_the_items_stand_as_their_downloads_do,
        ),
        (
            "a_line_the_engines_end_interrupts_goes_on_at_the_next_start_and_a_refresh_keeps_what_each_item_had",
            a_line_the_engines_end_interrupts_goes_on_at_the_next_start_and_a_refresh_keeps_what_each_item_had,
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

/// A fetcher that has nothing: no tool is fetched and no thumbnail is asked for here.
struct NoSource;

impl Fetcher for NoSource {
    fn fetch_to_file<'a>(
        &'a self,
        _address: &'a str,
        _file: &'a Path,
        _cap: u64,
        _progress: OnProgress<'a>,
    ) -> FetchFuture<'a, Fetched> {
        Box::pin(async { Err(FetchError::Status(404)) })
    }

    fn fetch_text<'a>(&'a self, _address: &'a str, _cap: usize) -> FetchFuture<'a, String> {
        Box::pin(async { Err(FetchError::Status(404)) })
    }

    fn redirect_target<'a>(&'a self, _address: &'a str) -> FetchFuture<'a, Option<String>> {
        Box::pin(async { Err(FetchError::Status(404)) })
    }
}

fn start_in(folder: &Path, path: &[&Path]) -> ServiceHost {
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    config.tool_fetcher = Some(Arc::new(NoSource));
    let texts: Vec<String> = path.iter().map(|folder| folder.display().to_string()).collect();
    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    config.tool_search_path = Some(fake_tool::search_path(&borrowed));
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

/// A counter of request numbers for a client, so that no two requests share one.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

async fn call(
    client: &InProcessClient,
    numbers: &mut Numbers,
    method_name: &str,
    params: Value,
) -> ResponseEnvelope {
    client
        .request(RequestEnvelope::new(numbers.next(), method_name, params))
        .await
}

async fn hello(client: &InProcessClient, numbers: &mut Numbers) {
    let params = json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } });
    assert!(call(client, numbers, method::ENGINE_HELLO, params).await.ok);
}

async fn settings(client: &InProcessClient, numbers: &mut Numbers, patch: Value) {
    let response = call(client, numbers, method::SETTINGS_SET, patch).await;
    assert!(response.ok, "{response:?}");
}

fn error_of(response: &ResponseEnvelope) -> (ErrorCode, String) {
    assert!(!response.ok, "expected a failure, got {response:?}");
    let error = response.error.as_ref().unwrap();
    (error.code, error.message.clone())
}

fn result_of<T: serde::de::DeserializeOwned>(response: ResponseEnvelope) -> T {
    assert!(response.ok, "expected success, got {response:?}");
    serde_json::from_value(response.result.unwrap()).unwrap()
}

async fn event_named(events: &mut mpsc::Receiver<EventEnvelope>, name: &str) -> Option<EventEnvelope> {
    for _ in 0..200 {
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

/// The playlist as `media.playlist.list` has it now.
async fn playlist(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> Playlist {
    let listed: PlaylistsResult =
        result_of(call(client, numbers, method::MEDIA_PLAYLIST_LIST, Value::Null).await);
    listed
        .playlists
        .into_iter()
        .find(|playlist| playlist.id == id)
        .unwrap_or_else(|| panic!("playlist {id} is not listed"))
}

/// Every item of a playlist, in its order.
async fn items(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> Vec<PlaylistItem> {
    let window: PlaylistItemsResult = result_of(
        call(
            client,
            numbers,
            method::MEDIA_PLAYLIST_ITEMS,
            json!({ "id": id, "length": 500 }),
        )
        .await,
    );
    window.items
}

/// Waits until the playlist is as `wanted` says, within `patience`, and returns it.
async fn until(
    client: &InProcessClient,
    numbers: &mut Numbers,
    id: u64,
    what: &str,
    patience: Duration,
    wanted: impl Fn(&Playlist) -> bool,
) -> Playlist {
    let began = Instant::now();
    loop {
        let now = playlist(client, numbers, id).await;
        if wanted(&now) {
            return now;
        }
        assert!(
            began.elapsed() < patience,
            "{what} did not happen within {} s: {now:?}",
            patience.as_secs()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The row of download `id`, through `downloads.get`.
async fn row_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> DownloadSummary {
    let got: Value = result_of(call(client, numbers, method::DOWNLOADS_GET, json!({ "id": id })).await);
    serde_json::from_value(got["download"].clone()).unwrap()
}

/// What each item of playlist `id` and its download are doing, for the words of a wait that
/// ran out: the item's state and position, and of its download the state, the bytes, the
/// error and the kinds of its history, as `downloads.get` has them.
async fn where_the_items_stand(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> String {
    let mut said = String::new();
    for item in items(client, numbers, id).await {
        said.push_str(&format!(
            "\n  item {} ({:?}): state {:?}, download {:?}",
            item.position,
            item.title.as_deref().unwrap_or(""),
            item.state,
            item.download
        ));
        let Some(download) = item.download else {
            continue;
        };
        let got: Value =
            result_of(call(client, numbers, method::DOWNLOADS_GET, json!({ "id": download })).await);
        let row = &got["download"];
        let history: Vec<String> = got["history"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["kind"].as_str().unwrap_or("?").to_owned())
                    .collect()
            })
            .unwrap_or_default();
        said.push_str(&format!(
            " -> {} of {} bytes, state {}, error {} ({}), history {}",
            row["downloaded_size"],
            row["total_size"],
            row["state"],
            row["error"],
            got["error_detail"],
            history.join(" ")
        ));
    }
    said
}

/// The last lines of the engine's log of this check, where one is written
/// (`service_host::logging::init_as`), for the words of a wait that ran out.
fn log_tail(logs: &Path, lines: usize) -> String {
    // The log is written by a thread of its own, a moment after the engine said something.
    std::thread::sleep(Duration::from_millis(300));
    let text = std::fs::read_to_string(logs.join("engine.log")).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(lines);
    all[from..].join("\n")
}

/// The files of the downloads folder, with their sizes, for the same words.
fn files_in(folder: &Path) -> String {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| {
                    let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
                    format!("{} ({size})", entry.file_name().to_string_lossy())
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.join(", ")
}

/// Where the time of the line went, for the words of a wait that ran out or took long: where
/// each item and its download stand ([`where_the_items_stand`]) with the moments of each
/// download's history, relative to its first; what the stand-in was started with for each
/// item, and the timing it wrote of each transfer (`timing=1`); the files of the downloads
/// folder; and the last lines of the engine's log, timestamped.
async fn where_the_time_went(
    client: &InProcessClient,
    numbers: &mut Numbers,
    id: u64,
    downloads: &Path,
    logs: &Path,
) -> String {
    let standing = where_the_items_stand(client, numbers, id).await;
    let mut moments = String::new();
    for item in items(client, numbers, id).await {
        let Some(download) = item.download else {
            continue;
        };
        let got: Value =
            result_of(call(client, numbers, method::DOWNLOADS_GET, json!({ "id": download })).await);
        let entries = got["history"].as_array().cloned().unwrap_or_default();
        let first = entries
            .first()
            .and_then(|entry| entry["at"].as_u64())
            .unwrap_or(0);
        let history: Vec<String> = entries
            .iter()
            .map(|entry| {
                let since = entry["at"].as_u64().unwrap_or(first).saturating_sub(first);
                format!(
                    "{}@+{}.{:03}s",
                    entry["kind"].as_str().unwrap_or("?"),
                    since / 1000,
                    since % 1000
                )
            })
            .collect();
        moments.push_str(&format!(
            "\n  download {download} (item {}): created {}, completed {:?}, history {}",
            item.position,
            got["download"]["created_at"],
            got["download"]["completed_at"],
            history.join(" ")
        ));
    }
    let runs: Vec<String> = ["a", "b", "c"]
        .iter()
        .map(|name| {
            let output = downloads.join(format!("Item {name}.mp4"));
            let mut timing = output.as_os_str().to_os_string();
            timing.push(".timing");
            format!(
                "{name}: {:?}, timing: {}",
                runs_of(&output),
                std::fs::read_to_string(timing)
                    .map(|text| text.trim().to_owned())
                    .unwrap_or_else(|_| "not written".to_owned())
            )
        })
        .collect();
    format!(
        "{standing}{moments}\n  starts of the stand-in: {}\n  files: {}\n  the engine's log:\n{}",
        runs.join("; "),
        files_in(downloads),
        log_tail(logs, 120)
    )
}

/// What the stand-in wrote of how it was started, one line a start, beside the file.
fn runs_of(output: &Path) -> Vec<String> {
    let mut runs = output.as_os_str().to_os_string();
    runs.push(".runs");
    std::fs::read_to_string(runs)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// A flat listing of the entries given, each `(id, address)`, under the title given.
fn listing(title: &str, entries: &[(&str, &str)]) -> String {
    let entries: Vec<String> = entries
        .iter()
        .map(|(id, address)| {
            format!(r#"{{"_type": "url", "id": "{id}", "url": "{address}", "title": "Item {id}", "duration": 61}}"#)
        })
        .collect();
    format!(
        r#"{{"id": "PL-{title}", "title": "{title}", "uploader": "Town Archive", "webpage_url": "https://media.example/playlist?list=PL-{title}", "extractor": "youtube:tab", "_type": "playlist", "playlist_count": {}, "entries": [{}]}}"#,
        entries.len(),
        entries.join(", ")
    )
}

/// The address of an item whose transfer by the stand-in is `bytes` long.
fn item_address(id: &str, bytes: u64) -> String {
    format!("https://media.example/watch?v={id}&bytes={bytes}&step=20000&ms=5")
}

fn a_playlist_is_imported_listed_windowed_selected_and_removed_and_its_words_are_gated() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "yt-dlp");
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(1);
    let address = "https://media.example/playlist?list=PL-1000";
    run(async {
        hello(&client, &mut numbers).await;
        let mut events = client.take_events().unwrap();
        assert!(
            call(
                &client,
                &mut numbers,
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["media"] })
            )
            .await
            .ok
        );
        // Not acknowledged: every word of the playlists is refused before anything else.
        for (method_name, params) in [
            (method::MEDIA_PLAYLIST_IMPORT, json!({ "url": address })),
            (method::MEDIA_PLAYLIST_LIST, Value::Null),
            (method::MEDIA_PLAYLIST_ITEMS, json!({ "id": 1 })),
            (
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": 1, "selected": true }),
            ),
            (method::MEDIA_PLAYLIST_ENQUEUE, json!({ "id": 1 })),
            (method::MEDIA_PLAYLIST_REFRESH, json!({ "id": 1 })),
            (method::MEDIA_PLAYLIST_DELETE, json!({ "id": 1 })),
        ] {
            let early = call(&client, &mut numbers, method_name, params).await;
            assert_eq!(error_of(&early).0, ErrorCode::NotAcknowledged, "{method_name}");
        }
        settings(
            &client,
            &mut numbers,
            json!({ "media": { "acknowledged": true } }),
        )
        .await;
        // The address is judged as the probe judges one.
        let local = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_IMPORT,
            json!({ "url": "http://192.168.1.9/list" }),
        )
        .await;
        assert_eq!(error_of(&local).0, ErrorCode::UrlBlocked);
        // Nothing beside the stand-in: the tool fails as it fails for an address it does not
        // know, and the refusal says so without the address.
        let unknown = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_IMPORT,
            json!({ "url": address }),
        )
        .await;
        let (code, message) = error_of(&unknown);
        assert_eq!(code, ErrorCode::ToolFailed);
        assert!(message.contains("Unsupported URL"), "{message}");
        assert!(!message.contains("PL-1000"), "{message}");
        // One item is no playlist: it is queued as one.
        std::fs::write(bin.join("probe.json"), VIDEO).unwrap();
        let single = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_IMPORT,
            json!({ "url": "https://media.example/watch?v=a1b2c3d4e5f" }),
        )
        .await;
        let (code, message) = error_of(&single);
        assert_eq!(code, ErrorCode::BadRequest);
        assert!(message.contains("media.enqueue"), "{message}");

        // A thousand entries, imported in their order, each selected and new.
        std::fs::write(
            bin.join("playlist.json"),
            fake_tool::playlist_document("Town walks", "https://media.example/watch?v=walk-", 1_000),
        )
        .unwrap();
        let imported: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_IMPORT,
                json!({ "url": address }),
            )
            .await,
        );
        assert_eq!(imported.url, address);
        assert_eq!(imported.title.as_deref(), Some("Town walks"));
        assert_eq!(imported.creator.as_deref(), Some("Town Archive"));
        assert_eq!(imported.extractor.as_deref(), Some("youtube:tab"));
        assert_eq!(
            (
                imported.count,
                imported.selected,
                imported.completed,
                imported.failed,
                imported.queued
            ),
            (1_000, 1_000, 0, 0, 0)
        );
        assert!(!imported.has_thumbnail);
        assert!(imported.refreshed_at.is_none());
        let said = event_named(&mut events, "media.playlist.updated").await.unwrap();
        let said: Playlist = serde_json::from_value(said.data).unwrap();
        assert_eq!(said, imported);
        // The same address again is the playlist on record: refreshed, not imported twice.
        let again = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_IMPORT,
            json!({ "url": address }),
        )
        .await;
        let (code, message) = error_of(&again);
        assert_eq!(code, ErrorCode::Conflict);
        assert!(
            message.contains(&format!("playlist {}", imported.id)),
            "{message}"
        );

        // Listed, and windowed as a list is.
        let listed: PlaylistsResult =
            result_of(call(&client, &mut numbers, method::MEDIA_PLAYLIST_LIST, Value::Null).await);
        assert_eq!(listed.playlists, vec![imported.clone()]);
        let window: PlaylistItemsResult = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ITEMS,
                json!({ "id": imported.id, "offset": 998, "length": 50 }),
            )
            .await,
        );
        assert_eq!(window.id, imported.id);
        assert_eq!(window.total, 1_000);
        assert_eq!(window.items.len(), 2);
        assert_eq!(window.items[0].position, 998);
        assert_eq!(window.items[0].url, "https://media.example/watch?v=walk-999");
        assert_eq!(window.items[0].title.as_deref(), Some("Item 999"));
        assert_eq!(window.items[0].duration, Some(1_059));
        assert!(window.items[0].selected);
        assert_eq!(window.items[0].state, PlaylistItemState::New);
        assert_eq!(window.items[0].download, None);
        assert_eq!(window.items[1].position, 999);
        let first: PlaylistItemsResult = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ITEMS,
                json!({ "id": imported.id }),
            )
            .await,
        );
        assert_eq!(first.items.len(), 50);
        assert_eq!(first.items[0].position, 0);
        let too_long = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_ITEMS,
            json!({ "id": imported.id, "length": 501 }),
        )
        .await;
        assert_eq!(error_of(&too_long).0, ErrorCode::BadRequest);
        let nobody = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_ITEMS,
            json!({ "id": imported.id + 7 }),
        )
        .await;
        assert_eq!(error_of(&nobody).0, ErrorCode::NotFound);

        // Selected and deselected, by positions and all at once; said each time.
        let three_less: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": imported.id, "positions": [0, 1, 2, 5000], "selected": false }),
            )
            .await,
        );
        assert_eq!(three_less.selected, 997);
        let said = event_named(&mut events, "media.playlist.updated").await.unwrap();
        assert_eq!(said.data["selected"], 997);
        let first: PlaylistItemsResult = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ITEMS,
                json!({ "id": imported.id, "length": 4 }),
            )
            .await,
        );
        assert_eq!(
            first.items.iter().map(|item| item.selected).collect::<Vec<_>>(),
            [false, false, false, true]
        );
        let none: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": imported.id, "selected": false }),
            )
            .await,
        );
        assert_eq!(none.selected, 0);
        let all: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": imported.id, "selected": true }),
            )
            .await,
        );
        assert_eq!(all.selected, 1_000);
        let no_such = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_SELECT,
            json!({ "id": imported.id + 7, "selected": true }),
        )
        .await;
        assert_eq!(error_of(&no_such).0, ErrorCode::NotFound);

        // The fixture of the reader, three entries, as a second playlist; its thumbnail is
        // asked for as a download's is, and there is none on record.
        std::fs::write(bin.join("playlist.json"), PLAYLIST).unwrap();
        let walks: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_IMPORT,
                json!({ "url": "https://media.example/playlist?list=PL-town-walks" }),
            )
            .await,
        );
        assert_eq!(walks.count, 3);
        let walk_items = items(&client, &mut numbers, walks.id).await;
        assert_eq!(walk_items[2].title.as_deref(), Some("Market day"));
        assert_eq!(walk_items[2].duration, None);
        let listed: PlaylistsResult =
            result_of(call(&client, &mut numbers, method::MEDIA_PLAYLIST_LIST, Value::Null).await);
        assert_eq!(listed.playlists.len(), 2);
        assert_eq!(listed.playlists[0].id, walks.id, "the newest import first");
        let no_picture = call(
            &client,
            &mut numbers,
            method::MEDIA_THUMBNAIL,
            json!({ "playlist": walks.id }),
        )
        .await;
        assert_eq!(error_of(&no_picture).0, ErrorCode::NotFound);

        // Removed: gone from the list, said as it was, and not found from then on.
        let removed = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_DELETE,
            json!({ "id": imported.id }),
        )
        .await;
        assert!(removed.ok, "{removed:?}");
        let said = event_named(&mut events, "media.playlist.updated").await.unwrap();
        assert_eq!(said.data["id"], imported.id);
        assert_eq!(said.data["count"], 1_000);
        let listed: PlaylistsResult =
            result_of(call(&client, &mut numbers, method::MEDIA_PLAYLIST_LIST, Value::Null).await);
        assert_eq!(listed.playlists.len(), 1);
        let gone = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_DELETE,
            json!({ "id": imported.id }),
        )
        .await;
        assert_eq!(error_of(&gone).0, ErrorCode::NotFound);
        let gone = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_ITEMS,
            json!({ "id": imported.id }),
        )
        .await;
        assert_eq!(error_of(&gone).0, ErrorCode::NotFound);
    });
    host.shutdown();
}

fn the_line_queues_the_selected_items_one_at_a_time_under_the_policy_and_the_items_stand_as_their_downloads_do()
 {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let program = fake_tool::copy_as(&bin, "yt-dlp");
    std::fs::write(bin.join("probe.json"), ITEM).unwrap();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(1);
    run(async {
        hello(&client, &mut numbers).await;
        settings(
            &client,
            &mut numbers,
            json!({ "media": { "acknowledged": true } }),
        )
        .await;
        // Four items, and one the engine refuses: an address of the local network.
        let entries = [
            ("one", item_address("one", 60_000)),
            ("two", item_address("two", 40_000)),
            ("private", "http://192.168.1.9/clip.mp4".to_owned()),
            ("three", item_address("three", 20_000)),
            ("four", item_address("four", 80_000)),
        ];
        let borrowed: Vec<(&str, &str)> = entries
            .iter()
            .map(|(id, address)| (*id, address.as_str()))
            .collect();
        std::fs::write(bin.join("playlist.json"), listing("Line", &borrowed)).unwrap();
        let imported: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_IMPORT,
                json!({ "url": "https://media.example/playlist?list=PL-Line" }),
            )
            .await,
        );
        assert_eq!(imported.count, 5);
        // Without a folder for the downloads to go into, the line is refused before it starts;
        // without the tool, too.
        let no_folder = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_ENQUEUE,
            json!({ "id": imported.id }),
        )
        .await;
        assert_eq!(error_of(&no_folder).0, ErrorCode::PathInvalid);
        settings(
            &client,
            &mut numbers,
            json!({ "engine": { "download_folder": downloads.display().to_string() } }),
        )
        .await;
        std::fs::rename(&program, bin.join("yt-dlp.aside")).unwrap();
        let no_tool = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_ENQUEUE,
            json!({ "id": imported.id }),
        )
        .await;
        assert_eq!(error_of(&no_tool).0, ErrorCode::ToolMissing);
        std::fs::rename(bin.join("yt-dlp.aside"), &program).unwrap();
        let unchanged = playlist(&client, &mut numbers, imported.id).await;
        assert_eq!((unchanged.queued, unchanged.failed), (0, 0));

        // The fourth item deselected: the line passes it over. The line queues the rest in
        // their order, each under the best file, with the item's own name; the item the
        // engine refuses is failed and the line goes on; each item is completed as its
        // download is.
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": imported.id, "positions": [4], "selected": false }),
            )
            .await,
        );
        let started: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": imported.id }),
            )
            .await,
        );
        assert_eq!(started.selected, 4);
        let done = until(
            &client,
            &mut numbers,
            imported.id,
            "the line",
            Duration::from_secs(60),
            |playlist| playlist.completed == 3 && playlist.failed == 1,
        )
        .await;
        assert_eq!(done.queued, 0);
        let listed = items(&client, &mut numbers, imported.id).await;
        let states: Vec<PlaylistItemState> = listed.iter().map(|item| item.state).collect();
        assert_eq!(
            states,
            [
                PlaylistItemState::Completed,
                PlaylistItemState::Completed,
                PlaylistItemState::Failed,
                PlaylistItemState::Completed,
                PlaylistItemState::New,
            ]
        );
        assert!(
            listed[2].download.is_none(),
            "an item the engine refused has no download"
        );
        assert!(listed[4].download.is_none());
        let mut ids = Vec::new();
        for (item, (id, bytes)) in listed.iter().zip([("one", 60_000), ("two", 40_000)]) {
            let download = item.download.expect("a completed item names its download");
            ids.push(download);
            let row = row_of(&client, &mut numbers, download).await;
            assert_eq!(row.state, DownloadState::Completed);
            assert_eq!(row.downloaded_size, bytes);
            assert_eq!(row.file_name.as_deref(), Some(format!("Item {id}.mp4").as_str()));
            let media = row.media.expect("the row says what media it is");
            assert_eq!(media.title.as_deref(), Some(format!("Item {id}").as_str()));
            assert_eq!(media.delegated, Some(true));
            let output = downloads.join(format!("Item {id}.mp4"));
            assert_eq!(std::fs::read(&output).unwrap(), fake_tool::file_of(bytes));
            let runs = runs_of(&output);
            assert_eq!(runs.len(), 1, "{runs:?}");
            assert!(runs[0].contains("-f 18 "), "the best file: {runs:?}");
        }
        let three = listed[3].download.unwrap();
        let in_order: Vec<u64> = vec![ids[0], ids[1], three];
        assert!(
            in_order.windows(2).all(|pair| pair[0] < pair[1]),
            "queued in the playlist's order: {in_order:?}"
        );

        // A download that is removed leaves its item new and deselected: the playlist does
        // not queue it again by itself.
        assert!(
            call(
                &client,
                &mut numbers,
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [ids[0]], "delete_file": false })
            )
            .await
            .ok
        );
        let after = until(
            &client,
            &mut numbers,
            imported.id,
            "the removal",
            Duration::from_secs(10),
            |playlist| playlist.completed == 2,
        )
        .await;
        assert_eq!(after.selected, 3);
        let listed = items(&client, &mut numbers, imported.id).await;
        assert_eq!(listed[0].state, PlaylistItemState::New);
        assert!(!listed[0].selected);
        assert!(listed[0].download.is_none());
        // Asked for again, the line queues nothing: nothing selected is new.
        let nothing: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": imported.id }),
            )
            .await,
        );
        assert_eq!(nothing.queued, 0);

        // Under the policy of sound alone, the fourth item, selected again, is queued as its
        // format of sound alone; the probe of the dialog meanwhile is served after the
        // line's probe, which takes its time, and not refused.
        settings(
            &client,
            &mut numbers,
            json!({ "media": { "playlist_policy": "audio_only" } }),
        )
        .await;
        let slow = "https://media.example/watch?v=slow&bytes=20000&step=20000&ms=5&probe_ms=1500";
        std::fs::write(bin.join("playlist.json"), listing("Slow", &[("slow", slow)])).unwrap();
        let slow_list: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_IMPORT,
                json!({ "url": "https://media.example/playlist?list=PL-Slow" }),
            )
            .await,
        );
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_SELECT,
                json!({ "id": imported.id, "positions": [4], "selected": true }),
            )
            .await,
        );
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": slow_list.id }),
            )
            .await,
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        let began = Instant::now();
        let probed: MediaProbeResult = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PROBE,
                json!({ "url": "https://media.example/watch?v=meanwhile" }),
            )
            .await,
        );
        assert!(
            began.elapsed() >= Duration::from_millis(800),
            "the probe of the dialog waited for the line's: {:?}",
            began.elapsed()
        );
        assert_eq!(probed.item.unwrap().title.as_deref(), Some("Item meanwhile"));
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": imported.id }),
            )
            .await,
        );
        until(
            &client,
            &mut numbers,
            slow_list.id,
            "the slow item",
            Duration::from_secs(30),
            |playlist| playlist.completed == 1,
        )
        .await;
        let fourth = until(
            &client,
            &mut numbers,
            imported.id,
            "the fourth item",
            Duration::from_secs(30),
            |playlist| playlist.completed == 3,
        )
        .await;
        assert_eq!(fourth.queued, 0);
        let listed = items(&client, &mut numbers, imported.id).await;
        let download = listed[4].download.unwrap();
        let row = row_of(&client, &mut numbers, download).await;
        assert_eq!(row.file_name.as_deref(), Some("Item four.m4a"));
        assert_eq!(
            row.media.as_ref().and_then(|media| media.title.as_deref()),
            Some("Item four")
        );
        let runs = runs_of(&downloads.join("Item four.m4a"));
        assert!(runs[0].contains("-f 140 "), "sound alone: {runs:?}");
        assert_eq!(
            std::fs::read(downloads.join("Item four.m4a")).unwrap(),
            fake_tool::file_of(80_000)
        );
        // Nothing runs on: the lines have ended, and the engine has nothing at work.
        let no_line = until(
            &client,
            &mut numbers,
            slow_list.id,
            "the end of the slow line",
            Duration::from_secs(10),
            |playlist| playlist.queued == 0,
        )
        .await;
        assert_eq!(no_line.completed, 1);
    });
    host.shutdown();
}

fn a_line_the_engines_end_interrupts_goes_on_at_the_next_start_and_a_refresh_keeps_what_each_item_had() {
    let folder = test_support::scratch_dir();
    // The engine's log, for the words of a wait that runs out or takes long: the first run of
    // the workflow on macOS (`4772c40`) saw the line after the restart stop at two items of
    // three, with nothing in the log to say which, since no test keeps one; the second
    // (`76ce7c3`) saw it take 59.46 s of the 60 s allowed (docs/roadmap.md, D162). Kept at
    // debug, so that the engine's timestamps say where the time went. Set once for the process.
    let logs = folder.path().join("logs");
    let _log = service_host::logging::init_debug_as(&logs, "engine.log").ok();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "yt-dlp");
    std::fs::write(bin.join("probe.json"), ITEM).unwrap();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    // Three items whose transfers take a while: 4,000,000 bytes in forty steps of 100,000,
    // 20 ms apart, under a second each on a quiet machine. The steps were 200 of 20,000
    // until the third run of the macOS job (`7aa7a31`, 2026-12-28; docs/roadmap.md, D162,
    // point 2): the runner there stretches a sleep of 20 ms to some 100 ms, which made three
    // transfers take 59.5 s of the 60 s allowed; fewer steps keep the same bytes, the same
    // resume and the same deadline. The stand-in writes the timing of each transfer beside
    // the file (`timing=1`), for the words below.
    let entries: Vec<(String, String)> = ["a", "b", "c"]
        .iter()
        .map(|id| {
            (
                (*id).to_owned(),
                format!("https://media.example/watch?v={id}&bytes=4000000&step=100000&ms=20&timing=1"),
            )
        })
        .collect();
    let borrowed: Vec<(&str, &str)> = entries
        .iter()
        .map(|(id, address)| (id.as_str(), address.as_str()))
        .collect();
    std::fs::write(bin.join("playlist.json"), listing("Long", &borrowed)).unwrap();
    let address = "https://media.example/playlist?list=PL-Long";
    let began = Instant::now();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(1);
    let id = run(async {
        hello(&client, &mut numbers).await;
        settings(
            &client,
            &mut numbers,
            json!({
                "media": { "acknowledged": true },
                "engine": { "download_folder": downloads.display().to_string() }
            }),
        )
        .await;
        // One download at a time in the default queue: the line stays one item ahead of it.
        let narrowed = call(
            &client,
            &mut numbers,
            method::QUEUES_UPDATE,
            json!({ "id": 1, "max_active": 1 }),
        )
        .await;
        assert!(narrowed.ok, "{narrowed:?}");
        let imported: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_IMPORT,
                json!({ "url": address }),
            )
            .await,
        );
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": imported.id }),
            )
            .await,
        );
        // The first item is at work (the stand-in writes its part file; the record's count
        // follows at the checkpoints, every two seconds, and is not waited for) and the
        // second waits for a place, taken by the line; the third is not taken before the
        // second is taken up: the engine ends in the middle of the line.
        let part = downloads.join("Item a.mp4.part");
        let began = Instant::now();
        loop {
            let listed = items(&client, &mut numbers, imported.id).await;
            if listed[1].state == PlaylistItemState::Queued
                && let Some(download) = listed[0].download
            {
                let row = row_of(&client, &mut numbers, download).await;
                let at_work = matches!(row.state, DownloadState::Connecting | DownloadState::Downloading);
                if at_work && part.exists() {
                    assert_eq!(
                        listed[2].state,
                        PlaylistItemState::New,
                        "one item ahead: {listed:?}"
                    );
                    break;
                }
            }
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "the first item was not taken up: {listed:?}"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        imported.id
    });
    let first_phase = began.elapsed();
    let began = Instant::now();
    host.shutdown();
    let shutdown = began.elapsed();
    let part = downloads.join("Item a.mp4.part");
    assert!(
        part.exists(),
        "the part file of the first item stays for the next start"
    );

    // The next start: the first item is the queues' to resume, and the line goes on with the
    // rest; every item is completed and every file whole.
    let began = Instant::now();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let restart = began.elapsed();
    run(async {
        hello(&client, &mut numbers).await;
        // Waited for as `until` waits, and told in full when the wait runs out, or when the
        // line took longer than the transfers account for (some three seconds of steps on a
        // quiet machine; the second macOS run took 59.46 s with five times the steps,
        // docs/roadmap.md, D162): where
        // each item and its download stand, with the moments of their history, what the
        // stand-in was started with and how long each of its transfers took, what is on the
        // disk, and the engine's words, timestamped.
        let patience = Duration::from_secs(60);
        let slow = Duration::from_secs(5);
        let began = Instant::now();
        let done = loop {
            let now = playlist(&client, &mut numbers, id).await;
            if now.completed == 3 {
                break now;
            }
            if began.elapsed() >= patience {
                let words = where_the_time_went(&client, &mut numbers, id, &downloads, &logs).await;
                panic!(
                    "the line after the restart did not happen within {} s: {now:?}{words}",
                    patience.as_secs()
                );
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        let line_after = began.elapsed();
        println!(
            "the first phase took {:.2} s, the shutdown {:.2} s, the restart {:.2} s, and the line after it {:.2} s",
            first_phase.as_secs_f64(),
            shutdown.as_secs_f64(),
            restart.as_secs_f64(),
            line_after.as_secs_f64()
        );
        if line_after > slow {
            println!(
                "the line after the restart took longer than {} s: {done:?}{}",
                slow.as_secs(),
                where_the_time_went(&client, &mut numbers, id, &downloads, &logs).await
            );
        }
        assert_eq!((done.queued, done.failed), (0, 0));
        for name in ["a", "b", "c"] {
            let output = downloads.join(format!("Item {name}.mp4"));
            assert_eq!(
                std::fs::read(&output).unwrap(),
                fake_tool::file_of(4_000_000),
                "{name}"
            );
        }
        assert!(!part.exists());
        let runs = runs_of(&downloads.join("Item a.mp4"));
        assert!(
            runs.len() >= 2 && runs.last().unwrap().contains("--continue"),
            "{runs:?}"
        );
        let listed = items(&client, &mut numbers, id).await;
        assert!(
            listed
                .iter()
                .all(|item| item.state == PlaylistItemState::Completed)
        );

        // A refresh: the source lists b and c still, in the other order, a new d, and a no
        // more. b and c keep their downloads at their new places, d is new and selected, a
        // stays behind as unavailable with its download; the title is the source's now.
        let refreshed_entries: Vec<(&str, &str)> = vec![
            ("c", borrowed[2].1),
            ("b", borrowed[1].1),
            ("d", "https://media.example/watch?v=d&bytes=30000&step=10000&ms=5"),
        ];
        std::fs::write(bin.join("playlist.json"), listing("Longer", &refreshed_entries)).unwrap();
        let refreshed: Playlist = result_of(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_REFRESH,
                json!({ "id": id }),
            )
            .await,
        );
        assert_eq!(refreshed.title.as_deref(), Some("Longer"));
        assert_eq!(refreshed.url, address, "the address of the record stays");
        assert!(refreshed.refreshed_at.is_some());
        assert_eq!(
            (
                refreshed.count,
                refreshed.selected,
                refreshed.completed,
                refreshed.failed,
                refreshed.queued
            ),
            (4, 4, 2, 1, 0)
        );
        let listed = items(&client, &mut numbers, id).await;
        let ids: Vec<&str> = listed
            .iter()
            .map(|item| item.title.as_deref().unwrap_or("").trim_start_matches("Item "))
            .collect();
        assert_eq!(ids, ["c", "b", "d", "a"]);
        assert_eq!(listed[0].state, PlaylistItemState::Completed);
        assert!(listed[0].download.is_some());
        assert_eq!(listed[1].state, PlaylistItemState::Completed);
        assert_eq!(listed[2].state, PlaylistItemState::New);
        assert!(listed[2].download.is_none());
        assert_eq!(listed[3].state, PlaylistItemState::Unavailable);
        assert!(
            listed[3].download.is_some(),
            "an item that went keeps its download"
        );
        assert_eq!(listed[3].position, 3);
        // The line queues the new item alone.
        result_of::<Playlist>(
            call(
                &client,
                &mut numbers,
                method::MEDIA_PLAYLIST_ENQUEUE,
                json!({ "id": id }),
            )
            .await,
        );
        let done = until(
            &client,
            &mut numbers,
            id,
            "the new item",
            Duration::from_secs(30),
            |playlist| playlist.completed == 3,
        )
        .await;
        assert_eq!(done.failed, 1);
        assert_eq!(
            std::fs::read(downloads.join("Item d.mp4")).unwrap(),
            fake_tool::file_of(30_000)
        );
        let no_such = call(
            &client,
            &mut numbers,
            method::MEDIA_PLAYLIST_REFRESH,
            json!({ "id": id + 9 }),
        )
        .await;
        assert_eq!(error_of(&no_such).0, ErrorCode::NotFound);
    });
    host.shutdown();
}
