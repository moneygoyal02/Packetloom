//! The media manager's probe and thumbnails through the engine's front door (Phase 8, subphase
//! 8D; docs/phase-8-plan.md, section 4.7): `media.probe` gated by the acknowledgement, the
//! address and the tool, answered through the stand-in for yt-dlp with a fixture beside it;
//! `media.thumbnail` of a download on record, fetched once through a fetcher of the test's own
//! into the cache; and `media` in the rows of the lists. And the transfers of subphase 8E
//! (section 4.8): `media.enqueue` of a probed item, delegated to the stand-in with its progress,
//! its pause and resume with `--continue`, another limit, a stop, a failure, the engine's end
//! and the next start; and a native transfer by the engine itself, handed to the tool once
//! where the source refuses it. This test program, copied under a tool's name, is the tool
//! (`test_support::fake_tool`), so its `main` is its own.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use ipc_protocol::{
    DownloadState, DownloadSummary, ErrorCode, FormatShape, IntegrityLevel, MediaKind, MediaProbeResult,
    NoteKind, ProbeKind, RequestEnvelope, ResponseEnvelope, Thumbnail, ThumbnailKind, TransferWay, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::fake_tool;
use test_support::{Content, FileResource, Reply, TestServer};

const VIDEO: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/video.json");
const PLAYLIST: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/playlist.json");
const DIRECT_LINK: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/direct-link.json");

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "the_probe_is_refused_before_the_acknowledgement_for_an_address_off_limits_and_without_the_tool",
            the_probe_is_refused_before_the_acknowledgement_for_an_address_off_limits_and_without_the_tool,
        ),
        (
            "an_address_is_probed_through_the_tool_and_what_it_says_is_answered_or_refused_with_why",
            an_address_is_probed_through_the_tool_and_what_it_says_is_answered_or_refused_with_why,
        ),
        (
            "a_local_input_that_looks_like_a_playlist_is_refused_as_an_address_and_no_tool_is_started",
            a_local_input_that_looks_like_a_playlist_is_refused_as_an_address_and_no_tool_is_started,
        ),
        (
            "the_rows_say_what_is_on_record_of_the_media_and_a_thumbnail_is_fetched_once_into_the_cache",
            the_rows_say_what_is_on_record_of_the_media_and_a_thumbnail_is_fetched_once_into_the_cache,
        ),
        (
            "a_probed_item_is_transferred_by_the_tool_with_its_progress_a_pause_a_resume_another_limit_and_a_stop",
            a_probed_item_is_transferred_by_the_tool_with_its_progress_a_pause_a_resume_another_limit_and_a_stop,
        ),
        (
            "a_delegated_transfer_that_fails_says_why_and_one_the_engines_end_interrupts_goes_on_at_the_next_start",
            a_delegated_transfer_that_fails_says_why_and_one_the_engines_end_interrupts_goes_on_at_the_next_start,
        ),
        (
            "a_direct_link_is_transferred_by_the_engine_itself_and_handed_to_the_tool_once_where_the_source_refuses_it",
            a_direct_link_is_transferred_by_the_engine_itself_and_handed_to_the_tool_once_where_the_source_refuses_it,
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

/// A fetcher of the test's own in the place of the engine's network code: the bytes each
/// address answers with, and every address asked.
#[derive(Default)]
struct FakeSource {
    files: Mutex<HashMap<String, Vec<u8>>>,
    fetched: Mutex<Vec<String>>,
}

impl FakeSource {
    fn with_file(self, address: &str, bytes: &[u8]) -> Self {
        self.files
            .lock()
            .unwrap()
            .insert(address.to_owned(), bytes.to_vec());
        self
    }

    fn fetched(&self) -> Vec<String> {
        self.fetched.lock().unwrap().clone()
    }
}

impl Fetcher for FakeSource {
    fn fetch_to_file<'a>(
        &'a self,
        address: &'a str,
        file: &'a Path,
        cap: u64,
        _progress: OnProgress<'a>,
    ) -> FetchFuture<'a, Fetched> {
        Box::pin(async move {
            self.fetched.lock().unwrap().push(address.to_owned());
            let bytes = self
                .files
                .lock()
                .unwrap()
                .get(address)
                .cloned()
                .ok_or(FetchError::Status(404))?;
            if u64::try_from(bytes.len()).unwrap() > cap {
                return Err(FetchError::TooLarge { cap });
            }
            std::fs::write(file, &bytes)?;
            Ok(Fetched {
                bytes: u64::try_from(bytes.len()).unwrap(),
                sha256: test_support::hex(&test_support::sha256_of(&bytes)),
            })
        })
    }

    fn fetch_text<'a>(&'a self, _address: &'a str, _cap: usize) -> FetchFuture<'a, String> {
        Box::pin(async { Err(FetchError::Status(404)) })
    }

    fn redirect_target<'a>(&'a self, _address: &'a str) -> FetchFuture<'a, Option<String>> {
        Box::pin(async { Err(FetchError::Status(404)) })
    }
}

fn start_in(folder: &Path, source: Arc<FakeSource>, path: &[&Path]) -> ServiceHost {
    ServiceHost::start(config_in(folder, source, path)).unwrap()
}

fn config_in(folder: &Path, source: Arc<FakeSource>, path: &[&Path]) -> HostConfig {
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    config.tool_fetcher = Some(source);
    let texts: Vec<String> = path.iter().map(|folder| folder.display().to_string()).collect();
    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    config.tool_search_path = Some(fake_tool::search_path(&borrowed));
    config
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

async fn acknowledge(client: &InProcessClient) {
    assert!(
        call(
            client,
            2,
            method::SETTINGS_SET,
            json!({ "media": { "acknowledged": true } })
        )
        .await
        .ok
    );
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

fn probe(url: &str) -> Value {
    json!({ "url": url })
}

fn the_probe_is_refused_before_the_acknowledgement_for_an_address_off_limits_and_without_the_tool() {
    let folder = test_support::scratch_dir();
    let host = start_in(folder.path(), Arc::new(FakeSource::default()), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        // Not acknowledged: refused before anything else is looked at.
        let early = call(
            &client,
            3,
            method::MEDIA_PROBE,
            probe("https://media.example/watch?v=1"),
        )
        .await;
        assert_eq!(error_of(&early).0, ErrorCode::NotAcknowledged);
        acknowledge(&client).await;
        // The address is judged before the tool is looked for: a sign-in in it, the local
        // network, this machine.
        let signed = call(
            &client,
            4,
            method::MEDIA_PROBE,
            probe("https://user:secret@media.example/x"),
        )
        .await;
        let (code, message) = error_of(&signed);
        assert_eq!(code, ErrorCode::UrlInvalid);
        assert!(!message.contains("secret"), "{message}");
        let local = call(
            &client,
            5,
            method::MEDIA_PROBE,
            probe("http://192.168.1.9/clip.mp4"),
        )
        .await;
        assert_eq!(error_of(&local).0, ErrorCode::UrlBlocked);
        let this_machine = call(
            &client,
            6,
            method::MEDIA_PROBE,
            probe("http://localhost:8080/clip.mp4"),
        )
        .await;
        assert_eq!(error_of(&this_machine).0, ErrorCode::UrlBlocked);
        let not_an_address = call(&client, 7, method::MEDIA_PROBE, json!({ "url": "ftp://x/y" })).await;
        assert_eq!(error_of(&not_an_address).0, ErrorCode::BadRequest);
        // No yt-dlp anywhere: the tool is missing, and the message says how to get one.
        let missing = call(
            &client,
            8,
            method::MEDIA_PROBE,
            probe("https://media.example/watch?v=1"),
        )
        .await;
        let (code, message) = error_of(&missing);
        assert_eq!(code, ErrorCode::ToolMissing);
        assert!(message.contains("yt-dlp"), "{message}");
    });
    host.shutdown();
}

fn an_address_is_probed_through_the_tool_and_what_it_says_is_answered_or_refused_with_why() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let program = fake_tool::copy_as(&bin, "yt-dlp");
    let fixture = bin.join("probe.json");
    std::fs::write(&fixture, VIDEO).unwrap();
    let host = start_in(folder.path(), Arc::new(FakeSource::default()), &[&bin]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // One item, with its formats as the reader gives them.
        let probed: MediaProbeResult = result_of(
            call(
                &client,
                3,
                method::MEDIA_PROBE,
                probe("https://media.example/watch?v=a1b2c3d4e5f"),
            )
            .await,
        );
        assert_eq!(probed.kind, ProbeKind::Single);
        assert!(probed.playlist.is_none());
        let item = probed.item.unwrap();
        assert_eq!(item.title.as_deref(), Some("A walk through the old town (4K)"));
        assert_eq!(item.creator.as_deref(), Some("Town Archive"));
        assert_eq!(item.duration, Some(754));
        assert_eq!(item.kind, MediaKind::Video);
        assert!(item.has_thumbnail);
        assert_eq!(item.formats.len(), 7);
        assert_eq!(item.formats[0].shape, FormatShape::Pair);
        assert_eq!(
            item.formats[0].note.as_deref(),
            Some("merged by FFmpeg after the transfer")
        );
        assert!(
            item.formats
                .iter()
                .all(|format| format.transfer == TransferWay::Delegated)
        );
        // A playlist: answered as one to import.
        std::fs::write(&fixture, PLAYLIST).unwrap();
        let listed: MediaProbeResult = result_of(
            call(
                &client,
                4,
                method::MEDIA_PROBE,
                probe("https://media.example/playlist?list=PL-town-walks"),
            )
            .await,
        );
        assert_eq!(listed.kind, ProbeKind::Playlist);
        assert!(listed.item.is_none());
        let preview = listed.playlist.unwrap();
        assert_eq!(preview.title.as_deref(), Some("Town walks"));
        assert_eq!(preview.count, Some(3));
        // What the tool prints is not an item: refused as the tool's failure, with why.
        std::fs::write(&fixture, b"not json at all").unwrap();
        let unread = call(
            &client,
            5,
            method::MEDIA_PROBE,
            probe("https://media.example/watch?v=2"),
        )
        .await;
        let (code, message) = error_of(&unread);
        assert_eq!(code, ErrorCode::ToolFailed);
        assert!(message.contains("not JSON"), "{message}");
        // The tool fails, as it does for an address it does not know: the code it ended with
        // and the last line it said, without the address.
        std::fs::remove_file(&fixture).unwrap();
        let failed = call(
            &client,
            6,
            method::MEDIA_PROBE,
            probe("https://media.example/watch?v=secret-3"),
        )
        .await;
        let (code, message) = error_of(&failed);
        assert_eq!(code, ErrorCode::ToolFailed);
        assert!(message.contains("code 1"), "{message}");
        assert!(message.contains("Unsupported URL"), "{message}");
        assert!(!message.contains("secret-3"), "{message}");
        assert!(!message.contains("media.example"), "{message}");
        // The tool prints more than a probe may (32 MiB since 8H; 4 MiB before): ended, and
        // said so.
        let mut too_much = Vec::from(&b"{\"_type\":\"video\",\"title\":\""[..]);
        too_much.resize(media_manager::tools::Limits::PROBE.output + 1024, b'x');
        too_much.extend_from_slice(b"\"}");
        std::fs::write(&fixture, &too_much).unwrap();
        let oversized = call(
            &client,
            7,
            method::MEDIA_PROBE,
            probe("https://media.example/watch?v=4"),
        )
        .await;
        assert_eq!(error_of(&oversized).0, ErrorCode::OutputTooLarge);
        // The tool ran where the wrapper put it, and nothing of it was written elsewhere.
        let tools = paths_in(folder.path()).tools_dir();
        assert!(tools.join("tmp").is_dir());
        assert!(program.is_file());
    });
    host.shutdown();
}

/// Row "Tools" of `security.md` §14 (Phase 11, subphase 11F): a local input that looks like a
/// playlist, through `media.probe`. A file of the user's own disk in the form of a playlist,
/// named by its path in every way of writing one, as a `file:` address, as a `data:` address
/// that holds one, and by its name alone, is no address the engine takes: refused before the
/// tool is looked for, with nothing of the path or the file said back, and the tool is not
/// started for any of them, so that no tool ever reads a file of the disk as a list of
/// addresses. An address of the web whose path names such a file is an address, and is probed
/// as any is.
fn a_local_input_that_looks_like_a_playlist_is_refused_as_an_address_and_no_tool_is_started() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "yt-dlp");
    std::fs::write(bin.join("probe.json"), PLAYLIST).unwrap();
    let playlist = folder.path().join("own.m3u8");
    std::fs::write(
        &playlist,
        "#EXTM3U\n#EXTINF:-1,Secret item\nhttps://media.example/secret-item.mp4\n",
    )
    .unwrap();
    let host = start_in(folder.path(), Arc::new(FakeSource::default()), &[&bin]);
    let client = host.connect();
    let log = paths_in(folder.path()).tools_dir().join("tmp").join("starts.log");
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // The sweep of the tools' temporary folder at the start is waited out before the log
        // of the starts is made (as `tests/tools.rs` does it).
        let _: ipc_protocol::DownloadCounts =
            result_of(call(&client, 100, method::DOWNLOADS_COUNTS, Value::Null).await);
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(&log, "").unwrap();
        let path = playlist.display().to_string();
        let forward = path.replace('\\', "/");
        let inputs = [
            path.clone(),
            forward.clone(),
            format!("file:///{}", forward.trim_start_matches('/')),
            format!("file://{forward}"),
            "own.m3u8".to_owned(),
            "./own.m3u8".to_owned(),
            "../own.m3u8".to_owned(),
            "~/own.m3u8".to_owned(),
            r"\\server\share\own.m3u8".to_owned(),
            "//server/share/own.m3u8".to_owned(),
            r"C:\own.m3u8".to_owned(),
            "data:audio/x-mpegurl,%23EXTM3U%0Ahttps://media.example/secret-item.mp4".to_owned(),
        ];
        for (index, input) in inputs.iter().enumerate() {
            let id = 10 + u64::try_from(index).unwrap();
            let refused = call(&client, id, method::MEDIA_PROBE, probe(input)).await;
            let (code, message) = error_of(&refused);
            assert!(
                matches!(code, ErrorCode::BadRequest | ErrorCode::UrlInvalid),
                "{input}: {code:?} {message}"
            );
            assert!(
                !message.contains("own.m3u8") && !message.contains("secret-item"),
                "{input}: {message}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "",
            "a tool was started for a local input"
        );
        // An address of the web whose path looks like a playlist file is an address: probed
        // through the tool, once.
        let listed: MediaProbeResult = result_of(
            call(
                &client,
                50,
                method::MEDIA_PROBE,
                probe("https://media.example/lists/remote.m3u8"),
            )
            .await,
        );
        assert_eq!(listed.kind, ProbeKind::Playlist);
        // The tool was started for that one probe (and once before it, for its version, as
        // every copy is asked once a run), and for nothing of the disk.
        let starts = std::fs::read_to_string(&log).unwrap();
        let probes = starts
            .lines()
            .filter(|line| line.contains("--dump-single-json"))
            .count();
        assert_eq!(probes, 1, "{starts}");
        assert!(!starts.contains("own.m3u8"), "{starts}");
    });
    host.shutdown();
}

fn the_rows_say_what_is_on_record_of_the_media_and_a_thumbnail_is_fetched_once_into_the_cache() {
    let folder = test_support::scratch_dir();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let mut jpeg = vec![0xFF_u8, 0xD8, 0xFF, 0xE0];
    jpeg.extend_from_slice(&[7_u8; 2_000]);
    let source = Arc::new(
        FakeSource::default()
            .with_file("https://i.example/clip.jpg", &jpeg)
            .with_file("https://i.example/page.html", b"<html>not a picture</html>"),
    );

    // A download is put on record; the media manager's record of it is written as subphase 8E
    // writes it, between two runs.
    let host = start_in(folder.path(), Arc::clone(&source), &[]);
    let client = host.connect();
    let (clip, page, plain) = run(async {
        hello(&client).await;
        let mut ids = Vec::new();
        for (id, name) in (3_u64..).zip(["clip", "page", "plain"]) {
            let added: DownloadSummary = result_of(
                call(
                    &client,
                    id,
                    method::DOWNLOADS_ADD,
                    json!({
                        "url": format!("https://media.example/{name}.mp4"),
                        "options": { "folder": downloads.display().to_string(), "start_paused": true }
                    }),
                )
                .await,
            );
            assert_eq!(added.media, None);
            ids.push(added.id);
        }
        (ids[0], ids[1], ids[2])
    });
    host.shutdown();
    let database = storage::Database::open(&paths_in(folder.path()).database_file()).unwrap();
    run(async {
        for (id, thumbnail) in [
            (clip, Some("https://i.example/clip.jpg")),
            (page, Some("https://i.example/page.html")),
        ] {
            database
                .write_media_metadata(storage::MediaMetadataRow {
                    download_id: i64::try_from(id).unwrap(),
                    title: Some("A walk through the old town (4K)".to_owned()),
                    creator: Some("Town Archive".to_owned()),
                    duration: Some(754),
                    format: Some("mp4".to_owned()),
                    resolution: Some("640x360".to_owned()),
                    thumbnail_path: thumbnail.map(str::to_owned),
                    kind: MediaKind::Video,
                    source_page: Some("https://media.example/watch?v=a1b2c3d4e5f".to_owned()),
                    extractor: Some("youtube".to_owned()),
                    extractor_id: Some("a1b2c3d4e5f".to_owned()),
                    format_id: Some("18".to_owned()),
                    video_codec: Some("avc1.42001E".to_owned()),
                    audio_codec: Some("mp4a.40.2".to_owned()),
                    chapters: None,
                })
                .await
                .unwrap();
        }
    });
    database.close();

    let host = start_in(folder.path(), Arc::clone(&source), &[]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        // The rows of the list, and the row of one download, say what is on record of the
        // media; a download that is no media says nothing.
        let listed: Value =
            result_of(call(&client, 3, method::DOWNLOADS_LIST, json!({ "length": 50 })).await);
        let rows: Vec<DownloadSummary> = serde_json::from_value(listed["rows"].clone()).unwrap();
        let of = |id: u64| rows.iter().find(|row| row.id == id).unwrap().media.clone();
        let media = of(clip).unwrap();
        assert_eq!(media.title.as_deref(), Some("A walk through the old town (4K)"));
        assert_eq!(media.creator.as_deref(), Some("Town Archive"));
        assert_eq!(media.kind, MediaKind::Video);
        assert_eq!(media.duration, Some(754));
        assert_eq!(media.resolution.as_deref(), Some("640x360"));
        assert_eq!(of(plain), None);
        let got: Value = result_of(call(&client, 4, method::DOWNLOADS_GET, json!({ "id": clip })).await);
        assert_eq!(
            got["download"]["media"]["title"],
            "A walk through the old town (4K)"
        );
        let got: Value = result_of(call(&client, 5, method::DOWNLOADS_GET, json!({ "id": plain })).await);
        assert!(got["download"].get("media").is_none());

        // The thumbnail: fetched on the first ask into the cache, under the digest of its
        // address; answered from the cache on the second, with nothing fetched again.
        let thumbnail: Thumbnail =
            result_of(call(&client, 6, method::MEDIA_THUMBNAIL, json!({ "download": clip })).await);
        assert_eq!(thumbnail.kind, ThumbnailKind::Jpeg);
        assert_eq!(thumbnail.bytes, media_manager::media::base64(&jpeg));
        let cached =
            paths_in(folder.path())
                .thumbnails_dir()
                .join(test_support::hex(&test_support::sha256_of(
                    b"https://i.example/clip.jpg",
                )));
        assert_eq!(std::fs::read(&cached).unwrap(), jpeg);
        let again: Thumbnail =
            result_of(call(&client, 7, method::MEDIA_THUMBNAIL, json!({ "download": clip })).await);
        assert_eq!(again.bytes, thumbnail.bytes);
        assert_eq!(source.fetched(), ["https://i.example/clip.jpg"]);
        // What is no picture is not kept and not answered; what is not on record is not found.
        let page_answer = call(&client, 8, method::MEDIA_THUMBNAIL, json!({ "download": page })).await;
        assert_eq!(error_of(&page_answer).0, ErrorCode::HttpError);
        assert!(
            !paths_in(folder.path())
                .thumbnails_dir()
                .join("page.html")
                .exists()
        );
        let none = call(&client, 9, method::MEDIA_THUMBNAIL, json!({ "download": plain })).await;
        assert_eq!(error_of(&none).0, ErrorCode::NotFound);
        let nobody = call(&client, 10, method::MEDIA_THUMBNAIL, json!({ "download": 999 })).await;
        assert_eq!(error_of(&nobody).0, ErrorCode::NotFound);
        let no_playlist = call(&client, 11, method::MEDIA_THUMBNAIL, json!({ "playlist": 1 })).await;
        assert_eq!(error_of(&no_playlist).0, ErrorCode::NotFound);
        let both = call(
            &client,
            12,
            method::MEDIA_THUMBNAIL,
            json!({ "download": clip, "playlist": 1 }),
        )
        .await;
        assert_eq!(error_of(&both).0, ErrorCode::BadRequest);
        // A download that goes takes what its row said with it.
        assert!(
            call(
                &client,
                13,
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [clip], "delete_file": false })
            )
            .await
            .ok
        );
        let listed: Value =
            result_of(call(&client, 14, method::DOWNLOADS_LIST, json!({ "length": 50 })).await);
        let rows: Vec<DownloadSummary> = serde_json::from_value(listed["rows"].clone()).unwrap();
        assert!(rows.iter().all(|row| row.id != clip));
    });
    host.shutdown();
}

/// A counter of request numbers for a client, so that no two requests share one.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// The row of download `id`, through `downloads.get`.
async fn row_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> DownloadSummary {
    let got: Value =
        result_of(call(client, numbers.next(), method::DOWNLOADS_GET, json!({ "id": id })).await);
    serde_json::from_value(got["download"].clone()).unwrap()
}

/// The history of download `id`: the kinds and the notes of its entries, oldest first.
async fn history_of(
    client: &InProcessClient,
    numbers: &mut Numbers,
    id: u64,
) -> Vec<(String, Option<NoteKind>)> {
    let got: Value = result_of(
        call(
            client,
            numbers.next(),
            method::DOWNLOADS_GET,
            json!({ "id": id, "history": 50 }),
        )
        .await,
    );
    got["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["kind"].as_str().unwrap().to_owned(),
                entry
                    .get("note")
                    .and_then(|note| serde_json::from_value(note.clone()).ok()),
            )
        })
        .collect()
}

/// Waits until the row of download `id` is as `wanted` says, within `patience`, and returns it.
async fn until(
    client: &InProcessClient,
    numbers: &mut Numbers,
    id: u64,
    what: &str,
    patience: Duration,
    wanted: impl Fn(&DownloadSummary) -> bool,
) -> DownloadSummary {
    let began = Instant::now();
    loop {
        let row = row_of(client, numbers, id).await;
        if wanted(&row) {
            return row;
        }
        assert!(
            began.elapsed() < patience,
            "{what} did not happen within {} s: {row:?}",
            patience.as_secs()
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

fn enqueue(url: &str, folder: &Path, more: Value) -> Value {
    let mut params = json!({ "url": url, "folder": folder.display().to_string() });
    if let (Some(params), Some(more)) = (params.as_object_mut(), more.as_object()) {
        for (name, value) in more {
            params.insert(name.clone(), value.clone());
        }
    }
    params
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

fn a_probed_item_is_transferred_by_the_tool_with_its_progress_a_pause_a_resume_another_limit_and_a_stop() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "yt-dlp");
    std::fs::write(bin.join("probe.json"), VIDEO).unwrap();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), Arc::new(FakeSource::default()), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    run(async {
        hello(&client).await;
        // Before the acknowledgement, and before a probe, nothing is queued.
        let page = "https://media.example/watch?v=a1b2c3d4e5f&bytes=3000000&step=30000&ms=30";
        let early = call(
            &client,
            3,
            method::MEDIA_ENQUEUE,
            enqueue(page, &downloads, json!({})),
        )
        .await;
        assert_eq!(error_of(&early).0, ErrorCode::NotAcknowledged);
        acknowledge(&client).await;
        let unprobed = call(
            &client,
            4,
            method::MEDIA_ENQUEUE,
            enqueue(page, &downloads, json!({})),
        )
        .await;
        assert_eq!(error_of(&unprobed).0, ErrorCode::NotFound);
        let probed: MediaProbeResult = result_of(call(&client, 5, method::MEDIA_PROBE, probe(page)).await);
        let item = probed.item.unwrap();
        assert!(
            item.formats
                .iter()
                .all(|format| format.transfer == TransferWay::Delegated)
        );

        // What the page does not offer is refused: a format of no such name, a pair of no such
        // name (the page's own pair, 137+140, is queued since Phase 9, subphase 9B, where
        // FFmpeg is found: `tests/jobs.rs`), sound alone of a format that is not.
        for (what, params) in [
            ("no such format", json!({ "format": "9999" })),
            ("a pair of no such name", json!({ "format": "v+a" })),
            ("not sound alone", json!({ "format": "18", "audio_only": true })),
        ] {
            let refused = call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(page, &downloads, params),
            )
            .await;
            assert_eq!(error_of(&refused).0, ErrorCode::BadRequest, "{what}");
        }

        // The best file, as the source orders them: queued as the tool's, with the metadata
        // on its row, and transferred by the stand-in with its progress.
        let queued: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(page, &downloads, json!({})),
            )
            .await,
        );
        let media = queued.media.clone().expect("the row says what media it is");
        assert_eq!(media.delegated, Some(true));
        assert_eq!(media.title.as_deref(), Some("A walk through the old town (4K)"));
        assert_eq!(media.kind, MediaKind::Video);
        assert_eq!(media.duration, Some(754));
        assert_eq!(media.resolution.as_deref(), Some("1920x1080"));
        let name = queued.file_name.clone().unwrap();
        // The title through the sanitiser, with the container as its ending: the control
        // character of the title is gone (a mistake made on purpose in 8H, the title taken as
        // it is, passed the looser check this had).
        assert_eq!(name, "A walk through the old town (4K).mp4");
        assert_eq!(queued.url, page);
        let output = downloads.join(&name);
        let at_work = until(
            &client,
            &mut numbers,
            queued.id,
            "the transfer",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Downloading && row.downloaded_size > 0,
        )
        .await;
        assert_eq!(at_work.total_size, Some(3_000_000));
        assert_eq!(at_work.integrity, IntegrityLevel::Pending);

        // Paused: the tool is ended, and its part file stays for the resume, which takes it
        // up with `--continue`; the file is whole in the end, and the record says so.
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_PAUSE,
                json!({ "ids": [queued.id] })
            )
            .await
            .ok
        );
        let paused = until(
            &client,
            &mut numbers,
            queued.id,
            "the pause",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Paused,
        )
        .await;
        let part = downloads.join(format!("{name}.part"));
        assert!(part.exists(), "the part file stays for the resume");
        let held = std::fs::metadata(&part).unwrap().len();
        assert!(held > 0 && held < 3_000_000, "{held}");
        assert_eq!(paused.downloaded_size, held);
        assert_eq!(runs_of(&output).len(), 1);
        assert!(
            runs_of(&output)[0].contains("--no-continue"),
            "{:?}",
            runs_of(&output)
        );
        assert!(
            runs_of(&output)[0].contains("-f hls-2176"),
            "{:?}",
            runs_of(&output)
        );
        assert!(
            runs_of(&output)[0].ends_with(&format!("-- {page}")),
            "{:?}",
            runs_of(&output)
        );
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_RESUME,
                json!({ "ids": [queued.id] })
            )
            .await
            .ok
        );
        let completed = until(
            &client,
            &mut numbers,
            queued.id,
            "the completion",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 3_000_000);
        assert_eq!(completed.total_size, Some(3_000_000));
        assert_eq!(completed.integrity, IntegrityLevel::Unverified);
        assert!(completed.completed_at.is_some());
        assert!(
            completed
                .media
                .as_ref()
                .is_some_and(|media| media.delegated == Some(true))
        );
        assert_eq!(std::fs::read(&output).unwrap(), fake_tool::file_of(3_000_000));
        assert!(!part.exists());
        let runs = runs_of(&output);
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!(runs[1].contains("--continue"), "{runs:?}");
        let history = history_of(&client, &mut numbers, queued.id).await;
        assert!(history.iter().any(|(kind, _)| kind == "taken_up"), "{history:?}");

        // A named format of the same page, queued again under another name, with a limit of
        // its own: the tool is given the limit, and started again with another when the limit
        // changes; a stop ends it and removes what it left.
        let limited: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(
                    page,
                    &downloads,
                    json!({ "format": "18", "file_name": "clip-18.mp4", "speed_limit": 100000 }),
                ),
            )
            .await,
        );
        assert_eq!(limited.file_name.as_deref(), Some("clip-18.mp4"));
        assert_eq!(
            limited
                .media
                .as_ref()
                .and_then(|media| media.resolution.as_deref()),
            Some("640x360")
        );
        let limited_output = downloads.join("clip-18.mp4");
        until(
            &client,
            &mut numbers,
            limited.id,
            "the limited transfer",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Downloading && row.downloaded_size > 0,
        )
        .await;
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_UPDATE,
                json!({ "id": limited.id, "speed_limit": 200000 })
            )
            .await
            .ok
        );
        let began = Instant::now();
        loop {
            let runs = runs_of(&limited_output);
            if runs.len() >= 2 {
                assert!(runs[0].contains("--limit-rate 100000"), "{runs:?}");
                assert!(runs[1].contains("--limit-rate 200000"), "{runs:?}");
                assert!(runs[1].contains("--continue"), "{runs:?}");
                assert!(runs[1].contains("-f 18 "), "{runs:?}");
                break;
            }
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "the tool was not started again: {runs:?}"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        let still_at_work = row_of(&client, &mut numbers, limited.id).await;
        assert!(
            matches!(
                still_at_work.state,
                DownloadState::Downloading | DownloadState::Connecting
            ),
            "{still_at_work:?}"
        );
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_STOP,
                json!({ "ids": [limited.id] })
            )
            .await
            .ok
        );
        let stopped = until(
            &client,
            &mut numbers,
            limited.id,
            "the stop",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Stopped,
        )
        .await;
        assert_eq!(stopped.downloaded_size, 0);
        assert!(!downloads.join("clip-18.mp4.part").exists());
        assert!(!limited_output.exists());
        // The lists say which transfers are the tool's.
        let listed: Value = result_of(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_LIST,
                json!({ "length": 50 }),
            )
            .await,
        );
        let rows: Vec<DownloadSummary> = serde_json::from_value(listed["rows"].clone()).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| {
            row.media
                .as_ref()
                .is_some_and(|media| media.delegated == Some(true))
        }));
    });
    host.shutdown();
}

fn a_delegated_transfer_that_fails_says_why_and_one_the_engines_end_interrupts_goes_on_at_the_next_start() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let program = fake_tool::copy_as(&bin, "yt-dlp");
    std::fs::write(bin.join("probe.json"), VIDEO).unwrap();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let source = Arc::new(FakeSource::default());
    let host = start_in(folder.path(), Arc::clone(&source), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let failing = "https://media.example/watch?v=secret-9&bytes=200000&step=20000&ms=10&fail=3";
    let long = "https://media.example/watch?v=long-1&bytes=4000000&step=20000&ms=25";
    let (interrupted, long_name) = run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // The tool ends with a code: the download has failed, the reason says the code and
        // the tool's last word, with no address in it.
        result_of::<MediaProbeResult>(
            call(&client, numbers.next(), method::MEDIA_PROBE, probe(failing)).await,
        );
        let failed: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(failing, &downloads, json!({ "file_name": "failing.mp4" })),
            )
            .await,
        );
        let ended = until(
            &client,
            &mut numbers,
            failed.id,
            "the failure",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Failed,
        )
        .await;
        assert_eq!(ended.error, Some(ErrorCode::ToolFailed));
        let got: Value = result_of(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_GET,
                json!({ "id": failed.id }),
            )
            .await,
        );
        let detail = got["error_detail"].as_str().unwrap_or_default().to_owned();
        assert!(detail.contains("code 3"), "{detail}");
        assert!(!detail.contains("secret-9"), "{detail}");
        assert!(!detail.contains("media.example"), "{detail}");

        // A transfer under way when the engine ends: the tool is ended, and the download is
        // queued again with its part file.
        result_of::<MediaProbeResult>(call(&client, numbers.next(), method::MEDIA_PROBE, probe(long)).await);
        let interrupted: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(long, &downloads, json!({ "file_name": "long.mp4" })),
            )
            .await,
        );
        until(
            &client,
            &mut numbers,
            interrupted.id,
            "the long transfer",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Downloading && row.downloaded_size > 0,
        )
        .await;
        (interrupted.id, "long.mp4".to_owned())
    });
    host.shutdown();
    let part = downloads.join(format!("{long_name}.part"));
    assert!(part.exists(), "the part file stays for the next start");
    let held_at_the_end = std::fs::metadata(&part).unwrap().len();
    assert!(
        held_at_the_end > 0 && held_at_the_end < 4_000_000,
        "{held_at_the_end}"
    );
    let database = storage::Database::open(&paths_in(folder.path()).database_file()).unwrap();
    let row = run(async {
        database
            .download_rows(vec![i64::try_from(interrupted).unwrap()])
            .await
            .unwrap()
            .pop()
            .flatten()
            .unwrap()
    });
    database.close();
    assert_eq!(row.status, DownloadState::Queued);
    assert_eq!(row.source_kind, storage::SourceKind::MediaDelegated);
    assert!(
        row.part_path
            .as_deref()
            .is_some_and(|path| path.ends_with("long.mp4.part"))
    );
    // No tool runs on: the part file does not grow.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(std::fs::metadata(&part).unwrap().len(), held_at_the_end);

    // The next start takes it up with `--continue` and finishes the file.
    let began = Instant::now();
    let host = start_in(folder.path(), Arc::clone(&source), &[&bin]);
    let client = host.connect();
    let restart = began.elapsed();
    let whole = run(async {
        hello(&client).await;
        let began = Instant::now();
        let completed = until(
            &client,
            &mut numbers,
            interrupted,
            "the completion after the restart",
            Duration::from_secs(40),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        // Said for the record of each system: the first run of the workflow on macOS
        // (`4772c40`) took three to four times as long as Linux over the checks that end a
        // tool by force and start the engine again.
        println!(
            "the restart took {:.2} s and the completion after it {:.2} s",
            restart.as_secs_f64(),
            began.elapsed().as_secs_f64()
        );
        assert_eq!(completed.downloaded_size, 4_000_000);
        let output = downloads.join(&long_name);
        assert_eq!(std::fs::read(&output).unwrap(), fake_tool::file_of(4_000_000));
        let runs = runs_of(&output);
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!(runs[1].contains("--continue"), "{runs:?}");
        assert!(!part.exists());

        // Without the tool, a delegated transfer fails as missing it, and a start once the
        // tool is there takes it up.
        let page = "https://media.example/watch?v=later-2&bytes=100000&step=50000&ms=5";
        result_of::<MediaProbeResult>(call(&client, numbers.next(), method::MEDIA_PROBE, probe(page)).await);
        std::fs::rename(&program, bin.join("yt-dlp.aside")).unwrap();
        let without: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(page, &downloads, json!({ "file_name": "later.mp4" })),
            )
            .await,
        );
        let missing = until(
            &client,
            &mut numbers,
            without.id,
            "the failure without the tool",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Failed,
        )
        .await;
        assert_eq!(missing.error, Some(ErrorCode::ToolMissing));
        std::fs::rename(bin.join("yt-dlp.aside"), &program).unwrap();
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_START,
                json!({ "ids": [without.id] })
            )
            .await
            .ok
        );
        let done = until(
            &client,
            &mut numbers,
            without.id,
            "the completion with the tool back",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(done.downloaded_size, 100_000);

        // A transfer under way when the engine is gone by force, which the tool finishes on
        // its own before its next word to the engine fails (seen in the live check of 8H with
        // the real tool and a small file): at the next start the file is there whole under the
        // record's name, and no part file.
        let finished = "https://media.example/watch?v=finished-4&bytes=3000000&step=20000&ms=25";
        result_of::<MediaProbeResult>(
            call(&client, numbers.next(), method::MEDIA_PROBE, probe(finished)).await,
        );
        let whole: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(finished, &downloads, json!({ "file_name": "finished.mp4" })),
            )
            .await,
        );
        until(
            &client,
            &mut numbers,
            whole.id,
            "the transfer the tool will finish alone",
            Duration::from_secs(20),
            |row| row.state == DownloadState::Downloading && row.downloaded_size > 0,
        )
        .await;
        whole.id
    });
    host.shutdown();
    // What the tool did on its own after the engine was gone: the file whole, the part gone.
    let finished_output = downloads.join("finished.mp4");
    std::fs::write(&finished_output, fake_tool::file_of(3_000_000)).unwrap();
    std::fs::remove_file(downloads.join("finished.mp4.part")).unwrap();

    // The next start takes it up as a resume; the tool finds the file, says it has it already
    // and ends well; the download is complete with the file's size, the file untouched.
    let host = start_in(folder.path(), Arc::clone(&source), &[&bin]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let completed = until(
            &client,
            &mut numbers,
            whole,
            "the completion of the file the tool finished alone",
            Duration::from_secs(40),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 3_000_000);
        assert_eq!(completed.attention, None);
        assert_eq!(
            std::fs::read(&finished_output).unwrap(),
            fake_tool::file_of(3_000_000)
        );
        let runs = runs_of(&finished_output);
        assert_eq!(runs.len(), 2, "{runs:?}");
        assert!(runs[1].contains("--continue"), "{runs:?}");
        assert!(!downloads.join("finished.mp4.part").exists());
    });
    host.shutdown();
}

fn a_direct_link_is_transferred_by_the_engine_itself_and_handed_to_the_tool_once_where_the_source_refuses_it()
{
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    fake_tool::copy_as(&bin, "yt-dlp");
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let content = Content::new(912, 300_000);
    let file = FileResource::new(content);
    let server = TestServer::start(move |request| match request.path() {
        "/clip.mp4" => file.respond(request),
        "/page.mp4" => Reply::web_page(200, "sign in to watch"),
        "/refused.mp4" => Reply::new(403),
        _ => Reply::new(404),
    });
    let port = server
        .url("/")
        .rsplit(':')
        .next()
        .and_then(|rest| rest.trim_end_matches('/').parse::<u16>().ok())
        .unwrap();
    let fixture_for = |name: &str| {
        String::from_utf8_lossy(DIRECT_LINK)
            .replace("127.0.0.1:8080/clip.mp4", &format!("127.0.0.1:{port}/{name}"))
            .replace(
                "\"id\": \"clip\"",
                &format!("\"id\": \"{}\"", name.trim_end_matches(".mp4")),
            )
    };
    let host = ServiceHost::start(
        config_in(folder.path(), Arc::new(FakeSource::default()), &[&bin]).with_public_loopback(),
    )
    .unwrap();
    let client = host.connect();
    let mut numbers = Numbers(100);
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // The engine's own transfer: the file's address, the engine's connections, the file
        // whole with the server's bytes, the metadata on the row.
        std::fs::write(bin.join("probe.json"), fixture_for("clip.mp4")).unwrap();
        let address = format!("http://127.0.0.1:{port}/clip.mp4");
        let probed: MediaProbeResult =
            result_of(call(&client, numbers.next(), method::MEDIA_PROBE, probe(&address)).await);
        let item = probed.item.unwrap();
        assert_eq!(item.formats.len(), 1);
        assert_eq!(item.formats[0].transfer, TransferWay::Native);
        assert_eq!(item.formats[0].shape, FormatShape::File);
        let native: DownloadSummary = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_ENQUEUE,
                enqueue(&address, &downloads, json!({})),
            )
            .await,
        );
        assert!(
            native
                .media
                .as_ref()
                .is_some_and(|media| media.delegated.is_none())
        );
        assert_eq!(native.url, address);
        let completed = until(
            &client,
            &mut numbers,
            native.id,
            "the native transfer",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 300_000);
        assert!(
            completed
                .media
                .as_ref()
                .is_some_and(|media| media.delegated.is_none())
        );
        let name = completed.file_name.clone().unwrap();
        assert_eq!(
            std::fs::read(downloads.join(&name)).unwrap(),
            content.bytes(0..300_000)
        );
        assert!(
            runs_of(&downloads.join(&name)).is_empty(),
            "the tool was not started"
        );

        // The source answers a page in place of the file, or refuses the engine: the transfer
        // is handed to the tool, once, and the history says so.
        for (name, what) in [("page.mp4", "a page"), ("refused.mp4", "a refusal")] {
            std::fs::write(bin.join("probe.json"), fixture_for(name)).unwrap();
            let address = format!("http://127.0.0.1:{port}/{name}?bytes=120000&step=60000&ms=5");
            result_of::<MediaProbeResult>(
                call(&client, numbers.next(), method::MEDIA_PROBE, probe(&address)).await,
            );
            let handed: DownloadSummary = result_of(
                call(
                    &client,
                    numbers.next(),
                    method::MEDIA_ENQUEUE,
                    enqueue(
                        &address,
                        &downloads,
                        json!({ "file_name": format!("handed-{name}") }),
                    ),
                )
                .await,
            );
            assert!(
                handed
                    .media
                    .as_ref()
                    .is_some_and(|media| media.delegated.is_none()),
                "{what}"
            );
            let done = until(
                &client,
                &mut numbers,
                handed.id,
                what,
                Duration::from_secs(30),
                |row| row.state == DownloadState::Completed,
            )
            .await;
            assert!(
                done.media
                    .as_ref()
                    .is_some_and(|media| media.delegated == Some(true)),
                "{what}: {done:?}"
            );
            assert_eq!(done.downloaded_size, 120_000, "{what}");
            let output = downloads.join(format!("handed-{name}"));
            assert_eq!(
                std::fs::read(&output).unwrap(),
                fake_tool::file_of(120_000),
                "{what}"
            );
            let runs = runs_of(&output);
            assert_eq!(runs.len(), 1, "{what}: {runs:?}");
            assert!(runs[0].contains("--no-continue"), "{what}: {runs:?}");
            let history = history_of(&client, &mut numbers, handed.id).await;
            assert_eq!(
                history
                    .iter()
                    .filter(|(_, note)| *note == Some(NoteKind::HandedToTool))
                    .count(),
                1,
                "{what}: {history:?}"
            );
        }
        // The server saw the engine's requests and nothing of the tool's.
        let paths: Vec<String> = server
            .requests()
            .iter()
            .map(|request| request.path().to_owned())
            .collect();
        assert!(paths.iter().any(|path| path == "/clip.mp4"), "{paths:?}");
        assert!(
            paths.iter().any(|path| path.starts_with("/page.mp4")),
            "{paths:?}"
        );
        assert!(
            paths.iter().any(|path| path.starts_with("/refused.mp4")),
            "{paths:?}"
        );
    });
    host.shutdown();
}
