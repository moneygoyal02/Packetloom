//! A delegated transfer at work (Phase 8, subphase 8E; docs/phase-8-plan.md, section 4.8): a
//! download whose `source_kind` is `media_delegated` is run by yt-dlp through the wrapper, not
//! by the engine's connections, and the service follows it as it follows a download of the
//! engine: it holds a place of its queue, its numbers are read at the rate of the mode, its
//! states are written to its record, and its end is reported where every end is heard.
//!
//! - **The tool** is found when the download is given its place; without one the download
//!   fails with `tool_missing`, and a start by the user, once the tool is there, takes it up.
//! - **The file** is `<folder>/<name>` as the record names it, decided under the download's
//!   policy for a file of the same name the first time it starts (as the engine decides it:
//!   asked, skipped, overwritten, or the next free number); the tool writes `<name>.part`
//!   beside it, which the record names as the partial file, and names the file when it is
//!   whole. The record's bytes follow the tool's progress, checkpointed as the engine's are.
//! - **Pause, stop and the engine's end** end the process by force and wait for it: a pause
//!   keeps the part file for `--continue`, a stop removes it with the tool's other files
//!   beside it, and the end of the engine leaves the download queued, taken up again at the
//!   next start with `--continue`. A queue that is stopped does the same as the engine's end.
//! - **The limit** the tool is given is the smallest of the download's own, its queue's and
//!   the whole's, at the start; when any of them changes, the tool is ended and started again
//!   with the new one, which `--continue` makes a pause and a resume the user does not see.
//! - **The budgets**: a delegated transfer counts as one download at work, like any other,
//!   and as one connection of the engine's budget while the tool runs.
//! - **The proxy** of the settings is given to the tool without its sign-in; one with a
//!   sign-in refuses the transfer with `proxy_needs_sign_in` (Decision M). The system's
//!   setting is followed under `System` and not asked under `Direct`, as for a probe.
//! - **A pair** (Phase 9, subphase 9B; docs/phase-9-plan.md, section 4.5): a format named
//!   `<video>+<audio>` is two streams, fetched one after the other as two transfers of the
//!   tool into `<name>.video` and `<name>.audio` beside the file (each written as a `.part`
//!   of its own and named when whole; a stream that is whole is kept over a pause, a stop
//!   of the queue, the engine's end or a failure of the other, and not fetched again), then
//!   merged by FFmpeg as a job of the line ([`super::jobs`]) while the download is
//!   `processing`: the container by the codecs FFprobe reports of the two, the merged file
//!   verified and given its name by the job, the two streams removed after that. A merge that
//!   fails leaves the download `failed` with the two streams kept, and a start merges them
//!   again (after FFmpeg is fetched or named, where that was the reason); a pause, a stop of
//!   the queue or the engine's end withdraws the merge and keeps the streams; a stop of the
//!   download removes them; a cancel of the job by `media.job.cancel` leaves the download
//!   `stopped` with the streams kept.
//!
//! The row's integrity is `unverified`: the tool states no digest. The row's state text says
//! that the transfer is handled by yt-dlp (`MediaRow::delegated`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use download_engine::{
    AttentionKind, Completed, ConflictPolicy, DownloadState, ErrorCode, Failure, IntegrityLevel, Outcome,
    Progress, SharedLimit,
};
use ipc_protocol::{JsRuntime, JsRuntimeChoice, NoteKind, Tool};
use media_manager::jobs::{StreamType, container_of_pair};
use media_manager::media::{TransferEnd, TransferOrder, leftovers_of, transfer, transfer_run, with_suffix};
use media_manager::tools::{Inventory, SystemStarter, make_folders};
use storage::{Database, DownloadPatch, DownloadRow, Durability, Occasion};
use tokio::sync::{mpsc, watch};

use super::jobs::{Line, Merge, MergeEnd, code_of, stream_facts};
use super::{Ended, Faults, Tell, number};

/// What a delegated transfer is started with: the download as its record has it, the format
/// its metadata names, the tools, and what the service judged of its proxy.
pub(super) struct Start {
    pub(super) id: u64,
    pub(super) row: DownloadRow,
    /// The format, by the source's name, or a selector of the tool's own; or the pair.
    pub(super) wanted: Wanted,
    pub(super) inventory: Arc<Inventory>,
    pub(super) choice: JsRuntimeChoice,
    /// The proxy the tool is given, judged by the engine: none, one without a sign-in, or the
    /// refusal.
    pub(super) proxy: Result<Option<String>, Failure>,
    /// The limit of the download's queue, shared with every download of it.
    pub(super) queue_limit: Option<SharedLimit>,
    /// The limit in force for everything.
    pub(super) whole_limit: Option<u64>,
    pub(super) database: Arc<Database>,
    pub(super) faults: Faults,
    /// The engine, whose budget of connections the transfer takes one of while the tool runs.
    pub(super) engine: download_engine::Engine,
    /// The line of the jobs, which merges a pair.
    pub(super) jobs: Line,
}

/// What the transfer fetches: one format, or the two streams of a pair, which FFmpeg merges
/// after the transfer (Phase 9, subphase 9B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wanted {
    One(String),
    Pair { video: String, audio: String },
}

impl Wanted {
    /// The format as the metadata names it: a pair is `<video>+<audio>`, as the reader of a
    /// probe names one (`media-manager`, `reader.rs`); a name of yt-dlp's own holds no `+`,
    /// which is the tool's own sign for a merge, so the first `+` parts the two.
    pub(super) fn of(format: &str) -> Self {
        match format.split_once('+') {
            Some((video, audio)) if !video.is_empty() && !audio.is_empty() => Self::Pair {
                video: video.to_owned(),
                audio: audio.to_owned(),
            },
            _ => Self::One(format.to_owned()),
        }
    }
}

/// How often the numbers of a transfer are looked at for the record: the checkpoint of its
/// bytes is written where they changed, at most this often.
const CHECKPOINT_EVERY: Duration = Duration::from_secs(2);

/// How often the record is looked at between checkpoints, for the first bytes, which make the
/// download `downloading`.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Follows a delegated transfer to its end, and reports the end where the service hears every
/// end.
pub(super) async fn follow(
    start: Start,
    told: mpsc::UnboundedReceiver<Tell>,
    numbers: watch::Sender<Progress>,
    report_end: mpsc::UnboundedSender<Ended>,
) {
    let id = start.id;
    let outcome = Transfer::new(start).run(told, &numbers).await;
    let _ = report_end.send(Ended { id, outcome });
}

/// Why the tool was ended on command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reason {
    Pause,
    Stop,
    /// The engine ends, or the queue was stopped: the download is queued again.
    Requeue,
    /// A limit changed: the tool is started again with the new one.
    Limits,
}

/// How one run of the tool for one file ended.
enum StreamEnd {
    /// The tool ended with 0: the file it was to write is whole.
    Whole,
    /// The transfer was told to end; the bytes are checkpointed, and the record is written by
    /// whoever asked for the stream.
    Told(Reason),
    Failed {
        code: ErrorCode,
        detail: String,
    },
}

/// The two streams of a pair beside the output `clip.mp4`: `clip.mp4.video` and
/// `clip.mp4.audio`, each written by the tool as `<stream>.part` and named when whole.
struct Streams {
    video: PathBuf,
    audio: PathBuf,
}

impl Streams {
    fn of(output: &Path) -> Self {
        Self {
            video: with_suffix(output, ".video"),
            audio: with_suffix(output, ".audio"),
        }
    }

    /// Whether anything of either stream is on the disk: a transfer under way, or whole.
    fn any_is_there(&self) -> bool {
        [&self.video, &self.audio]
            .into_iter()
            .any(|stream| stream.is_file() || with_suffix(stream, ".part").exists())
    }
}

/// One file the tool is to fetch: the format, where it goes, whether it goes on from its
/// part file, and what the record counts already.
struct StreamOrder<'a> {
    format: &'a str,
    output: &'a Path,
    resume: bool,
    /// The bytes of the streams that are whole, under which this file's bytes count.
    before: u64,
    /// The count the record has at the start.
    held: u64,
}

/// The programs a transfer runs, found once at its start.
struct Tooling {
    yt_dlp: PathBuf,
    runtime: Option<(JsRuntime, PathBuf)>,
    proxy: Option<String>,
    tools_folder: PathBuf,
}

struct Transfer {
    id: u64,
    row: DownloadRow,
    wanted: Wanted,
    inventory: Arc<Inventory>,
    choice: JsRuntimeChoice,
    proxy: Result<Option<String>, Failure>,
    own_limit: Option<u64>,
    queue_limit: Option<SharedLimit>,
    whole_limit: Option<u64>,
    database: Arc<Database>,
    faults: Faults,
    engine: download_engine::Engine,
    jobs: Line,
    /// The name the record holds for the file, as this transfer last wrote it.
    named: String,
    /// Whether this run has written `downloading` to the record: once, at the first bytes
    /// the tool reports, whatever the record held before (a resume is `connecting` until
    /// then, as a download of the engine is), and not again for the second stream of a pair.
    said_downloading: bool,
}

impl Transfer {
    fn new(start: Start) -> Self {
        Self {
            id: start.id,
            own_limit: start.row.speed_limit,
            named: start.row.file_name.clone(),
            row: start.row,
            wanted: start.wanted,
            inventory: start.inventory,
            choice: start.choice,
            proxy: start.proxy,
            queue_limit: start.queue_limit,
            whole_limit: start.whole_limit,
            database: start.database,
            faults: start.faults,
            engine: start.engine,
            jobs: start.jobs,
            said_downloading: false,
        }
    }

    /// The smallest of the limits in force for the download.
    fn limit(&self) -> Option<u64> {
        [
            self.own_limit,
            self.queue_limit.as_ref().and_then(SharedLimit::rate),
            self.whole_limit,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Writes `patch` to the record, with the durability of a change of state.
    async fn write(&self, patch: DownloadPatch) {
        if let Err(error) = self
            .database
            .update_downloads(vec![(number(self.id), patch)], Durability::Full)
            .await
        {
            let _ = self.faults.internal("recording a delegated transfer", &error);
        }
    }

    /// The download has failed: on record, and as the outcome.
    async fn failed(&self, code: ErrorCode, detail: String) -> Outcome {
        let detail: String = detail
            .chars()
            .take(storage::text_limit("error_detail").unwrap_or(1024) / 4)
            .collect();
        tracing::warn!(download = self.id, %code, detail, "a delegated transfer failed");
        self.write(
            DownloadPatch::new()
                .status(DownloadState::Failed)
                .error(Some((code, &detail)))
                .attention(None),
        )
        .await;
        Outcome::Failed(Failure::new(code, detail))
    }

    /// The tool, the runtime where there is one, the proxy, and the tools folder made; or the
    /// outcome of the transfer, which failed without a tool.
    async fn tooling(&self) -> Result<Tooling, Box<Outcome>> {
        let Some(yt_dlp) = self.inventory.find(Tool::YtDlp, self.choice).await else {
            return Err(Box::new(self
                .failed(
                    ErrorCode::ToolMissing,
                    "yt-dlp is not installed: fetch it on the Media page, or name your own copy, and start the \
                     download again"
                        .to_owned(),
                )
                .await));
        };
        if yt_dlp.too_old {
            return Err(Box::new(self
                .failed(
                    ErrorCode::ToolMissing,
                    format!(
                        "the yt-dlp found is {}, older than the program needs: fetch the pinned release on the \
                         Media page",
                        yt_dlp.version
                    ),
                )
                .await));
        }
        let runtime = self
            .inventory
            .find(Tool::JsRuntime, self.choice)
            .await
            .filter(|found| !found.too_old)
            .and_then(|found| Some((found.runtime?, found.path)));
        let proxy = match self.proxy.clone() {
            Ok(proxy) => proxy,
            Err(failure) => return Err(Box::new(self.failed(failure.code, failure.detail).await)),
        };
        let tools_folder = self.inventory.folder().to_path_buf();
        if let Err(error) = make_folders(&tools_folder) {
            return Err(Box::new(
                self.failed(
                    ErrorCode::FsPermission,
                    format!("the tools folder could not be written: {error}"),
                )
                .await,
            ));
        }
        Ok(Tooling {
            yt_dlp: yt_dlp.path,
            runtime,
            proxy,
            tools_folder,
        })
    }

    async fn run(
        mut self,
        mut told: mpsc::UnboundedReceiver<Tell>,
        numbers: &watch::Sender<Progress>,
    ) -> Outcome {
        let tooling = match self.tooling().await {
            Ok(tooling) => tooling,
            Err(outcome) => return *outcome,
        };
        // One connection of the engine's budget, as the plan has it: where there is no room,
        // the transfer waits for it, holding its place, as a download of the engine waits for
        // its first permit. The hold is given back when this transfer ends.
        let _connection = match self.engine.hold_a_connection(&self.row.url).await {
            Ok(hold) => hold,
            Err(failure) => return self.failed(failure.code, failure.detail).await,
        };

        // The file, under the policy for a file of the same name, the first time; a download
        // whose part file is on record goes on with it under the name it has.
        let folder = PathBuf::from(&self.row.destination);
        if let Err(error) = std::fs::create_dir_all(&folder) {
            return self
                .failed(
                    ErrorCode::FsPermission,
                    format!("the folder of the download could not be made: {error}"),
                )
                .await;
        }
        let name = if self.row.file_name.is_empty() {
            "media".to_owned()
        } else {
            self.row.file_name.clone()
        };
        let is_a_pair = matches!(self.wanted, Wanted::Pair { .. });
        let (name, resume) = match self.row.part_path.as_deref() {
            Some(part) if Path::new(part).exists() => (name, true),
            // A pair whose streams are on the disk, under way or whole, goes on with them
            // (Phase 9, subphase 9B).
            Some(_) if is_a_pair && Streams::of(&folder.join(&name)).any_is_there() => (name, true),
            // The tool had the transfer, and the file it was to write is there, whole, under
            // the name the record holds: the tool finished it after the engine was gone (the
            // live check of 8H, round J by hand: ended by force, the engine cannot end the
            // tool, which lives until its next write to the engine fails, and a small file is
            // whole by then). The tool is started as for a resume: it finds the file, says it
            // has it already, touches nothing (`--no-overwrites`) and ends well.
            Some(_) if folder.join(&name).is_file() => (name, true),
            _ => match name_under_policy(&folder, &name, self.row.conflict_policy) {
                Ok(named) => (named, false),
                Err(Named::Ask(detail)) => {
                    self.write(
                        DownloadPatch::new()
                            .status(DownloadState::NeedsAttention)
                            .error(Some((ErrorCode::FsExists, &detail)))
                            .attention(Some(AttentionKind::FileExists)),
                    )
                    .await;
                    return Outcome::NeedsAttention {
                        kind: AttentionKind::FileExists,
                        failure: Failure::new(ErrorCode::FsExists, detail),
                    };
                }
                Err(Named::Skip(existing)) => {
                    // Nothing was fetched, by the user's own rule: the download is at rest.
                    self.write(
                        DownloadPatch::new()
                            .status(DownloadState::Stopped)
                            .error(None)
                            .attention(None),
                    )
                    .await;
                    return Outcome::Skipped { existing };
                }
                Err(Named::Failed(detail)) => return self.failed(ErrorCode::FsExists, detail).await,
            },
        };
        let output = folder.join(&name);
        let part = with_suffix(&output, ".part");
        let base_name = self
            .row
            .base_name
            .clone()
            .unwrap_or_else(|| self.row.file_name.clone());
        // Connecting: the tool is about to be started. The record learns the names first.
        let mut first = DownloadPatch::new()
            .status(DownloadState::Connecting)
            .error(None)
            .attention(None)
            .part_path(Some(&part.to_string_lossy()));
        if name != self.row.file_name {
            first = first.file_name(&name, &base_name);
            self.named = name.clone();
        }
        if resume {
            first = first.happened(Occasion::TakenUp {
                held: self.row.downloaded_size,
            });
        }
        self.write(first).await;

        match self.wanted.clone() {
            Wanted::One(format) => {
                let order = StreamOrder {
                    format: &format,
                    output: &output,
                    resume,
                    before: 0,
                    held: if resume { self.row.downloaded_size } else { 0 },
                };
                match self.stream(&tooling, &mut told, numbers, &order).await {
                    StreamEnd::Whole => self.completed(&output).await,
                    StreamEnd::Told(reason) => self.ended_by_word(reason, &output).await,
                    StreamEnd::Failed { code, detail } => self.failed(code, detail).await,
                }
            }
            Wanted::Pair { video, audio } => {
                self.pair(&tooling, &mut told, numbers, &video, &audio, &output)
                    .await
            }
        }
    }

    /// The two streams of a pair, one after the other, each passed over where it is whole on
    /// the disk and resumed where its part file is; then the merge.
    async fn pair(
        &mut self,
        tooling: &Tooling,
        told: &mut mpsc::UnboundedReceiver<Tell>,
        numbers: &watch::Sender<Progress>,
        video: &str,
        audio: &str,
        output: &Path,
    ) -> Outcome {
        let streams = Streams::of(output);
        // The bytes of the streams that are whole, under which the one under way counts its
        // own.
        let mut before: u64 = 0;
        for (format, file) in [(video, &streams.video), (audio, &streams.audio)] {
            if let Some(size) = size_of_file(file) {
                before = before.saturating_add(size);
                continue;
            }
            let resume = with_suffix(file, ".part").exists();
            let order = StreamOrder {
                format,
                output: file,
                resume,
                before,
                held: if resume {
                    self.row.downloaded_size.max(before)
                } else {
                    before
                },
            };
            match self.stream(tooling, told, numbers, &order).await {
                StreamEnd::Whole => match size_of_file(file) {
                    Some(size) => before = before.saturating_add(size),
                    None => {
                        return self
                            .failed(
                                ErrorCode::ToolFailed,
                                "yt-dlp ended well, and the stream it was to write is not there".to_owned(),
                            )
                            .await;
                    }
                },
                StreamEnd::Told(reason) => return self.ended_by_word(reason, output).await,
                StreamEnd::Failed { code, detail } => return self.failed(code, detail).await,
            }
        }
        self.merge(tooling, told, numbers, &streams, output, before).await
    }

    /// Both streams are whole: the download is `processing` while the line merges them. The
    /// container is decided from the codecs FFprobe reports, and the merged file may have
    /// another ending than the name the record holds, which `completed` then records.
    async fn merge(
        &mut self,
        tooling: &Tooling,
        told: &mut mpsc::UnboundedReceiver<Tell>,
        numbers: &watch::Sender<Progress>,
        streams: &Streams,
        output: &Path,
        bytes: u64,
    ) -> Outcome {
        let ffmpeg = self.inventory.find(Tool::Ffmpeg, self.choice).await;
        let ffprobe = self.inventory.find(Tool::Ffprobe, self.choice).await;
        let (ffmpeg, ffprobe) = match (ffmpeg, ffprobe) {
            (Some(ffmpeg), Some(ffprobe)) if !ffmpeg.too_old && !ffprobe.too_old => {
                (ffmpeg.path, ffprobe.path)
            }
            (Some(ffmpeg), _) if ffmpeg.too_old => {
                return self
                    .failed(
                        ErrorCode::ToolMissing,
                        format!(
                            "the FFmpeg found is {}, older than the program needs: fetch the pinned release on \
                             the Media page, and start the download again to merge its two streams, which are \
                             kept",
                            ffmpeg.version
                        ),
                    )
                    .await;
            }
            _ => {
                return self
                    .failed(
                        ErrorCode::ToolMissing,
                        "FFmpeg and FFprobe are needed to merge the two streams of this download, which are \
                         kept: fetch them on the Media page, or name your own copy, and start the download again"
                            .to_owned(),
                    )
                    .await;
            }
        };
        self.checkpoint(bytes, Some(bytes)).await;
        self.write(
            DownloadPatch::new()
                .status(DownloadState::Processing)
                .error(None)
                .attention(None),
        )
        .await;
        numbers.send_replace(Progress {
            state: DownloadState::Processing,
            bytes,
            total: Some(bytes),
            bytes_per_second: 0,
            connections: 0,
        });
        // What the two streams hold, for the container and the verification.
        let video_info = match stream_facts(&ffprobe, &tooling.tools_folder, &streams.video).await {
            Ok(info) => info,
            Err(why) => {
                return self
                    .failed(
                        ErrorCode::ToolFailed,
                        format!("the video stream could not be read by ffprobe: {why}"),
                    )
                    .await;
            }
        };
        let audio_info = match stream_facts(&ffprobe, &tooling.tools_folder, &streams.audio).await {
            Ok(info) => info,
            Err(why) => {
                return self
                    .failed(
                        ErrorCode::ToolFailed,
                        format!("the audio stream could not be read by ffprobe: {why}"),
                    )
                    .await;
            }
        };
        let (Some(video_codec), Some(audio_codec)) = (
            video_info
                .first(StreamType::Video)
                .map(|stream| stream.codec.clone()),
            audio_info
                .first(StreamType::Audio)
                .map(|stream| stream.codec.clone()),
        ) else {
            return self
                .failed(
                    ErrorCode::ToolFailed,
                    "the two streams are not a picture and a sound, as ffprobe reads them".to_owned(),
                )
                .await;
        };
        let container = container_of_pair(&video_codec, &audio_codec);
        let longer_duration = match (video_info.duration, audio_info.duration) {
            (Some(one), Some(other)) => Some(one.max(other)),
            (one, other) => one.or(other),
        };
        let merged = output.with_extension(container.extension);
        tracing::info!(
            download = self.id,
            video = %video_codec,
            audio = %audio_codec,
            container = container.extension,
            "the two streams of a pair are whole, and their merge is asked for"
        );
        let mut answer = self.jobs.merge_request(Merge {
            download: self.id,
            video: streams.video.clone(),
            audio: streams.audio.clone(),
            output: merged,
            container,
            longer_duration,
            ffmpeg,
            ffprobe,
            tools_folder: tooling.tools_folder.clone(),
        });
        let mut reason: Option<Reason> = None;
        let end = loop {
            tokio::select! {
                end = &mut answer => break end.ok(),
                word = told.recv() => {
                    match word {
                        Some(Tell::Pause) => reason = Some(Reason::Pause),
                        Some(Tell::Stop) => reason = Some(Reason::Stop),
                        Some(Tell::GiveBack | Tell::End) | None => reason = Some(Reason::Requeue),
                        // A merge is not rate limited, and runs one process: a limit is noted
                        // for a resume and changes nothing now.
                        Some(Tell::SpeedLimit(limit)) => self.own_limit = limit,
                        Some(Tell::QueueLimit(limit)) => self.queue_limit = limit,
                        Some(Tell::Limits { whole }) => self.whole_limit = whole,
                        Some(Tell::Limit(_)) => {}
                    }
                    if reason.is_some() {
                        // The job is cancelled, and the answer comes as `Cancelled`.
                        self.jobs.withdraw(self.id);
                    }
                }
            }
        };
        if let Some(reason) = reason {
            return self.ended_by_word(reason, output).await;
        }
        match end {
            Some(MergeEnd::Completed { job, output: merged }) => {
                tracing::info!(download = self.id, job, "the pair was merged");
                remove_streams(streams);
                self.completed(&merged).await
            }
            Some(MergeEnd::Failed { job, code, detail }) => {
                tracing::warn!(download = self.id, job, "the merge of the pair failed");
                self.failed(
                    code,
                    format!("the two streams could not be merged ({detail}); they are kept, and a start merges them again"),
                )
                .await
            }
            // Cancelled by `media.job.cancel`: the download is stopped, with the streams kept
            // for a start (section 4.9).
            Some(MergeEnd::Cancelled { job }) => {
                tracing::info!(download = self.id, job, "the merge of the pair was cancelled");
                self.write(
                    DownloadPatch::new()
                        .status(DownloadState::Stopped)
                        .error(None)
                        .attention(None)
                        .clean_stop(true, None),
                )
                .await;
                Outcome::Stopped
            }
            // The line is gone: the engine ends.
            None => self.ended_by_word(Reason::Requeue, output).await,
        }
    }

    /// One run of the tool for one file, started again with the new limit when a limit
    /// changes, until it ends or is told to.
    async fn stream(
        &mut self,
        tooling: &Tooling,
        told: &mut mpsc::UnboundedReceiver<Tell>,
        numbers: &watch::Sender<Progress>,
        order: &StreamOrder<'_>,
    ) -> StreamEnd {
        let (format, output, before) = (order.format, order.output, order.before);
        let part = with_suffix(output, ".part");
        let mut held = order.held;
        let mut resume = order.resume;
        loop {
            let order = TransferOrder {
                address: self.row.url.clone(),
                format: format.to_owned(),
                output: output.to_path_buf(),
                resume,
                limit: self.limit(),
                runtime: tooling.runtime.clone(),
                proxy: tooling.proxy.clone(),
            };
            let run = transfer_run(&tooling.yt_dlp, &tooling.tools_folder, &order);
            tracing::info!(
                download = self.id,
                resume,
                limit = ?order.limit,
                "a delegated transfer starts the tool"
            );
            let mut reason: Option<Reason> = None;
            let mut checkpointed = held;
            let mut last_checkpoint = tokio::time::Instant::now();
            let on_progress = |progress: media_manager::tools::Progress| {
                let Some(bytes) = progress.downloaded else {
                    return;
                };
                numbers.send_replace(Progress {
                    state: DownloadState::Downloading,
                    bytes: before.saturating_add(bytes),
                    total: progress
                        .total
                        .or(progress.estimate)
                        .map(|total| before.saturating_add(total)),
                    bytes_per_second: progress.speed.unwrap_or(0),
                    connections: 1,
                });
            };
            let until = async {
                let mut looking = tokio::time::interval(LOOK_EVERY);
                looking.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tokio::select! {
                        word = told.recv() => {
                            match word {
                                Some(Tell::Pause) => reason = Some(Reason::Pause),
                                Some(Tell::Stop) => reason = Some(Reason::Stop),
                                Some(Tell::GiveBack | Tell::End) => reason = Some(Reason::Requeue),
                                // The service has let go of this transfer without a word: it
                                // ends, and the download is queued again.
                                None => reason = Some(Reason::Requeue),
                                Some(Tell::SpeedLimit(limit)) => {
                                    let before = self.limit();
                                    self.own_limit = limit;
                                    if self.limit() != before {
                                        reason = Some(Reason::Limits);
                                    }
                                }
                                Some(Tell::QueueLimit(limit)) => {
                                    let before = self.limit();
                                    self.queue_limit = limit;
                                    if self.limit() != before {
                                        reason = Some(Reason::Limits);
                                    }
                                }
                                Some(Tell::Limits { whole }) => {
                                    let before = self.limit();
                                    self.whole_limit = whole;
                                    if self.limit() != before {
                                        reason = Some(Reason::Limits);
                                    }
                                }
                                // A tool has one connection, whatever the ceiling.
                                Some(Tell::Limit(_)) => {}
                            }
                            if reason.is_some() {
                                return;
                            }
                        }
                        _ = looking.tick() => {
                            let now = *numbers.borrow();
                            if now.bytes > checkpointed || (now.bytes > 0 && !self.said_downloading) {
                                let due = last_checkpoint.elapsed() >= CHECKPOINT_EVERY;
                                // The first bytes of the run: the state, and a checkpoint at
                                // once.
                                let first_bytes = !self.said_downloading;
                                if first_bytes {
                                    self.said_downloading = true;
                                    self.write(
                                        DownloadPatch::new()
                                            .status(DownloadState::Downloading)
                                            .error(None)
                                            .attention(None),
                                    )
                                    .await;
                                }
                                if due || first_bytes {
                                    self.checkpoint(now.bytes, now.total).await;
                                    checkpointed = now.bytes;
                                    last_checkpoint = tokio::time::Instant::now();
                                }
                            }
                        }
                    }
                }
            };
            let started = tokio::time::Instant::now();
            let ended = transfer(&SystemStarter, &run, on_progress, until).await;
            // The record of Phase 11A (docs/roadmap.md, D162): how long the tool took, and
            // whether an end was found by asking rather than told by the runtime.
            let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            let ends_found_by_asking = media_manager::tools::ends_found_by_asking();
            let now = *numbers.borrow();
            held = held.max(now.bytes);
            match ended {
                Ok(TransferEnd::Told) => {
                    let reason = reason.unwrap_or(Reason::Requeue);
                    tracing::info!(
                        download = self.id,
                        ?reason,
                        bytes = held,
                        elapsed_ms,
                        ends_found_by_asking,
                        "a delegated transfer ended the tool"
                    );
                    self.checkpoint(held, now.total).await;
                    if reason == Reason::Limits {
                        // Started again with the new limit, from where the part file is.
                        resume = part.exists();
                        continue;
                    }
                    return StreamEnd::Told(reason);
                }
                Ok(TransferEnd::Ended { code: Some(0), .. }) => {
                    tracing::info!(
                        download = self.id,
                        bytes = held,
                        elapsed_ms,
                        ends_found_by_asking,
                        "a delegated transfer's tool ended whole"
                    );
                    return StreamEnd::Whole;
                }
                Ok(TransferEnd::Ended { code, stderr_tail }) => {
                    tracing::info!(
                        download = self.id,
                        ?code,
                        elapsed_ms,
                        ends_found_by_asking,
                        "a delegated transfer's tool ended with a code other than zero"
                    );
                    let last = last_line_of(&stderr_tail);
                    let detail = match (code, last.is_empty()) {
                        (Some(code), true) => format!("yt-dlp ended with code {code}"),
                        (Some(code), false) => format!("yt-dlp ended with code {code}, saying {last:?}"),
                        (None, true) => "yt-dlp was ended by the system, with no code".to_owned(),
                        (None, false) => format!("yt-dlp was ended by the system, saying {last:?}"),
                    };
                    self.checkpoint(held, now.total).await;
                    return StreamEnd::Failed {
                        code: ErrorCode::ToolFailed,
                        detail,
                    };
                }
                Err(error) => {
                    self.checkpoint(held, now.total).await;
                    return StreamEnd::Failed {
                        code: code_of(&error),
                        detail: error.to_string(),
                    };
                }
            }
        }
    }

    /// The transfer was told to end: the record says how, and what the tool left goes with a
    /// stop.
    async fn ended_by_word(&self, reason: Reason, output: &Path) -> Outcome {
        match reason {
            Reason::Pause => {
                self.write(
                    DownloadPatch::new()
                        .status(DownloadState::Paused)
                        .error(None)
                        .attention(None)
                        .clean_stop(true, None),
                )
                .await;
                Outcome::Paused
            }
            Reason::Requeue | Reason::Limits => {
                self.write(
                    DownloadPatch::new()
                        .status(DownloadState::Queued)
                        .error(None)
                        .attention(None)
                        .clean_stop(true, None),
                )
                .await;
                Outcome::Requeued
            }
            Reason::Stop => {
                // What the tool left goes with the stop; the record holds nothing of the file
                // any more.
                remove_leftovers(output);
                let patch = DownloadPatch::new()
                    .status(DownloadState::Stopped)
                    .error(None)
                    .attention(None)
                    .part_path(None)
                    .clean_stop(true, None);
                match patch.durable(Vec::new(), 0) {
                    Ok(patch) => self.write(patch).await,
                    Err(error) => {
                        let _ = self.faults.internal("recording a stop", &error);
                    }
                }
                Outcome::Stopped
            }
        }
    }

    /// The bytes of the file on record, as the engine's checkpoints write them: with SQLite's
    /// ordinary durability, and without a word to the subscribers.
    async fn checkpoint(&self, bytes: u64, total: Option<u64>) {
        let patch = DownloadPatch::new()
            .durable(Vec::new(), bytes)
            .and_then(|patch| patch.total_size(total));
        match patch {
            Ok(patch) => {
                if let Err(error) = self
                    .database
                    .checkpoint_downloads(vec![(number(self.id), patch)])
                    .await
                {
                    let _ = self.faults.internal("checkpointing a delegated transfer", &error);
                }
            }
            Err(error) => {
                let _ = self.faults.internal("checkpointing a delegated transfer", &error);
            }
        }
    }

    /// The tool ended well: the file it named is the download's, whole, marked as downloaded,
    /// and on record as complete with its size; its integrity is unverified, since the tool
    /// states no digest. A merged file whose name is not the one on record (another ending,
    /// or the next free number) gives the record its name.
    async fn completed(&self, output: &Path) -> Outcome {
        let size = match std::fs::metadata(output) {
            Ok(metadata) if metadata.is_file() => metadata.len(),
            _ => {
                return self
                    .failed(
                        ErrorCode::ToolFailed,
                        "yt-dlp ended well, and the file it was to write is not there".to_owned(),
                    )
                    .await;
            }
        };
        // The origin the systems that record one are given (Phase 11, subphase 11C, Decision
        // G): the page the item was probed at, without its query, which is what the record
        // keeps of a delegated transfer; the file's own address is the tool's, and not kept.
        let origin = without_query(&self.row.url);
        let origin_mark = platform_services::mark_as_downloaded(
            output,
            platform_services::Provenance {
                origin: Some(&origin),
                referrer: None,
            },
        );
        let mut patch = DownloadPatch::new()
            .status(DownloadState::Completed)
            .error(None)
            .attention(None)
            .part_path(None)
            .integrity(IntegrityLevel::Unverified)
            .completed_at(Some(unix_milliseconds()))
            .clean_stop(true, None);
        let name = output
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.is_empty() && name != self.named {
            let base_name = self
                .row
                .base_name
                .clone()
                .unwrap_or_else(|| self.row.file_name.clone());
            patch = patch.file_name(&name, &base_name);
        }
        if let download_engine::OriginMark::NotApplied { reason } = &origin_mark {
            tracing::info!(
                download = self.id,
                reason,
                "the file was not marked as downloaded"
            );
            patch = patch.happened(Occasion::Noted {
                note: NoteKind::NotMarkedAsDownloaded,
            });
        }
        match patch
            .durable(Vec::new(), size)
            .and_then(|patch| patch.total_size(Some(size)))
        {
            Ok(patch) => self.write(patch).await,
            Err(error) => {
                let _ = self.faults.internal("recording a completion", &error);
            }
        }
        tracing::info!(download = self.id, bytes = size, "a delegated transfer completed");
        Outcome::Completed(Completed {
            path: output.to_path_buf(),
            bytes: size,
            integrity: IntegrityLevel::Unverified,
            digest: None,
            origin_mark,
        })
    }
}

/// The size of the file at `path`, where a file is there.
fn size_of_file(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|metadata| metadata.len())
}

/// Removes the two streams of a merged pair, with what the tool left beside each.
fn remove_streams(streams: &Streams) {
    for stream in [&streams.video, &streams.audio] {
        if let Err(error) = std::fs::remove_file(stream)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "a stream of a merged pair could not be removed");
        }
        for path in leftovers_of(stream) {
            if let Err(error) = std::fs::remove_file(&path) {
                tracing::warn!(%error, "a file the tool left could not be removed");
            }
        }
    }
}

/// Why a name could not be given under the policy.
enum Named {
    /// The user is to be asked; the words of the failure.
    Ask(String),
    /// The file that is there, by the user's own rule.
    Skip(PathBuf),
    Failed(String),
}

/// The name the download gets under its policy for a file of the same name, as the engine
/// gives one (`download-engine`, `files.rs`): the name itself where nothing is at it; else
/// the next free numbered name, the name itself with the file in the way removed, a question
/// for the user, or nothing at all.
fn name_under_policy(folder: &Path, name: &str, policy: ConflictPolicy) -> Result<String, Named> {
    let wanted = folder.join(name);
    let Ok(existing) = std::fs::symlink_metadata(&wanted) else {
        return Ok(name.to_owned());
    };
    match policy {
        ConflictPolicy::Ask => Err(Named::Ask(format!(
            "a file named `{name}` already exists in the destination folder"
        ))),
        ConflictPolicy::Skip => Err(Named::Skip(wanted)),
        ConflictPolicy::Overwrite if existing.is_dir() => {
            Err(Named::Failed(format!("a folder named `{name}` is in the way")))
        }
        ConflictPolicy::Overwrite => match std::fs::remove_file(&wanted) {
            Ok(()) => Ok(name.to_owned()),
            Err(error) => Err(Named::Failed(format!(
                "the file named `{name}` in the way could not be removed: {error}"
            ))),
        },
        ConflictPolicy::Rename => {
            for count in 1..=HIGHEST_NUMBER {
                let candidate = download_engine::naming::numbered(name, count);
                if std::fs::symlink_metadata(folder.join(&candidate)).is_err() {
                    return Ok(candidate);
                }
            }
            Err(Named::Failed(format!(
                "every name from `{name}` up to number {HIGHEST_NUMBER} is taken"
            )))
        }
    }
}

/// The highest number a name is given to avoid another file, as the engine has it.
const HIGHEST_NUMBER: u32 = 9_999;

/// Removes what the tool left beside `output`: the part file, its control file and the
/// fragments; and, of a pair (Phase 9, subphase 9B), its two streams, whole or not, with what
/// the tool left beside each. What cannot be removed is in the log.
pub(super) fn remove_leftovers(output: &Path) {
    for path in leftovers_of(output) {
        if let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!(%error, "a file the tool left could not be removed");
        }
    }
    remove_streams(&Streams::of(output));
}

/// The last line of the tool's standard error that is not empty, cut short: already without
/// addresses and names of files, as the wrapper reads the tail.
fn last_line_of(tail: &str) -> String {
    tail.lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().chars().take(160).collect())
        .unwrap_or_default()
}

fn unix_milliseconds() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// `address` without its query and its fragment: what the mark of a finished file is given of
/// the page a media item was probed at (Decision G), as the record keeps an address.
fn without_query(address: &str) -> String {
    let end = address.find(['?', '#']).unwrap_or(address.len());
    address[..end].to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_origin_of_a_mark_is_the_page_without_its_query() {
        assert_eq!(
            super::without_query("https://media.example/watch?v=abc#t=10"),
            "https://media.example/watch"
        );
        assert_eq!(
            super::without_query("https://media.example/plain"),
            "https://media.example/plain"
        );
        assert_eq!(
            super::without_query("https://media.example/#top"),
            "https://media.example/"
        );
    }

    use super::*;

    /// The name under the policy: the name itself where nothing is at it; the next free number,
    /// a question, the file skipped, or the file in the way removed, where something is.
    #[test]
    fn a_name_is_given_under_the_policy_as_the_engine_gives_one() {
        let folder = test_support::scratch_dir();
        assert_eq!(
            name_under_policy(folder.path(), "clip.mp4", ConflictPolicy::Ask).ok(),
            Some("clip.mp4".to_owned())
        );
        std::fs::write(folder.path().join("clip.mp4"), b"old").unwrap();
        std::fs::write(folder.path().join("clip (1).mp4"), b"older").unwrap();
        assert!(matches!(
            name_under_policy(folder.path(), "clip.mp4", ConflictPolicy::Ask),
            Err(Named::Ask(_))
        ));
        assert!(matches!(
            name_under_policy(folder.path(), "clip.mp4", ConflictPolicy::Skip),
            Err(Named::Skip(existing)) if existing == folder.path().join("clip.mp4")
        ));
        assert_eq!(
            name_under_policy(folder.path(), "clip.mp4", ConflictPolicy::Rename).ok(),
            Some("clip (2).mp4".to_owned())
        );
        assert_eq!(
            name_under_policy(folder.path(), "clip.mp4", ConflictPolicy::Overwrite).ok(),
            Some("clip.mp4".to_owned())
        );
        assert!(!folder.path().join("clip.mp4").exists());
        std::fs::create_dir(folder.path().join("a folder.mp4")).unwrap();
        assert!(matches!(
            name_under_policy(folder.path(), "a folder.mp4", ConflictPolicy::Overwrite),
            Err(Named::Failed(_))
        ));
    }

    /// The last line of a tail, trimmed and cut short, or nothing.
    #[test]
    fn the_last_line_of_the_tail_is_said_cut_short() {
        assert_eq!(last_line_of(""), "");
        assert_eq!(last_line_of("a\nb\n\n  \n"), "b");
        assert_eq!(last_line_of(&"x".repeat(400)).len(), 160);
    }

    /// A format with a `+` in it is a pair of streams; anything else is one format, a `+`
    /// at either end included.
    #[test]
    fn a_pair_is_named_by_its_two_streams_with_a_plus_between() {
        assert_eq!(
            Wanted::of("137+140"),
            Wanted::Pair {
                video: "137".into(),
                audio: "140".into()
            }
        );
        assert_eq!(
            Wanted::of("hls-1080p+dash-audio-1"),
            Wanted::Pair {
                video: "hls-1080p".into(),
                audio: "dash-audio-1".into()
            }
        );
        assert_eq!(Wanted::of("best"), Wanted::One("best".into()));
        assert_eq!(Wanted::of("22+"), Wanted::One("22+".into()));
        assert_eq!(Wanted::of("+22"), Wanted::One("+22".into()));
    }

    /// A stop removes the part file of a transfer, and of a pair its streams and their files,
    /// and leaves the file of the download and everything else alone.
    #[test]
    fn the_leftovers_of_a_pair_go_with_its_part_file_and_nothing_else() {
        let folder = test_support::scratch_dir();
        let output = folder.path().join("clip.mp4");
        for name in [
            "clip.mp4",
            "clip.mp4.part",
            "clip.mp4.video",
            "clip.mp4.audio.part",
            "clip.mp4.audio.ytdl",
            "clip.mp4.audio.part-Frag1",
            "clip.mkv",
            "other.mp4.video",
        ] {
            std::fs::write(folder.path().join(name), b"x").unwrap();
        }
        remove_leftovers(&output);
        let mut left: Vec<String> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["clip.mkv", "clip.mp4", "other.mp4.video"]);
    }
}
