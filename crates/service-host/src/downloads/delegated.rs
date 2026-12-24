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
use ipc_protocol::{JsRuntimeChoice, NoteKind, Tool};
use media_manager::media::{TransferEnd, TransferOrder, leftovers_of, transfer, transfer_run, with_suffix};
use media_manager::tools::{Inventory, RunError, SystemStarter, make_folders};
use storage::{Database, DownloadPatch, DownloadRow, Durability, Occasion};
use tokio::sync::{mpsc, watch};

use super::{Ended, Faults, Tell, number};

/// What a delegated transfer is started with: the download as its record has it, the format
/// its metadata names, the tools, and what the service judged of its proxy.
pub(super) struct Start {
    pub(super) id: u64,
    pub(super) row: DownloadRow,
    /// The format, by the source's name, or a selector of the tool's own.
    pub(super) format: String,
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

struct Transfer {
    id: u64,
    row: DownloadRow,
    format: String,
    inventory: Arc<Inventory>,
    choice: JsRuntimeChoice,
    proxy: Result<Option<String>, Failure>,
    own_limit: Option<u64>,
    queue_limit: Option<SharedLimit>,
    whole_limit: Option<u64>,
    database: Arc<Database>,
    faults: Faults,
    engine: download_engine::Engine,
}

impl Transfer {
    fn new(start: Start) -> Self {
        Self {
            id: start.id,
            own_limit: start.row.speed_limit,
            row: start.row,
            format: start.format,
            inventory: start.inventory,
            choice: start.choice,
            proxy: start.proxy,
            queue_limit: start.queue_limit,
            whole_limit: start.whole_limit,
            database: start.database,
            faults: start.faults,
            engine: start.engine,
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

    async fn run(
        mut self,
        mut told: mpsc::UnboundedReceiver<Tell>,
        numbers: &watch::Sender<Progress>,
    ) -> Outcome {
        // The tool, and the runtime where there is one.
        let Some(yt_dlp) = self.inventory.find(Tool::YtDlp, self.choice).await else {
            return self
                .failed(
                    ErrorCode::ToolMissing,
                    "yt-dlp is not installed: fetch it on the Media page, or name your own copy, and start the \
                     download again"
                        .to_owned(),
                )
                .await;
        };
        if yt_dlp.too_old {
            return self
                .failed(
                    ErrorCode::ToolMissing,
                    format!(
                        "the yt-dlp found is {}, older than the program needs: fetch the pinned release on the \
                         Media page",
                        yt_dlp.version
                    ),
                )
                .await;
        }
        let runtime = self
            .inventory
            .find(Tool::JsRuntime, self.choice)
            .await
            .filter(|found| !found.too_old)
            .and_then(|found| Some((found.runtime?, found.path)));
        let proxy = match self.proxy.clone() {
            Ok(proxy) => proxy,
            Err(failure) => return self.failed(failure.code, failure.detail).await,
        };
        let tools_folder = self.inventory.folder().to_path_buf();
        if let Err(error) = make_folders(&tools_folder) {
            return self
                .failed(
                    ErrorCode::FsPermission,
                    format!("the tools folder could not be written: {error}"),
                )
                .await;
        }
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
        let (name, resume) = match self.row.part_path.as_deref() {
            Some(part) if Path::new(part).exists() => (name, true),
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
        }
        if resume {
            first = first.happened(Occasion::TakenUp {
                held: self.row.downloaded_size,
            });
        }
        self.write(first).await;
        let mut held = if resume { self.row.downloaded_size } else { 0 };
        let mut resume = resume;

        loop {
            let order = TransferOrder {
                address: self.row.url.clone(),
                format: self.format.clone(),
                output: output.clone(),
                resume,
                limit: self.limit(),
                runtime: runtime.clone(),
                proxy: proxy.clone(),
            };
            let run = transfer_run(&yt_dlp.path, &tools_folder, &order);
            tracing::info!(
                download = self.id,
                resume,
                limit = ?order.limit,
                "a delegated transfer starts the tool"
            );
            let mut reason: Option<Reason> = None;
            let mut said_downloading = held > 0;
            let mut checkpointed = held;
            let mut last_checkpoint = tokio::time::Instant::now();
            let on_progress = |progress: media_manager::tools::Progress| {
                let Some(bytes) = progress.downloaded else {
                    return;
                };
                numbers.send_replace(Progress {
                    state: DownloadState::Downloading,
                    bytes,
                    total: progress.total.or(progress.estimate),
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
                            if now.bytes > checkpointed || (now.bytes > 0 && !said_downloading) {
                                let due = last_checkpoint.elapsed() >= CHECKPOINT_EVERY;
                                if !said_downloading {
                                    said_downloading = true;
                                    self.write(
                                        DownloadPatch::new()
                                            .status(DownloadState::Downloading)
                                            .error(None)
                                            .attention(None),
                                    )
                                    .await;
                                }
                                if due || !said_downloading {
                                    self.checkpoint(now.bytes, now.total).await;
                                    checkpointed = now.bytes;
                                    last_checkpoint = tokio::time::Instant::now();
                                }
                            }
                        }
                    }
                }
            };
            let ended = transfer(&SystemStarter, &run, on_progress, until).await;
            let now = *numbers.borrow();
            held = held.max(now.bytes);
            match ended {
                Ok(TransferEnd::Told) => {
                    let reason = reason.unwrap_or(Reason::Requeue);
                    tracing::info!(
                        download = self.id,
                        ?reason,
                        bytes = held,
                        "a delegated transfer ended the tool"
                    );
                    match reason {
                        Reason::Limits => {
                            // Started again with the new limit, from where the part file is.
                            resume = part.exists();
                            self.checkpoint(held, now.total).await;
                            continue;
                        }
                        Reason::Pause => {
                            self.checkpoint(held, now.total).await;
                            self.write(
                                DownloadPatch::new()
                                    .status(DownloadState::Paused)
                                    .error(None)
                                    .attention(None)
                                    .clean_stop(true, None),
                            )
                            .await;
                            return Outcome::Paused;
                        }
                        Reason::Requeue => {
                            self.checkpoint(held, now.total).await;
                            self.write(
                                DownloadPatch::new()
                                    .status(DownloadState::Queued)
                                    .error(None)
                                    .attention(None)
                                    .clean_stop(true, None),
                            )
                            .await;
                            return Outcome::Requeued;
                        }
                        Reason::Stop => {
                            // What the tool left goes with the stop; the record holds nothing
                            // of the file any more.
                            remove_leftovers(&output);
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
                            return Outcome::Stopped;
                        }
                    }
                }
                Ok(TransferEnd::Ended { code: Some(0), .. }) => return self.completed(&output).await,
                Ok(TransferEnd::Ended { code, stderr_tail }) => {
                    let last = last_line_of(&stderr_tail);
                    let detail = match (code, last.is_empty()) {
                        (Some(code), true) => format!("yt-dlp ended with code {code}"),
                        (Some(code), false) => format!("yt-dlp ended with code {code}, saying {last:?}"),
                        (None, true) => "yt-dlp was ended by the system, with no code".to_owned(),
                        (None, false) => format!("yt-dlp was ended by the system, saying {last:?}"),
                    };
                    self.checkpoint(held, now.total).await;
                    return self.failed(ErrorCode::ToolFailed, detail).await;
                }
                Err(error) => {
                    let code = match error {
                        RunError::NotStarted(_) => ErrorCode::ToolMissing,
                        RunError::OutputTooLarge { .. } => ErrorCode::OutputTooLarge,
                        _ => ErrorCode::ToolFailed,
                    };
                    self.checkpoint(held, now.total).await;
                    return self.failed(code, error.to_string()).await;
                }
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
    /// states no digest.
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
        let origin_mark = platform_services::mark_as_downloaded(output);
        let mut patch = DownloadPatch::new()
            .status(DownloadState::Completed)
            .error(None)
            .attention(None)
            .part_path(None)
            .integrity(IntegrityLevel::Unverified)
            .completed_at(Some(unix_milliseconds()))
            .clean_stop(true, None);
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
/// fragments. What cannot be removed is in the log.
pub(super) fn remove_leftovers(output: &Path) {
    for path in leftovers_of(output) {
        if let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!(%error, "a file the tool left could not be removed");
        }
    }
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

#[cfg(test)]
mod tests {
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
}
