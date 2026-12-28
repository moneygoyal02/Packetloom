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

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use download_engine::naming::sanitise;
use download_engine::{DownloadState, NoteKind, Outcome, Progress, name_from_address};
use ipc_protocol::{
    AddOptions, ConflictPolicy, DownloadSummary, ErrorBody, ErrorCode, FormatShape, JsRuntime,
    JsRuntimeChoice, MediaChapter, MediaEnqueueParams, MediaFormat, MediaItem, MediaKind, MediaProbeParams,
    MediaProbeResult, MediaRow, MediaThumbnailParams, ProbeKind, Role, Thumbnail, Tool, TransferWay,
};
use media_manager::media::{
    Cache, Chapter, ProbeFailure, Probed, ProbedItem, ThumbnailError, base64, probe_run, read,
};
use media_manager::tools::{
    FetchError, Fetcher, Found, Inventory, Run, RunError, SystemStarter, execute, make_folders,
};
use serde_json::Value;
use storage::{Database, DownloadPatch, DownloadRow, Durability, MediaMetadataRow, Occasion, SourceKind};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch};

use super::adding::Given;
use super::bridge::First;
use super::waiting::Next;
use super::{Active, Faults, Service, Tell, delegated, encode, number};
use crate::router::Responder;

/// How many probed items are kept in memory for the transfers that follow (subphase 8E), the
/// most recent first.
const RECENT_PROBES: usize = 50;

/// How long a word of the window waits for the probe slot while another probe holds it: a
/// line's probe of one item (subphase 8F), or a probe of the dialog. The slot is given in the
/// order asked, so that a word that waits is served before a line takes the slot again.
const SLOT_PATIENCE: Duration = Duration::from_secs(10);

/// The items probed most recently, each with the address it was asked at, the newest first.
type Recent = Arc<Mutex<VecDeque<(String, Arc<ProbedItem>)>>>;

/// What the service holds of the media manager beside the tools.
pub(super) struct Media {
    /// The cache of thumbnails under the data folder.
    cache: Cache,
    /// What the thumbnails are fetched through: the engine's network code, or a test's own.
    fetcher: Arc<dyn Fetcher>,
    /// The one probe slot: each probe is a start of the tool, and one runs at a time. Taken by
    /// the dialog's probe, by an import or a refresh of a playlist, and by the line of a
    /// playlist for each of its items (subphase 8F), in the order asked.
    pub(super) slot: Arc<Semaphore>,
    /// Whether a line of a playlist holds the slot now: what a word that could not have the
    /// slot in time is told.
    pub(super) a_line_probes: Arc<AtomicBool>,
    /// What the rows of the lists say of each download that is media, by its number: read at a
    /// start, written over as the media manager records more (subphase 8E), let go of with the
    /// download. Behind an `Arc`, so that a list read beside the task has it as it was.
    rows: Arc<HashMap<u64, MediaRow>>,
    /// The items probed most recently, by the address asked: what a transfer needs of a format
    /// and the thumbnail's address, which the answer of the probe does not carry (read by the
    /// transfers of subphase 8E).
    recent: Recent,
    /// The media transfers of the engine's own that are at work and have not had their first
    /// answer yet (subphase 8E): the answer, or an end before one, decides whether the
    /// transfer is handed to the tool.
    pub(super) firsts: HashSet<u64>,
    /// Those that were told to stop for what their first answer was: handed to the tool as
    /// they come to rest.
    pub(super) handing: HashSet<u64>,
    /// The downloads a thumbnail job was queued for in this run (subphase 9C): counted when
    /// the job is queued, not when the picture is first asked for.
    pub(super) thumbnails_made: Arc<Mutex<HashSet<u64>>>,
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
                            delegated: record.delegated.then_some(true),
                            // The job of the download on its row: Phase 9, subphase 9B.
                            job: None,
                        },
                    );
                }
            }
            Err(error) => {
                let _ = faults.internal("reading what the rows say of the media", &error);
            }
        }
        // The job of each download that has one, as its row says it from the start (Phase 9,
        // subphase 9B; Decision E).
        match database.jobs_of_every_download().await {
            Ok(jobs) => {
                for job in jobs {
                    if let Some(row) = rows.get_mut(&u64::try_from(job.download_id).unwrap_or(0)) {
                        row.job = Some(ipc_protocol::MediaJobBrief {
                            id: u64::try_from(job.id).unwrap_or(0),
                            kind: job.kind,
                            state: job.status,
                            percent: (job.status == ipc_protocol::JobState::Completed).then_some(100),
                        });
                    }
                }
            }
            Err(error) => {
                let _ = faults.internal("reading what the rows say of the jobs", &error);
            }
        }
        Self {
            cache: Cache::new(thumbnails),
            fetcher,
            slot: Arc::new(Semaphore::new(1)),
            a_line_probes: Arc::new(AtomicBool::new(false)),
            rows: Arc::new(rows),
            recent: Arc::new(Mutex::new(VecDeque::new())),
            firsts: HashSet::new(),
            handing: HashSet::new(),
            thumbnails_made: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// What the row of download `id` says of its media from here on (subphase 8E): written
    /// when the media manager adds the download, and when its transfer is handed to the tool.
    pub(super) fn remember_row(&mut self, id: u64, row: MediaRow) {
        Arc::make_mut(&mut self.rows).insert(id, row);
    }

    /// Whether a media transfer of the engine's own that ended as `outcome` is to be handed to
    /// the tool: one that was stopped for what its first answer was, or one whose first request
    /// was refused before any answer with the file came (a status the engine does not retry,
    /// or a question of credentials: 401 and 407 are refusals of the file as 403 is, since the
    /// tool asks with a page's own means and the engine has nothing to answer them with). Said
    /// once: the download is then the tool's. A download that was paused, stopped by the user
    /// or queued again before its first answer stays the engine's.
    pub(super) fn hands_to_the_tool(&mut self, id: u64, outcome: &Outcome) -> bool {
        let stopped_for_its_answer = self.handing.remove(&id);
        let refused_at_its_first_request =
            self.firsts.remove(&id) && matches!(outcome, Outcome::Failed(_) | Outcome::NeedsAttention { .. });
        stopped_for_its_answer || refused_at_its_first_request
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
        self.firsts.remove(&id);
        self.handing.remove(&id);
    }
}

/// Takes the one probe slot for a word of the window: at once where it is free, or when the
/// probe that holds it is done, within [`SLOT_PATIENCE`]; after that the word is refused as a
/// `conflict` that says what holds the slot. A line of a playlist waits for the slot without
/// a limit, and after everybody who asked before it ([`super::playlists`]).
pub(super) async fn take_the_slot(
    slot: Arc<Semaphore>,
    a_line_probes: &AtomicBool,
) -> Result<OwnedSemaphorePermit, ErrorBody> {
    take_the_slot_within(slot, a_line_probes, SLOT_PATIENCE).await
}

async fn take_the_slot_within(
    slot: Arc<Semaphore>,
    a_line_probes: &AtomicBool,
    patience: Duration,
) -> Result<OwnedSemaphorePermit, ErrorBody> {
    match tokio::time::timeout(patience, slot.acquire_owned()).await {
        Ok(Ok(permit)) => Ok(permit),
        // The slot is closed only with the service.
        Ok(Err(_)) => Err(ErrorBody::engine_unavailable()),
        Err(_) if a_line_probes.load(Ordering::Acquire) => Err(ErrorBody::conflict(
            "the items of a playlist are being looked up, one at a time; try again in a moment",
        )),
        Err(_) => Err(ErrorBody::conflict(
            "an address is being probed already; one at a time: try again in a moment",
        )),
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
pub(super) fn judged(failure: &download_engine::Failure) -> ErrorBody {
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
        let inventory = Arc::clone(&self.tools.inventory);
        let choice = self.settings.media.js_runtime;
        let slot = Arc::clone(&self.media.slot);
        let a_line_probes = Arc::clone(&self.media.a_line_probes);
        let recent = Arc::clone(&self.media.recent);
        self.beside(async move {
            let permit = match take_the_slot(slot, &a_line_probes).await {
                Ok(permit) => permit,
                Err(refusal) => {
                    respond.answer(Err(refusal));
                    return;
                }
            };
            let answer = probe(&inventory, choice, proxy, &address, probe_run).await;
            drop(permit);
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
        let from_the_file = FromTheFile {
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            jobs: self.jobs.clone(),
            made: Arc::clone(&self.media.thumbnails_made),
        };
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
                // The source named no picture: one taken from the file, once it is there
                // (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.6).
                Ok(None) => match params.download {
                    Some(download) => from_the_file.answer(&database, &cache, download).await,
                    None => Err(ErrorBody::new(
                        ErrorCode::NotFound,
                        "nothing on record names a thumbnail for that",
                    )),
                },
                Err(refusal) => Err(refusal),
            };
            drop(database);
            respond.answer(answer);
        });
    }
}

/// The thumbnail the service takes from the file of a download whose source named no picture
/// (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.6): kept in the cache under the key
/// `file:<the file's absolute path>`, a key that is never fetched; made by a job of the line
/// when the details are first shown, once a run for each download, the answer `not_found`
/// until the job's end, at which the page asks again. A download is counted as made only
/// when its job is queued: asked without FFmpeg, or before the file could be read, it is
/// asked again later, so that FFmpeg fetched in the same run serves it (the audit of 9C,
/// M-e).
struct FromTheFile {
    inventory: Arc<Inventory>,
    choice: JsRuntimeChoice,
    jobs: super::jobs::Line,
    /// The downloads a thumbnail job was queued for in this run, so that one is queued once.
    made: Arc<Mutex<HashSet<u64>>>,
}

impl FromTheFile {
    /// The key of the picture of `file` in the cache.
    fn key_of(file: &std::path::Path) -> String {
        format!("file:{}", file.display())
    }

    async fn answer(&self, database: &Database, cache: &Cache, download: u64) -> Result<Value, ErrorBody> {
        let rows = database
            .download_rows(vec![number(download)])
            .await
            .map_err(|error| ErrorBody::new(ErrorCode::Internal, error.to_string()))?;
        let Some(Some(row)) = rows.into_iter().next() else {
            return Err(ErrorBody::new(
                ErrorCode::NotFound,
                "nothing on record names a thumbnail for that",
            ));
        };
        let none = || {
            Err(ErrorBody::new(
                ErrorCode::NotFound,
                "nothing on record names a thumbnail for that",
            ))
        };
        if row.status != DownloadState::Completed || row.file_name.is_empty() {
            return none();
        }
        let file = std::path::Path::new(&row.destination).join(&row.file_name);
        let key = Self::key_of(&file);
        if let Some((kind, bytes)) = cache.read(&key) {
            return encode(Thumbnail {
                kind,
                bytes: base64(&bytes),
            });
        }
        if !file.is_file() {
            return none();
        }
        let being_taken = || {
            Err(ErrorBody::new(
                ErrorCode::NotFound,
                "the picture is being taken from the file, or could not be: ask again at the end of its job",
            ))
        };
        if self.made(download) {
            return being_taken();
        }
        let (Some(ffmpeg), Some(ffprobe)) = (
            self.inventory.find(Tool::Ffmpeg, self.choice).await,
            self.inventory.find(Tool::Ffprobe, self.choice).await,
        ) else {
            return none();
        };
        if ffmpeg.too_old || ffprobe.too_old {
            return none();
        }
        let tools_folder = self.inventory.folder().to_path_buf();
        if make_folders(&tools_folder).is_err() {
            return none();
        }
        // A tenth of the way in, where the file has a picture and a duration.
        let Ok(info) = super::jobs::stream_facts(&ffprobe.path, &tools_folder, &file).await else {
            return none();
        };
        if !info.has(media_manager::jobs::StreamType::Video) {
            return none();
        }
        let at = info
            .duration
            .map_or(0, |duration| (duration / 10.0).floor() as u64);
        // Counted as made now that a job is queued, and only once: an ask that passed the
        // checks above beside this one queues nothing.
        if !self.mark_made(download) {
            return being_taken();
        }
        self.jobs.thumbnail(super::jobs::ThumbnailWork {
            download,
            input: file,
            place: cache.path_for(&key),
            cache: cache.clone(),
            at,
            ffmpeg: ffmpeg.path,
            tools_folder,
        });
        Err(ErrorBody::new(
            ErrorCode::NotFound,
            "the picture is being taken from the file: ask again at the end of its job",
        ))
    }

    /// Whether a thumbnail job was queued for `download` in this run.
    fn made(&self, download: u64) -> bool {
        self.made
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&download)
    }

    /// Counts `download` as made: `true` where it was not counted before.
    fn mark_made(&self, download: u64) -> bool {
        self.made
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(download)
    }
}

impl Service {
    /// `media.enqueue`: one download for an item that was probed, by its address, with the
    /// format the user chose (docs/phase-8-plan.md, section 4.8): a native transfer of the
    /// format's own address where the engine can make it, a delegated one through the tool
    /// otherwise; the metadata of the item on record beside the download. An item that is
    /// not among the fifty probed most recently is refused: it is looked up first.
    pub(super) async fn media_enqueue(
        &mut self,
        role: Role,
        params: MediaEnqueueParams,
    ) -> Result<Value, ErrorBody> {
        if self.settings.media.acknowledged.is_none() {
            return Err(ErrorBody::new(
                ErrorCode::NotAcknowledged,
                "the words of the Media page have not been acknowledged",
            ));
        }
        let address = self
            .engine
            .probe_address(&params.url)
            .map_err(|failure| judged(&failure))?;
        let probed = {
            let recent = self
                .media
                .recent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            recent
                .iter()
                .find(|(asked, _)| *asked == address)
                .map(|(_, item)| Arc::clone(item))
        };
        let Some(probed) = probed else {
            return Err(ErrorBody::new(
                ErrorCode::NotFound,
                "the address was not looked up: probe it first, and queue what the probe answered",
            ));
        };
        // Somebody is there to be asked about a file of the same name: the policy of the
        // request, or the category's, or the question.
        let summary = self
            .enqueue_probed(role, &probed, &address, &params, ConflictPolicy::Ask)
            .await?;
        encode(summary)
    }

    /// One download for the probed item `probed`, which was probed at `address`, with the
    /// format and the options `params` name: the way `media.enqueue` queues one, and the way
    /// the line of a playlist queues each of its items (subphase 8F), which takes the next free
    /// name for a file of the same name where nothing else is said (`conflict_otherwise`),
    /// since nobody is there to be asked while the line goes on.
    pub(super) async fn enqueue_probed(
        &mut self,
        role: Role,
        probed: &ProbedItem,
        address: &str,
        params: &MediaEnqueueParams,
        conflict_otherwise: ConflictPolicy,
    ) -> Result<DownloadSummary, ErrorBody> {
        let (index, way) = choose_format(&probed.item, params.format.as_deref(), params.audio_only)?;
        let format = &probed.item.formats[index];
        let record = &probed.records[index];
        if format.shape == FormatShape::Pair {
            // The two streams are merged by FFmpeg after the transfer (Phase 9, subphase 9B,
            // section 4.5): a pair is queued only where a copy of FFmpeg and one of FFprobe
            // are found now, so that the download is not queued towards a merge that cannot
            // run.
            self.ffmpeg_and_ffprobe_found().await?;
        }
        let (url, referrer, source_kind) = match way {
            TransferWay::Native => {
                let Some(url) = record.url.clone() else {
                    return Err(ErrorBody::bad_request(
                        "the format names no address of its own; it is transferred by the tool",
                    ));
                };
                let referrer = record
                    .headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("referer"))
                    .map(|(_, value)| value.clone())
                    .or_else(|| (probed.item.url != url).then(|| probed.item.url.clone()));
                (url, referrer, SourceKind::MediaNative)
            }
            TransferWay::Delegated => (address.to_owned(), None, SourceKind::MediaDelegated),
        };
        let file_name = match &params.file_name {
            Some(name) => name.clone(),
            None => name_for(&probed.item, format),
        };
        let options = AddOptions {
            folder: params.folder.clone(),
            file_name: Some(file_name),
            digest: None,
            checksum_text: None,
            conflict_policy: None,
            referrer,
            size_cap: None,
            max_connections: None,
            priority: params.priority,
            credentials: None,
            start_paused: params.start_paused,
            // A page is queued once for each format the user asks for.
            again: Some(true),
            queue: params.queue,
            category: params.category,
            speed_limit: params.speed_limit,
        };
        let mut given = Given::read(role, Some(options), self.folder_of_the_settings())?;
        given.source_kind = source_kind;
        given.media = Some(metadata_of(probed, index, source_kind, address));
        given.conflict_otherwise = conflict_otherwise;
        let summary = self.add_one(url, given).await?;
        tracing::info!(
            download = summary.id,
            delegated = source_kind == SourceKind::MediaDelegated,
            format = %format.id,
            "a media item was queued"
        );
        Ok(summary)
    }

    /// Has the tool take up a delegated transfer whose turn it is, for a place of `queue`
    /// ([`super::delegated`]).
    pub(super) async fn place_delegated(&mut self, queue: i64, next: Next, row: DownloadRow) {
        let id = next.id;
        let wanted = match self.database.media_metadata(number(id)).await {
            Ok(Some(metadata)) => {
                delegated::Wanted::of(&metadata.format_id.unwrap_or_else(|| "best".to_owned()))
            }
            Ok(None) => delegated::Wanted::One("best".to_owned()),
            Err(error) => {
                // The download stays `queued` on record and out of the line, as one the engine
                // could not take up.
                let _ = self
                    .faults
                    .internal("reading the metadata of a delegated transfer", &error);
                return;
            }
        };
        // Judged now, under the settings as they are: a proxy with a sign-in refuses the
        // transfer when it starts, not when it was queued.
        let proxy = self.engine.proxy_for_tool(&row.url);
        let (tell, told) = mpsc::unbounded_channel();
        let (numbers_sender, numbers) = watch::channel(Progress {
            state: DownloadState::Connecting,
            bytes: row.downloaded_size,
            total: row.total_size,
            bytes_per_second: 0,
            connections: 1,
        });
        let start = delegated::Start {
            id,
            row,
            wanted,
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            proxy,
            queue_limit: self.queues.limit_of(queue),
            whole_limit: self.limit,
            database: Arc::clone(&self.database),
            faults: self.faults.clone(),
            engine: self.engine.clone(),
            jobs: self.jobs.clone(),
        };
        tokio::spawn(delegated::follow(
            start,
            told,
            numbers_sender,
            self.report_end.clone(),
        ));
        self.queues.took_a_place(queue);
        self.active.insert(
            id,
            Active {
                queue,
                tell,
                numbers,
                told: None,
                numbers_told: None,
                remove: None,
                delegated: true,
            },
        );
        // A line of a playlist that waited for this download to be taken up goes on (8F).
        self.lines.download_moved(id);
    }

    /// The engine's first request for a download came to something: a capture that waits for
    /// it is answered ([`Service::first_answer`]); a media transfer of the engine's own is
    /// judged by it, and told to stop where the source refused the file or answered with a
    /// page, to be handed to the tool as it comes to rest (subphase 8E).
    pub(super) async fn heard_the_first_answer(&mut self, id: u64, first: First) {
        if self.media.firsts.remove(&id) {
            let handed = match &first {
                First::Answered { media_type, .. } => media_type
                    .as_deref()
                    .is_some_and(is_a_page)
                    .then_some("its source answered with a page in place of the file"),
                First::Failed(_) => {
                    Some("its source did not answer the engine's first request with the file")
                }
            };
            if let Some(why) = handed
                && let Some(active) = self.active.get(&id)
            {
                tracing::info!(download = id, why, "a media transfer is handed to the tool");
                self.media.handing.insert(id);
                let _ = active.tell.send(Tell::Stop);
            }
            return;
        }
        self.first_answer(id, first).await;
    }

    /// A media transfer of the engine's own could not be made: the download is the tool's from
    /// here on, queued again at the head of its line with nothing of its file, its history
    /// saying so. A page the engine took for the file, small enough to be whole before the
    /// engine could be told to stop, goes: it is the engine's own, and no file of the user's.
    pub(super) async fn hand_to_the_tool(&mut self, id: u64) {
        if let Ok(mut rows) = self.database.download_rows(vec![number(id)]).await
            && let Some(Some(row)) = rows.pop()
        {
            // Nothing of what the engine took is kept: the page it completed as the file, or
            // the partial file of a page it was stopped in the middle of.
            if row.status == DownloadState::Completed && !row.file_name.is_empty() {
                let page = std::path::Path::new(&row.destination).join(&row.file_name);
                if let Err(error) = download_engine::remove_completed_file(&page, row.downloaded_size) {
                    tracing::warn!(download = id, %error, "the page taken for the file was not removed");
                }
            }
            if let Some(partial) = row.part_path.as_deref()
                && let Err(error) = download_engine::remove_partial_file(std::path::Path::new(partial))
            {
                tracing::warn!(download = id, %error, "the partial file of the engine's attempt was not removed");
            }
        }
        // The tool is given the page the item was probed at, which the metadata holds, and not
        // the format's own address, which the source refused.
        let source_page = match self.database.media_metadata(number(id)).await {
            Ok(metadata) => metadata.and_then(|metadata| metadata.source_page),
            Err(error) => {
                let _ = self
                    .faults
                    .internal("reading the metadata of a media transfer", &error);
                None
            }
        };
        let mut patch = DownloadPatch::new();
        if let Some(page) = &source_page {
            patch = patch.url(page);
        }
        let patch = patch
            .source_kind(SourceKind::MediaDelegated)
            .status(DownloadState::Queued)
            .error(None)
            .attention(None)
            .part_path(None)
            .content_type(None)
            .completed_at(None)
            .integrity(ipc_protocol::IntegrityLevel::Pending)
            .clean_stop(true, None)
            .happened(Occasion::Noted {
                note: NoteKind::HandedToTool,
            });
        let patch = match patch
            .durable(Vec::new(), 0)
            .and_then(|patch| patch.total_size(None))
        {
            Ok(patch) => patch,
            Err(error) => {
                let _ = self
                    .faults
                    .internal("handing a media transfer to the tool", &error);
                return;
            }
        };
        match self
            .database
            .update_downloads(vec![(number(id), patch)], Durability::Full)
            .await
        {
            Ok(_) => {
                if let Some(row) = self.media.row_of(id) {
                    self.media.remember_row(
                        id,
                        MediaRow {
                            delegated: Some(true),
                            ..row
                        },
                    );
                }
                self.put_back_at_the_head(id).await;
            }
            Err(error) => {
                let _ = self
                    .faults
                    .internal("handing a media transfer to the tool", &error);
            }
        }
    }

    /// Tells every delegated transfer at work, or those of `queue`, that a limit may have
    /// changed: the limit in force for everything, or the limit of their queue (subphase 8E).
    pub(super) fn tell_delegated_the_limits(&self, queue: Option<i64>) {
        for active in self
            .active
            .values()
            .filter(|active| active.delegated && queue.is_none_or(|queue| active.queue == queue))
        {
            let _ = active.tell.send(Tell::Limits { whole: self.limit });
        }
    }
}

/// Whether a media type is a page's: what a source answers in place of a file when it wants
/// a sign-in, or does not serve the file to the engine (D127, rule 4).
fn is_a_page(media_type: &str) -> bool {
    let essence = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    essence == "text/html" || essence == "application/xhtml+xml"
}

/// Which of the item's formats is to be transferred, and how: the one named (a pair among
/// them since Phase 9, subphase 9B), or the best file as the source orders them (the last of
/// its kind in the list; never a pair unless named), or the best of sound alone.
///
/// # Errors
///
/// `bad_request`, naming what the item does not offer.
fn choose_format(
    item: &MediaItem,
    named: Option<&str>,
    audio_only: bool,
) -> Result<(usize, TransferWay), ErrorBody> {
    let index = match named {
        Some(named) => {
            let Some(index) = item.formats.iter().position(|format| format.id == named) else {
                return Err(ErrorBody::bad_request(
                    "format: the page offers no format of that name",
                ));
            };
            if audio_only && item.formats[index].shape != FormatShape::AudioOnly {
                return Err(ErrorBody::bad_request(
                    "format: sound alone was asked for, and the format is not sound alone",
                ));
            }
            index
        }
        None if audio_only => {
            let sound_alone = item
                .formats
                .iter()
                .rposition(|format| format.shape == FormatShape::AudioOnly);
            let audio_file = (item.kind == MediaKind::Audio)
                .then(|| {
                    item.formats
                        .iter()
                        .rposition(|format| format.shape == FormatShape::File)
                })
                .flatten();
            sound_alone.or(audio_file).ok_or_else(|| {
                ErrorBody::bad_request("audio_only: the page offers no format of sound alone")
            })?
        }
        None => item
            .formats
            .iter()
            .rposition(|format| format.shape == FormatShape::File)
            .ok_or_else(|| {
                ErrorBody::bad_request(
                    "the page offers no single file: its streams come apart; name the pair, which FFmpeg \
                     merges after the transfer",
                )
            })?,
    };
    Ok((index, item.formats[index].transfer))
}

/// The name of the file: the item's title, made a name a file can have, with the container of
/// the format as its ending; or a name from the item's address where it has no title.
fn name_for(item: &MediaItem, format: &MediaFormat) -> String {
    let stem = item
        .title
        .as_deref()
        .and_then(sanitise)
        .filter(|name| !name.is_empty())
        .or_else(|| {
            let name = name_from_address(&item.url);
            let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
            sanitise(stem)
        })
        .unwrap_or_else(|| "media".to_owned());
    // Room for the ending: a name has at most 255 bytes, a title may have four times that.
    let mut end = stem.len().min(200);
    while end > 0 && !stem.is_char_boundary(end) {
        end -= 1;
    }
    let stem = stem[..end].trim_end_matches(['.', ' ']).to_owned();
    let stem = if stem.is_empty() { "media".to_owned() } else { stem };
    match format.container.as_deref() {
        Some(container) if !container.is_empty() => format!("{stem}.{container}"),
        _ => stem,
    }
}

/// The metadata of the item for the download of its format `index`: the row of the table,
/// less the download's number, and what the row of the list says. The page on record is the
/// address the item was probed at, which the tool is given where a transfer is handed to it.
fn metadata_of(
    probed: &ProbedItem,
    index: usize,
    source_kind: SourceKind,
    page: &str,
) -> (MediaMetadataRow, MediaRow) {
    let item = &probed.item;
    let format = &item.formats[index];
    let chapters = chapters_json(&probed.chapters);
    let metadata = MediaMetadataRow {
        download_id: 0,
        title: item.title.clone(),
        creator: item.creator.clone(),
        duration: item.duration.and_then(|seconds| i64::try_from(seconds).ok()),
        format: format.container.clone(),
        resolution: format.resolution.clone(),
        thumbnail_path: probed.thumbnail.clone(),
        kind: item.kind,
        source_page: Some(page.to_owned()),
        extractor: item.extractor.clone(),
        extractor_id: item.extractor_id.clone(),
        format_id: Some(format.id.clone()),
        video_codec: format.video_codec.clone(),
        audio_codec: format.audio_codec.clone(),
        chapters,
    };
    let row = MediaRow {
        title: item.title.clone(),
        creator: item.creator.clone(),
        kind: item.kind,
        duration: item.duration,
        resolution: format.resolution.clone(),
        delegated: (source_kind == SourceKind::MediaDelegated).then_some(true),
        job: None,
    };
    (metadata, row)
}

/// The chapters as the column holds them, read back for the details of a download (subphase
/// 8F): `None` for a list that is empty, or one this build cannot read.
pub(super) fn chapters_of(column: &str) -> Option<Vec<MediaChapter>> {
    let listed: Vec<serde_json::Map<String, Value>> = serde_json::from_str(column).ok()?;
    let chapters: Vec<MediaChapter> = listed
        .iter()
        .filter_map(|chapter| {
            Some(MediaChapter {
                title: chapter.get("title").and_then(Value::as_str).map(str::to_owned),
                start: chapter.get("start")?.as_u64()?,
                end: chapter.get("end").and_then(Value::as_u64),
            })
        })
        .collect();
    (!chapters.is_empty()).then_some(chapters)
}

/// The chapters as the column holds them: a JSON list of `{title, start, end}`, or nothing
/// where there are none or the list would not fit the column.
fn chapters_json(chapters: &[Chapter]) -> Option<String> {
    if chapters.is_empty() {
        return None;
    }
    let listed: Vec<serde_json::Value> = chapters
        .iter()
        .map(|chapter| {
            serde_json::json!({
                "title": chapter.title,
                "start": chapter.start,
                "end": chapter.end,
            })
        })
        .collect();
    let text = serde_json::Value::Array(listed).to_string();
    let limit = storage::MEDIA_TEXT_LIMITS
        .iter()
        .find(|(column, _)| *column == "chapters")
        .map_or(64 * 1024, |(_, limit)| *limit);
    (text.len() <= limit).then_some(text)
}

/// The run a probe makes of the tool: of one item (`probe_run`), or of a playlist as an
/// import reads it (`import_run`, subphase 8F), under the limits of each.
pub(super) type RunOf =
    fn(&std::path::Path, &std::path::Path, Option<(JsRuntime, PathBuf)>, Option<String>, &str) -> Run;

/// One probe: the tool found, the runtime found where there is one, the run `run_of` makes,
/// and what it printed read.
pub(super) async fn probe(
    inventory: &Inventory,
    choice: JsRuntimeChoice,
    proxy: Option<String>,
    address: &str,
    run_of: RunOf,
) -> Result<Probed, ErrorBody> {
    let yt_dlp = yt_dlp_found(inventory, choice).await?;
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
    let run = run_of(&yt_dlp.path, &tools_folder, runtime, proxy, address);
    let started = tokio::time::Instant::now();
    let outcome = match execute(&SystemStarter, &run).await {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::warn!(%error, "a probe came to no outcome");
            return Err(probe_refusal(&ProbeFailure::Run(error)));
        }
    };
    // The record of Phase 11A (docs/roadmap.md, D162): how long the tool took, and whether an
    // end was found by asking rather than told by the runtime.
    tracing::info!(
        code = ?outcome.code,
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        ends_found_by_asking = media_manager::tools::ends_found_by_asking(),
        "a probe's tool ended"
    );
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

/// The yt-dlp the tools find, where one is found that is not too old; `tool_missing`
/// otherwise, saying how to get one.
pub(super) async fn yt_dlp_found(inventory: &Inventory, choice: JsRuntimeChoice) -> Result<Found, ErrorBody> {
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
    Ok(yt_dlp)
}

impl Service {
    /// FFmpeg and FFprobe, as `tools.list` finds them, neither too old: what a pair needs
    /// after its transfer (Phase 9, subphase 9B).
    ///
    /// # Errors
    ///
    /// `tool_missing`, with the words of the Media page.
    async fn ffmpeg_and_ffprobe_found(&self) -> Result<(), ErrorBody> {
        let choice = self.settings.media.js_runtime;
        for tool in [Tool::Ffmpeg, Tool::Ffprobe] {
            match self.tools.inventory.find(tool, choice).await {
                Some(found) if !found.too_old => {}
                Some(found) => {
                    return Err(ErrorBody::new(
                        ErrorCode::ToolMissing,
                        format!(
                            "the {tool} found is {}, older than the program needs to merge the two streams of \
                             this format: fetch the pinned release on the Media page",
                            found.version
                        ),
                    ));
                }
                None => {
                    return Err(ErrorBody::new(
                        ErrorCode::ToolMissing,
                        "the two streams of this format are merged by FFmpeg after the transfer, and FFmpeg \
                         and FFprobe are not installed: fetch them on the Media page, or name your own copy, \
                         and queue the format again",
                    ));
                }
            }
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The one probe slot: a word that asks while it is free has it at once; one that asks
    /// while another holds it waits its patience out and is refused as a `conflict`, naming
    /// the line of a playlist where one holds the slot, and the probe otherwise.
    #[tokio::test]
    async fn the_slot_is_had_at_once_or_waited_for_and_then_refused_naming_what_holds_it() {
        let slot = Arc::new(Semaphore::new(1));
        let a_line_probes = AtomicBool::new(false);
        let patience = Duration::from_millis(30);
        let held = take_the_slot_within(Arc::clone(&slot), &a_line_probes, patience)
            .await
            .unwrap();
        // Held by a probe of the dialog: refused after the patience, as a probe.
        let refused = take_the_slot_within(Arc::clone(&slot), &a_line_probes, patience)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert!(
            refused.message.contains("an address is being probed"),
            "{}",
            refused.message
        );
        // Held by a line: refused naming the line.
        a_line_probes.store(true, Ordering::Release);
        let refused = take_the_slot_within(Arc::clone(&slot), &a_line_probes, patience)
            .await
            .unwrap_err();
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert!(
            refused.message.contains("items of a playlist"),
            "{}",
            refused.message
        );
        // Let go of while another waits: that one has it, before the patience is out.
        let waiting = tokio::spawn({
            let slot = Arc::clone(&slot);
            async move {
                let began = tokio::time::Instant::now();
                let had = take_the_slot_within(slot, &AtomicBool::new(false), Duration::from_secs(5))
                    .await
                    .is_ok();
                (had, began.elapsed())
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(held);
        let (had, waited) = waiting.await.unwrap();
        assert!(had);
        assert!(waited < Duration::from_secs(1), "{waited:?}");
    }
}
