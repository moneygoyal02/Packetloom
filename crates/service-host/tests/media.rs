//! The media manager's probe and thumbnails through the engine's front door (Phase 8, subphase
//! 8D; docs/phase-8-plan.md, section 4.7): `media.probe` gated by the acknowledgement, the
//! address and the tool, answered through the stand-in for yt-dlp with a fixture beside it;
//! `media.thumbnail` of a download on record, fetched once through a fetcher of the test's own
//! into the cache; and `media` in the rows of the lists. This test program, copied under a
//! tool's name, is the tool (`test_support::fake_tool`), so its `main` is its own.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use ipc_protocol::{
    DownloadSummary, ErrorCode, FormatShape, MediaKind, MediaProbeResult, ProbeKind, RequestEnvelope,
    ResponseEnvelope, Thumbnail, ThumbnailKind, TransferWay, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::fake_tool;

const VIDEO: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/video.json");
const PLAYLIST: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/playlist.json");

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
            "the_rows_say_what_is_on_record_of_the_media_and_a_thumbnail_is_fetched_once_into_the_cache",
            the_rows_say_what_is_on_record_of_the_media_and_a_thumbnail_is_fetched_once_into_the_cache,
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
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    config.tool_fetcher = Some(source);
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
        assert_eq!(item.formats[0].note.as_deref(), Some("needs FFmpeg: Phase 9"));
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
        // The tool prints more than a probe may: ended, and said so.
        let mut too_much = Vec::from(&b"{\"_type\":\"video\",\"title\":\""[..]);
        too_much.resize(5 * 1024 * 1024, b'x');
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
