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

use download_engine::naming::sanitise;
use download_engine::{DownloadState, NoteKind, Outcome, Progress, name_from_address};
use ipc_protocol::{
    AddOptions, ErrorBody, ErrorCode, FormatShape, JsRuntimeChoice, MediaEnqueueParams, MediaFormat,
    MediaItem, MediaKind, MediaProbeParams, MediaProbeResult, MediaRow, MediaThumbnailParams, ProbeKind,
    Role, Thumbnail, Tool, TransferWay,
};
use media_manager::media::{
    Cache, Chapter, ProbeFailure, Probed, ProbedItem, ThumbnailError, base64, probe_run, read,
};
use media_manager::tools::{FetchError, Fetcher, Inventory, RunError, SystemStarter, execute, make_folders};
use serde_json::Value;
use storage::{Database, DownloadPatch, DownloadRow, Durability, MediaMetadataRow, Occasion, SourceKind};
use tokio::sync::{mpsc, watch};

use super::adding::Given;
use super::bridge::First;
use super::waiting::Next;
use super::{Active, Faults, Service, Tell, delegated, encode, number};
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
    /// The media transfers of the engine's own that are at work and have not had their first
    /// answer yet (subphase 8E): the answer, or an end before one, decides whether the
    /// transfer is handed to the tool.
    pub(super) firsts: HashSet<u64>,
    /// Those that were told to stop for what their first answer was: handed to the tool as
    /// they come to rest.
    pub(super) handing: HashSet<u64>,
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
            firsts: HashSet::new(),
            handing: HashSet::new(),
        }
    }

    /// What the row of download `id` says of its media from here on (subphase 8E): written
    /// when the media manager adds the download, and when its transfer is handed to the tool.
    pub(super) fn remember_row(&mut self, id: u64, row: MediaRow) {
        Arc::make_mut(&mut self.rows).insert(id, row);
    }

    /// Whether a media transfer of the engine's own that ended as `outcome` is to be handed to
    /// the tool: one that was stopped for what its first answer was, or that failed before or
    /// at its first answer with nothing of its file held. Said once: the download is then the
    /// tool's.
    pub(super) fn hands_to_the_tool(&mut self, id: u64, outcome: &Outcome) -> bool {
        let stopped_for_its_answer = self.handing.remove(&id);
        let failed_at_its_first_request = self.firsts.remove(&id) && matches!(outcome, Outcome::Failed(_));
        stopped_for_its_answer || failed_at_its_first_request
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
        let (index, way) = choose_format(&probed.item, params.format.as_deref(), params.audio_only)?;
        let format = &probed.item.formats[index];
        let record = &probed.records[index];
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
            TransferWay::Delegated => (address.clone(), None, SourceKind::MediaDelegated),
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
        given.media = Some(metadata_of(&probed, index, source_kind, &address));
        let summary = self.add_one(url, given).await?;
        tracing::info!(
            download = summary.id,
            delegated = source_kind == SourceKind::MediaDelegated,
            format = %format.id,
            "a media item was queued"
        );
        encode(summary)
    }

    /// Has the tool take up a delegated transfer whose turn it is, for a place of `queue`
    /// ([`super::delegated`]).
    pub(super) async fn place_delegated(&mut self, queue: i64, next: Next, row: DownloadRow) {
        let id = next.id;
        let format = match self.database.media_metadata(number(id)).await {
            Ok(Some(metadata)) => metadata.format_id.unwrap_or_else(|| "best".to_owned()),
            Ok(None) => "best".to_owned(),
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
            format,
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            proxy,
            queue_limit: self.queues.limit_of(queue),
            whole_limit: self.limit,
            database: Arc::clone(&self.database),
            faults: self.faults.clone(),
            engine: self.engine.clone(),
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
            && row.status == DownloadState::Completed
            && !row.file_name.is_empty()
        {
            let page = std::path::Path::new(&row.destination).join(&row.file_name);
            if let Err(error) = download_engine::remove_completed_file(&page, row.downloaded_size) {
                tracing::warn!(download = id, %error, "the page taken for the file was not removed");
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

/// Which of the item's formats is to be transferred, and how: the one named, or the best file
/// as the source orders them (the last of its kind in the list; Decision G: no pair), or the
/// best of sound alone.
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
            if item.formats[index].shape == FormatShape::Pair {
                return Err(ErrorBody::bad_request(
                    "format: a pair of streams needs FFmpeg, which a later version brings",
                ));
            }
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
                    "the page offers no single file: its streams come apart, and joining them needs FFmpeg, \
                     which a later version brings",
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
    };
    (metadata, row)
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
