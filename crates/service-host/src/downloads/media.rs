//! The media manager's probe and thumbnails, as the download service serves them (Phase 8,
//! subphase 8D; docs/phase-8-plan.md, sections 2.13 and 4.7; docs/api.md, section 1.23):
//! `media.probe`, which asks yt-dlp what an address is and answers with the item and its
//! formats, or with the playlist to import; `media.thumbnail`, which answers the picture of a
//! download or a playlist on record, fetched on the first ask into the cache; and what the rows
//! of the lists say of the media a download is, kept here beside the rows for the Videos and
//! Music views.
//!
//! Both words wait for a program or a server, so each is answered beside the service's task.
//! One probe runs at a time: each is a start of the tool, which the official build pays with
//! some fifty megabytes unpacked into its temporary folder (Decision J). The acknowledgement of
//! the Media page gates the probe (Decision M); the thumbnails of what is on record are served
//! without it, since what is on record was acknowledged when it was put there.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ipc_protocol::{
    ErrorBody, ErrorCode, JsRuntimeChoice, MediaProbeParams, MediaProbeResult, MediaRow,
    MediaThumbnailParams, ProbeKind, Thumbnail, Tool,
};
use media_manager::media::{
    Cache, ProbeFailure, Probed, ProbedItem, ThumbnailError, base64, probe_run, read,
};
use media_manager::tools::{FetchError, Fetcher, Inventory, RunError, SystemStarter, execute, make_folders};
use storage::Database;

use super::{Faults, Service, encode};
use crate::router::Responder;

/// How many probed items are kept in memory for the transfers that follow (subphase 8E), the
/// most recent first.
const RECENT_PROBES: usize = 50;

/// The items probed most recently, each with the address it was asked at, the newest first.
type Recent = Arc<Mutex<VecDeque<(String, Arc<ProbedItem>)>>>;

/// What the service holds of the media manager beside the tools.
pub(super) struct Media {
    /// The cache of thumbnails under the data folder.
    cache: Cache,
    /// What the thumbnails are fetched through: the engine's network code, or a test's own.
    fetcher: Arc<dyn Fetcher>,
    /// Whether a probe is under way: one at a time.
    probing: Arc<AtomicBool>,
    /// What the rows of the lists say of each download that is media, by its number: read at a
    /// start, written over as the media manager records more (subphase 8E), let go of with the
    /// download. Behind an `Arc`, so that a list read beside the task has it as it was.
    rows: Arc<HashMap<u64, MediaRow>>,
    /// The items probed most recently, by the address asked: what a transfer needs of a format
    /// and the thumbnail's address, which the answer of the probe does not carry (read by the
    /// transfers of subphase 8E).
    recent: Recent,
}

impl Media {
    /// The media manager over the thumbnail cache in `thumbnails`, fetching through `fetcher`,
    /// with what the database says of the media every download is.
    pub(super) async fn new(
        thumbnails: PathBuf,
        fetcher: Arc<dyn Fetcher>,
        database: &Database,
        faults: &Faults,
    ) -> Self {
        let mut rows = HashMap::new();
        match database.media_rows().await {
            Ok(records) => {
                for record in records {
                    rows.insert(
                        u64::try_from(record.download_id).unwrap_or(0),
                        MediaRow {
                            title: record.title,
                            creator: record.creator,
                            kind: record.kind,
                            duration: record.duration.and_then(|seconds| u64::try_from(seconds).ok()),
                            resolution: record.resolution,
                        },
                    );
                }
            }
            Err(error) => {
                let _ = faults.internal("reading what the rows say of the media", &error);
            }
        }
        Self {
            cache: Cache::new(thumbnails),
            fetcher,
            probing: Arc::new(AtomicBool::new(false)),
            rows: Arc::new(rows),
            recent: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// What the row of download `id` says of the media it is, if it is any.
    pub(super) fn row_of(&self, id: u64) -> Option<MediaRow> {
        self.rows.get(&id).cloned()
    }

    /// What the rows say of every download that is media, as it is now, for a list read beside
    /// the task.
    pub(super) fn rows(&self) -> Arc<HashMap<u64, MediaRow>> {
        Arc::clone(&self.rows)
    }

    /// A download is gone, and with it what its row said.
    pub(super) fn forget(&mut self, id: u64) {
        if self.rows.contains_key(&id) {
            Arc::make_mut(&mut self.rows).remove(&id);
        }
    }
}

/// Keeps a probed item among the most recent, the newest first, in place of one probed at the
/// same address before.
fn remember(recent: &Recent, address: String, item: ProbedItem) {
    let mut recent = recent.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    recent.retain(|(asked, _)| *asked != address);
    recent.push_front((address, Arc::new(item)));
    recent.truncate(RECENT_PROBES);
}

/// What a probe that failed is answered with.
fn probe_refusal(failure: &ProbeFailure) -> ErrorBody {
    match failure {
        ProbeFailure::Run(RunError::OutputTooLarge { limit }) => ErrorBody::new(
            ErrorCode::OutputTooLarge,
            format!("the tool printed more than the {limit} bytes a probe may, and was ended"),
        ),
        ProbeFailure::Run(error) => ErrorBody::new(ErrorCode::ToolFailed, error.to_string()),
        ProbeFailure::Ended { .. } | ProbeFailure::NoCode | ProbeFailure::Read(_) => {
            ErrorBody::new(ErrorCode::ToolFailed, failure.to_string())
        }
    }
}

/// What the engine's judgement of an address or a proxy is answered with: the engine's own
/// words, under its own code.
fn judged(failure: &download_engine::Failure) -> ErrorBody {
    ErrorBody::new(failure.code, failure.detail.clone())
}

/// What a thumbnail that was not had is answered with.
fn thumbnail_refusal(error: &ThumbnailError) -> ErrorBody {
    match error {
        ThumbnailError::NotSecure => ErrorBody::new(ErrorCode::UrlBlocked, error.to_string()),
        ThumbnailError::Fetch(FetchError::Refused(reason)) => {
            ErrorBody::new(ErrorCode::UrlBlocked, reason.clone())
        }
        ThumbnailError::Fetch(FetchError::Status(status)) => ErrorBody::new(
            ErrorCode::HttpError,
            format!("the source answered {status} for the thumbnail"),
        ),
        ThumbnailError::Fetch(FetchError::TooLarge { cap }) => ErrorBody::new(
            ErrorCode::SizeLimit,
            format!("the thumbnail is larger than the {cap} bytes one may be"),
        ),
        ThumbnailError::Fetch(error) => ErrorBody::new(ErrorCode::NetReset, error.to_string()),
        ThumbnailError::NotAPicture => ErrorBody::new(ErrorCode::HttpError, error.to_string()),
        ThumbnailError::Io(error) => ErrorBody::new(ErrorCode::FsPermission, error.to_string()),
    }
}

impl Service {
    /// `media.probe`: asks the tool what the address is, once the Media page's words were
    /// acknowledged, the address judged, the proxy judged and the tool found; answers with the
    /// item and its formats, or with the playlist to import.
    pub(super) fn media_probe(&mut self, params: MediaProbeParams, respond: Responder) {
        if self.settings.media.acknowledged.is_none() {
            respond.answer(Err(ErrorBody::new(
                ErrorCode::NotAcknowledged,
                "the words of the Media page have not been acknowledged",
            )));
            return;
        }
        let address = match self.engine.probe_address(&params.url) {
            Ok(address) => address,
            Err(failure) => {
                respond.answer(Err(judged(&failure)));
                return;
            }
        };
        let proxy = match self.engine.proxy_for_tool(&address) {
            Ok(proxy) => proxy,
            Err(failure) => {
                respond.answer(Err(judged(&failure)));
                return;
            }
        };
        if self
            .media
            .probing
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            respond.answer(Err(ErrorBody::conflict(
                "an address is being probed already; one at a time",
            )));
            return;
        }
        let inventory = Arc::clone(&self.tools.inventory);
        let choice = self.settings.media.js_runtime;
        let probing = Arc::clone(&self.media.probing);
        let recent = Arc::clone(&self.media.recent);
        self.beside(async move {
            let answer = probe(&inventory, choice, proxy, &address).await;
            probing.store(false, Ordering::Release);
            let answer = match answer {
                Ok(Probed::Single(item)) => {
                    tracing::info!(
                        formats = item.item.formats.len(),
                        kind = %item.item.kind,
                        "an address was probed: one item"
                    );
                    let result = MediaProbeResult {
                        kind: ProbeKind::Single,
                        item: Some(item.item.clone()),
                        playlist: None,
                    };
                    remember(&recent, address, *item);
                    encode(result)
                }
                Ok(Probed::Playlist(playlist)) => {
                    tracing::info!(count = ?playlist.preview.count, "an address was probed: a playlist");
                    encode(MediaProbeResult {
                        kind: ProbeKind::Playlist,
                        item: None,
                        playlist: Some(playlist.preview),
                    })
                }
                Err(refusal) => Err(refusal),
            };
            respond.answer(answer);
        });
    }

    /// `media.thumbnail`: the picture of a download or a playlist on record, from the cache,
    /// or fetched into it on this first ask.
    pub(super) fn media_thumbnail(&mut self, params: MediaThumbnailParams, respond: Responder) {
        let database = Arc::clone(&self.database);
        let faults = self.faults.clone();
        let cache = self.media.cache.clone();
        let fetcher = Arc::clone(&self.media.fetcher);
        self.beside(async move {
            let found = match (params.download, params.playlist) {
                (Some(download), _) => database
                    .media_metadata(i64::try_from(download).unwrap_or(i64::MAX))
                    .await
                    .map(|row| row.and_then(|row| row.thumbnail_path))
                    .map_err(|error| faults.internal("media.thumbnail", &error)),
                (None, Some(playlist)) => database
                    .playlist(i64::try_from(playlist).unwrap_or(i64::MAX))
                    .await
                    .map(|row| row.and_then(|row| row.thumbnail_path))
                    .map_err(|error| faults.internal("media.thumbnail", &error)),
                (None, None) => Err(ErrorBody::bad_request(
                    "one of download and playlist must be named",
                )),
            };
            let answer = match found {
                Ok(Some(address)) => match cache.get(fetcher.as_ref(), &address).await {
                    Ok((kind, bytes)) => encode(Thumbnail {
                        kind,
                        bytes: base64(&bytes),
                    }),
                    Err(error) => {
                        tracing::warn!(%error, "a thumbnail was not had");
                        Err(thumbnail_refusal(&error))
                    }
                },
                Ok(None) => Err(ErrorBody::new(
                    ErrorCode::NotFound,
                    "nothing on record names a thumbnail for that",
                )),
                Err(refusal) => Err(refusal),
            };
            drop(database);
            respond.answer(answer);
        });
    }
}

/// One probe: the tool found, the runtime found where there is one, the run, and what it
/// printed read.
async fn probe(
    inventory: &Inventory,
    choice: JsRuntimeChoice,
    proxy: Option<String>,
    address: &str,
) -> Result<Probed, ErrorBody> {
    let Some(yt_dlp) = inventory.find(Tool::YtDlp, choice).await else {
        return Err(ErrorBody::new(
            ErrorCode::ToolMissing,
            "yt-dlp is not installed: fetch it on the Media page, or name your own copy",
        ));
    };
    if yt_dlp.too_old {
        return Err(ErrorBody::new(
            ErrorCode::ToolMissing,
            format!(
                "the yt-dlp found is {}, older than the program needs: fetch the pinned release on the Media page",
                yt_dlp.version
            ),
        ));
    }
    let runtime = inventory
        .find(Tool::JsRuntime, choice)
        .await
        .filter(|found| !found.too_old)
        .and_then(|found| Some((found.runtime?, found.path)));
    let tools_folder = inventory.folder().to_path_buf();
    if let Err(error) = make_folders(&tools_folder) {
        return Err(ErrorBody::new(
            ErrorCode::FsPermission,
            format!("the tools folder could not be written: {error}"),
        ));
    }
    let run = probe_run(&yt_dlp.path, &tools_folder, runtime, proxy, address);
    let outcome = match execute(&SystemStarter, &run).await {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::warn!(%error, "a probe came to no outcome");
            return Err(probe_refusal(&ProbeFailure::Run(error)));
        }
    };
    match outcome.code {
        Some(0) => {}
        Some(code) => {
            let failure = ProbeFailure::Ended {
                code,
                last: last_line_of(&outcome.stderr_tail),
            };
            tracing::warn!(%failure, "a probe failed");
            return Err(probe_refusal(&failure));
        }
        None => return Err(probe_refusal(&ProbeFailure::NoCode)),
    }
    read(&outcome.stdout, address).map_err(|error| {
        tracing::warn!(%error, "what a probe printed was not read");
        probe_refusal(&ProbeFailure::Read(error))
    })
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
