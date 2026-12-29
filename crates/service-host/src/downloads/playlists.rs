//! The playlists of the media manager (Phase 8, subphase 8F; docs/phase-8-plan.md, section
//! 4.9; docs/api.md, section 1.25): a playlist imported from what the tool lists of it, flat,
//! and put on record with every entry in its order (`media.playlist.import`); the playlists
//! and the items of one, windowed (`.list`, `.items`); the items selected and deselected
//! (`.select`); the line of a playlist, which probes the selected items that are new one at a
//! time, each as `media.probe` would, and queues each as `media.enqueue` would, under the
//! playlist policy of the settings (`.enqueue`); a refresh, which reads the source again and
//! keeps what each item had (`.refresh`); and the removal (`.delete`).
//!
//! The line of a playlist is a task beside the service ([`run_line`]): for each item it takes
//! the one probe slot, after whoever asked for it before, and tells the service what it found
//! ([`Step`]); the service queues the item, and lets the line go on once the item's download
//! has left the line of its queue, or at once where nothing was queued. So at most one probed
//! item waits in a queue ahead of the transfers at work: what a probe found is fresh when the
//! transfer begins, and the temporary writes of the tool's starts (Decision J) keep the pace of
//! the transfers. The item the line is about to probe is `queued` on record without a download
//! from the moment the line takes it, so that the record says the line has it. A line ends when
//! no selected item is new any more, when the tool or the proxy refuses every item, with the
//! playlist, and with the engine; at a start, a playlist whose line had begun goes on with the
//! selected items that are new, the one the line had taken among them
//! ([`Service::continue_the_lines`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use download_engine::{Engine, Outcome};
use ipc_protocol::{
    ConflictPolicy, DownloadState, ErrorBody, ErrorCode, Event, IdParams, JsRuntimeChoice,
    MediaEnqueueParams, Nothing, Playlist, PlaylistImportParams, PlaylistItem, PlaylistItemState,
    PlaylistItemsParams, PlaylistItemsResult, PlaylistPolicy, PlaylistSelectParams, PlaylistsResult, Role,
};
use media_manager::media::{Probed, ProbedItem, ProbedPlaylist, import_run, probe_run};
use media_manager::tools::Inventory;
use serde_json::Value;
use storage::{
    Database, ItemFailure, NewPlaylist, NewPlaylistItem, PlaylistItemRow, PlaylistRow, StorageError,
};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::AbortHandle;

use super::media::{judged, probe, take_the_slot};
use super::{Faults, Service, encode, now_in_milliseconds, number, unsigned};
use crate::router::{Responder, RouterMessage};

/// How many items one window of `media.playlist.items` gives where the request says nothing.
const ITEMS_WINDOW: u32 = 50;

/// How often `media.playlist.updated` is said of one playlist by the service's own doing, at
/// most: twice a second (docs/api.md, section 1.6). What a line does between two sayings is
/// said once, when the next is due; what the user asks is answered and said at once.
const SAY_EVERY: Duration = Duration::from_millis(500);

/// What a line tells the service.
pub(super) enum Step {
    /// The line took the next item: `queued` on record, without a download yet.
    Took { playlist: i64 },
    /// An item was probed: what was found of it, or why not. The service queues the item and
    /// says when the line may go on; a line whose reply goes unanswered ends.
    Probed {
        playlist: i64,
        /// Boxed: the row carries its reason since Phase 11, subphase 11D, and the step is
        /// sent over a channel beside the small ones.
        item: Box<PlaylistItemRow>,
        found: Result<(String, Box<ProbedItem>), Refusal>,
        reply: oneshot::Sender<()>,
    },
    /// The line of a playlist has ended.
    Ended { playlist: i64 },
    /// A saying of a playlist that was held back is due.
    Say { playlist: i64 },
}

/// Why an item of a line was not probed: a refusal of the item, which is `failed` and the line
/// goes on; or one of the line's, which ends it with the item still new: the tool is missing,
/// or the proxy of the settings is one the tool cannot be given.
pub(super) struct Refusal {
    error: ErrorBody,
    ends_the_line: bool,
}

impl Refusal {
    fn of_the_item(error: ErrorBody) -> Self {
        Self {
            error,
            ends_the_line: false,
        }
    }

    fn of_the_line(error: ErrorBody) -> Self {
        Self {
            error,
            ends_the_line: true,
        }
    }
}

/// The lines of the playlists, as the service keeps them.
pub(super) struct Lines {
    /// By the playlist.
    running: HashMap<i64, Line>,
    say_step: mpsc::UnboundedSender<Step>,
    /// Where the service hears the lines.
    pub(super) steps: mpsc::UnboundedReceiver<Step>,
    /// When each playlist was last said by the service's own doing, and whether a saying is
    /// held back until the next is due.
    said: HashMap<i64, (tokio::time::Instant, bool)>,
}

/// One line.
struct Line {
    handle: AbortHandle,
    /// Who asked for the line: the role its downloads are added under.
    role: Role,
    /// The download of the item queued last, and how the line is let go on once that download
    /// has left the line of its queue.
    waiting: Option<(u64, oneshot::Sender<()>)>,
}

impl Lines {
    pub(super) fn new() -> Self {
        let (say_step, steps) = mpsc::unbounded_channel();
        Self {
            running: HashMap::new(),
            say_step,
            steps,
            said: HashMap::new(),
        }
    }

    /// Whether no line runs: a line that runs is work the engine has, as a download at work
    /// is ([`Service::has_nothing_at_work`]).
    pub(super) fn is_idle(&self) -> bool {
        self.running.is_empty()
    }

    /// Ends the line of a playlist, if one runs: a probe under way is ended with it.
    fn stop(&mut self, playlist: i64) {
        if let Some(line) = self.running.remove(&playlist) {
            line.handle.abort();
            tracing::info!(playlist, "the line of a playlist was stopped");
        }
    }

    /// A download has left the line of its queue, or the record: a line that waited on it
    /// goes on.
    pub(super) fn download_moved(&mut self, download: u64) {
        for line in self.running.values_mut() {
            if line.waiting.as_ref().is_some_and(|(id, _)| *id == download)
                && let Some((_, go_on)) = line.waiting.take()
            {
                let _ = go_on.send(());
            }
        }
    }
}

/// What a line starts with.
struct LineStart {
    playlist: i64,
    first: PlaylistItemRow,
    inventory: Arc<Inventory>,
    choice: JsRuntimeChoice,
    engine: Engine,
    database: Arc<Database>,
    slot: Arc<Semaphore>,
    a_line_probes: Arc<AtomicBool>,
    steps: mpsc::UnboundedSender<Step>,
}

/// The line of a playlist: each selected item that is new is probed, after the slot is had,
/// and what was found is told to the service, which queues it and says when the line may go
/// on; then the next item is read from the record, which the user may have changed meanwhile,
/// and taken: `queued` without a download, until it is probed.
async fn run_line(start: LineStart) {
    let LineStart {
        playlist,
        first,
        inventory,
        choice,
        engine,
        database,
        slot,
        a_line_probes,
        steps,
    } = start;
    let mut item = first;
    loop {
        // The slot is closed only with the service, which has let go of this line by then.
        let Ok(permit) = Arc::clone(&slot).acquire_owned().await else {
            return;
        };
        a_line_probes.store(true, Ordering::Release);
        let found = probe_item(&engine, &inventory, choice, &item.source_url).await;
        a_line_probes.store(false, Ordering::Release);
        drop(permit);
        let (reply, go_on) = oneshot::channel();
        if steps
            .send(Step::Probed {
                playlist,
                item: Box::new(item),
                found,
                reply,
            })
            .is_err()
        {
            return;
        }
        if go_on.await.is_err() {
            break;
        }
        match take_the_next_item(&database, playlist).await {
            Ok(Some(next)) => {
                item = next;
                let _ = steps.send(Step::Took { playlist });
            }
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(playlist, %error, "the next item of a playlist could not be read; its line ends");
                break;
            }
        }
    }
    let _ = steps.send(Step::Ended { playlist });
}

/// The next item of a playlist the line is to probe, taken: the first selected item that is
/// new, `queued` on record without a download from here on. `None` where there is none.
async fn take_the_next_item(
    database: &Database,
    playlist: i64,
) -> Result<Option<PlaylistItemRow>, StorageError> {
    let Some(mut next) = database.next_playlist_item_to_queue(playlist).await? else {
        return Ok(None);
    };
    database
        .set_playlist_item_state(next.id, PlaylistItemState::Queued, None, None)
        .await?;
    next.state = PlaylistItemState::Queued;
    Ok(Some(next))
}

/// One item probed as `media.probe` probes an address: the address judged, the proxy judged,
/// the tool run. The address the item was probed at goes with what was found.
async fn probe_item(
    engine: &Engine,
    inventory: &Inventory,
    choice: JsRuntimeChoice,
    url: &str,
) -> Result<(String, Box<ProbedItem>), Refusal> {
    let address = engine
        .probe_address(url)
        .map_err(|failure| Refusal::of_the_item(judged(&failure)))?;
    // The proxy is a setting: one the tool cannot be given refuses every item.
    let proxy = engine
        .proxy_for_tool(&address)
        .map_err(|failure| Refusal::of_the_line(judged(&failure)))?;
    match probe(inventory, choice, proxy, &address, probe_run).await {
        Ok(Probed::Single(item)) => Ok((address, item)),
        Ok(Probed::Playlist(_)) => Err(Refusal::of_the_item(ErrorBody::bad_request(
            "the entry is a playlist itself, which the line does not queue",
        ))),
        Err(error) if error.code == ErrorCode::ToolMissing => Err(Refusal::of_the_line(error)),
        Err(error) => Err(Refusal::of_the_item(error)),
    }
}

/// What an import or a refresh takes beside the task: the tool, the slot and the record.
struct Reading {
    inventory: Arc<Inventory>,
    choice: JsRuntimeChoice,
    slot: Arc<Semaphore>,
    a_line_probes: Arc<AtomicBool>,
    database: Arc<Database>,
    router: mpsc::UnboundedSender<RouterMessage>,
    faults: Faults,
}

impl Reading {
    /// Reads the playlist at `address` through the tool, the slot taken for it: the run of an
    /// import, under its limits. An address that is one item is refused: it is queued as one.
    async fn read(&self, proxy: Option<String>, address: &str) -> Result<ProbedPlaylist, ErrorBody> {
        let permit = take_the_slot(Arc::clone(&self.slot), &self.a_line_probes).await?;
        let probed = probe(&self.inventory, self.choice, proxy, address, import_run).await;
        drop(permit);
        match probed? {
            Probed::Playlist(playlist) => Ok(playlist),
            Probed::Single(_) => Err(ErrorBody::bad_request(
                "the address is one item, not a playlist: probe it, and queue it with media.enqueue",
            )),
        }
    }

    /// The playlist as the protocol says it, with its counts.
    async fn playlist_of(&self, row: &PlaylistRow, word: &str) -> Result<Playlist, ErrorBody> {
        playlist_of(&self.database, row)
            .await
            .map_err(|error| self.faults.internal(word, &error))
    }

    fn publish(&self, playlist: Playlist) {
        let _ = self
            .router
            .send(RouterMessage::Publish(Box::new(Event::PlaylistUpdated(playlist))));
    }
}

/// The entries of a playlist as the record takes them.
fn items_of(playlist: &ProbedPlaylist) -> Vec<NewPlaylistItem> {
    playlist
        .entries
        .iter()
        .map(|entry| NewPlaylistItem {
            source_url: entry.url.clone(),
            title: entry.title.clone(),
            creator: entry.creator.clone(),
            duration: entry.duration.and_then(|seconds| i64::try_from(seconds).ok()),
        })
        .collect()
}

/// The playlist as the protocol says it: its row, with its items counted.
async fn playlist_of(database: &Database, row: &PlaylistRow) -> Result<Playlist, StorageError> {
    let counts = database.playlist_counts(row.id).await?;
    Ok(Playlist {
        id: unsigned(row.id),
        url: row.source_url.clone(),
        extractor: row.extractor.clone(),
        title: row.title.clone(),
        creator: row.creator.clone(),
        count: counts.items,
        selected: counts.selected,
        completed: counts.completed,
        failed: counts.failed,
        queued: counts.queued,
        has_thumbnail: row.thumbnail_path.is_some(),
        imported_at: unsigned(row.imported_at),
        refreshed_at: row.refreshed_at.map(unsigned),
    })
}

/// An item as the protocol says it.
fn item_of(row: &PlaylistItemRow) -> PlaylistItem {
    PlaylistItem {
        position: row.position,
        url: row.source_url.clone(),
        title: row.title.clone(),
        creator: row.creator.clone(),
        duration: row.duration.and_then(|seconds| u64::try_from(seconds).ok()),
        selected: row.selected,
        state: row.state,
        download: row.download_id.map(unsigned),
        failure_code: row.failure.as_ref().map(|failure| failure.code.clone()),
        failure_detail: row.failure.as_ref().and_then(|failure| failure.detail.clone()),
    }
}

/// Why an item failed, as the record keeps it (Phase 11, subphase 11D): the code of the
/// refusal or the failure, and its words cut to what the column holds.
fn reason_of(code: ErrorCode, message: &str) -> ItemFailure {
    const MOST: usize = 1024;
    let mut detail = message.to_owned();
    if detail.len() > MOST {
        let mut end = MOST;
        while !detail.is_char_boundary(end) {
            end -= 1;
        }
        detail.truncate(end);
    }
    ItemFailure {
        code: code.as_str().to_owned(),
        detail: (!detail.is_empty()).then_some(detail),
    }
}

fn no_such_playlist(id: u64) -> ErrorBody {
    ErrorBody::new(ErrorCode::NotFound, format!("there is no playlist {id}"))
}

fn moment() -> i64 {
    i64::try_from(now_in_milliseconds()).unwrap_or(i64::MAX)
}

impl Service {
    /// The words of the Media page acknowledged (Decision M): every word of the playlists
    /// wants it, as the probe does.
    fn must_be_acknowledged(&self) -> Result<(), ErrorBody> {
        if self.settings.media.acknowledged.is_none() {
            return Err(ErrorBody::new(
                ErrorCode::NotAcknowledged,
                "the words of the Media page have not been acknowledged",
            ));
        }
        Ok(())
    }

    fn reading(&self) -> Reading {
        Reading {
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            slot: Arc::clone(&self.media.slot),
            a_line_probes: Arc::clone(&self.media.a_line_probes),
            database: Arc::clone(&self.database),
            router: self.router.clone(),
            faults: self.faults.clone(),
        }
    }

    /// The row of playlist `id`, or `not_found`.
    async fn playlist_row(&self, id: u64, word: &str) -> Result<PlaylistRow, ErrorBody> {
        self.database
            .playlist(number(id))
            .await
            .map_err(|error| self.faults.internal(word, &error))?
            .ok_or_else(|| no_such_playlist(id))
    }

    /// `media.playlist.import`: the playlist at the address, read through the tool and put on
    /// record with every entry in its order, each selected and new; answered with the playlist
    /// and its counts, which `media.playlist.updated` says too. The address is judged as the
    /// probe judges one, and the proxy too; the slot is taken for the import. An address a
    /// playlist on record has is refused as a `conflict` that names it: it is refreshed.
    pub(super) fn playlist_import(&mut self, params: PlaylistImportParams, respond: Responder) {
        if let Err(refusal) = self.must_be_acknowledged() {
            respond.answer(Err(refusal));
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
        let reading = self.reading();
        self.beside(async move {
            let answer = async {
                // One record of a playlist: the one that is there is refreshed instead.
                let on_record = reading
                    .database
                    .list_playlists()
                    .await
                    .map_err(|error| reading.faults.internal("media.playlist.import", &error))?;
                if let Some(row) = on_record.iter().find(|row| row.source_url == address) {
                    return Err(ErrorBody::conflict(format!(
                        "the playlist is on record already, as playlist {}: refresh it",
                        unsigned(row.id)
                    )));
                }
                let playlist = reading.read(proxy, &address).await?;
                let items = items_of(&playlist);
                let new = NewPlaylist {
                    source_url: address,
                    extractor: playlist.extractor,
                    title: playlist.preview.title,
                    creator: playlist.preview.creator,
                    thumbnail_path: playlist.thumbnail,
                    imported_at: moment(),
                };
                let row = reading
                    .database
                    .add_playlist(new, items)
                    .await
                    .map_err(|error| reading.faults.internal("media.playlist.import", &error))?;
                let playlist = reading.playlist_of(&row, "media.playlist.import").await?;
                tracing::info!(
                    playlist = row.id,
                    items = playlist.count,
                    "a playlist was imported"
                );
                reading.publish(playlist.clone());
                encode(playlist)
            }
            .await;
            drop(reading);
            respond.answer(answer);
        });
    }

    /// `media.playlist.refresh`: the source of a playlist on record read again, and the record
    /// brought up to it: an entry that was there keeps its selection, its state and its
    /// download at its new place, a new entry is selected and new, and an entry the source no
    /// longer lists stays behind the others as `unavailable`. Answered with the playlist.
    pub(super) fn playlist_refresh(&mut self, params: IdParams, respond: Responder) {
        if let Err(refusal) = self.must_be_acknowledged() {
            respond.answer(Err(refusal));
            return;
        }
        let id = params.id;
        let engine = self.engine.clone();
        let reading = self.reading();
        self.beside(async move {
            let answer = async {
                let row = reading
                    .database
                    .playlist(number(id))
                    .await
                    .map_err(|error| reading.faults.internal("media.playlist.refresh", &error))?
                    .ok_or_else(|| no_such_playlist(id))?;
                let address = engine
                    .probe_address(&row.source_url)
                    .map_err(|failure| judged(&failure))?;
                let proxy = engine
                    .proxy_for_tool(&address)
                    .map_err(|failure| judged(&failure))?;
                let playlist = reading.read(proxy, &address).await?;
                let items = items_of(&playlist);
                let refreshed = reading
                    .database
                    .refresh_playlist(
                        number(id),
                        playlist.preview.title,
                        playlist.preview.creator,
                        items,
                        moment(),
                    )
                    .await
                    .map_err(|error| reading.faults.internal("media.playlist.refresh", &error))?
                    .ok_or_else(|| no_such_playlist(id))?;
                let playlist = reading.playlist_of(&refreshed, "media.playlist.refresh").await?;
                tracing::info!(
                    playlist = refreshed.id,
                    items = playlist.count,
                    "a playlist was refreshed"
                );
                reading.publish(playlist.clone());
                encode(playlist)
            }
            .await;
            drop(reading);
            drop(engine);
            respond.answer(answer);
        });
    }

    /// `media.playlist.list`: every playlist on record, the newest import first, each with its
    /// counts. Read beside this task.
    pub(super) fn playlist_list(&mut self, respond: Responder) {
        if let Err(refusal) = self.must_be_acknowledged() {
            respond.answer(Err(refusal));
            return;
        }
        let database = Arc::clone(&self.database);
        let faults = self.faults.clone();
        self.beside(async move {
            let answer = async {
                let rows = database
                    .list_playlists()
                    .await
                    .map_err(|error| faults.internal("media.playlist.list", &error))?;
                let mut playlists = Vec::with_capacity(rows.len());
                for row in &rows {
                    playlists.push(
                        playlist_of(&database, row)
                            .await
                            .map_err(|error| faults.internal("media.playlist.list", &error))?,
                    );
                }
                encode(PlaylistsResult { playlists })
            }
            .await;
            drop(database);
            respond.answer(answer);
        });
    }

    /// `media.playlist.items`: one window of a playlist's items in the playlist's order, from
    /// `offset`, at most `length` (50 where the request says nothing; a window of a list at
    /// most), with how many items the playlist has in all. Read beside this task.
    pub(super) fn playlist_items(&mut self, params: PlaylistItemsParams, respond: Responder) {
        if let Err(refusal) = self.must_be_acknowledged() {
            respond.answer(Err(refusal));
            return;
        }
        let database = Arc::clone(&self.database);
        let faults = self.faults.clone();
        self.beside(async move {
            let answer = async {
                let id = number(params.id);
                let internal = |error: &StorageError| faults.internal("media.playlist.items", error);
                if database
                    .playlist(id)
                    .await
                    .map_err(|error| internal(&error))?
                    .is_none()
                {
                    return Err(no_such_playlist(params.id));
                }
                let counts = database
                    .playlist_counts(id)
                    .await
                    .map_err(|error| internal(&error))?;
                let rows = database
                    .playlist_items(
                        id,
                        params.offset.unwrap_or(0),
                        params.length.unwrap_or(ITEMS_WINDOW),
                    )
                    .await
                    .map_err(|error| internal(&error))?;
                encode(PlaylistItemsResult {
                    id: params.id,
                    total: counts.items,
                    items: rows.iter().map(item_of).collect(),
                })
            }
            .await;
            drop(database);
            respond.answer(answer);
        });
    }

    /// `media.playlist.select`: the items at the positions named are selected or deselected,
    /// or every item where none is named. Answered with the playlist; a line that runs reads
    /// the selection as it reaches each item.
    pub(super) async fn playlist_select(&mut self, params: PlaylistSelectParams) -> Result<Value, ErrorBody> {
        self.must_be_acknowledged()?;
        let row = self.playlist_row(params.id, "media.playlist.select").await?;
        self.database
            .select_playlist_items(row.id, params.positions, params.selected)
            .await
            .map_err(|error| self.faults.internal("media.playlist.select", &error))?;
        let playlist = playlist_of(&self.database, &row)
            .await
            .map_err(|error| self.faults.internal("media.playlist.select", &error))?;
        self.publish(Event::PlaylistUpdated(playlist.clone()));
        encode(playlist)
    }

    /// `media.playlist.enqueue`: the line of the playlist starts, for the selected items that
    /// are new, in their order; one that runs already goes on, and reads the selection as it
    /// reaches each item. Refused where the tool is not there to probe anything with, and
    /// where the downloads would have no folder to go into. Answered with the playlist.
    pub(super) async fn playlist_enqueue(
        &mut self,
        role: Role,
        params: IdParams,
    ) -> Result<Value, ErrorBody> {
        self.must_be_acknowledged()?;
        let row = self.playlist_row(params.id, "media.playlist.enqueue").await?;
        super::media::yt_dlp_found(&self.tools.inventory, self.settings.media.js_runtime).await?;
        if self.folder_of_the_settings().is_none() && !self.categories.any_has_a_folder() {
            return Err(ErrorBody::new(
                ErrorCode::PathInvalid,
                "the downloads of the playlist would have no folder to go into: the settings name none \
                 (engine.download_folder), and no category names one",
            ));
        }
        if !self.lines.running.contains_key(&row.id) {
            let first = take_the_next_item(&self.database, row.id)
                .await
                .map_err(|error| self.faults.internal("media.playlist.enqueue", &error))?;
            if let Some(first) = first {
                self.start_the_line(row.id, first, role);
            }
        }
        let playlist = playlist_of(&self.database, &row)
            .await
            .map_err(|error| self.faults.internal("media.playlist.enqueue", &error))?;
        self.publish(Event::PlaylistUpdated(playlist.clone()));
        encode(playlist)
    }

    /// `media.playlist.delete`: the playlist goes off the record with its items, its line
    /// ended first; the downloads made of its items stay. `media.playlist.updated` says the
    /// playlist as it was.
    pub(super) async fn playlist_delete(&mut self, params: IdParams) -> Result<Value, ErrorBody> {
        self.must_be_acknowledged()?;
        let row = self.playlist_row(params.id, "media.playlist.delete").await?;
        let as_it_was = playlist_of(&self.database, &row)
            .await
            .map_err(|error| self.faults.internal("media.playlist.delete", &error))?;
        self.lines.stop(row.id);
        self.lines.said.remove(&row.id);
        self.database
            .remove_playlist(row.id)
            .await
            .map_err(|error| self.faults.internal("media.playlist.delete", &error))?
            .ok_or_else(|| no_such_playlist(params.id))?;
        tracing::info!(playlist = row.id, "a playlist was removed");
        self.publish(Event::PlaylistUpdated(as_it_was));
        encode(Nothing {})
    }

    /// Starts the line of a playlist at `first`, beside this task.
    fn start_the_line(&mut self, playlist: i64, first: PlaylistItemRow, role: Role) {
        let start = LineStart {
            playlist,
            first,
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            engine: self.engine.clone(),
            database: Arc::clone(&self.database),
            slot: Arc::clone(&self.media.slot),
            a_line_probes: Arc::clone(&self.media.a_line_probes),
            steps: self.lines.say_step.clone(),
        };
        let handle = self.beside_with_a_handle(run_line(start));
        self.lines.running.insert(
            playlist,
            Line {
                handle,
                role,
                waiting: None,
            },
        );
        tracing::info!(playlist, "the line of a playlist starts");
    }

    /// A line said something.
    pub(super) async fn line_stepped(&mut self, step: Step) {
        match step {
            Step::Took { playlist } => self.say_playlist(playlist).await,
            Step::Probed {
                playlist,
                item,
                found,
                reply,
            } => self.item_probed(playlist, *item, found, reply).await,
            Step::Ended { playlist } => {
                if self.lines.running.remove(&playlist).is_some() {
                    tracing::info!(playlist, "the line of a playlist has ended");
                    self.say_playlist(playlist).await;
                }
            }
            Step::Say { playlist } => {
                if let Some(held) = self.lines.said.get_mut(&playlist) {
                    held.1 = false;
                }
                self.say_playlist(playlist).await;
            }
        }
    }

    /// An item of a line was probed: queued as `media.enqueue` queues one, under the playlist
    /// policy, taking the next free name for a file of the same name, and `queued` with its
    /// download; or `failed`, with why in the log. The line goes on once the download has
    /// left the line of its queue, or at once where nothing was queued. An item that is not
    /// where the line took it any more, or not the line's (moved by a refresh, queued otherwise
    /// meanwhile), is passed over.
    async fn item_probed(
        &mut self,
        playlist: i64,
        item: PlaylistItemRow,
        found: Result<(String, Box<ProbedItem>), Refusal>,
        reply: oneshot::Sender<()>,
    ) {
        // A line that is over: the reply goes unanswered with it.
        let Some(role) = self.lines.running.get(&playlist).map(|line| line.role) else {
            return;
        };
        let now = match self.database.playlist_items(playlist, item.position, 1).await {
            Ok(mut rows) => rows.pop().filter(|row| {
                row.source_url == item.source_url
                    && row.state == PlaylistItemState::Queued
                    && row.download_id.is_none()
            }),
            Err(error) => {
                let _ = self.faults.internal("reading an item of a playlist", &error);
                None
            }
        };
        let Some(now) = now else {
            let _ = reply.send(());
            return;
        };
        let queued = match found {
            Ok((address, probed)) => {
                let params = MediaEnqueueParams {
                    url: address.clone(),
                    format: None,
                    audio_only: self.settings.media.playlist_policy == PlaylistPolicy::AudioOnly,
                    folder: None,
                    file_name: None,
                    queue: None,
                    category: None,
                    priority: None,
                    speed_limit: None,
                    start_paused: None,
                };
                match self
                    .enqueue_probed(role, &probed, &address, &params, ConflictPolicy::Rename)
                    .await
                {
                    Ok(summary) => Ok(summary.id),
                    Err(error) => {
                        tracing::warn!(
                            playlist,
                            position = now.position,
                            code = %error.code,
                            reason = %error.message,
                            "an item of a playlist was not queued"
                        );
                        Err(reason_of(error.code, &error.message))
                    }
                }
            }
            Err(refusal) if refusal.ends_the_line => {
                tracing::warn!(
                    playlist,
                    position = now.position,
                    code = %refusal.error.code,
                    reason = %refusal.error.message,
                    "the line of a playlist ends: its items cannot be probed"
                );
                // Unanswered: the line ends, and the item is new again for the next line.
                if let Err(error) = self
                    .database
                    .set_playlist_item_state(now.id, PlaylistItemState::New, None, None)
                    .await
                {
                    let _ = self
                        .faults
                        .internal("recording where an item of a playlist stands", &error);
                }
                drop(reply);
                self.say_playlist(playlist).await;
                return;
            }
            Err(refusal) => {
                tracing::warn!(
                    playlist,
                    position = now.position,
                    code = %refusal.error.code,
                    reason = %refusal.error.message,
                    "an item of a playlist could not be probed"
                );
                Err(reason_of(refusal.error.code, &refusal.error.message))
            }
        };
        // Why an item failed goes on record with its state (Phase 11, subphase 11D), where
        // until then the log alone had it.
        let (state, download, why) = match &queued {
            Ok(id) => (PlaylistItemState::Queued, Some(number(*id)), None),
            Err(why) => (PlaylistItemState::Failed, None, Some(why.clone())),
        };
        let queued = queued.ok();
        if let Err(error) = self
            .database
            .set_playlist_item_state(now.id, state, download, why)
            .await
        {
            let _ = self
                .faults
                .internal("recording where an item of a playlist stands", &error);
        }
        match queued {
            // Queued and not at work yet: the line waits for the download to be taken up.
            Some(id) if !self.active.contains_key(&id) => {
                if let Some(line) = self.lines.running.get_mut(&playlist) {
                    line.waiting = Some((id, reply));
                }
            }
            _ => {
                let _ = reply.send(());
            }
        }
        self.say_playlist(playlist).await;
    }

    /// A media download has ended: the item of a playlist it was made of, if any, stands as
    /// it ended.
    pub(super) async fn item_of_download_ended(&mut self, id: u64, outcome: &Outcome) {
        let (state, why) = match outcome {
            Outcome::Completed(_) => (PlaylistItemState::Completed, None),
            Outcome::Failed(failure) => (
                PlaylistItemState::Failed,
                Some(reason_of(failure.code, &failure.detail)),
            ),
            _ => return,
        };
        let item = match self.database.playlist_item_of_download(number(id)).await {
            Ok(item) => item,
            Err(error) => {
                let _ = self
                    .faults
                    .internal("finding the item of a playlist a download was made of", &error);
                return;
            }
        };
        let Some(item) = item else {
            return;
        };
        if let Err(error) = self
            .database
            .set_playlist_item_state(item.id, state, Some(number(id)), why)
            .await
        {
            let _ = self
                .faults
                .internal("recording where an item of a playlist stands", &error);
        }
        self.say_playlist(item.playlist_id).await;
    }

    /// The items of playlists that downloads were made of, for downloads about to be removed:
    /// each is new again, and deselected, once the download is gone ([`Service::items_left`]):
    /// the playlist does not queue it again by itself.
    pub(super) async fn items_of_downloads(&self, ids: &[u64]) -> Vec<PlaylistItemRow> {
        let mut items = Vec::new();
        for id in ids {
            if self.media.row_of(*id).is_none() {
                continue;
            }
            match self.database.playlist_item_of_download(number(*id)).await {
                Ok(Some(item)) => items.push(item),
                Ok(None) => {}
                Err(error) => {
                    let _ = self
                        .faults
                        .internal("finding the item of a playlist a download was made of", &error);
                }
            }
        }
        items
    }

    /// The downloads of `items` are gone: each item is new again, and deselected.
    pub(super) async fn items_left(&mut self, items: Vec<PlaylistItemRow>) {
        let mut playlists = Vec::new();
        for item in items {
            self.item_left(&item).await;
            if !playlists.contains(&item.playlist_id) {
                playlists.push(item.playlist_id);
            }
        }
        for playlist in playlists {
            self.say_playlist(playlist).await;
        }
    }

    async fn item_left(&mut self, item: &PlaylistItemRow) {
        if let Err(error) = self
            .database
            .set_playlist_item_state(item.id, PlaylistItemState::New, None, None)
            .await
        {
            let _ = self
                .faults
                .internal("recording where an item of a playlist stands", &error);
        }
        if let Err(error) = self
            .database
            .select_playlist_items(item.playlist_id, Some(vec![item.position]), false)
            .await
        {
            let _ = self.faults.internal("deselecting an item of a playlist", &error);
        }
    }

    /// Tells the subscribers of `media` the playlist as it is now, at most twice a second for
    /// one playlist: a saying that comes too soon after the last is held back until the next
    /// is due, and said then as the playlist is then. Nothing of one that is gone.
    async fn say_playlist(&mut self, playlist: i64) {
        let now = tokio::time::Instant::now();
        let held = self
            .lines
            .said
            .entry(playlist)
            .or_insert((now - SAY_EVERY, false));
        if held.1 {
            return;
        }
        let since = now.duration_since(held.0);
        if since < SAY_EVERY {
            held.1 = true;
            let wait = SAY_EVERY - since;
            let steps = self.lines.say_step.clone();
            self.beside(async move {
                tokio::time::sleep(wait).await;
                let _ = steps.send(Step::Say { playlist });
            });
            return;
        }
        held.0 = now;
        let row = match self.database.playlist(playlist).await {
            Ok(Some(row)) => row,
            Ok(None) => return,
            Err(error) => {
                let _ = self.faults.internal("reading a playlist", &error);
                return;
            }
        };
        match playlist_of(&self.database, &row).await {
            Ok(playlist) => self.publish(Event::PlaylistUpdated(playlist)),
            Err(error) => {
                let _ = self.faults.internal("counting the items of a playlist", &error);
            }
        }
    }

    /// What a start does for the playlists: an item `queued` as the run before left it stands
    /// as its download does now (completed, failed, or new again where the line had taken it
    /// and not probed it yet), and a playlist whose line had begun, which has an item queued,
    /// completed or failed, goes on with the selected items that are new, as if the line had
    /// been asked for again.
    pub(super) async fn continue_the_lines(&mut self) {
        let playlists = match self.database.list_playlists().await {
            Ok(rows) => rows,
            Err(error) => {
                let _ = self.faults.internal("reading the playlists at a start", &error);
                return;
            }
        };
        for row in playlists {
            let begun = match self.settle_the_items(row.id).await {
                Ok(begun) => begun,
                Err(error) => {
                    let _ = self
                        .faults
                        .internal("settling the items of a playlist at a start", &error);
                    continue;
                }
            };
            if !begun {
                continue;
            }
            match take_the_next_item(&self.database, row.id).await {
                Ok(Some(first)) => {
                    tracing::info!(
                        playlist = row.id,
                        "the line of a playlist goes on after the start"
                    );
                    self.start_the_line(row.id, first, Role::Ui);
                }
                Ok(None) => {}
                Err(error) => {
                    let _ = self
                        .faults
                        .internal("reading the next item of a playlist at a start", &error);
                }
            }
        }
    }

    /// Brings the items of a playlist up to their downloads, as a start finds them. Returns
    /// whether the line of the playlist had begun: an item is queued, completed or failed.
    async fn settle_the_items(&mut self, playlist: i64) -> Result<bool, StorageError> {
        let counts = self.database.playlist_counts(playlist).await?;
        if counts.queued == 0 && counts.completed == 0 && counts.failed == 0 {
            return Ok(false);
        }
        let mut begun = false;
        let mut offset = 0;
        loop {
            let items = self
                .database
                .playlist_items(playlist, offset, ipc_protocol::limits::LIST_WINDOW)
                .await?;
            if items.is_empty() {
                break;
            }
            offset += items.len() as u64;
            for item in &items {
                begun |= matches!(
                    item.state,
                    PlaylistItemState::Queued | PlaylistItemState::Completed | PlaylistItemState::Failed
                );
                if item.state != PlaylistItemState::Queued {
                    continue;
                }
                let Some(download) = item.download_id else {
                    // The line had taken it and not probed it yet: new again, for the line to
                    // take again below.
                    self.database
                        .set_playlist_item_state(item.id, PlaylistItemState::New, None, None)
                        .await?;
                    continue;
                };
                let row = self.database.download_rows(vec![download]).await?.pop().flatten();
                let (state, why) = match row.as_ref().map(|row| row.status) {
                    None => {
                        self.item_left(item).await;
                        continue;
                    }
                    Some(DownloadState::Completed) => (PlaylistItemState::Completed, None),
                    // Why the download failed, as its own record says it.
                    Some(DownloadState::Failed) => (
                        PlaylistItemState::Failed,
                        row.as_ref().and_then(|row| {
                            row.error_code
                                .map(|code| reason_of(code, row.error_detail.as_deref().unwrap_or_default()))
                        }),
                    ),
                    // At work, or waiting: the queues' to resume.
                    Some(_) => continue,
                };
                self.database
                    .set_playlist_item_state(item.id, state, Some(download), why)
                    .await?;
            }
        }
        Ok(begun)
    }
}
