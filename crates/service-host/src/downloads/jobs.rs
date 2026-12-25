//! The line of the jobs of the media manager (Phase 9, subphase 9B; docs/phase-9-plan.md,
//! sections 4.4, 4.9, 4.11 and 4.12): one queue of jobs apart from the queues of the downloads,
//! taking jobs in the order they were made, as many at once as the mode allows (Economy one,
//! Balanced two, Performance three), each a run of FFmpeg through the wrapper under the share
//! of the mode (its threads, its cap). The line keeps the record of every job (`media_jobs`),
//! says every change of state and the progress at most twice a second (`media.job.updated`),
//! tells the service the state of a download's job for its row, answers `media.jobs.list` and
//! `media.job.cancel`, and sweeps at a start what the run before left.
//!
//! The jobs: the merge of a pair (section 4.5), which a delegated transfer asks for when both
//! streams are whole and waits for; since 9C the operations of the user (section 4.6; a remux,
//! the extraction of the sound, a conversion, a split by chapter, each `media.convert`), and
//! the thumbnail the service takes from a file for the cache. Every job writes to its
//! `temp_path` and is renamed at the end, once FFmpeg ended with 0, the output is a file of
//! more than zero bytes, and — for a merge — FFprobe finds a video stream and an audio stream
//! in it with the duration of the longer input (section 4.9). A job that fails or is cancelled
//! removes its temporary file; its inputs are never touched.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ipc_protocol::{
    ENDED_JOBS_LISTED, ErrorBody, ErrorCode, Event, JobKind, JobState, MediaJob, MediaJobBrief,
    MediaJobsResult, ResourceMode,
};
use media_manager::jobs::{
    Container, FileInfo, JobProgress, MergeOrder, Operation, OperationOrder, Share, Watch, merge_run,
    operation_run, probe_file, probe_file_run, run_job, verify_merge,
};
use media_manager::media::{Cache, TransferEnd, thumbnails};
use media_manager::tools::{RunError, SystemStarter};
use storage::{Database, JobEnd, JobRow, NewJob};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;

use super::Faults;
use crate::router::RouterMessage;

/// What the line is asked.
pub(super) enum Request {
    /// A merge of a pair, asked for by its delegated transfer: queued, and answered when it
    /// ended.
    Merge {
        merge: Box<Merge>,
        reply: oneshot::Sender<MergeEnd>,
    },
    /// `media.job.cancel`.
    Cancel {
        id: u64,
        reply: oneshot::Sender<Result<MediaJob, ErrorBody>>,
    },
    /// `media.jobs.list`.
    List {
        reply: oneshot::Sender<Result<MediaJobsResult, ErrorBody>>,
    },
    /// The transfer of `download` lets go of the merge it asked for (a pause, a stop, the
    /// engine's end): the job is cancelled, queued or running, and the transfer is answered
    /// `Cancelled` as for any cancel.
    Withdraw { download: u64 },
    /// `media.convert`: an operation of the user's, queued behind the jobs before it and
    /// answered as queued (subphase 9C).
    Operation {
        work: Box<OperationWork>,
        reply: oneshot::Sender<Result<MediaJob, ErrorBody>>,
    },
    /// A thumbnail from a file, the service's own job (section 4.6): queued, nobody waits.
    Thumbnail { work: Box<ThumbnailWork> },
    /// The mode changed: the share of the jobs that start from here on, and how many at once.
    Mode(ResourceMode),
    /// The engine ends: every running job is ended by force and marked, the queued ones too;
    /// `done` is told when that is so.
    End { done: oneshot::Sender<()> },
}

/// A merge of a pair, as the delegated transfer asks for it (section 4.5).
#[derive(Debug, Clone)]
pub(super) struct Merge {
    pub(super) download: u64,
    /// The two streams, whole.
    pub(super) video: PathBuf,
    pub(super) audio: PathBuf,
    /// The name the merged file is given, in the folder of the download; where a file is at
    /// it by the time the merge ends, the next free number is taken.
    pub(super) output: PathBuf,
    pub(super) container: Container,
    /// The longer input's duration, where FFprobe stated one, for the percentage and for the
    /// verification.
    pub(super) longer_duration: Option<f64>,
    pub(super) ffmpeg: PathBuf,
    pub(super) ffprobe: PathBuf,
    pub(super) tools_folder: PathBuf,
}

/// An operation of the user's (subphase 9C): the file, where the output goes, and what FFmpeg
/// is to do, as `media.convert` judged it.
#[derive(Debug, Clone)]
pub(super) struct OperationWork {
    pub(super) download: u64,
    pub(super) kind: JobKind,
    pub(super) input: PathBuf,
    /// The file the output is given, or the folder of a split; the next free number where
    /// that is taken by the time the job ends.
    pub(super) output: PathBuf,
    pub(super) what: What,
    /// The file's duration, for the percentage.
    pub(super) duration: Option<f64>,
    /// What the job was asked, as JSON, for the record.
    pub(super) options: String,
    pub(super) ffmpeg: PathBuf,
    pub(super) tools_folder: PathBuf,
}

/// What an operation does: one run of FFmpeg, or one a chapter.
#[derive(Debug, Clone)]
pub(super) enum What {
    One(Operation),
    Split { muxer: &'static str, chapters: Vec<Cut> },
}

/// One chapter of a split: where it begins and how long it is (to the end where it has no
/// length), and the name of its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cut {
    pub(super) start: u64,
    pub(super) length: Option<u64>,
    pub(super) name: String,
}

/// A thumbnail from a file (section 4.6): the service's own job, which writes into the cache
/// of 8D under the key `file:<the file's absolute path>`.
#[derive(Debug, Clone)]
pub(super) struct ThumbnailWork {
    pub(super) download: u64,
    pub(super) input: PathBuf,
    /// Where the picture is kept once it is a JPEG of a size the cache admits.
    pub(super) place: PathBuf,
    pub(super) cache: Cache,
    /// A tenth of the way in, in seconds.
    pub(super) at: u64,
    pub(super) ffmpeg: PathBuf,
    pub(super) tools_folder: PathBuf,
}

/// How a merge ended, as the transfer that asked for it hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum MergeEnd {
    /// The merged file is at `output`, whole and verified; the job's number, for the row.
    Completed { job: u64, output: PathBuf },
    /// The job failed: the inputs are as they were.
    Failed {
        job: u64,
        code: ErrorCode,
        detail: String,
    },
    /// The job was cancelled (by `media.job.cancel`, or by the line's end).
    Cancelled { job: u64 },
}

/// What the line tells the service of a download's job, for its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct JobChanged {
    pub(super) download: u64,
    pub(super) brief: MediaJobBrief,
    /// How many jobs are queued or running after this change: the service's idleness.
    pub(super) at_work: usize,
}

/// The handle the service and the transfers hold on the line.
#[derive(Clone)]
pub(super) struct Line {
    requests: mpsc::UnboundedSender<Request>,
}

impl Line {
    /// Starts the line beside the service's task: the sweep of what the run before left,
    /// then the requests as they come. Changes of a download's job are told through
    /// `changed`.
    pub(super) fn start(
        database: Arc<Database>,
        router: mpsc::UnboundedSender<RouterMessage>,
        faults: Faults,
        mode: ResourceMode,
        changed: mpsc::UnboundedSender<JobChanged>,
    ) -> Self {
        let (requests, inbox) = mpsc::unbounded_channel();
        tokio::spawn(run(database, router, faults, mode, changed, inbox));
        Self { requests }
    }

    pub(super) fn ask(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    /// Asks for a merge; its end is answered on the receiver, which is closed without an
    /// answer where the line is gone.
    pub(super) fn merge_request(&self, merge: Merge) -> oneshot::Receiver<MergeEnd> {
        let (reply, answer) = oneshot::channel();
        self.ask(Request::Merge {
            merge: Box::new(merge),
            reply,
        });
        answer
    }

    /// The transfer of `download` lets go of its merge: the job is cancelled, and the
    /// receiver of [`Line::merge_request`] is answered `Cancelled`.
    pub(super) fn withdraw(&self, download: u64) {
        self.ask(Request::Withdraw { download });
    }

    /// Queues an operation of the user's and answers the job as queued (subphase 9C).
    pub(super) async fn operation(&self, work: OperationWork) -> Result<MediaJob, ErrorBody> {
        let (reply, answer) = oneshot::channel();
        self.ask(Request::Operation {
            work: Box::new(work),
            reply,
        });
        answer
            .await
            .unwrap_or_else(|_| Err(ErrorBody::engine_unavailable()))
    }

    /// Queues a thumbnail from a file, the service's own job (subphase 9C).
    pub(super) fn thumbnail(&self, work: ThumbnailWork) {
        self.ask(Request::Thumbnail { work: Box::new(work) });
    }

    pub(super) async fn cancel(&self, id: u64) -> Result<MediaJob, ErrorBody> {
        let (reply, answer) = oneshot::channel();
        self.ask(Request::Cancel { id, reply });
        answer
            .await
            .unwrap_or_else(|_| Err(ErrorBody::engine_unavailable()))
    }

    pub(super) async fn list(&self) -> Result<MediaJobsResult, ErrorBody> {
        let (reply, answer) = oneshot::channel();
        self.ask(Request::List { reply });
        answer
            .await
            .unwrap_or_else(|_| Err(ErrorBody::engine_unavailable()))
    }

    /// Ends the line and waits until every job is ended and marked, at most `patience`.
    pub(super) async fn end(&self, patience: Duration) {
        let (done, ended) = oneshot::channel();
        self.ask(Request::End { done });
        let _ = tokio::time::timeout(patience, ended).await;
    }
}

/// The reason the sweep gives a job the run before left.
const LEFT_BY_THE_RUN_BEFORE: &str = "the engine ended while the job ran";

/// How often the progress of a job is said at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// The rate at which the trailer of a large output is allowed to be written in silence, for
/// the stall limit once the progress reached the end (section 4.12): bytes a second.
const TRAILER_RATE: u64 = 25 * 1024 * 1024;

/// A job that is running.
struct Running {
    download: Option<u64>,
    kind: JobKind,
    cancel: watch::Sender<bool>,
    progress: JobProgress,
    duration: Option<f64>,
    said_at: Instant,
}

/// What a job's task says back to the line.
enum FromJob {
    Progress(u64, JobProgress),
    Ended(u64, Ended),
}

/// How a job's task ended.
enum Ended {
    Completed { output: PathBuf },
    Failed { code: ErrorCode, detail: String },
    Cancelled,
}

/// A job that waits for its turn, and what it is to do.
struct Queued {
    row: JobRow,
    work: Work,
}

/// What a queued job does.
enum Work {
    Merge(Merge, oneshot::Sender<MergeEnd>),
    Operation(OperationWork),
    Thumbnail(ThumbnailWork),
}

impl Work {
    fn download(&self) -> u64 {
        match self {
            Self::Merge(merge, _) => merge.download,
            Self::Operation(work) => work.download,
            Self::Thumbnail(work) => work.download,
        }
    }

    fn kind(&self) -> JobKind {
        match self {
            Self::Merge(..) => JobKind::Merge,
            Self::Operation(work) => work.kind,
            Self::Thumbnail(_) => JobKind::Thumbnail,
        }
    }

    /// The duration the percentage is of.
    fn duration(&self) -> Option<f64> {
        match self {
            Self::Merge(merge, _) => merge.longer_duration,
            Self::Operation(work) => work.duration,
            Self::Thumbnail(_) => None,
        }
    }
}

struct State {
    database: Arc<Database>,
    router: mpsc::UnboundedSender<RouterMessage>,
    faults: Faults,
    share: Share,
    changed: mpsc::UnboundedSender<JobChanged>,
    queued: VecDeque<Queued>,
    running: HashMap<u64, Running>,
    /// The merges whose transfers wait for an answer, by the job's number.
    replies: HashMap<u64, oneshot::Sender<MergeEnd>>,
    tasks: JoinSet<()>,
    from_jobs: mpsc::UnboundedSender<FromJob>,
    /// The work of a job that could not be put on record, for its asker to be answered.
    taken_back: Option<Work>,
}

async fn run(
    database: Arc<Database>,
    router: mpsc::UnboundedSender<RouterMessage>,
    faults: Faults,
    mode: ResourceMode,
    changed: mpsc::UnboundedSender<JobChanged>,
    mut inbox: mpsc::UnboundedReceiver<Request>,
) {
    let (from_jobs, mut heard) = mpsc::unbounded_channel();
    let mut state = State {
        database,
        router,
        faults,
        share: Share::of(mode, processors()),
        changed,
        queued: VecDeque::new(),
        running: HashMap::new(),
        replies: HashMap::new(),
        tasks: JoinSet::new(),
        from_jobs,
        taken_back: None,
    };
    state.sweep().await;
    loop {
        tokio::select! {
            request = inbox.recv() => {
                match request {
                    Some(Request::Merge { merge, reply }) => state.queue_merge(*merge, reply).await,
                    Some(Request::Cancel { id, reply }) => {
                        let answer = state.cancel(id).await;
                        let _ = reply.send(answer);
                    }
                    Some(Request::List { reply }) => {
                        let _ = reply.send(state.list().await);
                    }
                    Some(Request::Withdraw { download }) => state.withdraw(download).await,
                    Some(Request::Operation { work, reply }) => {
                        let answer = state.queue_operation(*work).await;
                        let _ = reply.send(answer);
                    }
                    Some(Request::Thumbnail { work }) => state.queue_thumbnail(*work).await,
                    Some(Request::Mode(mode)) => {
                        state.share = Share::of(mode, processors());
                        state.start_what_can_start().await;
                    }
                    Some(Request::End { done }) => {
                        state.end().await;
                        let _ = done.send(());
                        return;
                    }
                    None => {
                        state.end().await;
                        return;
                    }
                }
            }
            said = heard.recv() => {
                match said {
                    Some(FromJob::Progress(id, progress)) => state.progressed(id, progress).await,
                    Some(FromJob::Ended(id, ended)) => state.ended(id, ended).await,
                    None => {}
                }
            }
            Some(_) = state.tasks.join_next(), if !state.tasks.is_empty() => {}
        }
    }
}

/// The logical processors of this machine.
fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, |count| count.get())
}

fn now_milliseconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}

fn number(id: u64) -> i64 {
    i64::try_from(id).unwrap_or(i64::MAX)
}

impl State {
    /// What the run before left queued or running is failed, and the file each was writing
    /// removed (section 4.4); the jobs that ended long ago are pruned.
    async fn sweep(&mut self) {
        match self
            .database
            .fail_every_unfinished_job(
                now_milliseconds(),
                ErrorCode::Internal.as_str().to_owned(),
                LEFT_BY_THE_RUN_BEFORE.to_owned(),
            )
            .await
        {
            Ok(left) => {
                for job in &left {
                    if let Some(temp) = &job.temp_path {
                        let_go_of_temp(Path::new(temp));
                    }
                }
                if !left.is_empty() {
                    tracing::info!(jobs = left.len(), "jobs the run before left are marked failed");
                }
            }
            Err(error) => {
                let _ = self
                    .faults
                    .internal("sweeping the jobs of the run before", &error);
            }
        }
        match self.database.prune_ended_jobs(storage::ENDED_JOBS_KEPT).await {
            Ok(0) => {}
            Ok(removed) => tracing::info!(removed, "old jobs were pruned"),
            Err(error) => {
                let _ = self.faults.internal("pruning the jobs", &error);
            }
        }
    }

    fn publish(&self, event: Event) {
        let _ = self.router.send(RouterMessage::Publish(Box::new(event)));
    }

    fn at_work(&self) -> usize {
        self.queued.len() + self.running.len()
    }

    /// Tells the service of a download's job, and says the job to whoever follows the topic.
    fn say(&self, job: &MediaJob) {
        if let Some(download) = job.download
            && job.kind != JobKind::Thumbnail
        {
            let _ = self.changed.send(JobChanged {
                download,
                brief: MediaJobBrief {
                    id: job.id,
                    kind: job.kind,
                    state: job.state,
                    percent: job.percent,
                },
                at_work: self.at_work(),
            });
        }
        self.publish(Event::JobUpdated(job.clone()));
    }

    async fn queue_merge(&mut self, merge: Merge, reply: oneshot::Sender<MergeEnd>) {
        let new = NewJob {
            download_id: Some(number(merge.download)),
            kind: JobKind::Merge,
            input_paths: serde_json::to_string(&[
                merge.video.to_string_lossy().as_ref(),
                merge.audio.to_string_lossy().as_ref(),
            ])
            .unwrap_or_else(|_| "[]".to_owned()),
            output_path: Some(merge.output.to_string_lossy().into_owned()),
            temp_path: Some(temp_of(&merge.output).to_string_lossy().into_owned()),
            options: format!("{{\"container\":\"{}\"}}", merge.container.extension),
            created_at: now_milliseconds(),
        };
        // The merge of a pair goes before the jobs of the user (section 4.4).
        if let Err(failure) = self.queue(new, Work::Merge(merge, reply), true).await
            && let Some(Work::Merge(_, reply)) = self.taken_back.take()
        {
            let _ = reply.send(MergeEnd::Failed {
                job: 0,
                code: failure.code,
                detail: failure.message,
            });
        }
    }

    /// `media.convert`: queued behind every job before it, and answered as queued. The one
    /// job a download may have is judged here once more, in the line's own task, where
    /// nothing else queues a job in between: two requests that both passed the service's
    /// check before the first was on record cannot both be queued (the audit of 9C, M-a).
    /// The folder of a split is settled and made here, so that the record names the
    /// temporary file where it will be (M-b).
    async fn queue_operation(&mut self, work: OperationWork) -> Result<MediaJob, ErrorBody> {
        if let Some((kind, id)) = self.active_job_of(work.download).await? {
            return Err(job_active(kind, id));
        }
        let work = match &work.what {
            What::One(_) => work,
            What::Split { .. } => {
                let folder = free_name(&work.output);
                if let Err(error) = std::fs::create_dir_all(&folder) {
                    return Err(ErrorBody::new(
                        ErrorCode::FsPermission,
                        format!("the folder of the chapters could not be made: {error}"),
                    ));
                }
                OperationWork {
                    output: folder,
                    ..work
                }
            }
        };
        let new = NewJob {
            download_id: Some(number(work.download)),
            kind: work.kind,
            input_paths: serde_json::to_string(&[work.input.to_string_lossy().as_ref()])
                .unwrap_or_else(|_| "[]".to_owned()),
            output_path: Some(work.output.to_string_lossy().into_owned()),
            temp_path: Some(temp_of_work(&work).to_string_lossy().into_owned()),
            options: work.options.clone(),
            created_at: now_milliseconds(),
        };
        let row = match self.queue(new, Work::Operation(work), false).await {
            Ok(row) => row,
            Err(failure) => {
                if let Some(work) = self.taken_back.take() {
                    let_go_of_queued(&work);
                }
                return Err(failure);
            }
        };
        Ok(job_of(&row, None))
    }

    /// The job of `download` that is queued or running and is not a thumbnail, by the line's
    /// own lists and by the record: its kind and its number.
    async fn active_job_of(&self, download: u64) -> Result<Option<(JobKind, u64)>, ErrorBody> {
        let running = self
            .running
            .iter()
            .find(|(_, running)| running.download == Some(download) && running.kind != JobKind::Thumbnail)
            .map(|(id, running)| (running.kind, *id));
        if running.is_some() {
            return Ok(running);
        }
        let queued = self
            .queued
            .iter()
            .find(|queued| queued.work.download() == download && queued.work.kind() != JobKind::Thumbnail)
            .map(|queued| (queued.work.kind(), u64::try_from(queued.row.id).unwrap_or(0)));
        if queued.is_some() {
            return Ok(queued);
        }
        let on_record = self
            .database
            .active_job_of_download(number(download))
            .await
            .map_err(|error| self.faults.internal("reading the jobs of a download", &error))?;
        Ok(on_record.map(|row| (row.kind, u64::try_from(row.id).unwrap_or(0))))
    }

    async fn queue_thumbnail(&mut self, work: ThumbnailWork) {
        let new = NewJob {
            download_id: Some(number(work.download)),
            kind: JobKind::Thumbnail,
            input_paths: serde_json::to_string(&[work.input.to_string_lossy().as_ref()])
                .unwrap_or_else(|_| "[]".to_owned()),
            output_path: Some(work.place.to_string_lossy().into_owned()),
            temp_path: Some(temp_of(&work.place).to_string_lossy().into_owned()),
            options: format!("{{\"at\":{}}}", work.at),
            created_at: now_milliseconds(),
        };
        let _ = self.queue(new, Work::Thumbnail(work), false).await;
    }

    /// Puts a job on record and in the line, at its front where `first`, and starts what can
    /// start. The work of a job that could not be recorded is handed back in `taken_back`.
    async fn queue(&mut self, new: NewJob, work: Work, first: bool) -> Result<JobRow, ErrorBody> {
        let row = match self.database.add_job(new).await {
            Ok(row) => row,
            Err(error) => {
                let failure = self.faults.internal("recording a job", &error);
                self.taken_back = Some(work);
                return Err(failure);
            }
        };
        let job = job_of(&row, None);
        self.say(&job);
        let queued = Queued {
            row: row.clone(),
            work,
        };
        if first {
            self.queued.push_front(queued);
        } else {
            self.queued.push_back(queued);
        }
        self.start_what_can_start().await;
        Ok(row)
    }

    async fn start_what_can_start(&mut self) {
        while self.running.len() < self.share.at_once {
            let Some(next) = self.queued.pop_front() else {
                break;
            };
            self.start(next).await;
        }
    }

    async fn start(&mut self, next: Queued) {
        let id = u64::try_from(next.row.id).unwrap_or(0);
        let temp = next
            .row
            .temp_path
            .as_deref()
            .map_or_else(PathBuf::new, PathBuf::from);
        match self.database.start_job(next.row.id, None).await {
            Ok(true) => {}
            Ok(false) => {
                // Cancelled while it waited: it is not started.
                if let Work::Merge(_, reply) = next.work {
                    let _ = reply.send(MergeEnd::Cancelled { job: id });
                }
                return;
            }
            Err(error) => {
                let failure = self.faults.internal("starting a job", &error);
                if let Work::Merge(_, reply) = next.work {
                    let _ = reply.send(MergeEnd::Failed {
                        job: id,
                        code: failure.code,
                        detail: failure.message,
                    });
                }
                return;
            }
        }
        let (cancel, cancelled) = watch::channel(false);
        self.running.insert(
            id,
            Running {
                download: Some(next.work.download()),
                kind: next.work.kind(),
                cancel,
                progress: JobProgress::default(),
                duration: next.work.duration(),
                said_at: Instant::now() - PROGRESS_EVERY,
            },
        );
        if let Ok(Some(row)) = self.database.job(next.row.id).await {
            self.say(&job_of(&row, None));
        }
        let share = self.share;
        let from_jobs = self.from_jobs.clone();
        let progress_of = {
            let from_jobs = from_jobs.clone();
            move |progress: JobProgress| {
                let _ = from_jobs.send(FromJob::Progress(id, progress));
            }
        };
        tracing::info!(job = id, download = next.work.download(), kind = %next.work.kind(), "a job starts");
        match next.work {
            Work::Merge(merge, reply) => {
                self.replies.insert(id, reply);
                self.tasks.spawn(async move {
                    let ended = merge_task(&merge, &temp, share, cancelled, progress_of).await;
                    let _ = from_jobs.send(FromJob::Ended(id, ended));
                });
            }
            Work::Operation(work) => {
                self.tasks.spawn(async move {
                    let ended = operation_task(&work, &temp, share, cancelled, progress_of).await;
                    let _ = from_jobs.send(FromJob::Ended(id, ended));
                });
            }
            Work::Thumbnail(work) => {
                self.tasks.spawn(async move {
                    let ended = thumbnail_task(&work, &temp, share, cancelled).await;
                    let _ = from_jobs.send(FromJob::Ended(id, ended));
                });
            }
        }
    }

    async fn progressed(&mut self, id: u64, progress: JobProgress) {
        let Some(running) = self.running.get_mut(&id) else {
            return;
        };
        running.progress = progress;
        if running.said_at.elapsed() < PROGRESS_EVERY {
            return;
        }
        running.said_at = Instant::now();
        let Ok(Some(row)) = self.database.job(number(id)).await else {
            return;
        };
        let live = Some((progress, running.duration));
        self.say(&job_of(&row, live));
    }

    async fn ended(&mut self, id: u64, ended: Ended) {
        let Some(running) = self.running.remove(&id) else {
            return;
        };
        let (end, merge_end) = match ended {
            Ended::Completed { output } => (
                JobEnd {
                    status: JobState::Completed,
                    output_path: Some(output.to_string_lossy().into_owned()),
                    error_code: None,
                    error_detail: None,
                    finished_at: now_milliseconds(),
                },
                MergeEnd::Completed { job: id, output },
            ),
            Ended::Failed { code, detail } => {
                let detail: String = detail.chars().take(1024).collect();
                tracing::warn!(job = id, %code, detail, "a job failed");
                (
                    JobEnd {
                        status: JobState::Failed,
                        output_path: None,
                        error_code: Some(code.as_str().to_owned()),
                        error_detail: Some(detail.clone()),
                        finished_at: now_milliseconds(),
                    },
                    MergeEnd::Failed {
                        job: id,
                        code,
                        detail,
                    },
                )
            }
            Ended::Cancelled => (
                JobEnd {
                    status: JobState::Cancelled,
                    output_path: None,
                    error_code: None,
                    error_detail: None,
                    finished_at: now_milliseconds(),
                },
                MergeEnd::Cancelled { job: id },
            ),
        };
        if let Err(error) = self.database.end_job(number(id), end).await {
            let _ = self.faults.internal("recording the end of a job", &error);
        }
        if let Ok(Some(row)) = self.database.job(number(id)).await {
            self.say(&job_of(&row, None));
        }
        tracing::info!(job = id, download = ?running.download, kind = %running.kind, "a job ended");
        if let Some(reply) = self.replies.remove(&id) {
            let _ = reply.send(merge_end);
        }
        self.start_what_can_start().await;
    }

    /// `media.job.cancel`: a running job is ended by force, a queued one taken out of the
    /// line; one that ended is answered as it stands.
    async fn cancel(&mut self, id: u64) -> Result<MediaJob, ErrorBody> {
        if let Some(running) = self.running.get(&id) {
            running.cancel.send_replace(true);
            // The task says `Cancelled` when the tool is gone and the file removed; the answer
            // is the job as it stands now, running still, which the event that follows ends.
            let row = self
                .database
                .job(number(id))
                .await
                .map_err(|error| self.faults.internal("reading a job", &error))?
                .ok_or_else(|| ErrorBody::new(ErrorCode::NotFound, format!("no job {id} is on record")))?;
            return Ok(job_of(&row, Some((running.progress, running.duration))));
        }
        if let Some(at) = self.queued.iter().position(|queued| queued.row.id == number(id))
            && let Some(queued) = self.queued.remove(at)
        {
            let end = JobEnd {
                status: JobState::Cancelled,
                output_path: None,
                error_code: None,
                error_detail: None,
                finished_at: now_milliseconds(),
            };
            self.database
                .end_job(queued.row.id, end)
                .await
                .map_err(|error| self.faults.internal("cancelling a job", &error))?;
            let_go_of_queued(&queued.work);
            if let Work::Merge(_, reply) = queued.work {
                let _ = reply.send(MergeEnd::Cancelled { job: id });
            }
        }
        let row = self
            .database
            .job(number(id))
            .await
            .map_err(|error| self.faults.internal("reading a job", &error))?
            .ok_or_else(|| ErrorBody::new(ErrorCode::NotFound, format!("no job {id} is on record")))?;
        let job = job_of(&row, None);
        if job.state == JobState::Cancelled {
            self.say(&job);
        }
        Ok(job)
    }

    /// The transfer of `download` lets go of its merge: the one job of that download that is
    /// queued or running is cancelled as `media.job.cancel` cancels one.
    async fn withdraw(&mut self, download: u64) {
        let running = self
            .running
            .iter()
            .find(|(_, running)| running.download == Some(download) && running.kind == JobKind::Merge)
            .map(|(id, _)| *id);
        let queued = self
            .queued
            .iter()
            .find(|queued| {
                queued.row.download_id == Some(number(download)) && queued.row.kind == JobKind::Merge
            })
            .map(|queued| u64::try_from(queued.row.id).unwrap_or(0));
        if let Some(id) = running.or(queued)
            && let Err(error) = self.cancel(id).await
        {
            tracing::warn!(download, job = id, code = %error.code, reason = %error.message, "a merge could not be withdrawn");
        }
    }

    /// `media.jobs.list`: every job that is queued or running, with the progress of the
    /// running ones as it stands, then the last hundred that ended.
    async fn list(&self) -> Result<MediaJobsResult, ErrorBody> {
        let rows = self
            .database
            .jobs_for_listing(ENDED_JOBS_LISTED)
            .await
            .map_err(|error| self.faults.internal("listing the jobs", &error))?;
        let jobs = rows
            .iter()
            .map(|row| {
                let live = self
                    .running
                    .get(&u64::try_from(row.id).unwrap_or(0))
                    .map(|running| (running.progress, running.duration));
                job_of(row, live)
            })
            .collect();
        Ok(MediaJobsResult { jobs })
    }

    /// The engine ends: every running job is ended by force and waited for, every queued one
    /// cancelled; each is marked, since nobody takes a job up again.
    async fn end(&mut self) {
        for running in self.running.values() {
            running.cancel.send_replace(true);
        }
        while let Some(queued) = self.queued.pop_front() {
            let end = JobEnd {
                status: JobState::Cancelled,
                output_path: None,
                error_code: None,
                error_detail: None,
                finished_at: now_milliseconds(),
            };
            let _ = self.database.end_job(queued.row.id, end).await;
            let_go_of_queued(&queued.work);
            if let Work::Merge(_, reply) = queued.work {
                let _ = reply.send(MergeEnd::Cancelled {
                    job: u64::try_from(queued.row.id).unwrap_or(0),
                });
            }
        }
        // The tasks end as their tools are gone; their words are heard no more, so each is
        // marked here.
        while self.tasks.join_next().await.is_some() {}
        let running: Vec<u64> = self.running.keys().copied().collect();
        for id in running {
            self.running.remove(&id);
            let end = JobEnd {
                status: JobState::Cancelled,
                output_path: None,
                error_code: None,
                error_detail: None,
                finished_at: now_milliseconds(),
            };
            let _ = self.database.end_job(number(id), end).await;
            if let Some(reply) = self.replies.remove(&id) {
                let _ = reply.send(MergeEnd::Cancelled { job: id });
            }
        }
    }
}

/// The code a run that came to no outcome is answered with: a program that could not be
/// started is the tool missing; one that started and could not be held under the job object,
/// a flood, a stall or a read that failed is the tool failing (the audit of 9B: a refused job
/// object said `tool_missing` of a tool that was there).
pub(super) fn code_of(error: &RunError) -> ErrorCode {
    match error {
        RunError::NotStarted(_) => ErrorCode::ToolMissing,
        RunError::OutputTooLarge { .. } => ErrorCode::OutputTooLarge,
        RunError::NotHeld(_) | RunError::Stalled(_) | RunError::TimedOut(_) | RunError::Output(_) => {
            ErrorCode::ToolFailed
        }
    }
}

/// Where a job writes while it runs: `<output>.part` beside the output (section 4.9).
pub(super) fn temp_of(output: &Path) -> PathBuf {
    media_manager::media::with_suffix(output, ".part")
}

/// The name of the one temporary file of a split, inside its folder.
const CHAPTER_PART: &str = "chapter.part";

/// The refusal of a second job of a download while one is queued or running (section 4.11),
/// naming the job: the service's words before the facts are read, and the line's own.
pub(super) fn job_active(kind: JobKind, id: u64) -> ErrorBody {
    ErrorBody::new(
        ErrorCode::JobActive,
        format!("a job of this download is at work: {kind} (job {id}); cancel it, or wait for its end"),
    )
}

fn remove_quietly(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "the file a job wrote could not be removed"),
    }
}

/// Removes the temporary file a job named on its record, and, where that is the chapter of a
/// split, the folder of the split as well if nothing is in it (a split that was queued and
/// never ran, or failed at its first chapter, leaves no empty folder behind); a folder with
/// chapters whole in it stays.
fn let_go_of_temp(temp: &Path) {
    remove_quietly(temp);
    if temp.file_name().is_some_and(|name| name == CHAPTER_PART)
        && let Some(folder) = temp.parent()
    {
        let _ = std::fs::remove_dir(folder);
    }
}

/// What a job that is taken out of the line before it ran leaves: the folder of a split,
/// made when it was queued, empty.
fn let_go_of_queued(work: &Work) {
    if let Work::Operation(work) = work
        && let What::Split { .. } = &work.what
    {
        let _ = std::fs::remove_dir(&work.output);
    }
}

/// A job as the protocol says it, from its record and, for one that runs, its progress.
fn job_of(row: &JobRow, live: Option<(JobProgress, Option<f64>)>) -> MediaJob {
    let error = row.error_code.as_deref().map(|code| {
        let code = ErrorCode::ALL
            .iter()
            .copied()
            .find(|known| known.as_str() == code)
            .unwrap_or(ErrorCode::Internal);
        ErrorBody::new(code, row.error_detail.clone().unwrap_or_default())
    });
    let (percent, out_time_s) = match live {
        Some((progress, duration)) => (progress.percent_of(duration), progress.out_time_s()),
        None => ((row.status == JobState::Completed).then_some(100), None),
    };
    let output = (row.status == JobState::Completed)
        .then_some(row.output_path.as_deref())
        .flatten()
        .and_then(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().into_owned());
    MediaJob {
        id: u64::try_from(row.id).unwrap_or(0),
        download: row.download_id.and_then(|id| u64::try_from(id).ok()),
        kind: row.kind,
        state: row.status,
        percent,
        out_time_s,
        output,
        error,
        created_at: u64::try_from(row.created_at).unwrap_or(0),
        finished_at: row.finished_at.and_then(|at| u64::try_from(at).ok()),
    }
}

/// A merge, run to its end beside the line: FFmpeg through the wrapper under the share, the
/// output verified by FFprobe and renamed to the name the download has (the next free number
/// where that is taken by now), the temporary file removed on any failure or cancel.
async fn merge_task(
    merge: &Merge,
    temp: &Path,
    share: Share,
    mut cancelled: watch::Receiver<bool>,
    on_progress: impl FnMut(JobProgress),
) -> Ended {
    remove_quietly(temp);
    let order = MergeOrder {
        video: merge.video.clone(),
        audio: merge.audio.clone(),
        temp: temp.to_path_buf(),
        container: merge.container,
        share,
    };
    let run = merge_run(&merge.ffmpeg, &merge.tools_folder, &order);
    let mut watch = Watch::of(temp);
    let longer = merge.longer_duration;
    // When the progress reached the end of the longer input: from then on the trailer is
    // allowed its time (section 4.12). Shared by the two closures, which run one at a time;
    // a mutex since the task is sent between threads.
    let reached_the_end_at: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let reached = || {
        *reached_the_end_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let mut on_progress = on_progress;
    let ended = run_job(
        &SystemStarter,
        &run,
        |progress| {
            if reached().is_none()
                && let (Some(out_time_us), Some(longer)) = (progress.out_time_us, longer)
                && out_time_us as f64 / 1_000_000.0 >= longer - 1.0
            {
                *reached_the_end_at
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
            }
            on_progress(progress);
        },
        || {
            // Writing in silence: at work (section 4.12). Or the trailer of a large output,
            // allowed at the rate a disk writes.
            if watch.still_working() {
                return true;
            }
            match (reached(), std::fs::metadata(temp)) {
                (Some(since), Ok(metadata)) => {
                    let allowed = Duration::from_secs(metadata.len() / TRAILER_RATE + 1);
                    since.elapsed() < allowed
                }
                _ => false,
            }
        },
        async {
            while !*cancelled.borrow() {
                if cancelled.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        },
    )
    .await;
    let ended = match ended {
        Ok(TransferEnd::Told) => {
            remove_quietly(temp);
            return Ended::Cancelled;
        }
        Ok(TransferEnd::Ended { code: Some(0), .. }) => Ok(()),
        Ok(TransferEnd::Ended { code, stderr_tail }) => {
            let last = stderr_tail
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.chars().take(200).collect::<String>())
                .unwrap_or_default();
            Err((
                ErrorCode::ToolFailed,
                match (code, last.is_empty()) {
                    (Some(code), true) => format!("ffmpeg ended with code {code}"),
                    (Some(code), false) => format!("ffmpeg ended with code {code}, saying {last:?}"),
                    (None, true) => "ffmpeg was ended by the system, with no code".to_owned(),
                    (None, false) => format!("ffmpeg was ended by the system, saying {last:?}"),
                },
            ))
        }
        Err(error) => Err((code_of(&error), error.to_string())),
    };
    if let Err((code, detail)) = ended {
        remove_quietly(temp);
        return Ended::Failed { code, detail };
    }
    // The output is a file of more than zero bytes, with both streams and the duration of
    // the longer input (section 4.9).
    match std::fs::metadata(temp) {
        Ok(metadata) if metadata.is_file() && metadata.len() > 0 => {}
        _ => {
            remove_quietly(temp);
            return Ended::Failed {
                code: ErrorCode::ToolFailed,
                detail: "ffmpeg ended well, and the file it was to write is not there".to_owned(),
            };
        }
    }
    let verified = match probe_file(
        &SystemStarter,
        &probe_file_run(&merge.ffprobe, &merge.tools_folder, temp),
    )
    .await
    {
        Ok(info) => verify_merge(&info, longer).map_err(|why| why.to_string()),
        Err(error) => Err(format!("the merged file could not be read by ffprobe: {error}")),
    };
    if let Err(why) = verified {
        remove_quietly(temp);
        return Ended::Failed {
            code: ErrorCode::ToolFailed,
            detail: why,
        };
    }
    let output = free_name(&merge.output);
    match std::fs::rename(temp, &output) {
        Ok(()) => Ended::Completed { output },
        Err(error) => {
            remove_quietly(temp);
            Ended::Failed {
                code: ErrorCode::FsPermission,
                detail: format!("the merged file could not be given its name: {error}"),
            }
        }
    }
}

/// Where an operation writes while it runs: `<output>.part` beside a file, and
/// `<folder>/chapter.part` inside the folder of a split, where every chapter is written in
/// turn and renamed as its run ends, so that the record names one temporary file. The
/// folder of a split is the one settled when the job was queued (`queue_operation`), so that
/// what the record names is where the job writes, whatever folder of that name was there
/// before (the audit of 9C, M-b).
pub(super) fn temp_of_work(work: &OperationWork) -> PathBuf {
    match &work.what {
        What::One(_) => temp_of(&work.output),
        What::Split { .. } => work.output.join(CHAPTER_PART),
    }
}

/// An operation of the user's, run to its end beside the line: one run of FFmpeg through the
/// wrapper under the share, the output renamed to the name the user was shown (the next free
/// number where that is taken by now); for a split one run a chapter into the folder settled
/// when the job was queued, each chapter renamed as its run ends, a cancel in the middle
/// keeping the chapters already whole (section 4.6). The temporary file is removed on any
/// failure or cancel, and with it the folder of a split that holds nothing; the source is
/// never touched.
async fn operation_task(
    work: &OperationWork,
    temp: &Path,
    share: Share,
    mut cancelled: watch::Receiver<bool>,
    mut on_progress: impl FnMut(JobProgress),
) -> Ended {
    match &work.what {
        What::One(operation) => {
            remove_quietly(temp);
            let order = OperationOrder {
                input: work.input.clone(),
                temp: temp.to_path_buf(),
                operation: operation.clone(),
                share,
            };
            let run = operation_run(&work.ffmpeg, &work.tools_folder, &order);
            if let Err(ended) = one_run(&run, temp, &mut cancelled, &mut on_progress).await {
                return ended;
            }
            let output = free_name(&work.output);
            match std::fs::rename(temp, &output) {
                Ok(()) => Ended::Completed { output },
                Err(error) => {
                    remove_quietly(temp);
                    Ended::Failed {
                        code: ErrorCode::FsPermission,
                        detail: format!("the output could not be given its name: {error}"),
                    }
                }
            }
        }
        What::Split { muxer, chapters } => {
            let folder = work.output.clone();
            if let Err(error) = std::fs::create_dir_all(&folder) {
                return Ended::Failed {
                    code: ErrorCode::FsPermission,
                    detail: format!("the folder of the chapters could not be made: {error}"),
                };
            }
            let temp = folder.join(CHAPTER_PART);
            // `position` is the chapter under way, and the count of those whole before it.
            for (position, cut) in chapters.iter().enumerate() {
                if *cancelled.borrow() {
                    let_go_of_temp(&temp);
                    tracing::info!(
                        whole = position,
                        of = chapters.len(),
                        "a split was cancelled with chapters whole"
                    );
                    return Ended::Cancelled;
                }
                remove_quietly(&temp);
                let order = OperationOrder {
                    input: work.input.clone(),
                    temp: temp.clone(),
                    operation: Operation::Chapter {
                        start: cut.start,
                        length: cut.length,
                        muxer,
                    },
                    share,
                };
                let run = operation_run(&work.ffmpeg, &work.tools_folder, &order);
                // The progress of the whole: this chapter's start and its own progress.
                let offset = cut.start.saturating_mul(1_000_000);
                let ended = one_run(&run, &temp, &mut cancelled, |progress| {
                    on_progress(JobProgress {
                        out_time_us: progress.out_time_us.map(|us| us.saturating_add(offset)),
                        ..progress
                    });
                })
                .await;
                if let Err(ended) = ended {
                    let_go_of_temp(&temp);
                    if matches!(ended, Ended::Cancelled) {
                        tracing::info!(
                            whole = position,
                            of = chapters.len(),
                            "a split was cancelled with chapters whole"
                        );
                    }
                    return ended;
                }
                let chapter = free_name(&folder.join(&cut.name));
                if let Err(error) = std::fs::rename(&temp, &chapter) {
                    let_go_of_temp(&temp);
                    return Ended::Failed {
                        code: ErrorCode::FsPermission,
                        detail: format!("chapter {} could not be given its name: {error}", position + 1),
                    };
                }
            }
            Ended::Completed { output: folder }
        }
    }
}

/// One run of FFmpeg for a job: the tool followed through its progress, ended by force on a
/// cancel, the output a file of more than zero bytes at the end; the temporary file removed
/// where it is not.
///
/// # Errors
///
/// How the job ended, where it did not complete.
async fn one_run(
    run: &media_manager::tools::Run,
    temp: &Path,
    cancelled: &mut watch::Receiver<bool>,
    on_progress: impl FnMut(JobProgress),
) -> Result<(), Ended> {
    let mut watch = Watch::of(temp);
    let ended = run_job(
        &SystemStarter,
        run,
        on_progress,
        || watch.still_working(),
        async {
            while !*cancelled.borrow() {
                if cancelled.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        },
    )
    .await;
    match ended {
        Ok(TransferEnd::Told) => {
            remove_quietly(temp);
            Err(Ended::Cancelled)
        }
        Ok(TransferEnd::Ended { code: Some(0), .. }) => match std::fs::metadata(temp) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => Ok(()),
            _ => {
                remove_quietly(temp);
                Err(Ended::Failed {
                    code: ErrorCode::ToolFailed,
                    detail: "ffmpeg ended well, and the file it was to write is not there".to_owned(),
                })
            }
        },
        Ok(TransferEnd::Ended { code, stderr_tail }) => {
            remove_quietly(temp);
            let last = stderr_tail
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(|line| line.chars().take(200).collect::<String>())
                .unwrap_or_default();
            Err(Ended::Failed {
                code: ErrorCode::ToolFailed,
                detail: match (code, last.is_empty()) {
                    (Some(code), true) => format!("ffmpeg ended with code {code}"),
                    (Some(code), false) => format!("ffmpeg ended with code {code}, saying {last:?}"),
                    (None, true) => "ffmpeg was ended by the system, with no code".to_owned(),
                    (None, false) => format!("ffmpeg was ended by the system, saying {last:?}"),
                },
            })
        }
        Err(error) => {
            remove_quietly(temp);
            Err(Ended::Failed {
                code: code_of(&error),
                detail: error.to_string(),
            })
        }
    }
}

/// A thumbnail from a file (section 4.6): one frame a tenth of the way in, as a JPEG into the
/// cache of 8D, admitted as a fetched picture is admitted: sniffed as a JPEG, at most
/// [`thumbnails::MOST_BYTES`], the cache trimmed to its cap after.
async fn thumbnail_task(
    work: &ThumbnailWork,
    temp: &Path,
    share: Share,
    mut cancelled: watch::Receiver<bool>,
) -> Ended {
    if let Err(error) = std::fs::create_dir_all(work.cache.folder()) {
        return Ended::Failed {
            code: ErrorCode::FsPermission,
            detail: format!("the cache of the thumbnails could not be made: {error}"),
        };
    }
    remove_quietly(temp);
    let order = OperationOrder {
        input: work.input.clone(),
        temp: temp.to_path_buf(),
        operation: Operation::Thumbnail { at: work.at },
        share: Share { threads: 1, ..share },
    };
    let run = operation_run(&work.ffmpeg, &work.tools_folder, &order);
    if let Err(ended) = one_run(&run, temp, &mut cancelled, |_| {}).await {
        return ended;
    }
    let admitted = match std::fs::metadata(temp) {
        Ok(metadata) if metadata.len() > thumbnails::MOST_BYTES => Err(format!(
            "the picture is {} bytes, more than the {} the cache admits",
            metadata.len(),
            thumbnails::MOST_BYTES
        )),
        Ok(_) => match std::fs::read(temp) {
            Ok(bytes) if thumbnails::sniff(&bytes) == Some(ipc_protocol::ThumbnailKind::Jpeg) => Ok(()),
            Ok(_) => Err("what ffmpeg wrote is not a JPEG".to_owned()),
            Err(error) => Err(format!("the picture could not be read: {error}")),
        },
        Err(error) => Err(format!("the picture is not there: {error}")),
    };
    if let Err(why) = admitted {
        remove_quietly(temp);
        return Ended::Failed {
            code: ErrorCode::ToolFailed,
            detail: why,
        };
    }
    match std::fs::rename(temp, &work.place) {
        Ok(()) => {
            work.cache.trim();
            Ended::Completed {
                output: work.place.clone(),
            }
        }
        Err(error) => {
            remove_quietly(temp);
            Ended::Failed {
                code: ErrorCode::FsPermission,
                detail: format!("the picture could not be put into the cache: {error}"),
            }
        }
    }
}

/// `wanted` where nothing is at it, else the next free numbered name beside it (section 4.9:
/// a job never asks and never overwrites).
pub(super) fn free_name(wanted: &Path) -> PathBuf {
    if std::fs::symlink_metadata(wanted).is_err() {
        return wanted.to_path_buf();
    }
    let folder = wanted.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    let name = wanted
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "media".to_owned());
    for count in 1..=9_999 {
        let candidate = folder.join(download_engine::naming::numbered(&name, count));
        if std::fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    wanted.to_path_buf()
}

/// What FFprobe says of a stream file, for the merge's order: the codec of its one stream of
/// `kind`, and its duration.
pub(super) async fn stream_facts(
    ffprobe: &Path,
    tools_folder: &Path,
    file: &Path,
) -> Result<FileInfo, String> {
    probe_file(&SystemStarter, &probe_file_run(ffprobe, tools_folder, file))
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_is_said_from_its_record_and_its_progress() {
        // Paths of this system's form on the record, so that the name of the output is read
        // as the system reads one (a `C:\\Films\\clip.mp4` is one name on Linux).
        let films = std::env::current_dir().unwrap().join("Films");
        let in_films = |name: &str| films.join(name).to_string_lossy().into_owned();
        let row = JobRow {
            id: 12,
            download_id: Some(3),
            kind: JobKind::Merge,
            input_paths: "[]".to_owned(),
            output_path: Some(in_films("clip.mp4")),
            temp_path: Some(in_films("clip.mp4.part")),
            options: "{}".to_owned(),
            status: JobState::Running,
            error_code: None,
            error_detail: None,
            created_at: 1_000,
            finished_at: None,
        };
        let progress = JobProgress {
            out_time_us: Some(15_000_000),
            total_size: Some(1_000),
            ended: false,
        };
        let job = job_of(&row, Some((progress, Some(60.0))));
        assert_eq!(
            (job.id, job.download, job.kind, job.state),
            (12, Some(3), JobKind::Merge, JobState::Running)
        );
        assert_eq!(
            (job.percent, job.out_time_s, job.output),
            (Some(25), Some(15), None)
        );
        let done = JobRow {
            status: JobState::Completed,
            output_path: Some(in_films("clip (2).mp4")),
            finished_at: Some(2_000),
            ..row.clone()
        };
        let job = job_of(&done, None);
        assert_eq!(
            (job.percent, job.output.as_deref(), job.finished_at),
            (Some(100), Some("clip (2).mp4"), Some(2_000))
        );
        let failed = JobRow {
            status: JobState::Failed,
            error_code: Some("tool_failed".to_owned()),
            error_detail: Some("ffmpeg ended with code 1".to_owned()),
            download_id: None,
            ..row
        };
        let job = job_of(&failed, None);
        assert_eq!(job.download, None);
        assert_eq!(
            job.error.as_ref().map(|error| error.code),
            Some(ErrorCode::ToolFailed)
        );
        assert_eq!(job.output, None);
    }

    #[test]
    fn a_program_that_could_not_be_started_is_missing_and_one_that_could_not_be_held_has_failed() {
        let not_there = RunError::NotStarted(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no such program",
        ));
        assert_eq!(code_of(&not_there), ErrorCode::ToolMissing);
        let not_held = RunError::NotHeld(std::io::Error::other(platform_services::NotHeld {
            reason: "access is denied".to_owned(),
        }));
        assert_eq!(code_of(&not_held), ErrorCode::ToolFailed);
        assert_eq!(
            code_of(&RunError::Stalled(Duration::from_secs(120))),
            ErrorCode::ToolFailed
        );
        assert_eq!(
            code_of(&RunError::OutputTooLarge { limit: 1 }),
            ErrorCode::OutputTooLarge
        );
    }

    #[test]
    fn a_name_that_is_taken_is_given_the_next_free_number_and_the_temporary_file_stands_beside() {
        let folder = test_support::scratch_dir();
        let wanted = folder.path().join("clip.mp4");
        assert_eq!(free_name(&wanted), wanted);
        std::fs::write(&wanted, b"taken").unwrap();
        let next = free_name(&wanted);
        assert_ne!(next, wanted);
        assert_eq!(next.parent(), wanted.parent());
        std::fs::write(&next, b"taken too").unwrap();
        assert_ne!(free_name(&wanted), next);
        assert_eq!(temp_of(&wanted), folder.path().join("clip.mp4.part"));
    }
}
