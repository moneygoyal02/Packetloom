//! The jobs of the media manager through the engine's front door (Phase 9, subphase 9B;
//! docs/phase-9-plan.md, sections 4.4, 4.5, 4.9 and 4.11): a pair of streams fetched as two
//! transfers of the stand-in yt-dlp and merged by the stand-in FFmpeg as a job of the line,
//! verified by the stand-in FFprobe; the job on the download's row and in `media.jobs.list`,
//! said under the topic `jobs`; what a pause, a stop, the engine's end, a failure of a stream
//! or of the merge, a missing FFmpeg and `media.job.cancel` do; and the sweep at a start. This
//! test program, copied under a tool's name, is the tool (`test_support::fake_tool`).

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ipc_protocol::{
    DownloadState, DownloadSummary, ErrorCode, EventEnvelope, JobKind, JobState, MediaJob, MediaJobsResult,
    MediaProbeResult, RequestEnvelope, ResponseEnvelope, event, method,
};
use media_manager::tools::{FetchError, FetchFuture, Fetched, Fetcher, OnProgress};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use storage::{JobEnd, NewJob};
use test_support::fake_tool;
use tokio::sync::mpsc;

const VIDEO: &[u8] = include_bytes!("../../media-manager/tests/fixtures/probe/video.json");

/// The pair of the fixture: the video stream 137 and the audio stream 140
/// (`requested_formats`), as the reader names it.
const PAIR: &str = "137+140";

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "a_pair_is_fetched_as_two_streams_and_merged_into_one_file_with_its_job_on_the_row",
            a_pair_is_fetched_as_two_streams_and_merged_into_one_file_with_its_job_on_the_row,
        ),
        (
            "a_stream_that_fails_keeps_the_other_and_a_start_fetches_the_rest_and_merges",
            a_stream_that_fails_keeps_the_other_and_a_start_fetches_the_rest_and_merges,
        ),
        (
            "a_merge_is_withdrawn_by_a_pause_and_a_stop_and_left_stopped_by_a_cancel_of_the_job",
            a_merge_is_withdrawn_by_a_pause_and_a_stop_and_left_stopped_by_a_cancel_of_the_job,
        ),
        (
            "without_ffmpeg_a_pair_is_refused_at_the_queue_and_a_merge_that_fails_is_tried_again_by_a_start",
            without_ffmpeg_a_pair_is_refused_at_the_queue_and_a_merge_that_fails_is_tried_again_by_a_start,
        ),
        (
            "the_engines_end_withdraws_a_merge_and_the_next_start_merges_and_sweeps_what_the_run_before_left",
            the_engines_end_withdraws_a_merge_and_the_next_start_merges_and_sweeps_what_the_run_before_left,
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

/// A fetcher that answers nothing: no tool is fetched in these checks.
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

/// The three stand-ins in `bin`, with the probe's fixture beside them and the job's script:
/// the path of the copy that is FFmpeg.
fn tools_in(bin: &Path, job_script: &str) -> std::path::PathBuf {
    fake_tool::copy_as(bin, "yt-dlp");
    fake_tool::copy_as(bin, "ffprobe");
    let ffmpeg = fake_tool::copy_as(bin, "ffmpeg");
    std::fs::write(bin.join("probe.json"), VIDEO).unwrap();
    std::fs::write(bin.join("job.txt"), job_script).unwrap();
    ffmpeg
}

/// Drives client futures on a small runtime of the test's own, separate from the engine's.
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

/// Probes `page` and queues its pair into `folder` under `name`: the download as queued.
async fn queue_the_pair(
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
    result_of(
        call(
            client,
            numbers.next(),
            method::MEDIA_ENQUEUE,
            json!({ "url": page, "folder": folder.display().to_string(), "format": PAIR, "file_name": name }),
        )
        .await,
    )
}

/// The row of download `id`, through `downloads.get`.
async fn row_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> DownloadSummary {
    let got: Value =
        result_of(call(client, numbers.next(), method::DOWNLOADS_GET, json!({ "id": id })).await);
    serde_json::from_value(got["download"].clone()).unwrap()
}

/// The reason the record gives for a failure of download `id`.
async fn error_detail_of(client: &InProcessClient, numbers: &mut Numbers, id: u64) -> String {
    let got: Value =
        result_of(call(client, numbers.next(), method::DOWNLOADS_GET, json!({ "id": id })).await);
    got["error_detail"].as_str().unwrap_or_default().to_owned()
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

async fn jobs_listed(client: &InProcessClient, numbers: &mut Numbers) -> Vec<MediaJob> {
    result_of::<MediaJobsResult>(call(client, numbers.next(), method::MEDIA_JOBS_LIST, Value::Null).await)
        .jobs
}

async fn a_word(client: &InProcessClient, numbers: &mut Numbers, method_name: &str, id: u64) {
    let answer = call(client, numbers.next(), method_name, json!({ "ids": [id] })).await;
    assert!(answer.ok, "{method_name}: {answer:?}");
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

/// The names of the files in `folder`, sorted, the stand-in's `.runs` left out.
fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| !name.ends_with(".runs"))
        .collect();
    names.sort();
    names
}

/// The jobs said under the topic so far, within a short wait for more.
async fn jobs_said(events: &mut mpsc::Receiver<EventEnvelope>) -> Vec<MediaJob> {
    let mut said = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_millis(300), events.recv()).await {
            Ok(Some(envelope)) if envelope.event == event::MEDIA_JOB_UPDATED => {
                said.push(serde_json::from_value(envelope.data).unwrap());
            }
            Ok(Some(_)) => {}
            _ => return said,
        }
    }
}

fn a_pair_is_fetched_as_two_streams_and_merged_into_one_file_with_its_job_on_the_row() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    tools_in(&bin, "steps=8\nms=250\n");
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut events = client.take_events().unwrap();
    let mut numbers = Numbers(100);
    // The two streams of different sizes: the record's bytes are the sum.
    let page = "https://media.example/watch?v=pair-1&bytes_137=600000&bytes_140=200000&step=50000&ms=15";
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
        let queued = queue_the_pair(&client, &mut numbers, page, &downloads, "walk.mp4").await;
        assert_eq!(
            queued.media.as_ref().and_then(|media| media.delegated),
            Some(true)
        );
        assert_eq!(queued.media.as_ref().and_then(|media| media.job), None);
        let output = downloads.join("walk.mp4");
        let video = downloads.join("walk.mp4.video");
        let audio = downloads.join("walk.mp4.audio");

        // Both streams whole: the download is `processing`, with its merge running, which the
        // row says and the list of the jobs says.
        let processing = until(
            &client,
            &mut numbers,
            queued.id,
            "the merge",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Processing,
        )
        .await;
        assert_eq!(processing.downloaded_size, 800_000);
        assert_eq!(processing.total_size, Some(800_000));
        assert!(video.is_file() && audio.is_file(), "{:?}", files_in(&downloads));
        let brief = until(
            &client,
            &mut numbers,
            queued.id,
            "the job on the row",
            Duration::from_secs(10),
            |row| {
                row.media
                    .as_ref()
                    .and_then(|media| media.job.as_ref())
                    .is_some_and(|job| job.state == JobState::Running)
            },
        )
        .await
        .media
        .unwrap()
        .job
        .unwrap();
        assert_eq!(brief.kind, JobKind::Merge);
        let listed = jobs_listed(&client, &mut numbers).await;
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(
            (listed[0].id, listed[0].download, listed[0].kind, listed[0].state),
            (brief.id, Some(queued.id), JobKind::Merge, JobState::Running)
        );
        assert_eq!(listed[0].output, None);

        // Merged: one file under the name, beginning as the stand-in's merge begins, of the
        // length of the longer stream; the streams are gone; the record is complete with the
        // merged file's size, its job completed on the row.
        let completed = until(
            &client,
            &mut numbers,
            queued.id,
            "the completion",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        let merged = std::fs::read(&output).unwrap();
        assert!(merged.starts_with(fake_tool::MERGED_MARK));
        assert_eq!(merged.len(), 600_000);
        assert_eq!(completed.downloaded_size, 600_000);
        assert_eq!(completed.file_name.as_deref(), Some("walk.mp4"));
        assert_eq!(files_in(&downloads), ["walk.mp4"]);
        let job = completed.media.unwrap().job.unwrap();
        assert_eq!(
            (job.kind, job.state, job.percent),
            (JobKind::Merge, JobState::Completed, Some(100))
        );
        // The tool was started once for each stream, each into its own file; the merge took
        // both with `-c copy`, the container of the codecs the stand-in reports (h264 and aac:
        // mp4, with the index moved to the front), and wrote to the part file first.
        let video_runs = runs_of(&video);
        let audio_runs = runs_of(&audio);
        assert_eq!(
            (video_runs.len(), audio_runs.len()),
            (1, 1),
            "{video_runs:?} {audio_runs:?}"
        );
        assert!(video_runs[0].contains("-f 137 "), "{video_runs:?}");
        assert!(audio_runs[0].contains("-f 140 "), "{audio_runs:?}");
        let merge_runs = runs_of(&downloads.join("walk.mp4.part"));
        assert_eq!(merge_runs.len(), 1, "{merge_runs:?}");
        for word in [
            "-c copy",
            "-map 0:v:0",
            "-map 1:a:0",
            "-movflags +faststart",
            "-f mp4",
            "-progress pipe:1",
        ] {
            assert!(merge_runs[0].contains(word), "{word}: {merge_runs:?}");
        }
        assert!(merge_runs[0].ends_with("walk.mp4.part"), "{merge_runs:?}");
        // The list keeps the job that ended, with the name of its output.
        let listed = jobs_listed(&client, &mut numbers).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].state, JobState::Completed);
        assert_eq!(listed[0].output.as_deref(), Some("walk.mp4"));
        assert!(listed[0].finished_at.is_some());
        // The topic said the job queued, running (with its progress), and completed.
        let said = jobs_said(&mut events).await;
        let states: Vec<JobState> = said.iter().map(|job| job.state).collect();
        assert_eq!(states.first(), Some(&JobState::Queued), "{states:?}");
        assert!(states.contains(&JobState::Running), "{states:?}");
        assert_eq!(states.last(), Some(&JobState::Completed), "{states:?}");
        assert!(
            said.iter()
                .any(|job| job.state == JobState::Running && job.percent.is_some_and(|percent| percent > 0)),
            "{said:?}"
        );
        assert!(said.iter().all(|job| job.id == listed[0].id), "{said:?}");
    });
    host.shutdown();
}

fn a_stream_that_fails_keeps_the_other_and_a_start_fetches_the_rest_and_merges() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    tools_in(&bin, "steps=2\nms=20\n");
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    // The audio stream fails half way, once.
    std::fs::write(downloads.join("clip.mp4.audio.fail"), "3").unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    // The audio stream takes its time, so that its states can be seen.
    let page = "https://media.example/watch?v=pair-2&bytes=400000&step=20000&ms=10&ms_140=60";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        let queued = queue_the_pair(&client, &mut numbers, page, &downloads, "clip.mp4").await;
        let failed = until(
            &client,
            &mut numbers,
            queued.id,
            "the failure of the second stream",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Failed,
        )
        .await;
        assert_eq!(failed.error, Some(ErrorCode::ToolFailed));
        let detail = error_detail_of(&client, &mut numbers, queued.id).await;
        assert!(detail.contains("code 3"), "{detail}");
        // The first stream is whole and kept, the second half way in its part file; no merge
        // was asked for.
        let video = downloads.join("clip.mp4.video");
        let audio_part = downloads.join("clip.mp4.audio.part");
        assert_eq!(std::fs::metadata(&video).unwrap().len(), 400_000);
        let held = std::fs::metadata(&audio_part).unwrap().len();
        assert!(held > 0 && held < 400_000, "{held}");
        assert_eq!(failed.downloaded_size, 400_000 + held);
        assert!(jobs_listed(&client, &mut numbers).await.is_empty());

        // A start: the whole stream is not fetched again, the other goes on from its part
        // file, and the download is `downloading` while it does (the audit of 9B found a
        // resumed pair left `connecting` where its first stream was whole already); then the
        // merge follows.
        a_word(&client, &mut numbers, method::DOWNLOADS_START, queued.id).await;
        let resumed = until(
            &client,
            &mut numbers,
            queued.id,
            "the resumed second stream",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Downloading && row.downloaded_size >= 400_000 + held,
        )
        .await;
        assert!(resumed.downloaded_size < 800_000, "{resumed:?}");
        let completed = until(
            &client,
            &mut numbers,
            queued.id,
            "the completion after the start",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 400_000);
        assert_eq!(runs_of(&video).len(), 1);
        let audio_runs = runs_of(&downloads.join("clip.mp4.audio"));
        assert_eq!(audio_runs.len(), 2, "{audio_runs:?}");
        assert!(audio_runs[1].contains("--continue"), "{audio_runs:?}");
        assert_eq!(files_in(&downloads), ["clip.mp4"]);
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].state, JobState::Completed);
    });
    host.shutdown();
}

fn a_merge_is_withdrawn_by_a_pause_and_a_stop_and_left_stopped_by_a_cancel_of_the_job() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    // A merge that takes its time: ten seconds, a step every quarter second.
    tools_in(&bin, "steps=40\nms=250\n");
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=pair-3&bytes=300000&step=30000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;

        // A pause in the middle of the merge: the job is cancelled, the streams are kept, and
        // a resume merges them again, in a new job.
        let paused_one = queue_the_pair(&client, &mut numbers, page, &downloads, "one.mp4").await;
        until(
            &client,
            &mut numbers,
            paused_one.id,
            "the merge",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Processing,
        )
        .await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        a_word(&client, &mut numbers, method::DOWNLOADS_PAUSE, paused_one.id).await;
        let paused = until(
            &client,
            &mut numbers,
            paused_one.id,
            "the pause",
            Duration::from_secs(10),
            |row| row.state == DownloadState::Paused,
        )
        .await;
        assert_eq!(paused.downloaded_size, 600_000);
        assert_eq!(files_in(&downloads), ["one.mp4.audio", "one.mp4.video"]);
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 1, "{jobs:?}");
        assert_eq!(jobs[0].state, JobState::Cancelled);
        let paused_row_job = paused.media.unwrap().job.unwrap();
        assert_eq!(paused_row_job.state, JobState::Cancelled);
        a_word(&client, &mut numbers, method::DOWNLOADS_RESUME, paused_one.id).await;
        let completed = until(
            &client,
            &mut numbers,
            paused_one.id,
            "the completion after the resume",
            Duration::from_secs(40),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 300_000);
        assert_eq!(files_in(&downloads), ["one.mp4"]);
        assert_eq!(runs_of(&downloads.join("one.mp4.video")).len(), 1);
        assert_eq!(runs_of(&downloads.join("one.mp4.audio")).len(), 1);
        assert_eq!(runs_of(&downloads.join("one.mp4.part")).len(), 2);
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 2, "{jobs:?}");
        assert_eq!(jobs[0].state, JobState::Completed);
        assert_eq!(jobs[1].state, JobState::Cancelled);

        // A stop in the middle of the merge: the job is cancelled, and nothing of the
        // download is left on the disk.
        let stopped_one = queue_the_pair(&client, &mut numbers, page, &downloads, "two.mp4").await;
        until(
            &client,
            &mut numbers,
            stopped_one.id,
            "the second merge",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Processing,
        )
        .await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        a_word(&client, &mut numbers, method::DOWNLOADS_STOP, stopped_one.id).await;
        let stopped = until(
            &client,
            &mut numbers,
            stopped_one.id,
            "the stop",
            Duration::from_secs(10),
            |row| row.state == DownloadState::Stopped,
        )
        .await;
        assert_eq!(stopped.downloaded_size, 0);
        assert_eq!(files_in(&downloads), ["one.mp4"]);
        assert_eq!(
            jobs_listed(&client, &mut numbers).await[0].state,
            JobState::Cancelled
        );

        // The job cancelled by the user: the download is stopped, with its streams kept, and
        // a start merges them again.
        let cancelled_one = queue_the_pair(&client, &mut numbers, page, &downloads, "three.mp4").await;
        let running = until(
            &client,
            &mut numbers,
            cancelled_one.id,
            "the third merge on the row",
            Duration::from_secs(30),
            |row| {
                row.media
                    .as_ref()
                    .and_then(|media| media.job.as_ref())
                    .is_some_and(|job| job.state == JobState::Running)
            },
        )
        .await;
        let job = running.media.unwrap().job.unwrap();
        let answered: MediaJob = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_JOB_CANCEL,
                json!({ "id": job.id }),
            )
            .await,
        );
        assert_eq!(answered.id, job.id);
        let stopped = until(
            &client,
            &mut numbers,
            cancelled_one.id,
            "the stop by the cancel",
            Duration::from_secs(10),
            |row| row.state == DownloadState::Stopped,
        )
        .await;
        assert_eq!(stopped.downloaded_size, 600_000);
        assert_eq!(
            files_in(&downloads),
            ["one.mp4", "three.mp4.audio", "three.mp4.video"]
        );
        // A cancel of a job that ended answers it as it stands.
        let again: MediaJob = result_of(
            call(
                &client,
                numbers.next(),
                method::MEDIA_JOB_CANCEL,
                json!({ "id": job.id }),
            )
            .await,
        );
        assert_eq!(again.state, JobState::Cancelled);
        a_word(&client, &mut numbers, method::DOWNLOADS_START, cancelled_one.id).await;
        until(
            &client,
            &mut numbers,
            cancelled_one.id,
            "the completion after the cancel",
            Duration::from_secs(40),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(files_in(&downloads), ["one.mp4", "three.mp4"]);
    });
    host.shutdown();
}

fn without_ffmpeg_a_pair_is_refused_at_the_queue_and_a_merge_that_fails_is_tried_again_by_a_start() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    let ffmpeg = tools_in(&bin, "steps=2\nms=20\nfail=1\n");
    let aside = bin.join("ffmpeg.aside");
    std::fs::rename(&ffmpeg, &aside).unwrap();
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=pair-4&bytes=100000&step=50000&ms=5";
    run(async {
        hello(&client).await;
        acknowledge(&client).await;
        result_of::<MediaProbeResult>(
            call(
                &client,
                numbers.next(),
                method::MEDIA_PROBE,
                json!({ "url": page }),
            )
            .await,
        );
        // Without FFmpeg, the pair is refused where it is queued; a single format is not.
        let refused = call(
            &client,
            numbers.next(),
            method::MEDIA_ENQUEUE,
            json!({ "url": page, "folder": downloads.display().to_string(), "format": PAIR }),
        )
        .await;
        let (code, message) = error_of(&refused);
        assert_eq!(code, ErrorCode::ToolMissing);
        assert!(message.contains("FFmpeg"), "{message}");
        // With FFmpeg there and FFprobe gone, the same: a merge is verified by FFprobe, and a
        // pair is not queued without it.
        std::fs::rename(&aside, &ffmpeg).unwrap();
        let ffprobe = bin.join(format!("ffprobe{}", std::env::consts::EXE_SUFFIX));
        let probe_aside = bin.join("ffprobe.aside");
        std::fs::rename(&ffprobe, &probe_aside).unwrap();
        let refused = call(
            &client,
            numbers.next(),
            method::MEDIA_ENQUEUE,
            json!({ "url": page, "folder": downloads.display().to_string(), "format": PAIR }),
        )
        .await;
        assert_eq!(error_of(&refused).0, ErrorCode::ToolMissing);
        std::fs::rename(&probe_aside, &ffprobe).unwrap();
        std::fs::rename(&ffmpeg, &aside).unwrap();
        let single = call(
            &client,
            numbers.next(),
            method::MEDIA_ENQUEUE,
            json!({ "url": page, "folder": downloads.display().to_string(), "format": "18", "file_name": "single.mp4" }),
        )
        .await;
        assert!(single.ok, "{single:?}");

        // With FFmpeg there, the pair is queued; a copy that fails the merge (the stand-in
        // ends with 1) fails the download, with the streams kept; and FFmpeg gone by the next
        // start, the merge fails as missing the tool, the streams kept still.
        std::fs::rename(&aside, &ffmpeg).unwrap();
        let queued = queue_the_pair(&client, &mut numbers, page, &downloads, "pair.mp4").await;
        let failed = until(
            &client,
            &mut numbers,
            queued.id,
            "the failure of the merge",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Failed,
        )
        .await;
        assert_eq!(failed.error, Some(ErrorCode::ToolFailed));
        let detail = error_detail_of(&client, &mut numbers, queued.id).await;
        assert!(detail.contains("could not be merged"), "{detail}");
        assert!(detail.contains("code 1"), "{detail}");
        assert!(downloads.join("pair.mp4.video").is_file() && downloads.join("pair.mp4.audio").is_file());
        assert!(!downloads.join("pair.mp4.part").exists());
        assert!(!downloads.join("pair.mp4").exists());
        let jobs = jobs_listed(&client, &mut numbers).await;
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].state, JobState::Failed);
        assert_eq!(
            jobs[0].error.as_ref().map(|error| error.code),
            Some(ErrorCode::ToolFailed)
        );
        let failed_job = failed.media.unwrap().job.unwrap();
        assert_eq!((failed_job.id, failed_job.state), (jobs[0].id, JobState::Failed));
        std::fs::rename(&ffmpeg, &aside).unwrap();
        a_word(&client, &mut numbers, method::DOWNLOADS_START, queued.id).await;
        let missing = until(
            &client,
            &mut numbers,
            queued.id,
            "the failure for the missing tool",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Failed && row.error == Some(ErrorCode::ToolMissing),
        )
        .await;
        assert_eq!(missing.downloaded_size, 200_000);
        assert!(downloads.join("pair.mp4.video").is_file() && downloads.join("pair.mp4.audio").is_file());
        // The streams were not fetched again.
        assert_eq!(runs_of(&downloads.join("pair.mp4.video")).len(), 1);
        assert_eq!(runs_of(&downloads.join("pair.mp4.audio")).len(), 1);

        // FFmpeg back and merging well: a start merges the kept streams.
        std::fs::rename(&aside, &ffmpeg).unwrap();
        std::fs::write(bin.join("job.txt"), "steps=2\nms=20\n").unwrap();
        a_word(&client, &mut numbers, method::DOWNLOADS_START, queued.id).await;
        let completed = until(
            &client,
            &mut numbers,
            queued.id,
            "the completion",
            Duration::from_secs(30),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 100_000);
        assert_eq!(runs_of(&downloads.join("pair.mp4.video")).len(), 1);
        assert!(!downloads.join("pair.mp4.video").exists());
        assert!(downloads.join("pair.mp4").is_file());
        // Removed with its file: nothing of it is left.
        assert!(
            call(
                &client,
                numbers.next(),
                method::DOWNLOADS_REMOVE,
                json!({ "ids": [queued.id], "delete_file": true })
            )
            .await
            .ok
        );
        assert!(!downloads.join("pair.mp4").exists());
    });
    host.shutdown();
}

fn the_engines_end_withdraws_a_merge_and_the_next_start_merges_and_sweeps_what_the_run_before_left() {
    let folder = test_support::scratch_dir();
    let bin = folder.path().join("bin");
    tools_in(&bin, "steps=40\nms=250\n");
    let downloads = folder.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let database_file = paths_in(folder.path()).database_file();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    let mut numbers = Numbers(100);
    let page = "https://media.example/watch?v=pair-5&bytes=300000&step=30000&ms=5";
    let (id, job) = run(async {
        hello(&client).await;
        acknowledge(&client).await;
        let queued = queue_the_pair(&client, &mut numbers, page, &downloads, "late.mp4").await;
        let processing = until(
            &client,
            &mut numbers,
            queued.id,
            "the merge",
            Duration::from_secs(30),
            |row| {
                row.state == DownloadState::Processing
                    && row
                        .media
                        .as_ref()
                        .and_then(|media| media.job.as_ref())
                        .is_some_and(|job| job.state == JobState::Running)
            },
        )
        .await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        (queued.id, processing.media.unwrap().job.unwrap().id)
    });
    // The engine ends in order: the merge is withdrawn, its job cancelled and its part file
    // removed, the streams kept, the download queued again.
    host.shutdown();
    assert_eq!(files_in(&downloads), ["late.mp4.audio", "late.mp4.video"]);
    let database = storage::Database::open(&database_file).unwrap();
    let (row, job_row, left_running) = run(async {
        let row = database
            .download_rows(vec![i64::try_from(id).unwrap()])
            .await
            .unwrap()
            .pop()
            .flatten()
            .unwrap();
        let job_row = database.job(i64::try_from(job).unwrap()).await.unwrap().unwrap();
        // A job the run before left running, as a crash leaves one: its record says so, and
        // its temporary file is on the disk.
        let temp = downloads.join("crashed.mkv.part");
        std::fs::write(&temp, b"half a file").unwrap();
        let left = database
            .add_job(NewJob {
                download_id: None,
                kind: JobKind::Remux,
                input_paths: "[]".to_owned(),
                output_path: Some(downloads.join("crashed.mkv").to_string_lossy().into_owned()),
                temp_path: Some(temp.to_string_lossy().into_owned()),
                options: "{}".to_owned(),
                created_at: 1_000,
            })
            .await
            .unwrap();
        assert!(database.start_job(left.id, None).await.unwrap());
        // And one that ended long ago stays as it ended.
        let ended = database
            .add_job(NewJob {
                download_id: None,
                kind: JobKind::Convert,
                input_paths: "[]".to_owned(),
                output_path: None,
                temp_path: None,
                options: "{}".to_owned(),
                created_at: 900,
            })
            .await
            .unwrap();
        database
            .end_job(
                ended.id,
                JobEnd {
                    status: JobState::Cancelled,
                    output_path: None,
                    error_code: None,
                    error_detail: None,
                    finished_at: 950,
                },
            )
            .await
            .unwrap();
        (row, job_row, left.id)
    });
    database.close();
    assert_eq!(row.status, DownloadState::Queued);
    assert!(
        row.part_path
            .as_deref()
            .is_some_and(|path| path.ends_with("late.mp4.part"))
    );
    assert_eq!(job_row.status, JobState::Cancelled);

    // The next start sweeps the job the run before left, and takes the queued download up:
    // the streams are not fetched again, and the merge runs to its end.
    std::fs::write(bin.join("job.txt"), "steps=2\nms=20\n").unwrap();
    let host = start_in(folder.path(), &[&bin]);
    let client = host.connect();
    run(async {
        hello(&client).await;
        let completed = until(
            &client,
            &mut numbers,
            id,
            "the completion after the restart",
            Duration::from_secs(40),
            |row| row.state == DownloadState::Completed,
        )
        .await;
        assert_eq!(completed.downloaded_size, 300_000);
        assert_eq!(files_in(&downloads), ["late.mp4"]);
        assert_eq!(runs_of(&downloads.join("late.mp4.video")).len(), 1);
        assert_eq!(runs_of(&downloads.join("late.mp4.audio")).len(), 1);
        let jobs = jobs_listed(&client, &mut numbers).await;
        let swept = jobs
            .iter()
            .find(|job| job.id == u64::try_from(left_running).unwrap())
            .unwrap();
        assert_eq!(swept.state, JobState::Failed);
        let error = swept.error.as_ref().unwrap();
        assert_eq!(error.code, ErrorCode::Internal);
        assert_eq!(error.message, "the engine ended while the job ran");
        assert!(
            jobs.iter()
                .any(|job| job.kind == JobKind::Convert && job.state == JobState::Cancelled)
        );
        let states: Vec<(JobKind, JobState)> = jobs.iter().map(|job| (job.kind, job.state)).collect();
        assert!(
            states.contains(&(JobKind::Merge, JobState::Completed))
                && states.contains(&(JobKind::Merge, JobState::Cancelled)),
            "{states:?}"
        );
    });
    host.shutdown();
}
