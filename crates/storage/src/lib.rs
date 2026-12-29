//! Local SQLite storage.
//!
//! The database holds application metadata only: settings, since Phase 4C the record of each
//! download and of the parts of its file that are on the disk for sure, and since Phase 5A what
//! happened to a download, for the user to read, and the user and the password of a download or
//! of the proxy, sealed under a key that is never in the database (`secrets.rs`). Queue
//! information follows in later phases. It
//! never holds the contents of downloaded files. Three things keep that true by construction:
//!
//! - the public functions accept typed records, never arbitrary bytes;
//! - this crate does not depend on any crate that handles file content;
//! - every column that takes outside input carries a size limit in its table definition.
//!
//! One thread owns the only read-write connection and a second owns a read-only one, so writes are
//! serialised without lock contention and reads continue while a write is in progress. Lists are
//! read on the second.
//!
//! Whoever wants to know what is written of the downloads can listen
//! ([`Database::watch_downloads`]): the thread that writes says so after each write, in the order
//! of the writes, which is the only order in which two changes to one download can be told apart.

mod categories;
mod cipher;
mod connection;
mod downloads;
mod error;
mod events;
mod health;
mod jobs;
mod lists;
mod media;
mod migrations;
mod queues;
mod schedules;
mod secrets;
mod settings;
mod snapshots;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use ipc_protocol::{AttentionKind, ErrorCode, PlaylistItemState, Priority, Settings, SettingsPatch};
use tokio::sync::mpsc;

pub use categories::{CATEGORY_TEXT_LIMITS, CategoryPatch, CategoryRow, NewCategory};
pub use cipher::SecretKey;
pub use downloads::{
    DownloadPatch, DownloadRecord, DownloadRow, Durability, NewDownload, Queued, Recovered, ReferenceDigest,
    RequestedBy, SegmentRow, SourceKind, TEXT_LIMITS, WaitingAnswer, text_limit,
};
pub use error::StorageError;
pub use events::{EVENT_DETAILS_LIMIT, EventKind, EventRetention, EventRow, Occasion, Said, StateChange};
pub use health::Opened;
pub use jobs::{ENDED_JOBS_KEPT, JOB_TEXT_LIMITS, JobEnd, JobOfDownload, JobRow, NewJob};
pub use lists::{
    LIST_TEXT_LIMIT, LIST_WINDOW_LIMIT, ListOrder, ListQuery, ListSort, ListWindow, StateCounts,
};
pub use media::{
    ItemFailure, MEDIA_TEXT_LIMITS, MediaMetadataRow, MediaRowRecord, NewPlaylist, NewPlaylistItem,
    PLAYLIST_ITEMS_LIMIT, PlaylistCounts, PlaylistItemRow, PlaylistRow,
};
pub use migrations::LATEST_SCHEMA_VERSION;
pub use queues::{
    Moved, NewQueue, QUEUE_NAME_LIMIT, QueueCounts, QueuePatch, QueueRow, ROWS_READ_BACK, RemovedQueue,
};
pub use schedules::{Fired, NewSchedule, SCHEDULE_TEXT_LIMITS, SchedulePatch, ScheduleRow};
use secrets::Seal;
pub use secrets::{
    Credentials, EngineSecret, ForgottenSecrets, OpenedSecrets, SECRET_FIELD_LIMIT, Secret, Session,
    StoredKinds,
};
pub use snapshots::{
    Restore, SNAPSHOT_INTERVAL, SNAPSHOTS_KEPT, Snapshot, SnapshotFile, is_a_snapshot_name, list_in,
};
use worker::Worker;

/// Something that was written of a download, as whoever listens is told of it
/// ([`Database::watch_downloads`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadChange {
    /// A download was put on record. The row is what was written.
    Added(DownloadRow),
    /// The record of a download was changed, by something other than a checkpoint. The row is
    /// the record as that write left it.
    Updated(DownloadRow),
    /// A download was taken off the record. The row is the record as it was.
    Removed(DownloadRow),
}

/// Who listens to what is written of the downloads, if anybody does.
type Listener = Arc<Mutex<Option<mpsc::UnboundedSender<DownloadChange>>>>;

/// What seals and opens the secrets, once the database has been given its key.
type KeptSeal = Arc<Mutex<Option<Arc<dyn Seal>>>>;

pub struct Database {
    // Declared in the order they must stop: the reader first, so that the writer is the last
    // connection to close and can remove the write-ahead log.
    reader: Worker,
    writer: Worker,
    path: PathBuf,
    opened: Opened,
    listener: Listener,
    sealer: KeptSeal,
}

impl Database {
    /// Opens the database at `path`, creating it and applying migrations as needed.
    ///
    /// Fails without changing anything if the file was written by a newer build.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        Self::open_at(path, SystemTime::now())
    }

    /// [`Database::open`] at the moment `now`, which the look before the opening counts from:
    /// the first start of a day reads the whole file, and a snapshot put back and a database
    /// moved aside are named after the moment.
    pub(crate) fn open_at(path: &Path, now: SystemTime) -> Result<Self, StorageError> {
        // A snapshot the user asked for is put in the database's place first (Phase 11,
        // subphase 11D); then the database is looked at before it is used, and moved aside if
        // it is damaged (docs/database.md, section 8).
        let opened = health::examine(path, now)?;
        let writer = Worker::spawn(
            "dlm-db-writer",
            path.to_path_buf(),
            connection::open_writer,
            connection::close_writer,
        )?;
        let reader = Worker::spawn(
            "dlm-db-reader",
            path.to_path_buf(),
            connection::open_reader,
            |_| {},
        )?;
        Ok(Self {
            reader,
            writer,
            path: path.to_path_buf(),
            opened,
            listener: Listener::default(),
            sealer: KeptSeal::default(),
        })
    }

    /// Hands the database the key its secrets are sealed under (docs/phase-5a-plan.md, section
    /// 4.6). From now on a user and a password can be stored and opened. The key is held by
    /// the cipher, in memory, and is written nowhere by this crate: whoever keeps it for the
    /// user of this machine does that outside the database (docs/roadmap.md, D50).
    ///
    /// # Errors
    ///
    /// If the cipher does not take the key.
    pub fn use_key(&self, key: &SecretKey) -> Result<(), StorageError> {
        let sealer: Arc<dyn Seal> = Arc::new(cipher::Sealer::new(key)?);
        *self.sealer.lock().unwrap_or_else(PoisonError::into_inner) = Some(sealer);
        Ok(())
    }

    /// Whether the database has been given a key. Without one nothing is sealed and nothing
    /// is opened, and a write that names a secret is refused ([`StorageError::NoKey`]).
    pub fn has_key(&self) -> bool {
        self.sealer().is_some()
    }

    /// What seals at this moment, for a write to use.
    fn sealer(&self) -> Option<Arc<dyn Seal>> {
        self.sealer.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// From now on, whatever is written of a download is sent to the receiver that is returned:
    /// every download that is put on record, every change to a record but those of a
    /// checkpoint, and every download that is taken off. The thread that writes sends, after
    /// the write is on record and before it writes anything else, so what arrives arrives in
    /// the order in which it was written.
    ///
    /// Two things are not told. A checkpoint, which says how far a file has come and happens
    /// to every download at work every few seconds: whoever shows such numbers has them from
    /// the download itself. And what [`Database::recover_downloads`] does at a start, before
    /// anybody could have seen what it changes.
    ///
    /// There is one listener. Asking again ends the one before: its receiver is closed.
    pub fn watch_downloads(&self) -> mpsc::UnboundedReceiver<DownloadChange> {
        let (sender, receiver) = mpsc::unbounded_channel();
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        receiver
    }

    /// The listener as it is at this moment, for a write to tell when it is done.
    fn listener(&self) -> Option<mpsc::UnboundedSender<DownloadChange>> {
        self.listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What opening the database found: whether the run before closed it, and whether it had to
    /// be replaced.
    pub const fn opened(&self) -> &Opened {
        &self.opened
    }

    /// The folder in which the snapshots of this database are kept: `snapshots`, beside the
    /// database. It is there once a snapshot has been made.
    pub fn snapshots_folder(&self) -> PathBuf {
        snapshots::folder_beside(&self.path)
    }

    /// The snapshots of this database, the newest first (Phase 11, subphase 11D): those in
    /// its folder, and where this start moved a damaged database aside with its snapshots,
    /// those as well, so that the user can go on from the newest of them. Each is a file the
    /// listing read at this moment.
    ///
    /// # Errors
    ///
    /// [`StorageError::Snapshot`] if a folder that is there cannot be read.
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotFile>, StorageError> {
        let mut found = snapshots::list_in(&self.snapshots_folder()).map_err(StorageError::Snapshot)?;
        if let Some(aside) = &self.opened.snapshots_moved_aside {
            found.extend(snapshots::list_in(aside).map_err(StorageError::Snapshot)?);
        }
        Ok(found)
    }

    /// Keeps the user's word that `snapshot`, one of [`Database::list_snapshots`], is to be
    /// put in this database's place at the next start: the database of now is moved aside
    /// then, beside it. A word given before is replaced.
    ///
    /// # Errors
    ///
    /// [`StorageError::Snapshot`] if the word cannot be written.
    pub fn ask_restore(&self, snapshot: &Path) -> Result<(), StorageError> {
        snapshots::ask_restore(&self.path, snapshot).map_err(StorageError::Snapshot)
    }

    /// The snapshot the user asked to have put back at the next start, if any.
    ///
    /// # Errors
    ///
    /// [`StorageError::Snapshot`] if the word is there and cannot be read.
    pub fn restore_asked(&self) -> Result<Option<PathBuf>, StorageError> {
        snapshots::restore_asked(&self.path).map_err(StorageError::Snapshot)
    }

    /// Takes the word back: nothing is put back at the next start.
    ///
    /// # Errors
    ///
    /// [`StorageError::Snapshot`] if the word is there and cannot be removed.
    pub fn withdraw_restore(&self) -> Result<(), StorageError> {
        snapshots::withdraw_restore(&self.path).map_err(StorageError::Snapshot)
    }

    /// Makes a snapshot of the database as it is at this moment, unless one was made within
    /// the last day, and removes all snapshots but the three newest
    /// (docs/database.md, section 8). `now` is the moment the snapshot is named after, and the
    /// one the age of the others is counted from.
    ///
    /// SQLite writes the copy on the connection that writes, so whatever else is to be written
    /// waits until it is made; what is read goes on. A snapshot holds what the database
    /// holds, the secrets in their sealed form, and is written into
    /// [`Database::snapshots_folder`] and nowhere else.
    ///
    /// # Errors
    ///
    /// [`StorageError::Snapshot`] if the folder cannot be read or made, or the copy cannot be
    /// handed to the disk or given its name; [`StorageError::Sqlite`] if SQLite could not write
    /// the copy, as on a disk that is full. The database is as it was, no snapshot that was
    /// there is removed, and nothing is left under the name of one.
    pub async fn snapshot_if_due(&self, now: SystemTime) -> Result<Snapshot, StorageError> {
        let folder = self.snapshots_folder();
        self.writer
            .call(move |connection| snapshots::make_if_due(connection, &folder, now))
            .await
    }

    /// The schema version recorded in the file.
    pub async fn schema_version(&self) -> Result<u32, StorageError> {
        self.reader
            .call(|connection| migrations::current_version(connection))
            .await
    }

    /// The settings of the window, as they are stored. Those of the download engine are not
    /// read: see [`Database::load_settings_over`].
    pub async fn load_settings(&self) -> Result<Settings, StorageError> {
        self.load_settings_over(Settings::default()).await
    }

    /// The settings: each as it is stored, and one that was never set as `defaults` says. The
    /// settings of the download engine are read if `defaults` has a part for them, which whoever
    /// runs the engine gives: only it knows what the engine does when it is told nothing.
    ///
    /// No user and no password of a proxy is read. That they are stored is said.
    pub async fn load_settings_over(&self, defaults: Settings) -> Result<Settings, StorageError> {
        self.reader
            .call(move |connection| settings::load(connection, defaults))
            .await
    }

    /// Applies `patch` in one transaction and returns the settings of the window as they are
    /// afterwards. See [`Database::update_settings_over`].
    pub async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings, StorageError> {
        self.update_settings_over(patch, Settings::default()).await
    }

    /// Applies `patch` in one transaction and returns the settings as they are afterwards, read
    /// as [`Database::load_settings_over`] reads them.
    ///
    /// The user and the password a patch gives for the proxy are no setting. They are sealed and
    /// stored as the secret of the engine ([`EngineSecret::Proxy`]) in the same transaction, in
    /// place of what was stored; they stay while the proxy at the same address stays the way of
    /// the connections; and they are removed, in that transaction too, when another proxy or
    /// none is to be used, or when the patch takes them away by name (docs/phase-5a-plan.md,
    /// section 4.6).
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if a user and a password are to be stored and the database has
    /// no key; [`StorageError::TooLong`] if a value is longer than a row of `settings` takes.
    /// Nothing is written then.
    pub async fn update_settings_over(
        &self,
        patch: SettingsPatch,
        defaults: Settings,
    ) -> Result<Settings, StorageError> {
        let now = unix_milliseconds();
        let sealer = self.sealer();
        self.writer
            .call(move |connection| settings::update(connection, &patch, defaults, sealer.as_deref(), now))
            .await
    }

    /// The user's own copies of the tools of the media manager (Phase 8, subphase 8C), by the
    /// tool's name and the path as it was named: the rows `tools.own.<tool>` of the settings.
    pub async fn own_tools(&self) -> Result<Vec<(String, String)>, StorageError> {
        self.reader
            .call(|connection| settings::own_tools(connection))
            .await
    }

    /// Writes, or with `None` removes, the row of the user's own copy of the tool `tool`. The
    /// write is on the disk when this returns.
    ///
    /// # Errors
    ///
    /// [`StorageError::TooLong`] for a path longer than a row of `settings` takes.
    pub async fn set_own_tool(&self, tool: &str, path: Option<&str>) -> Result<(), StorageError> {
        let now = unix_milliseconds();
        let (tool, path) = (tool.to_owned(), path.map(str::to_owned));
        self.writer
            .call(move |connection| settings::set_own_tool(connection, &tool, path.as_deref(), now))
            .await
    }

    /// Records a new download as `queued`, or as `paused` if it is to wait for the user, with the
    /// rows of `events` that say so, and returns its id. The write is on the disk when this
    /// returns.
    pub async fn add_download(&self, new: NewDownload) -> Result<i64, StorageError> {
        let rows = self.add_downloads(vec![new]).await?;
        rows.first().map(|row| row.id).ok_or(StorageError::Closed)
    }

    /// Records new downloads in one transaction: all of them, or none if one cannot be written.
    /// Returns their rows, in the order given. The write is on the disk when this returns.
    ///
    /// **The number of a download** is given once. A new download gets the number after the
    /// highest that was ever given, also when the download that had that number is gone, and
    /// also in a later run: a command that still names a download that was removed finds
    /// nothing, and never another download (docs/database.md, section 3.4; the fifth
    /// migration).
    pub async fn add_downloads(&self, new: Vec<NewDownload>) -> Result<Vec<DownloadRow>, StorageError> {
        self.add_downloads_with_secrets(new, Vec::new()).await
    }

    /// As [`Database::add_downloads`], and each download whose place in `credentials` holds a
    /// user and a password has them sealed and stored with it, in the same transaction: the
    /// download and its secret are on record together, or neither is. A place that holds
    /// nothing, or that is not there, is a download without a secret.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if a secret is to be stored and the database has no key. No
    /// download of the call is put on record then.
    pub async fn add_downloads_with_credentials(
        &self,
        new: Vec<NewDownload>,
        credentials: Vec<Option<Credentials>>,
    ) -> Result<Vec<DownloadRow>, StorageError> {
        let secrets = credentials
            .into_iter()
            .map(|credentials| credentials.map(Secret::of_credentials))
            .collect();
        self.add_downloads_with_secrets(new, secrets).await
    }

    /// As [`Database::add_downloads`], and each download whose place in `secrets` holds a
    /// secret (a user and a password, the browser's session, or both; Phase 8, subphase 8B)
    /// has it sealed and stored with it, in the same transaction: the download and its secret
    /// are on record together, or neither is. A place that holds nothing, or that is not
    /// there, is a download without a secret.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if a secret is to be stored and the database has no key, and
    /// [`StorageError::TooLong`] if a secret is larger than a sealed row holds. No download of
    /// the call is put on record then.
    pub async fn add_downloads_with_secrets(
        &self,
        new: Vec<NewDownload>,
        secrets: Vec<Option<Secret>>,
    ) -> Result<Vec<DownloadRow>, StorageError> {
        let now = unix_milliseconds();
        let listener = self.listener();
        let sealer = self.sealer();
        self.writer
            .call(move |connection| {
                let rows = downloads::add(connection, &new, &secrets, sealer.as_deref(), now)?;
                tell(listener.as_ref(), rows.iter().cloned().map(DownloadChange::Added));
                Ok(rows)
            })
            .await
    }

    /// Writes `patch` to the record of one download, in one transaction. A patch that names a
    /// state writes a row of `events` with it. Returns whether the download was there, and in
    /// the generation the patch asked for.
    pub async fn update_download(
        &self,
        id: i64,
        patch: DownloadPatch,
        durability: Durability,
    ) -> Result<bool, StorageError> {
        let rows = self.update_downloads(vec![(id, patch)], durability).await?;
        Ok(rows.first().is_some_and(Option::is_some))
    }

    /// Writes patches to the records of several downloads in one transaction: all that can be
    /// applied, or none if one of them cannot be written. Returns, in the order given, each
    /// record as the write left it; `None` for a download that was not there, or not in the
    /// generation its patch asked for.
    pub async fn update_downloads(
        &self,
        changes: Vec<(i64, DownloadPatch)>,
        durability: Durability,
    ) -> Result<Vec<Option<DownloadRow>>, StorageError> {
        let now = unix_milliseconds();
        let listener = self.listener();
        let sealer = self.sealer();
        self.writer
            .call(move |connection| {
                let rows = downloads::update(connection, &changes, durability, sealer.as_deref(), now)?;
                tell(
                    listener.as_ref(),
                    rows.iter().flatten().cloned().map(DownloadChange::Updated),
                );
                Ok(rows)
            })
            .await
    }

    /// Takes downloads off the record, each with the parts of its file, its history and its
    /// sealed secret, in one transaction. Returns, in the order given, each record as it was;
    /// `None` for a number that was not on record. No file is touched: what a download left on
    /// the disk is for whoever removes the download to deal with first.
    pub async fn remove_downloads(&self, ids: Vec<i64>) -> Result<Vec<Option<DownloadRow>>, StorageError> {
        let listener = self.listener();
        self.writer
            .call(move |connection| {
                let rows = downloads::remove(connection, &ids)?;
                tell(
                    listener.as_ref(),
                    rows.iter().flatten().cloned().map(DownloadChange::Removed),
                );
                Ok(rows)
            })
            .await
    }

    /// Writes the checkpoints of several downloads in one transaction, with SQLite's ordinary
    /// durability (docs/database.md, section 5). Returns how many of them were applied. If one
    /// of them cannot be written, none is.
    pub async fn checkpoint_downloads(
        &self,
        checkpoints: Vec<(i64, DownloadPatch)>,
    ) -> Result<usize, StorageError> {
        let now = unix_milliseconds();
        self.writer
            .call(move |connection| downloads::checkpoint(connection, &checkpoints, now))
            .await
    }

    /// The record of one download with the parts of its file, or `None` if there is none of
    /// that id.
    pub async fn download(&self, id: i64) -> Result<Option<DownloadRecord>, StorageError> {
        let sealer = self.sealer();
        self.reader
            .call(move |connection| downloads::load(connection, sealer.as_deref(), id))
            .await
    }

    /// The records of the downloads of these numbers, in the order given, without the parts of
    /// their files. `None` for a number that is not on record.
    pub async fn download_rows(&self, ids: Vec<i64>) -> Result<Vec<Option<DownloadRow>>, StorageError> {
        self.reader
            .call(move |connection| downloads::rows(connection, &ids))
            .await
    }

    /// For each address, the number of the download that has it on record, the oldest if
    /// several have; `None` if none has. The address is looked for as a record holds it: as it
    /// was given, without credentials, every byte of it.
    pub async fn find_downloads_by_url(&self, urls: Vec<String>) -> Result<Vec<Option<i64>>, StorageError> {
        self.reader
            .call(move |connection| downloads::find_by_url(connection, &urls))
            .await
    }

    /// The downloads that are `queued`, queue by queue and in the order of their places, each
    /// with its priority.
    pub async fn queued_downloads(&self) -> Result<Vec<Queued>, StorageError> {
        self.reader.call(|connection| downloads::queued(connection)).await
    }

    /// The downloads of one queue that are `queued`, in the order of their places.
    pub async fn queued_in_queue(&self, queue: i64) -> Result<Vec<Queued>, StorageError> {
        self.reader
            .call(move |connection| downloads::queued_in(connection, queue))
            .await
    }

    /// The downloads that wait for the user under `attention` because of `error`, in the order
    /// of their numbers, each with its priority: those that one answer answers together.
    pub async fn downloads_waiting_for(
        &self,
        attention: AttentionKind,
        error: ErrorCode,
    ) -> Result<Vec<(i64, Priority)>, StorageError> {
        self.reader
            .call(move |connection| downloads::waiting_for(connection, attention, error))
            .await
    }

    /// Every download on record, in the order in which they were added.
    pub async fn downloads(&self) -> Result<Vec<DownloadRow>, StorageError> {
        self.reader.call(|connection| downloads::list(connection)).await
    }

    /// A window of the downloads on record: the rows that match `query`, in its order, and how
    /// many match in all (docs/database.md, section 6). It is read on the connection that cannot
    /// write, as one moment of the database: what is written meanwhile is in the next window.
    pub async fn list_downloads(&self, query: ListQuery) -> Result<ListWindow, StorageError> {
        self.reader
            .call(move |connection| lists::list(connection, &query))
            .await
    }

    /// How many downloads are on record in each state, and how many there are
    /// (docs/database.md, section 6). Counted in the indexes, without reading a record, on
    /// the connection that cannot write, as one moment of the database.
    pub async fn count_downloads(&self) -> Result<StateCounts, StorageError> {
        self.reader.call(lists::counts).await
    }

    // --- The queues, the categories and the schedules (docs/phase-6-plan.md, section 4.7) ----

    /// Every queue: the default first, then in the order they were made.
    pub async fn list_queues(&self) -> Result<Vec<QueueRow>, StorageError> {
        self.reader.call(|connection| queues::list(connection)).await
    }

    /// The number of the default queue, which is always there.
    pub async fn default_queue(&self) -> Result<i64, StorageError> {
        self.reader
            .call(|connection| queues::default_queue(connection))
            .await
    }

    /// How many downloads each queue holds, by the number of the queue, counted in the index
    /// of the queues as one moment of the record. A queue that holds none is not in the answer.
    pub async fn queue_counts(&self) -> Result<Vec<(i64, QueueCounts)>, StorageError> {
        self.reader.call(|connection| queues::counts(connection)).await
    }

    /// Records a queue. A name another queue has refuses it ([`StorageError::NameTaken`]).
    pub async fn add_queue(&self, new: NewQueue) -> Result<QueueRow, StorageError> {
        self.writer
            .call(move |connection| queues::add(connection, &new))
            .await
    }

    /// Writes `patch` to the record of one queue. The default queue cannot be disabled
    /// ([`StorageError::DefaultQueue`]). `None` for a number that names no queue.
    pub async fn update_queue(&self, id: i64, patch: QueuePatch) -> Result<Option<QueueRow>, StorageError> {
        self.writer
            .call(move |connection| queues::update(connection, id, &patch))
            .await
    }

    /// Takes a queue off the record; the downloads it holds go to the end of `move_to` in the
    /// order they had, and whoever listens is told of each that is read back. A queue that
    /// holds downloads is refused without one ([`StorageError::QueueHoldsDownloads`]), and the
    /// default queue in any case. `None` for a number that names no queue.
    pub async fn remove_queue(
        &self,
        id: i64,
        move_to: Option<i64>,
    ) -> Result<Option<RemovedQueue>, StorageError> {
        let listener = self.listener();
        self.writer
            .call(move |connection| {
                let removed = queues::remove(connection, id, move_to)?;
                if let Some(removed) = &removed {
                    tell_of_the_moved(listener.as_ref(), &removed.moved);
                }
                Ok(removed)
            })
            .await
    }

    /// Puts the downloads named at the head of a queue, in the order they are named in, and
    /// the rest of the queue behind them in the order they had. Each must be in the queue
    /// ([`StorageError::NotInTheQueue`]). Returns the rows that changed, as [`Moved`] says;
    /// whoever listens is told of each that is read back.
    pub async fn reorder_queue(&self, queue: i64, ids: Vec<i64>) -> Result<Moved, StorageError> {
        let listener = self.listener();
        self.writer
            .call(move |connection| {
                let moved = queues::reorder(connection, queue, &ids)?;
                tell_of_the_moved(listener.as_ref(), &moved);
                Ok(moved)
            })
            .await
    }

    /// Moves one download of a queue to the place `to`, counted from 0 and no further than
    /// the last place; the others close their ranks. Returns the rows that changed, and tells
    /// whoever listens of each that is read back.
    pub async fn move_within_queue(&self, queue: i64, download: i64, to: u64) -> Result<Moved, StorageError> {
        let listener = self.listener();
        self.writer
            .call(move |connection| {
                let moved = queues::move_within(connection, queue, download, to)?;
                tell_of_the_moved(listener.as_ref(), &moved);
                Ok(moved)
            })
            .await
    }

    /// Moves downloads to the end of another queue, in the order they are named in; the
    /// queues they leave close their ranks. Returns the rows that changed: those moved, and
    /// those behind them in the queues they left; whoever listens is told of each that is
    /// read back.
    pub async fn move_to_queue(&self, ids: Vec<i64>, queue: i64) -> Result<Moved, StorageError> {
        let listener = self.listener();
        self.writer
            .call(move |connection| {
                let moved = queues::move_to_queue(connection, &ids, queue)?;
                tell_of_the_moved(listener.as_ref(), &moved);
                Ok(moved)
            })
            .await
    }

    /// Every category, in their order.
    pub async fn list_categories(&self) -> Result<Vec<CategoryRow>, StorageError> {
        self.reader.call(|connection| categories::list(connection)).await
    }

    /// Records a category. A name another category has refuses it.
    pub async fn add_category(&self, new: NewCategory) -> Result<CategoryRow, StorageError> {
        self.writer
            .call(move |connection| categories::add(connection, &new))
            .await
    }

    /// Writes `patch` to the record of one category. `None` for a number that names none.
    pub async fn update_category(
        &self,
        id: i64,
        patch: CategoryPatch,
    ) -> Result<Option<CategoryRow>, StorageError> {
        self.writer
            .call(move |connection| categories::update(connection, id, &patch))
            .await
    }

    /// Takes a category off the record. Its downloads are of no category from then on. `None`
    /// for a number that names none.
    pub async fn remove_category(&self, id: i64) -> Result<Option<CategoryRow>, StorageError> {
        self.writer
            .call(move |connection| categories::remove(connection, id))
            .await
    }

    // --- The media manager (Phase 8, subphase 8A; docs/phase-8-plan.md, sections 4.6 to 4.9) ---

    /// Writes what is known of the media a download is, in place of what was written before.
    /// The download must be on record ([`StorageError::NoSuchDownload`]).
    pub async fn write_media_metadata(&self, metadata: MediaMetadataRow) -> Result<(), StorageError> {
        self.writer
            .call(move |connection| media::write_metadata(connection, &metadata))
            .await
    }

    /// What is recorded of the media one download is. `None` where nothing is.
    pub async fn media_metadata(&self, download_id: i64) -> Result<Option<MediaMetadataRow>, StorageError> {
        self.reader
            .call(move |connection| media::metadata_of(connection, download_id))
            .await
    }

    /// What is recorded of the media of each download named, for those that have a row.
    pub async fn media_metadata_of_many(
        &self,
        download_ids: Vec<i64>,
    ) -> Result<Vec<MediaMetadataRow>, StorageError> {
        self.reader
            .call(move |connection| media::metadata_of_many(connection, &download_ids))
            .await
    }

    /// What the rows of the lists say of every download that is media (Phase 8, subphase 8D):
    /// read once at a start, and kept by the service beside the rows.
    pub async fn media_rows(&self) -> Result<Vec<MediaRowRecord>, StorageError> {
        self.reader
            .call(|connection| media::rows_of_all(connection))
            .await
    }

    /// Writes where the thumbnail of a download is kept, or that there is none. `false` where
    /// the download has no metadata.
    pub async fn set_media_thumbnail(
        &self,
        download_id: i64,
        path: Option<String>,
    ) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| media::set_thumbnail(connection, download_id, path.as_deref()))
            .await
    }

    /// Records a playlist with its items, in the order given, every item selected and new.
    pub async fn add_playlist(
        &self,
        new: NewPlaylist,
        items: Vec<NewPlaylistItem>,
    ) -> Result<PlaylistRow, StorageError> {
        self.writer
            .call(move |connection| media::add_playlist(connection, &new, &items))
            .await
    }

    /// Every playlist, the newest import first.
    pub async fn list_playlists(&self) -> Result<Vec<PlaylistRow>, StorageError> {
        self.reader.call(|connection| media::playlists(connection)).await
    }

    /// The row of one playlist. `None` for a number that names none.
    pub async fn playlist(&self, id: i64) -> Result<Option<PlaylistRow>, StorageError> {
        self.reader
            .call(move |connection| media::playlist(connection, id))
            .await
    }

    /// Writes the entries of a playlist as its source lists them now (`media::refresh_playlist`
    /// says what each keeps). `None` for a number that names no playlist.
    pub async fn refresh_playlist(
        &self,
        id: i64,
        title: Option<String>,
        creator: Option<String>,
        items: Vec<NewPlaylistItem>,
        refreshed_at: i64,
    ) -> Result<Option<PlaylistRow>, StorageError> {
        self.writer
            .call(move |connection| {
                media::refresh_playlist(
                    connection,
                    id,
                    title.as_deref(),
                    creator.as_deref(),
                    &items,
                    refreshed_at,
                )
            })
            .await
    }

    /// Takes a playlist off the record with its items; the downloads made of them stay.
    /// Returns the row as it was; `None` for a number that names none.
    pub async fn remove_playlist(&self, id: i64) -> Result<Option<PlaylistRow>, StorageError> {
        self.writer
            .call(move |connection| media::remove_playlist(connection, id))
            .await
    }

    /// Writes where the thumbnail of a playlist is kept. `false` for a number that names none.
    pub async fn set_playlist_thumbnail(&self, id: i64, path: Option<String>) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| media::set_playlist_thumbnail(connection, id, path.as_deref()))
            .await
    }

    /// One window of a playlist's items, in the playlist's order, from `offset`, at most
    /// `length`, which is held to a window of a list ([`StorageError::WindowTooLong`]).
    pub async fn playlist_items(
        &self,
        id: i64,
        offset: u64,
        length: u32,
    ) -> Result<Vec<PlaylistItemRow>, StorageError> {
        if length > LIST_WINDOW_LIMIT {
            return Err(StorageError::WindowTooLong {
                limit: LIST_WINDOW_LIMIT,
                length,
            });
        }
        self.reader
            .call(move |connection| media::items_of(connection, id, offset, u64::from(length)))
            .await
    }

    /// The item a download was made of, where one was.
    pub async fn playlist_item_of_download(
        &self,
        download_id: i64,
    ) -> Result<Option<PlaylistItemRow>, StorageError> {
        self.reader
            .call(move |connection| media::item_of_download(connection, download_id))
            .await
    }

    /// The first selected item of a playlist that is still new: the next the line queues.
    pub async fn next_playlist_item_to_queue(
        &self,
        id: i64,
    ) -> Result<Option<PlaylistItemRow>, StorageError> {
        self.reader
            .call(move |connection| media::next_item_to_queue(connection, id))
            .await
    }

    /// Selects or deselects the items at the positions named, or every item where none is.
    /// Returns how many rows changed.
    pub async fn select_playlist_items(
        &self,
        id: i64,
        positions: Option<Vec<u64>>,
        selected: bool,
    ) -> Result<u64, StorageError> {
        self.writer
            .call(move |connection| media::select_items(connection, id, positions.as_deref(), selected))
            .await
    }

    /// Writes where an item stands, the download that was made of it, and why it failed where
    /// it did (Phase 11, subphase 11D; a reason goes with `failed` alone). `false` for a
    /// number that names no item.
    pub async fn set_playlist_item_state(
        &self,
        item_id: i64,
        state: PlaylistItemState,
        download_id: Option<i64>,
        failure: Option<ItemFailure>,
    ) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| {
                media::set_item_state(connection, item_id, state, download_id, failure.as_ref())
            })
            .await
    }

    /// How the items of a playlist stand, counted.
    pub async fn playlist_counts(&self, id: i64) -> Result<PlaylistCounts, StorageError> {
        self.reader
            .call(move |connection| media::playlist_counts(connection, id))
            .await
    }

    // --- The jobs of the media manager (Phase 9, subphase 9A; docs/phase-9-plan.md, section 4.3) ---

    /// Records a job, queued. A download that is named must be on record
    /// ([`StorageError::NoSuchDownload`]).
    pub async fn add_job(&self, new: NewJob) -> Result<JobRow, StorageError> {
        self.writer
            .call(move |connection| jobs::add(connection, &new))
            .await
    }

    /// One job by its number. `None` where there is none.
    pub async fn job(&self, id: i64) -> Result<Option<JobRow>, StorageError> {
        self.reader
            .call(move |connection| jobs::job(connection, id))
            .await
    }

    /// Marks a queued job running, with the file it writes where one is named. `false` where
    /// the job is not there or not queued.
    pub async fn start_job(&self, id: i64, temp_path: Option<String>) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| jobs::start(connection, id, temp_path.as_deref()))
            .await
    }

    /// Marks a job ended: completed, failed or cancelled. `false` where it had ended already.
    pub async fn end_job(&self, id: i64, end: JobEnd) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| jobs::end(connection, id, &end))
            .await
    }

    /// The job of a download that is queued or running and is not a thumbnail: the one that
    /// refuses a second with `job_active` (docs/phase-9-plan.md, section 4.11).
    pub async fn active_job_of_download(&self, download_id: i64) -> Result<Option<JobRow>, StorageError> {
        self.reader
            .call(move |connection| jobs::active_of_download(connection, download_id))
            .await
    }

    /// The latest job of a download that is not a thumbnail, whatever its state (Decision E).
    pub async fn latest_job_of_download(&self, download_id: i64) -> Result<Option<JobRow>, StorageError> {
        self.reader
            .call(move |connection| jobs::latest_of_download(connection, download_id))
            .await
    }

    /// The job of every download that has one, as the rows say it at a start.
    pub async fn jobs_of_every_download(&self) -> Result<Vec<JobOfDownload>, StorageError> {
        self.reader
            .call(|connection| jobs::of_every_download(connection))
            .await
    }

    /// Every job that is queued or running, in the order they were made.
    pub async fn unfinished_jobs(&self) -> Result<Vec<JobRow>, StorageError> {
        self.reader.call(|connection| jobs::unfinished(connection)).await
    }

    /// What `media.jobs.list` answers with: every job that is queued or running, oldest first,
    /// then the last `ended_most` that ended, newest first.
    pub async fn jobs_for_listing(&self, ended_most: usize) -> Result<Vec<JobRow>, StorageError> {
        self.reader
            .call(move |connection| jobs::for_listing(connection, ended_most))
            .await
    }

    /// Marks every job the run before left queued or running as failed, with the reason given,
    /// and returns them as they were (the sweep at a start).
    pub async fn fail_every_unfinished_job(
        &self,
        finished_at: i64,
        error_code: String,
        error_detail: String,
    ) -> Result<Vec<JobRow>, StorageError> {
        self.writer
            .call(move |connection| {
                jobs::fail_every_unfinished(connection, finished_at, &error_code, &error_detail)
            })
            .await
    }

    /// Removes the oldest jobs that ended beyond the newest `keep`; how many went.
    pub async fn prune_ended_jobs(&self, keep: usize) -> Result<u64, StorageError> {
        self.writer
            .call(move |connection| jobs::prune_ended(connection, keep))
            .await
    }

    /// Every schedule, in the order they were made, each with its queues.
    pub async fn list_schedules(&self) -> Result<Vec<ScheduleRow>, StorageError> {
        self.reader.call(|connection| schedules::list(connection)).await
    }

    /// Records a schedule with its queues, each of which must be there
    /// ([`StorageError::NoSuchQueue`]).
    pub async fn add_schedule(&self, new: NewSchedule) -> Result<ScheduleRow, StorageError> {
        self.writer
            .call(move |connection| schedules::add(connection, &new))
            .await
    }

    /// Writes `patch` to the record of one schedule. `None` for a number that names none.
    pub async fn update_schedule(
        &self,
        id: i64,
        patch: SchedulePatch,
    ) -> Result<Option<ScheduleRow>, StorageError> {
        self.writer
            .call(move |connection| schedules::update(connection, id, &patch))
            .await
    }

    /// Writes down when a schedule's start or stop fired: `at` in milliseconds since 1970, as
    /// the service's clock has it. Returns whether the schedule was there.
    pub async fn schedule_fired(&self, id: i64, what: Fired, at: i64) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| schedules::fired(connection, id, what, at))
            .await
    }

    /// Takes a schedule off the record, with its queues. `None` for a number that names none.
    pub async fn remove_schedule(&self, id: i64) -> Result<Option<ScheduleRow>, StorageError> {
        self.writer
            .call(move |connection| schedules::remove(connection, id))
            .await
    }

    /// What the start of an engine does with the record of the run before it
    /// (docs/database.md, section 8): downloads that were at work become `queued`, marked as not
    /// stopped cleanly, and those whose file was being finished are named.
    pub async fn recover_downloads(&self) -> Result<Recovered, StorageError> {
        let now = unix_milliseconds();
        self.writer
            .call(move |connection| downloads::recover(connection, now))
            .await
    }

    /// The newest `newest` events of one download, in the order in which they happened.
    pub async fn download_events(&self, id: i64, newest: usize) -> Result<Vec<EventRow>, StorageError> {
        self.reader
            .call(move |connection| events::of_download(connection, id, newest))
            .await
    }

    /// Whether what is kept of the history of a download holds a state that a download is in
    /// only while it is at work: whether a run of it has begun before. `false` for a download
    /// that is not on record, and for one whose history was cut to nothing
    /// (docs/database.md, section 8).
    pub async fn download_has_been_at_work(&self, id: i64) -> Result<bool, StorageError> {
        self.reader
            .call(move |connection| events::has_been_at_work(connection, id))
            .await
    }

    /// Cuts `events` to what `keep` allows: rows beyond the age go, and of the rest the newest
    /// stay (docs/database.md, section 8). Returns how many rows went. No record of a download is
    /// touched.
    pub async fn trim_events(&self, keep: EventRetention) -> Result<u64, StorageError> {
        let now = unix_milliseconds();
        self.writer
            .call(move |connection| events::trim(connection, keep, now))
            .await
    }

    /// Opens the secret of every download that has one, under the key the database was given.
    /// A sealed secret that does not open, because it was sealed under another key or for
    /// another download or was changed, is removed in the same transaction and named: nothing
    /// is kept that nobody can read.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if the database has no key. Nothing is removed then: see
    /// [`Database::forget_secrets`].
    pub async fn open_download_secrets(&self) -> Result<OpenedSecrets, StorageError> {
        let sealer = self.sealer().ok_or(StorageError::NoKey)?;
        self.writer
            .call(move |connection| secrets::open_for_downloads(connection, sealer.as_ref()))
            .await
    }

    /// Stores a user and a password for download `id`, sealed, in place of the user and the
    /// password that were stored for it; a session stored with them stays. Returns whether the
    /// download is on record: nothing is stored for one that is not.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if the database has no key.
    pub async fn store_download_secret(
        &self,
        id: i64,
        credentials: Credentials,
    ) -> Result<bool, StorageError> {
        let patch = DownloadPatch::new().credentials(credentials);
        self.update_download(id, patch, Durability::Full).await
    }

    /// Stores the browser's session for download `id`, sealed, in place of the session that was
    /// stored for it; a user and a password stored with it stay (Phase 8, subphase 8B). Returns
    /// whether the download is on record: nothing is stored for one that is not.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if the database has no key, and [`StorageError::TooLong`] if the
    /// session, with what is stored beside it, is larger than a sealed row holds.
    pub async fn store_download_session(&self, id: i64, session: Session) -> Result<bool, StorageError> {
        let patch = DownloadPatch::new().session(session);
        self.update_download(id, patch, Durability::Full).await
    }

    /// Stores the secret `which` of the engine, sealed, in place of what was stored under that
    /// name.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if the database has no key.
    pub async fn store_engine_secret(
        &self,
        which: EngineSecret,
        credentials: Credentials,
    ) -> Result<(), StorageError> {
        let sealer = self.sealer();
        self.writer
            .call(move |connection| {
                secrets::store_for_engine(connection, sealer.as_deref(), which, &credentials)
            })
            .await
    }

    /// The secret `which` of the engine, opened. `None` if none is stored, and if what is
    /// stored does not open under the key the database was given: such a row is removed.
    ///
    /// # Errors
    ///
    /// [`StorageError::NoKey`] if the database has no key.
    pub async fn engine_secret(&self, which: EngineSecret) -> Result<Option<Credentials>, StorageError> {
        let sealer = self.sealer().ok_or(StorageError::NoKey)?;
        self.writer
            .call(move |connection| secrets::open_for_engine(connection, sealer.as_ref(), which))
            .await
    }

    /// Removes the secret `which` of the engine. Returns whether one was stored.
    pub async fn remove_engine_secret(&self, which: EngineSecret) -> Result<bool, StorageError> {
        self.writer
            .call(move |connection| secrets::remove_for_engine(connection, which))
            .await
    }

    /// Removes every sealed secret, of the downloads and of the engine, and says which they
    /// were: what is done where the key is gone, or cannot be opened on this machine, and with
    /// it every way to read them (docs/phase-5a-plan.md, section 4.6). It needs no key.
    pub async fn forget_secrets(&self) -> Result<ForgottenSecrets, StorageError> {
        self.writer.call(secrets::forget_all).await
    }

    /// Stops both threads and closes the file. The write-ahead log is folded back into the database.
    pub fn close(mut self) {
        self.reader.stop();
        self.writer.stop();
    }
}

/// Tells whoever listens of the rows a write of the places changed, as far as they were read
/// back: a row beyond those is on record as it is, and whoever shows it reads it again.
fn tell_of_the_moved(listener: Option<&mpsc::UnboundedSender<DownloadChange>>, moved: &Moved) {
    tell(listener, moved.rows.iter().cloned().map(DownloadChange::Updated));
}

/// Tells whoever listens of what was just written. A listener that has gone is nobody.
fn tell(
    listener: Option<&mpsc::UnboundedSender<DownloadChange>>,
    changes: impl Iterator<Item = DownloadChange>,
) {
    if let Some(listener) = listener {
        for change in changes {
            if listener.send(change).is_err() {
                break;
            }
        }
    }
}

fn unix_milliseconds() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod download_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod job_tests;
#[cfg(test)]
mod list_tests;
#[cfg(test)]
mod media_tests;
#[cfg(test)]
mod queue_tests;
#[cfg(test)]
mod secret_tests;
#[cfg(test)]
mod service_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;
