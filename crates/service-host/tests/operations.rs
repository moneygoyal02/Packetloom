//! The operations of the user through the engine's front door (Phase 9, subphase 9C;
//! docs/phase-9-plan.md, sections 4.6, 4.9 and 4.11): `media.operations` on a completed
//! download, read from what the stand-in FFprobe says of the file and what the stand-in
//! FFmpeg lists and passes; `media.convert` for a remux, the extraction of the sound, a
//! conversion of the sound and of the picture, and a split by chapter, each a job of the line
//! run by the stand-in, with its name, its progress and its end on the row and under the
//! topic; `job_active`, `job_input_missing`, `no_chapters` and `tool_missing`; and the
//! thumbnail the service takes from a file whose source named no picture. This test program,
//! copied under a tool's name, is the tool (`test_support::fake_tool`).

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ipc_protocol::{
    DownloadState, DownloadSummary, ErrorCode, JobKind, JobState, MediaJob, MediaJobsResult, MediaOperations,
    MediaProbeResult, RequestEnvelope, ResponseEnvelope, SnapshotsRestoreResult, SnapshotsResult, Thumbnail,
    ThumbnailKind, event, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::fake_tool;

const VIDEO: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/video.json");

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "what_a_file_allows_is_offered_with_the_names_of_the_outputs_and_refused_where_it_cannot_be",
            what_a_file_allows_is_offered_with_the_names_of_the_outputs_and_refused_where_it_cannot_be,
        ),
        (
            "a_remux_an_extraction_and_the_conversions_run_as_jobs_one_a_download_at_a_time",
            a_remux_an_extraction_and_the_conversions_run_as_jobs_one_a_download_at_a_time,
        ),
        (
            "a_split_writes_one_file_a_chapter_into_a_folder_and_a_cancel_keeps_the_chapters_whole",
            a_split_writes_one_file_a_chapter_into_a_folder_and_a_cancel_keeps_the_chapters_whole,
        ),
        (
            "a_thumbnail_is_taken_from_the_file_of_a_download_whose_source_named_no_picture",
            a_thumbnail_is_taken_from_the_file_of_a_download_whose_source_named_no_picture,
        ),
        (
            "two_conversions_asked_at_once_for_one_download_queue_one_and_refuse_the_other",
            two_conversions_asked_at_once_for_one_download_queue_one_and_refuse_the_other,
        ),
        (
            "a_cancelled_conversion_leaves_no_temporary_file_and_the_source_as_it_was",
            a_cancelled_conversion_leaves_no_temporary_file_and_the_source_as_it_was,
        ),
        (
            "a_snapshot_is_not_put_back_while_a_job_is_at_work_and_the_word_taken_back_is_never_refused",
            a_snapshot_is_not_put_back_while_a_job_is_at_work_and_the_word_taken_back_is_never_refused,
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

#[derive(Default)]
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

/// The fixture of the probe with three chapters, and without the picture of the source where
/// `without_thumbnail`.
fn fixture(without_thumbnail: bool) -> Vec<u8> {
    let mut document: Value = serde_json::from_slice(VIDEO).unwrap();
    document["chapters"] = json!([
        { "title": "Intro: the <start>", "start_time": 0.0, "end_time": 4.0 },
        { "title": "Middle", "start_time": 4.0, "end_time": 8.0 },
        { "title": "End", "start_time": 8.0 }
    ]);
    if without_thumbnail {
        let object = document.as_object_mut().unwrap();
        object.remove("thumbnail");
        object.remove("thumbnails");
    }
    serde_json::to_vec(&document).unwrap()
}

/// The three stand-ins in `bin`, with the probe's fixture beside them and the job's script:
/// the path of the copy that is FFmpeg.
fn tools_in(bin: &Path, job_script: &str, without_thumbnail: bool) -> std::path::PathBuf {
    fake_tool::copy_as(bin, "yt-dlp");
    fake_tool::copy_as(bin, "ffprobe");
    let ffmpeg = fake_tool::copy_as(bin, "ffmpeg");
    std::fs::write(bin.join("probe.json"), fixture(without_thumbnail)).unwrap();
    std::fs::write(bin.join("job.txt"), job_script).unwrap();
    ffmpeg
}

fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(future)
}

struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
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

async fn row_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> DownloadSummary {
    let got: Value =
        result_of(call(client, numbers.next(), method::DOWNLOADS_GET, json!({ "id": id })).await);
    serde_json::from_value(got["download"].clone()).unwrap()
}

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

/// Probes `page`, queues its best file into `folder` under `name`, and waits for the
/// completion: the download as completed.
async fn a_completed_download(
    client: &InProcessClient,
    numbers: &mut Numbers,
    page: &str,
    folder: &Path,
    name: &str,
) -> DownloadSummary {
    result_of::<MediaProbeResult>(
        call(
            client,
            numbers.next(),
            method::MEDIA_PROBE,
            json!({ "url": page }),
        )
        .await,
    );
    let queued: DownloadSummary = result_of(
        call(
            client,
            numbers.next(),
            method::MEDIA_ENQUEUE,
            json!({ "url": page, "folder": folder.display().to_string(), "file_name": name }),
        )
        .await,
    );
    until(
        client,
        numbers,
        queued.id,
        "the download",
        Duration::from_secs(30),
        |row| row.state == DownloadState::Completed,
    )
    .await
}

async fn operations_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> ResponseEnvelope {
    call(
        client,
        numbers.next(),
        method::MEDIA_OPERATIONS,
        json!({ "download": id }),
    )
    .await
}

async fn convert(client: &InProcessClient, numbers: &mut Numbers, params: Value) -> ResponseEnvelope {
    call(client, numbers.next(), method::MEDIA_CONVERT, params).await
}

async fn jobs_listed(client: &InProcessClient, numbers: &mut Numbers) -> Vec<MediaJob> {
    result_of::<MediaJobsResult>(call(client, numbers.next(), method::MEDIA_JOBS_LIST, Value::Null).await)
        .jobs
}

/// Waits until job `id` is in `state` on the list, within `patience`.
async fn job_until(client: &InProcessClient, numbers: &mut Numbers, id: u64, state: JobState) -> MediaJob {
    let began = Instant::now();
    loop {
        let jobs = jobs_listed(client, numbers).await;
        if let Some(job) = jobs.iter().find(|job| job.id == id && job.state == state) {
            return job.clone();
        }
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "job {id} did not reach {state} within 30 s: {jobs:?}"
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

fn runs_of(output: &Path) -> Vec<String> {
    let mut runs = output.as_os_str().to_os_string();
    runs.push(".runs");
    std::fs::read_to_string(runs)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".runs"))
        .collect();
    names.sort();
    names
}

fn what_a_file_allows_is_offered_with_the_names_of_the_outputs_and_refused_where_it_cannot_be() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let ffmpeg = tools_in(&bin, "steps=2\nms=20\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-1&bytes=300000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // Nothing is offered for a download that is not on record, or not completed.
        assert_eq!(
            error_of(&operations_of(&client, &mut numbers, 999).await).0,
            ErrorCode::NotFound
        );
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        // The stand-in's FFprobe reads the file as H.264 and AAC in MP4, its FFmpeg lists the
        // four encoders of the sound and OpenH264, which passes the probe (the hardware's
        // encoders are not listed by the stand-in's usual list): a remux to `mkv` alone, the
        // sound into `m4a`, the four codecs, H.264 by OpenH264, and the three chapters.
        let offered: MediaOperations = result_of(operations_of(&client, &mut numbers, film.id).await);
        assert_eq!(
            offered
                .remux
                .iter()
                .map(|offer| (offer.container, offer.name.clone()))
                .collect::<Vec<_>>(),
            [(ipc_protocol::Container::Mkv, "film.mkv".to_owned())]
        );
        assert_eq!(
            offered.extract_audio.as_ref().map(|offer| offer.name.as_str()),
            Some("film.m4a")
        );
        assert_eq!(offered.audio.len(), 4, "{:?}", offered.audio);
        assert_eq!(offered.audio[0].name, "film.m4a");
        assert_eq!(offered.audio[3].name, "film.flac");
        assert_eq!(
            offered
                .video
                .as_ref()
                .map(|offer| (offer.encoder.as_str(), offer.name.as_str())),
            Some(("libopenh264", "film (h264).mp4"))
        );
        assert_eq!(
            offered
                .split
                .as_ref()
                .map(|offer| (offer.chapters, offer.folder.as_str())),
            Some((3, "film"))
        );
        // The frame of the encoders' probe is gone after it.
        let temporary = paths_in(folder.path()).tools_dir().join("tmp");
        let frames: Vec<String> = std::fs::read_dir(&temporary)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| name.starts_with("frame-"))
                    .collect()
            })
            .unwrap_or_default();
        assert!(frames.is_empty(), "{frames:?}");

        // Refused: what the file does not allow.
        let (code, message) = error_of(
            &convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mp4" }),
            )
            .await,
        );
        assert_eq!(code, ErrorCode::OperationUnavailable, "{message}");
        let (code, _) = error_of(
            &convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "webm" }),
            )
            .await,
        );
        assert_eq!(code, ErrorCode::OperationUnavailable);
        let (code, message) = error_of(
            &convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv", "output_name": "film.mp4" }),
            )
            .await,
        );
        assert_eq!(code, ErrorCode::BadRequest, "{message}");
        // A name of the user's own that the file system would not take as it is: refused,
        // never altered in silence, and never a path (the audit of 9C, B1): a drive's prefix
        // (refused by the protocol, with any colon), a name the system reserves, a dot at
        // the end.
        for (wrong, said) in [
            ("C:film.mkv", "colon"),
            ("film:hidden.mkv", "colon"),
            ("NUL.mkv", "\"_NUL.mkv\" would be taken"),
            ("CON", "\"_CON\" would be taken"),
            ("film.mkv.", "dot or a space"),
            ("a/b.mkv", "separator"),
        ] {
            let (code, message) = error_of(
                &convert(
                    &client,
                    &mut numbers,
                    json!({ "download": film.id, "operation": "remux", "container": "mkv", "output_name": wrong }),
                )
                .await,
            );
            assert_eq!(code, ErrorCode::BadRequest, "{wrong:?}: {message}");
            assert!(message.contains(said), "{wrong:?}: {message}");
        }
        assert!(
            jobs_listed(&client, &mut numbers).await.is_empty(),
            "nothing was queued"
        );
        assert_eq!(files_in(&downloads), ["film.mp4"]);
        // A file without chapters on record has no split: a download of the same page whose
        // probe lists none.
        std::fs::write(bin.join("probe.json"), VIDEO).unwrap();
        let plain = a_completed_download(
            &client,
            &mut numbers,
            "https://media.example/watch?v=op-2&bytes=100000&step=50000&ms=5",
            &downloads,
            "plain.mp4",
        )
        .await;
        let offered: MediaOperations = result_of(operations_of(&client, &mut numbers, plain.id).await);
        assert_eq!(offered.split, None);
        let (code, _) = error_of(
            &convert(
                &client,
                &mut numbers,
                json!({ "download": plain.id, "operation": "split_chapters" }),
            )
            .await,
        );
        assert_eq!(code, ErrorCode::NoChapters);
        // The file gone from where the record says: `job_input_missing`.
        std::fs::remove_file(downloads.join("plain.mp4")).unwrap();
        assert_eq!(
            error_of(&operations_of(&client, &mut numbers, plain.id).await).0,
            ErrorCode::JobInputMissing
        );
        // Without FFmpeg: `tool_missing`.
        std::fs::rename(&ffmpeg, bin.join("ffmpeg.aside")).unwrap();
        let (code, message) = error_of(&operations_of(&client, &mut numbers, film.id).await);
        assert_eq!(code, ErrorCode::ToolMissing);
        assert!(message.contains("FFmpeg"), "{message}");
        assert_eq!(
            error_of(
                &convert(
                    &client,
                    &mut numbers,
                    json!({ "download": film.id, "operation": "extract_audio" })
                )
                .await
            )
            .0,
            ErrorCode::ToolMissing
        );
    });
    host.shutdown();
}

fn a_remux_an_extraction_and_the_conversions_run_as_jobs_one_a_download_at_a_time() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    // A job that takes a while: a step a quarter second, eight steps.
    tools_in(&bin, "steps=8\nms=250\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut events = client.take_events().unwrap();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-3&bytes=300000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        assert!(
            call(
                &client,
                numbers.next(),
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["jobs"] })
            )
            .await
            .ok
        );
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        // A remux: queued, on the row, run by the stand-in, the output named as offered, the
        // source untouched.
        let queued: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        assert_eq!(
            (queued.kind, queued.state, queued.download),
            (JobKind::Remux, JobState::Queued, Some(film.id))
        );
        // A second job of the same download while the first is queued or running: refused,
        // naming the job.
        let (code, message) = error_of(
            &convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "extract_audio" }),
            )
            .await,
        );
        assert_eq!(code, ErrorCode::JobActive);
        assert!(message.contains(&format!("job {}", queued.id)), "{message}");
        let running = until(
            &client,
            &mut numbers,
            film.id,
            "the remux on the row",
            Duration::from_secs(20),
            |row| {
                row.media
                    .as_ref()
                    .and_then(|media| media.job.as_ref())
                    .is_some_and(|job| job.id == queued.id && job.state == JobState::Running)
            },
        )
        .await;
        assert_eq!(
            running.state,
            DownloadState::Completed,
            "the download stays completed"
        );
        let done = job_until(&client, &mut numbers, queued.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film.mkv"));
        let remuxed = downloads.join("film.mkv");
        assert!(
            std::fs::read(&remuxed)
                .unwrap()
                .starts_with(fake_tool::MERGED_MARK)
        );
        assert_eq!(
            std::fs::metadata(downloads.join("film.mp4")).unwrap().len(),
            300_000
        );
        assert!(!downloads.join("film.mkv.part").exists());
        let runs = runs_of(&downloads.join("film.mkv.part"));
        assert_eq!(runs.len(), 1, "{runs:?}");
        for word in ["-map 0:v?", "-map 0:a?", "-c copy", "-f matroska"] {
            assert!(runs[0].contains(word), "{word}: {runs:?}");
        }
        assert!(!runs[0].contains("faststart"), "{runs:?}");
        let on_the_row = until(
            &client,
            &mut numbers,
            film.id,
            "the job on the row",
            Duration::from_secs(10),
            |row| {
                row.media
                    .as_ref()
                    .and_then(|media| media.job.as_ref())
                    .is_some_and(|job| job.state == JobState::Completed)
            },
        )
        .await;
        assert_eq!(on_the_row.media.unwrap().job.unwrap().percent, Some(100));

        // The extraction of the sound, then a conversion to FLAC and to H.264, each once the
        // one before ended; a name of the user's own is taken; a name that is taken by the
        // end is given the next free number.
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\n").unwrap();
        let extracted: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "extract_audio", "output_name": "film sound.m4a" }),
            )
            .await,
        );
        assert_eq!(extracted.kind, JobKind::Remux);
        let done = job_until(&client, &mut numbers, extracted.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film sound.m4a"));
        let runs = runs_of(&downloads.join("film sound.m4a.part"));
        assert!(
            runs[0].contains("-map 0:a:0 -vn -c:a copy") && runs[0].contains("-f ipod"),
            "{runs:?}"
        );
        std::fs::write(downloads.join("film.flac"), b"taken").unwrap();
        let flac: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "convert", "audio_codec": "flac" }),
            )
            .await,
        );
        assert_eq!(flac.kind, JobKind::Convert);
        let done = job_until(&client, &mut numbers, flac.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film (1).flac"));
        assert_eq!(std::fs::read(downloads.join("film.flac")).unwrap(), b"taken");
        let runs = runs_of(&downloads.join("film.flac.part"));
        assert!(
            runs[0].contains("-c:a flac") && !runs[0].contains("-b:a"),
            "{runs:?}"
        );
        let h264: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "convert", "video_codec": "h264", "quality": 29 }),
            )
            .await,
        );
        let done = job_until(&client, &mut numbers, h264.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film (h264).mp4"));
        let runs = runs_of(&downloads.join("film (h264).mp4.part"));
        // The stand-in's FFprobe says a picture of 800 kbit/s: at 29, half of that.
        assert!(
            runs[0].contains("-c:v libopenh264 -rc_mode quality -b:v 400000 -c:a copy -movflags +faststart"),
            "{runs:?}"
        );
        let opus: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "convert", "audio_codec": "opus", "quality": 96 }),
            )
            .await,
        );
        job_until(&client, &mut numbers, opus.id, JobState::Completed).await;
        let runs = runs_of(&downloads.join("film.opus.part"));
        assert!(
            runs[0].contains("-c:a libopus -b:a 96k -vbr on") && runs[0].contains("-f opus"),
            "{runs:?}"
        );
        let mut listed = files_in(&downloads);
        listed.retain(|name| !name.ends_with(".part"));
        assert_eq!(
            listed,
            [
                "film (1).flac",
                "film (h264).mp4",
                "film sound.m4a",
                "film.flac",
                "film.mkv",
                "film.mp4",
                "film.opus"
            ]
        );
        // The topic said every job: five completed, each queued and running before.
        let mut said: Vec<MediaJob> = Vec::new();
        while let Ok(Some(envelope)) = tokio::time::timeout(Duration::from_millis(300), events.recv()).await {
            if envelope.event == event::MEDIA_JOB_UPDATED {
                said.push(serde_json::from_value(envelope.data).unwrap());
            }
        }
        for id in [queued.id, extracted.id, flac.id, h264.id, opus.id] {
            let states: Vec<JobState> = said
                .iter()
                .filter(|job| job.id == id)
                .map(|job| job.state)
                .collect();
            assert_eq!(states.first(), Some(&JobState::Queued), "{id}: {states:?}");
            assert!(states.contains(&JobState::Running), "{id}: {states:?}");
            assert_eq!(states.last(), Some(&JobState::Completed), "{id}: {states:?}");
        }
        // The list: the five that ended, newest first, nothing queued or running.
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(
            jobs.iter().map(|job| job.id).collect::<Vec<_>>(),
            [opus.id, h264.id, flac.id, extracted.id, queued.id]
        );
    });
    host.shutdown();
}

fn a_split_writes_one_file_a_chapter_into_a_folder_and_a_cancel_keeps_the_chapters_whole() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    // A chapter takes two seconds.
    tools_in(&bin, "steps=8\nms=250\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-4&bytes=200000&step=50000&ms=5";
    let (cancelled, completed) = run(async {
        hello(&client).await;
        acknowledge(&client).await;
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        let split: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "split_chapters" }),
            )
            .await,
        );
        assert_eq!(split.kind, JobKind::Split);
        let chapters = downloads.join("film");
        // The first chapter whole: its file named, the second under way as `chapter.part`.
        let began = Instant::now();
        loop {
            if chapters.join("01 - Intro_ the _start_.mp4").is_file() {
                break;
            }
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "the first chapter was not written"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(
            chapters.join("chapter.part").is_file(),
            "{:?}",
            files_in(&chapters)
        );
        let answered: MediaJob = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_JOB_CANCEL,
                json!({ "id": split.id }),
            )
            .await,
        );
        assert_eq!(answered.id, split.id);
        job_until(&client, &mut numbers, split.id, JobState::Cancelled).await;
        assert_eq!(files_in(&chapters), ["01 - Intro_ the _start_.mp4"]);
        let runs = runs_of(&chapters.join("chapter.part"));
        assert!(
            runs[0].contains("-ss 0 -t 4 -i") && runs[0].contains("-c copy -avoid_negative_ts make_zero"),
            "{runs:?}"
        );
        assert!(runs[1].contains("-ss 4 -t 4 -i"), "{runs:?}");
        // Asked again, quickly: into the next free folder, every chapter whole, the last to
        // the end of the file.
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\n").unwrap();
        let again: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "split_chapters" }),
            )
            .await,
        );
        let done = job_until(&client, &mut numbers, again.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film (1)"));
        let second = downloads.join("film (1)");
        assert_eq!(
            files_in(&second),
            ["01 - Intro_ the _start_.mp4", "02 - Middle.mp4", "03 - End.mp4"]
        );
        let runs = runs_of(&second.join("chapter.part"));
        assert_eq!(runs.len(), 3, "{runs:?}");
        assert!(
            runs[2].contains("-ss 8 -i") && !runs[2].contains("-t "),
            "{runs:?}"
        );
        assert_eq!(done.percent, Some(100));
        // A split of a file without an ending goes into `<stem> (chapters)`, since the
        // folder cannot take the file's own name (the audit, M-b).
        let bare = a_completed_download(
            &client,
            &mut numbers,
            "https://media.example/watch?v=op-4b&bytes=100000&step=50000&ms=5",
            &downloads,
            "lecture",
        )
        .await;
        let offered: MediaOperations = result_of(operations_of(&client, &mut numbers, bare.id).await);
        assert_eq!(offered.split.unwrap().folder, "lecture (chapters)");
        let split_bare: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": bare.id, "operation": "split_chapters" }),
            )
            .await,
        );
        let done = job_until(&client, &mut numbers, split_bare.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("lecture (chapters)"));
        assert_eq!(files_in(&downloads.join("lecture (chapters)")).len(), 3);
        (split.id, again.id)
    });
    host.shutdown();
    // The record names the temporary file where the job wrote it: the folder of the second
    // split was settled when it was queued, so that a sweep after a crash removes
    // `film (1)/chapter.part` and not a `film/chapter.part` that was never there (the audit,
    // M-b). The database is read once the engine has let go of it.
    let database = storage::Database::open(&paths_in(folder.path()).database_file()).unwrap();
    let (first, second) = run(async {
        (
            database
                .job(i64::try_from(cancelled).unwrap())
                .await
                .unwrap()
                .unwrap(),
            database
                .job(i64::try_from(completed).unwrap())
                .await
                .unwrap()
                .unwrap(),
        )
    });
    let temp_of = |row: &storage::JobRow| -> (String, String) {
        let temp = std::path::PathBuf::from(row.temp_path.as_deref().unwrap());
        (
            temp.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            temp.file_name().unwrap().to_string_lossy().into_owned(),
        )
    };
    assert_eq!(temp_of(&first), ("film".to_owned(), "chapter.part".to_owned()));
    assert_eq!(
        temp_of(&second),
        ("film (1)".to_owned(), "chapter.part".to_owned())
    );
    assert_eq!(
        second
            .output_path
            .as_deref()
            .map(|path| std::path::Path::new(path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()),
        Some("film (1)".to_owned())
    );
    assert_eq!(second.status, JobState::Completed);
}

fn a_thumbnail_is_taken_from_the_file_of_a_download_whose_source_named_no_picture() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let ffmpeg = tools_in(&bin, "steps=2\nms=20\n", true);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut events = client.take_events().unwrap();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-5&bytes=100000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        assert!(
            call(
                &client,
                numbers.next(),
                method::EVENTS_SUBSCRIBE,
                json!({ "topics": ["jobs"] })
            )
            .await
            .ok
        );
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        // Asked without FFmpeg: nothing, and no job; the download is not counted as made, so
        // that FFmpeg fetched later in the run serves it (the audit of 9C, M-e).
        std::fs::rename(&ffmpeg, bin.join("ffmpeg.aside")).unwrap();
        let without = call(
            &client,
            numbers.next(),
            method::MEDIA_THUMBNAIL,
            json!({ "download": film.id }),
        )
        .await;
        let (code, message) = error_of(&without);
        assert_eq!(code, ErrorCode::NotFound);
        assert!(!message.contains("taken from the file"), "{message}");
        assert!(jobs_listed(&client, &mut numbers).await.is_empty());
        std::fs::rename(bin.join("ffmpeg.aside"), &ffmpeg).unwrap();
        // Asked for the first time with FFmpeg: not there yet, the job queued; asked again at
        // once: the same, and no second job.
        let first = call(
            &client,
            numbers.next(),
            method::MEDIA_THUMBNAIL,
            json!({ "download": film.id }),
        )
        .await;
        let (code, message) = error_of(&first);
        assert_eq!(code, ErrorCode::NotFound);
        assert!(message.contains("taken from the file"), "{message}");
        let second = call(
            &client,
            numbers.next(),
            method::MEDIA_THUMBNAIL,
            json!({ "download": film.id }),
        )
        .await;
        assert_eq!(error_of(&second).0, ErrorCode::NotFound);
        // The job ends: said under the topic, never on the row.
        let began = Instant::now();
        let completed = loop {
            let envelope = tokio::time::timeout(Duration::from_secs(10), events.recv())
                .await
                .expect("the job's end within ten seconds")
                .unwrap();
            if envelope.event == event::MEDIA_JOB_UPDATED {
                let job: MediaJob = serde_json::from_value(envelope.data).unwrap();
                assert_eq!((job.kind, job.download), (JobKind::Thumbnail, Some(film.id)));
                if job.state == JobState::Completed {
                    break job;
                }
                assert_ne!(job.state, JobState::Failed, "{job:?}");
            }
            assert!(began.elapsed() < Duration::from_secs(20));
        };
        assert!(completed.output.is_some());
        let row = row_of(&client, &mut numbers, film.id).await;
        assert_eq!(
            row.media.unwrap().job,
            None,
            "a thumbnail job is never the download's job"
        );
        // Asked again: the picture, a JPEG, from the cache; the list shows the one job.
        let picture: Thumbnail = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_THUMBNAIL,
                json!({ "download": film.id }),
            )
            .await,
        );
        assert_eq!(picture.kind, ThumbnailKind::Jpeg);
        assert!(picture.bytes.starts_with("/9j/"), "{}", &picture.bytes[..16]);
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].kind, JobKind::Thumbnail);
        // The run of the stand-in: a tenth of the way in, one frame, 320 wide, a JPEG.
        let cache = paths_in(folder.path()).thumbnails_dir();
        let runs: Vec<String> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ending| ending == "runs"))
            .flat_map(|path| {
                std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(runs.len(), 1, "{runs:?}");
        assert!(
            runs[0].contains("-ss 0 -i")
                && runs[0].contains("-frames:v 1 -vf scale=320:-2 -c:v mjpeg -q:v 4")
                && runs[0].contains("-f image2"),
            "{runs:?}"
        );
        // A conversion is not refused by the thumbnail job, which is not the download's: not
        // after it ended, and not while it runs (a second download, whose thumbnail the
        // stand-in takes two seconds over).
        let remux: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        job_until(&client, &mut numbers, remux.id, JobState::Completed).await;
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\npicture_ms=2000\n").unwrap();
        let second = a_completed_download(
            &client,
            &mut numbers,
            "https://media.example/watch?v=op-5b&bytes=100000&step=50000&ms=5",
            &downloads,
            "second.mp4",
        )
        .await;
        let asked = call(
            &client,
            numbers.next(),
            method::MEDIA_THUMBNAIL,
            json!({ "download": second.id }),
        )
        .await;
        assert_eq!(error_of(&asked).0, ErrorCode::NotFound);
        let beside: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": second.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        assert_eq!(beside.state, JobState::Queued);
        job_until(&client, &mut numbers, beside.id, JobState::Completed).await;
        let thumbnail_of_second = jobs_listed(&client, &mut numbers)
            .await
            .into_iter()
            .find(|job| job.kind == JobKind::Thumbnail && job.download == Some(second.id))
            .unwrap();
        job_until(&client, &mut numbers, thumbnail_of_second.id, JobState::Completed).await;
        // A picture larger than the cache admits (512 KiB) is refused by the job, counted as
        // every fetched picture is counted: the job fails, nothing is in the cache for it.
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\npicture_bytes=700000\n").unwrap();
        let large = a_completed_download(
            &client,
            &mut numbers,
            "https://media.example/watch?v=op-5c&bytes=100000&step=50000&ms=5",
            &downloads,
            "large.mp4",
        )
        .await;
        let asked = call(
            &client,
            numbers.next(),
            method::MEDIA_THUMBNAIL,
            json!({ "download": large.id }),
        )
        .await;
        assert_eq!(error_of(&asked).0, ErrorCode::NotFound);
        let thumbnail_of_large = jobs_listed(&client, &mut numbers)
            .await
            .into_iter()
            .find(|job| job.kind == JobKind::Thumbnail && job.download == Some(large.id))
            .unwrap();
        let failed = job_until(&client, &mut numbers, thumbnail_of_large.id, JobState::Failed).await;
        let error = failed.error.unwrap();
        assert_eq!(error.code, ErrorCode::ToolFailed);
        assert!(error.message.contains("more than the"), "{}", error.message);
        assert_eq!(
            error_of(
                &call(
                    &client,
                    numbers.next(),
                    method::MEDIA_THUMBNAIL,
                    json!({ "download": large.id })
                )
                .await
            )
            .0,
            ErrorCode::NotFound
        );
        let pictures: Vec<String> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !name.ends_with(".runs"))
            .collect();
        assert_eq!(pictures.len(), 2, "{pictures:?}");
        assert!(
            pictures.iter().all(|name| !name.ends_with(".part")),
            "{pictures:?}"
        );
    });
    host.shutdown();
}

/// Two requests for one download at once (the audit of 9C, M-a): both pass the service's
/// check of the record before either is on it, and the line, in its own task, queues the
/// first and refuses the second with `job_active` naming the first; the folder holds one
/// output, not one output and a numbered twin of it.
fn two_conversions_asked_at_once_for_one_download_queue_one_and_refuse_the_other() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    tools_in(&bin, "steps=4\nms=100\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-6&bytes=100000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        // Ten rounds, since the race is one of timing: in each, both are sent before either
        // is answered, and exactly one is queued.
        for round in 0..10 {
            let remux = json!({ "download": film.id, "operation": "remux", "container": "mkv" });
            let extract = json!({ "download": film.id, "operation": "extract_audio" });
            let (first, second) = (numbers.next(), numbers.next());
            let (one, other) = tokio::join!(
                call(&client, first, method::MEDIA_CONVERT, remux),
                call(&client, second, method::MEDIA_CONVERT, extract),
            );
            let (queued, refused) = match (one.ok, other.ok) {
                (true, false) => (one, other),
                (false, true) => (other, one),
                _ => panic!("round {round}: one is queued and one refused, not {one:?} and {other:?}"),
            };
            let queued: MediaJob = result_of(queued);
            let (code, message) = error_of(&refused);
            assert_eq!(code, ErrorCode::JobActive, "round {round}: {message}");
            assert!(
                message.contains(&format!("job {}", queued.id)),
                "round {round}: {message}"
            );
            job_until(&client, &mut numbers, queued.id, JobState::Completed).await;
        }
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 10, "{jobs:?}");
        assert!(
            jobs.iter().all(|job| job.state == JobState::Completed),
            "{jobs:?}"
        );
        // Each round wrote one output: ten files beside the source, and no `.part`.
        let mut names = files_in(&downloads);
        names.retain(|name| !name.ends_with(".part"));
        assert_eq!(names.len(), 11, "{names:?}");
    });
    host.shutdown();
}

/// A conversion cancelled while it runs (section 4.9; the mistakes of 9D found no test of a
/// job of one run cancelled, only of a split and of a merge): the job is `cancelled`, the
/// temporary file is gone, no output is there, and the source is as it was; a conversion
/// asked for after it runs to its end under the same name.
/// A snapshot is not put back while a job of the media manager is at work (Phase 11, subphase
/// 11D; docs/roadmap.md, D165, point 1, the owner's call): a remux of a completed download,
/// which has no place in the engine, is a job alone, and the word is refused naming the job;
/// taking the word back is never refused; and once the job is cancelled the word is taken.
fn a_snapshot_is_not_put_back_while_a_job_is_at_work_and_the_word_taken_back_is_never_refused() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    // A job of ten seconds, a step a quarter second.
    tools_in(&bin, "steps=40\nms=250\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-9&bytes=200000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        // The start makes a snapshot a moment after it: the one the word names.
        let began = Instant::now();
        let snapshot = loop {
            let listed: SnapshotsResult =
                result_of(call(&client, numbers.next(), method::SNAPSHOTS_LIST, Value::Null).await);
            if let Some(first) = listed.snapshots.first() {
                break first.clone();
            }
            assert!(began.elapsed() < Duration::from_secs(20), "no snapshot was made");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        let word = json!({ "name": snapshot.name, "of_the_database_moved_aside": false });
        let withdrawal = json!({ "of_the_database_moved_aside": false });

        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        let remux: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        job_until(&client, &mut numbers, remux.id, JobState::Running).await;
        // The download is complete and has no place in the engine: the job alone is at work.
        assert_eq!(
            row_of(&client, &mut numbers, film.id).await.state,
            DownloadState::Completed
        );
        let refused = call(&client, numbers.next(), method::SNAPSHOTS_RESTORE, word.clone()).await;
        let (code, message) = error_of(&refused);
        assert_eq!(code, ErrorCode::Conflict, "{message}");
        assert!(
            message.starts_with("1 job(s) of the media manager are at work"),
            "{message}"
        );
        let listed: SnapshotsResult =
            result_of(call(&client, numbers.next(), method::SNAPSHOTS_LIST, Value::Null).await);
        assert_eq!(listed.restore_at_next_start, None);
        // Taking the word back is never refused, at work or not.
        let withdrawn: SnapshotsRestoreResult = result_of(
            call(
                &client,
                numbers.next(),
                method::SNAPSHOTS_RESTORE,
                withdrawal.clone(),
            )
            .await,
        );
        assert_eq!(withdrawn.restore_at_next_start, None);

        // Cancelled, the job is at work no more, and the word is taken.
        let _: MediaJob = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_JOB_CANCEL,
                json!({ "id": remux.id }),
            )
            .await,
        );
        job_until(&client, &mut numbers, remux.id, JobState::Cancelled).await;
        let began = Instant::now();
        let asked = loop {
            let answer = call(&client, numbers.next(), method::SNAPSHOTS_RESTORE, word.clone()).await;
            if answer.ok {
                break result_of::<SnapshotsRestoreResult>(answer);
            }
            // The job's end is told the service a moment after the list says it.
            let (code, message) = error_of(&answer);
            assert_eq!(code, ErrorCode::Conflict, "{message}");
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the word was still refused after the job's end: {message}"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        };
        assert_eq!(
            asked.restore_at_next_start.map(|entry| entry.name),
            Some(snapshot.name.clone())
        );
        let withdrawn: SnapshotsRestoreResult =
            result_of(call(&client, numbers.next(), method::SNAPSHOTS_RESTORE, withdrawal).await);
        assert_eq!(withdrawn.restore_at_next_start, None);
    });
    host.shutdown();
}

fn a_cancelled_conversion_leaves_no_temporary_file_and_the_source_as_it_was() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    // A job of ten seconds, a step a quarter second.
    tools_in(&bin, "steps=40\nms=250\n", false);
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=op-7&bytes=200000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        let film = a_completed_download(&client, &mut numbers, page, &downloads, "film.mp4").await;
        let remux: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        job_until(&client, &mut numbers, remux.id, JobState::Running).await;
        let temp = downloads.join("film.mkv.part");
        let began = Instant::now();
        while !temp.is_file() {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the job did not begin to write"
            );
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
        let answered: MediaJob = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_JOB_CANCEL,
                json!({ "id": remux.id }),
            )
            .await,
        );
        assert_eq!(answered.id, remux.id);
        job_until(&client, &mut numbers, remux.id, JobState::Cancelled).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!temp.exists(), "{:?}", files_in(&downloads));
        assert!(!downloads.join("film.mkv").exists(), "{:?}", files_in(&downloads));
        assert_eq!(
            std::fs::metadata(downloads.join("film.mp4")).unwrap().len(),
            200_000
        );
        let on_the_row = row_of(&client, &mut numbers, film.id).await;
        assert_eq!(on_the_row.state, DownloadState::Completed);
        assert_eq!(
            on_the_row.media.unwrap().job.map(|job| job.state),
            Some(JobState::Cancelled)
        );
        // Asked again: the same name, and the job runs to its end.
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\n").unwrap();
        let again: MediaJob = result_of(
            convert(
                &client,
                &mut numbers,
                json!({ "download": film.id, "operation": "remux", "container": "mkv" }),
            )
            .await,
        );
        let done = job_until(&client, &mut numbers, again.id, JobState::Completed).await;
        assert_eq!(done.output.as_deref(), Some("film.mkv"));
        assert!(!temp.exists());
    });
    host.shutdown();
}
