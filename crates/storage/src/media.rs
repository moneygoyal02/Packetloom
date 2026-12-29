//! The media manager's record (Phase 8, subphase 8A; docs/phase-8-plan.md, sections 4.6 to 4.9;
//! docs/database.md, section 3): what a probe found of a download that is media, one row of
//! `media_metadata` for the download; a playlist as it was imported, one row of `playlists`; and
//! every entry of a playlist in the order of its source, one row of `playlist_items`, with
//! whether the user selected it, where it stands, and the download that was made of it.
//!
//! Every text comes from a source the program does not trust and is held to the limit of its
//! column, which the table holds it to as well; the kind of a media item and the state of an item
//! are words of the protocol's vocabulary; the chapters of a long mix are JSON the media manager
//! made from what the source said, held to 64 KiB. Nothing here is a file's content, and nothing
//! here is a secret.

use ipc_protocol::{MediaKind, PlaylistItemState};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::StorageError;

/// Everything that is recorded of the media a download is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaMetadataRow {
    pub download_id: i64,
    pub title: Option<String>,
    pub creator: Option<String>,
    /// In whole seconds.
    pub duration: Option<i64>,
    /// The container: `mp4`, `webm`, `m4a`.
    pub format: Option<String>,
    /// `1920x1080`; nothing for sound.
    pub resolution: Option<String>,
    /// Where the thumbnail is kept, in the cache of the media manager.
    pub thumbnail_path: Option<String>,
    pub kind: MediaKind,
    /// The page the item was probed from.
    pub source_page: Option<String>,
    pub extractor: Option<String>,
    pub extractor_id: Option<String>,
    /// The format that was chosen, by the source's name for it.
    pub format_id: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    /// The chapters of a long mix, as JSON.
    pub chapters: Option<String>,
}

/// A playlist as it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistRow {
    pub id: i64,
    pub source_url: String,
    pub extractor: Option<String>,
    pub title: Option<String>,
    pub creator: Option<String>,
    /// How many items the source counted when the playlist was imported.
    pub item_count: i64,
    pub thumbnail_path: Option<String>,
    /// In milliseconds since 1970.
    pub imported_at: i64,
    pub refreshed_at: Option<i64>,
}

/// A playlist that is about to be recorded, with its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPlaylist {
    pub source_url: String,
    pub extractor: Option<String>,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub thumbnail_path: Option<String>,
    pub imported_at: i64,
}

/// One entry of a playlist as the source lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPlaylistItem {
    pub source_url: String,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub duration: Option<i64>,
}

/// One item of a playlist as it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistItemRow {
    pub id: i64,
    pub playlist_id: i64,
    /// Its place in the source's order, from 0.
    pub position: u64,
    pub source_url: String,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub duration: Option<i64>,
    pub selected: bool,
    pub state: PlaylistItemState,
    /// The download that was made of it, while that is on record.
    pub download_id: Option<i64>,
    /// Why it failed, where it did (Phase 11, subphase 11D): the code and the words of the
    /// refusal or the failure, as the line wrote them to the log before. `None` for an item
    /// that did not fail, and for one that failed before the reason went on record.
    pub failure: Option<ItemFailure>,
}

/// Why an item of a playlist failed: the code of the protocol and the words that went with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemFailure {
    pub code: String,
    pub detail: Option<String>,
}

/// How the items of a playlist stand, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlaylistCounts {
    pub items: u64,
    pub selected: u64,
    pub completed: u64,
    pub failed: u64,
    pub queued: u64,
}

/// What the row of a list says of a download that is media (Phase 8, subphase 8D): the
/// five fields of the protocol's `MediaRow`, read of every download at a start, and since 8E
/// whether its transfer is delegated to the tool, which the download's own row says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaRowRecord {
    pub download_id: i64,
    pub title: Option<String>,
    pub creator: Option<String>,
    pub kind: MediaKind,
    /// In whole seconds.
    pub duration: Option<i64>,
    pub resolution: Option<String>,
    /// The download's `source_kind` is `media_delegated`.
    pub delegated: bool,
}

/// The limits in bytes of the columns that take text from outside, as the tables have them.
pub const MEDIA_TEXT_LIMITS: &[(&str, usize)] = &[
    ("title", 1024),
    ("creator", 1024),
    ("format", 64),
    ("resolution", 32),
    ("thumbnail_path", 32768),
    ("source_page", 16384),
    ("source_url", 16384),
    ("extractor", 128),
    ("extractor_id", 256),
    ("format_id", 64),
    ("video_codec", 64),
    ("audio_codec", 64),
    ("chapters", 65536),
    // Phase 11, subphase 11D: why an item of a playlist failed, as the protocol's code and the
    // words of the refusal, which the line cuts to this length before it writes them.
    ("failure_code", 64),
    ("failure_detail", 1024),
];

/// The most items a playlist holds, and the most one window of them gives.
pub const PLAYLIST_ITEMS_LIMIT: usize = 5_000;

fn limit_of(column: &'static str) -> usize {
    MEDIA_TEXT_LIMITS
        .iter()
        .find(|(name, _)| *name == column)
        .map_or(usize::MAX, |(_, limit)| *limit)
}

fn check_text(column: &'static str, value: &str) -> Result<(), StorageError> {
    let limit = limit_of(column);
    if value.len() > limit {
        return Err(StorageError::TooLong {
            column,
            limit,
            length: value.len(),
        });
    }
    Ok(())
}

fn check_optional(column: &'static str, value: Option<&str>) -> Result<(), StorageError> {
    value.map_or(Ok(()), |value| check_text(column, value))
}

fn check_duration(column: &'static str, value: Option<i64>) -> Result<(), StorageError> {
    match value {
        Some(seconds) if seconds < 0 => Err(StorageError::OutOfRange {
            column,
            value: seconds.unsigned_abs(),
        }),
        _ => Ok(()),
    }
}

fn word<T: Copy>(
    column: &'static str,
    all: &[T],
    as_str: impl Fn(T) -> &'static str,
    text: &str,
) -> Result<T, StorageError> {
    all.iter()
        .copied()
        .find(|candidate| as_str(*candidate) == text)
        .ok_or_else(|| StorageError::Unreadable {
            column,
            value: text.to_owned(),
        })
}

// --- media_metadata ------------------------------------------------------------------------

const METADATA_COLUMNS: &str = "download_id, title, creator, duration, format, resolution, thumbnail_path, media_kind,
                                source_page, extractor, extractor_id, format_id, video_codec, audio_codec, chapters";

fn read_metadata(row: &Row<'_>) -> Result<MediaMetadataRow, StorageError> {
    let kind: String = row.get(7)?;
    Ok(MediaMetadataRow {
        download_id: row.get(0)?,
        title: row.get(1)?,
        creator: row.get(2)?,
        duration: row.get(3)?,
        format: row.get(4)?,
        resolution: row.get(5)?,
        thumbnail_path: row.get(6)?,
        kind: word("media_kind", MediaKind::ALL, MediaKind::as_str, &kind)?,
        source_page: row.get(8)?,
        extractor: row.get(9)?,
        extractor_id: row.get(10)?,
        format_id: row.get(11)?,
        video_codec: row.get(12)?,
        audio_codec: row.get(13)?,
        chapters: row.get(14)?,
    })
}

fn metadata_mapped(row: &Row<'_>) -> rusqlite::Result<Result<MediaMetadataRow, StorageError>> {
    Ok(read_metadata(row))
}

fn check_metadata(metadata: &MediaMetadataRow) -> Result<(), StorageError> {
    check_optional("title", metadata.title.as_deref())?;
    check_optional("creator", metadata.creator.as_deref())?;
    check_duration("duration", metadata.duration)?;
    check_optional("format", metadata.format.as_deref())?;
    check_optional("resolution", metadata.resolution.as_deref())?;
    check_optional("thumbnail_path", metadata.thumbnail_path.as_deref())?;
    check_optional("source_page", metadata.source_page.as_deref())?;
    check_optional("extractor", metadata.extractor.as_deref())?;
    check_optional("extractor_id", metadata.extractor_id.as_deref())?;
    check_optional("format_id", metadata.format_id.as_deref())?;
    check_optional("video_codec", metadata.video_codec.as_deref())?;
    check_optional("audio_codec", metadata.audio_codec.as_deref())?;
    check_optional("chapters", metadata.chapters.as_deref())
}

/// Writes what is known of the media a download is: a row for the download, in place of the
/// row it had. The download must be on record ([`StorageError::NoSuchDownload`]).
pub(crate) fn write_metadata(
    connection: &Connection,
    metadata: &MediaMetadataRow,
) -> Result<(), StorageError> {
    check_metadata(metadata)?;
    let written = connection
        .prepare_cached(&format!(
            "INSERT INTO media_metadata ({METADATA_COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
             ON CONFLICT(download_id) DO UPDATE SET
               title = excluded.title, creator = excluded.creator, duration = excluded.duration,
               format = excluded.format, resolution = excluded.resolution,
               thumbnail_path = excluded.thumbnail_path, media_kind = excluded.media_kind,
               source_page = excluded.source_page, extractor = excluded.extractor,
               extractor_id = excluded.extractor_id, format_id = excluded.format_id,
               video_codec = excluded.video_codec, audio_codec = excluded.audio_codec,
               chapters = excluded.chapters"
        ))?
        .execute(params![
            metadata.download_id,
            metadata.title,
            metadata.creator,
            metadata.duration,
            metadata.format,
            metadata.resolution,
            metadata.thumbnail_path,
            metadata.kind.as_str(),
            metadata.source_page,
            metadata.extractor,
            metadata.extractor_id,
            metadata.format_id,
            metadata.video_codec,
            metadata.audio_codec,
            metadata.chapters,
        ]);
    match written {
        Ok(_) => Ok(()),
        Err(error) if is_a_missing_reference(&error) => {
            Err(StorageError::NoSuchDownload(metadata.download_id))
        }
        Err(error) => Err(error.into()),
    }
}

/// What is recorded of the media one download is. `None` where nothing is.
pub(crate) fn metadata_of(
    connection: &Connection,
    download_id: i64,
) -> Result<Option<MediaMetadataRow>, StorageError> {
    connection
        .prepare_cached(&format!(
            "SELECT {METADATA_COLUMNS} FROM media_metadata WHERE download_id = ?1"
        ))?
        .query_row(params![download_id], metadata_mapped)
        .optional()?
        .transpose()
}

/// What is recorded of the media of each of the downloads named, for those that have a row, in
/// the order of the numbers given. For the rows of a list window: at most a window's worth.
pub(crate) fn metadata_of_many(
    connection: &Connection,
    download_ids: &[i64],
) -> Result<Vec<MediaMetadataRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {METADATA_COLUMNS} FROM media_metadata WHERE download_id = ?1"
    ))?;
    let mut found = Vec::new();
    for id in download_ids {
        if let Some(row) = statement
            .query_row(params![id], metadata_mapped)
            .optional()?
            .transpose()?
        {
            found.push(row);
        }
    }
    Ok(found)
}

/// What the rows of the lists say of every download that is media: the fields of the
/// protocol's `MediaRow` and nothing more, read once at a start and kept by the service.
pub(crate) fn rows_of_all(connection: &Connection) -> Result<Vec<MediaRowRecord>, StorageError> {
    let mut statement = connection.prepare_cached(
        "SELECT m.download_id, m.title, m.creator, m.media_kind, m.duration, m.resolution,
                d.source_kind
         FROM media_metadata AS m JOIN downloads AS d ON d.id = m.download_id
         ORDER BY m.download_id",
    )?;
    let rows = statement.query_map([], |row| {
        let kind: String = row.get(3)?;
        let source_kind: String = row.get(6)?;
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, Option<String>>(2)?,
            kind,
            row.get::<_, Option<i64>>(4)?,
            row.get::<_, Option<String>>(5)?,
            source_kind,
        ))
    })?;
    let mut records = Vec::new();
    for row in rows {
        let (download_id, title, creator, kind, duration, resolution, source_kind) = row?;
        records.push(MediaRowRecord {
            download_id,
            title,
            creator,
            kind: word("media_kind", MediaKind::ALL, MediaKind::as_str, &kind)?,
            duration,
            resolution,
            delegated: source_kind == "media_delegated",
        });
    }
    Ok(records)
}

/// Writes where the thumbnail of a download is kept, or that there is none. `false` where the
/// download has no metadata.
pub(crate) fn set_thumbnail(
    connection: &Connection,
    download_id: i64,
    path: Option<&str>,
) -> Result<bool, StorageError> {
    check_optional("thumbnail_path", path)?;
    let changed = connection
        .prepare_cached("UPDATE media_metadata SET thumbnail_path = ?2 WHERE download_id = ?1")?
        .execute(params![download_id, path])?;
    Ok(changed == 1)
}

fn is_a_missing_reference(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
                && failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
    )
}

// --- playlists -----------------------------------------------------------------------------

const PLAYLIST_COLUMNS: &str =
    "id, source_url, extractor, title, creator, item_count, thumbnail_path, imported_at, refreshed_at";

fn read_playlist(row: &Row<'_>) -> Result<PlaylistRow, StorageError> {
    Ok(PlaylistRow {
        id: row.get(0)?,
        source_url: row.get(1)?,
        extractor: row.get(2)?,
        title: row.get(3)?,
        creator: row.get(4)?,
        item_count: row.get(5)?,
        thumbnail_path: row.get(6)?,
        imported_at: row.get(7)?,
        refreshed_at: row.get(8)?,
    })
}

fn playlist_mapped(row: &Row<'_>) -> rusqlite::Result<Result<PlaylistRow, StorageError>> {
    Ok(read_playlist(row))
}

const ITEM_COLUMNS: &str = "id, playlist_id, position, source_url, title, creator, duration, selected, state, download_id, \
     failure_code, failure_detail";

fn read_item(row: &Row<'_>) -> Result<PlaylistItemRow, StorageError> {
    let position: i64 = row.get(2)?;
    let state: String = row.get(8)?;
    Ok(PlaylistItemRow {
        id: row.get(0)?,
        playlist_id: row.get(1)?,
        position: u64::try_from(position).map_err(|_| StorageError::Unreadable {
            column: "position",
            value: position.to_string(),
        })?,
        source_url: row.get(3)?,
        title: row.get(4)?,
        creator: row.get(5)?,
        duration: row.get(6)?,
        selected: row.get::<_, i64>(7)? != 0,
        state: word("state", PlaylistItemState::ALL, PlaylistItemState::as_str, &state)?,
        download_id: row.get(9)?,
        failure: row.get::<_, Option<String>>(10)?.map(|code| ItemFailure {
            code,
            detail: row.get(11).ok().flatten(),
        }),
    })
}

fn item_mapped(row: &Row<'_>) -> rusqlite::Result<Result<PlaylistItemRow, StorageError>> {
    Ok(read_item(row))
}

fn check_item(item: &NewPlaylistItem) -> Result<(), StorageError> {
    if item.source_url.is_empty() {
        return Err(StorageError::TooLong {
            column: "source_url",
            limit: limit_of("source_url"),
            length: 0,
        });
    }
    check_text("source_url", &item.source_url)?;
    check_optional("title", item.title.as_deref())?;
    check_optional("creator", item.creator.as_deref())?;
    check_duration("duration", item.duration)
}

fn check_items(items: &[NewPlaylistItem]) -> Result<(), StorageError> {
    if items.len() > PLAYLIST_ITEMS_LIMIT {
        return Err(StorageError::OutOfRange {
            column: "position",
            value: items.len() as u64,
        });
    }
    items.iter().try_for_each(check_item)
}

/// The row of one playlist. `None` if there is no such playlist.
pub(crate) fn playlist(connection: &Connection, id: i64) -> Result<Option<PlaylistRow>, StorageError> {
    connection
        .prepare_cached(&format!("SELECT {PLAYLIST_COLUMNS} FROM playlists WHERE id = ?1"))?
        .query_row(params![id], playlist_mapped)
        .optional()?
        .transpose()
}

fn must_exist(connection: &Connection, id: i64) -> Result<PlaylistRow, StorageError> {
    playlist(connection, id)?.ok_or(StorageError::NoSuchPlaylist(id))
}

/// Every playlist, the newest import first.
pub(crate) fn playlists(connection: &Connection) -> Result<Vec<PlaylistRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {PLAYLIST_COLUMNS} FROM playlists ORDER BY imported_at DESC, id DESC"
    ))?;
    let rows = statement.query_map([], playlist_mapped)?;
    let mut found = Vec::new();
    for row in rows {
        found.push(row??);
    }
    Ok(found)
}

/// Records a playlist with its items, in the order given, every item selected and new.
pub(crate) fn add_playlist(
    connection: &mut Connection,
    new: &NewPlaylist,
    items: &[NewPlaylistItem],
) -> Result<PlaylistRow, StorageError> {
    if new.source_url.is_empty() {
        return Err(StorageError::TooLong {
            column: "source_url",
            limit: limit_of("source_url"),
            length: 0,
        });
    }
    check_text("source_url", &new.source_url)?;
    check_optional("extractor", new.extractor.as_deref())?;
    check_optional("title", new.title.as_deref())?;
    check_optional("creator", new.creator.as_deref())?;
    check_optional("thumbnail_path", new.thumbnail_path.as_deref())?;
    check_items(items)?;
    let transaction = connection.transaction()?;
    transaction
        .prepare_cached(
            "INSERT INTO playlists (source_url, extractor, title, creator, item_count, thumbnail_path, imported_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            new.source_url,
            new.extractor,
            new.title,
            new.creator,
            items.len() as i64,
            new.thumbnail_path,
            new.imported_at,
        ])?;
    let id = transaction.last_insert_rowid();
    insert_items(&transaction, id, items, None)?;
    let row = must_exist(&transaction, id)?;
    transaction.commit()?;
    Ok(row)
}

/// What an item keeps across a refresh: its selection, its state and its download.
struct Kept {
    selected: bool,
    state: PlaylistItemState,
    download_id: Option<i64>,
}

fn insert_items(
    transaction: &Transaction<'_>,
    playlist_id: i64,
    items: &[NewPlaylistItem],
    kept: Option<&std::collections::HashMap<String, Kept>>,
) -> Result<(), StorageError> {
    let mut insert = transaction.prepare_cached(
        "INSERT INTO playlist_items (playlist_id, position, source_url, title, creator, duration, selected, state, download_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for (position, item) in items.iter().enumerate() {
        let was = kept.and_then(|kept| kept.get(&item.source_url));
        insert.execute(params![
            playlist_id,
            position as i64,
            item.source_url,
            item.title,
            item.creator,
            item.duration,
            i64::from(was.is_none_or(|was| was.selected)),
            was.map_or(PlaylistItemState::New, |was| was.state).as_str(),
            was.and_then(|was| was.download_id),
        ])?;
    }
    Ok(())
}

/// Writes the entries of a playlist as the source lists them now: an entry that was there
/// keeps its selection, its state and its download at its new place; a new entry is selected
/// and new; an entry the source no longer lists stays behind the others, in the order it had,
/// as `unavailable`, with its download. The moment is recorded as the refresh. `None` for a
/// number that names no playlist.
pub(crate) fn refresh_playlist(
    connection: &mut Connection,
    id: i64,
    title: Option<&str>,
    creator: Option<&str>,
    items: &[NewPlaylistItem],
    refreshed_at: i64,
) -> Result<Option<PlaylistRow>, StorageError> {
    check_items(items)?;
    check_optional("title", title)?;
    check_optional("creator", creator)?;
    let transaction = connection.transaction()?;
    if playlist(&transaction, id)?.is_none() {
        return Ok(None);
    }
    let before = items_of(&transaction, id, 0, PLAYLIST_ITEMS_LIMIT as u64)?;
    let mut kept = std::collections::HashMap::new();
    for item in &before {
        kept.entry(item.source_url.clone()).or_insert(Kept {
            selected: item.selected,
            state: item.state,
            download_id: item.download_id,
        });
    }
    let listed: std::collections::HashSet<&str> = items.iter().map(|item| item.source_url.as_str()).collect();
    let gone: Vec<NewPlaylistItem> = before
        .iter()
        .filter(|item| !listed.contains(item.source_url.as_str()))
        .map(|item| NewPlaylistItem {
            source_url: item.source_url.clone(),
            title: item.title.clone(),
            creator: item.creator.clone(),
            duration: item.duration,
        })
        .collect();
    for item in &gone {
        if let Some(was) = kept.get_mut(&item.source_url) {
            was.state = PlaylistItemState::Unavailable;
        }
    }
    let mut all: Vec<NewPlaylistItem> = items.to_vec();
    all.extend(gone);
    if all.len() > PLAYLIST_ITEMS_LIMIT {
        all.truncate(PLAYLIST_ITEMS_LIMIT);
    }
    transaction
        .prepare_cached("DELETE FROM playlist_items WHERE playlist_id = ?1")?
        .execute(params![id])?;
    insert_items(&transaction, id, &all, Some(&kept))?;
    transaction
        .prepare_cached(
            "UPDATE playlists SET title = coalesce(?2, title), creator = coalesce(?3, creator),
                                  item_count = ?4, refreshed_at = ?5
             WHERE id = ?1",
        )?
        .execute(params![id, title, creator, items.len() as i64, refreshed_at])?;
    let row = must_exist(&transaction, id)?;
    transaction.commit()?;
    Ok(Some(row))
}

/// Takes a playlist off the record with its items; the downloads made of them stay. Returns
/// the row as it was; `None` for a number that names no playlist.
pub(crate) fn remove_playlist(
    connection: &mut Connection,
    id: i64,
) -> Result<Option<PlaylistRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = playlist(&transaction, id)? else {
        return Ok(None);
    };
    transaction
        .prepare_cached("DELETE FROM playlists WHERE id = ?1")?
        .execute(params![id])?;
    transaction.commit()?;
    Ok(Some(before))
}

/// Writes where the thumbnail of a playlist is kept. `false` for a number that names none.
pub(crate) fn set_playlist_thumbnail(
    connection: &Connection,
    id: i64,
    path: Option<&str>,
) -> Result<bool, StorageError> {
    check_optional("thumbnail_path", path)?;
    let changed = connection
        .prepare_cached("UPDATE playlists SET thumbnail_path = ?2 WHERE id = ?1")?
        .execute(params![id, path])?;
    Ok(changed == 1)
}

/// One window of a playlist's items, in the playlist's order, from `offset`, at most `length`.
pub(crate) fn items_of(
    connection: &Connection,
    playlist_id: i64,
    offset: u64,
    length: u64,
) -> Result<Vec<PlaylistItemRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {ITEM_COLUMNS} FROM playlist_items WHERE playlist_id = ?1 ORDER BY position LIMIT ?2 OFFSET ?3"
    ))?;
    let rows = statement.query_map(
        params![
            playlist_id,
            i64::try_from(length).unwrap_or(i64::MAX),
            i64::try_from(offset).unwrap_or(i64::MAX)
        ],
        item_mapped,
    )?;
    let mut found = Vec::new();
    for row in rows {
        found.push(row??);
    }
    Ok(found)
}

/// The item a download was made of, where one was.
pub(crate) fn item_of_download(
    connection: &Connection,
    download_id: i64,
) -> Result<Option<PlaylistItemRow>, StorageError> {
    connection
        .prepare_cached(&format!(
            "SELECT {ITEM_COLUMNS} FROM playlist_items WHERE download_id = ?1 ORDER BY id LIMIT 1"
        ))?
        .query_row(params![download_id], item_mapped)
        .optional()?
        .transpose()
}

/// The first selected item of a playlist that is still new: the next the line queues. `None`
/// where there is none.
pub(crate) fn next_item_to_queue(
    connection: &Connection,
    playlist_id: i64,
) -> Result<Option<PlaylistItemRow>, StorageError> {
    connection
        .prepare_cached(&format!(
            "SELECT {ITEM_COLUMNS} FROM playlist_items
             WHERE playlist_id = ?1 AND selected = 1 AND state = 'new'
             ORDER BY position LIMIT 1"
        ))?
        .query_row(params![playlist_id], item_mapped)
        .optional()?
        .transpose()
}

/// Selects or deselects the items of a playlist: those at the positions named, or every item
/// where none is named. Returns how many rows changed.
pub(crate) fn select_items(
    connection: &mut Connection,
    playlist_id: i64,
    positions: Option<&[u64]>,
    selected: bool,
) -> Result<u64, StorageError> {
    let transaction = connection.transaction()?;
    let changed = match positions {
        None => transaction
            .prepare_cached(
                "UPDATE playlist_items SET selected = ?2 WHERE playlist_id = ?1 AND selected <> ?2",
            )?
            .execute(params![playlist_id, i64::from(selected)])? as u64,
        Some(positions) => {
            let mut update = transaction.prepare_cached(
                "UPDATE playlist_items SET selected = ?3 WHERE playlist_id = ?1 AND position = ?2 AND selected <> ?3",
            )?;
            let mut changed = 0u64;
            for position in positions {
                let position = i64::try_from(*position).map_err(|_| StorageError::OutOfRange {
                    column: "position",
                    value: *position,
                })?;
                changed += update.execute(params![playlist_id, position, i64::from(selected)])? as u64;
            }
            changed
        }
    };
    transaction.commit()?;
    Ok(changed)
}

/// Writes where an item stands, the download that was made of it, and why it failed where it
/// did (Phase 11, subphase 11D): a reason is written with the state `failed` alone, and every
/// other state clears what was written before. `false` for a number that names no item.
pub(crate) fn set_item_state(
    connection: &Connection,
    item_id: i64,
    state: PlaylistItemState,
    download_id: Option<i64>,
    failure: Option<&ItemFailure>,
) -> Result<bool, StorageError> {
    let failure = failure.filter(|_| state == PlaylistItemState::Failed);
    if let Some(failure) = failure {
        check_text("failure_code", &failure.code)?;
        check_optional("failure_detail", failure.detail.as_deref())?;
    }
    let changed = connection
        .prepare_cached(
            "UPDATE playlist_items SET state = ?2, download_id = ?3, failure_code = ?4, failure_detail = ?5
             WHERE id = ?1",
        )?
        .execute(params![
            item_id,
            state.as_str(),
            download_id,
            failure.map(|failure| failure.code.as_str()),
            failure.and_then(|failure| failure.detail.as_deref()),
        ])?;
    Ok(changed == 1)
}

/// How the items of a playlist stand, counted.
pub(crate) fn playlist_counts(
    connection: &Connection,
    playlist_id: i64,
) -> Result<PlaylistCounts, StorageError> {
    let counted = connection
        .prepare_cached(
            "SELECT count(*),
                    coalesce(sum(selected), 0),
                    coalesce(sum(state = 'completed'), 0),
                    coalesce(sum(state IN ('failed', 'unavailable')), 0),
                    coalesce(sum(state = 'queued'), 0)
             FROM playlist_items WHERE playlist_id = ?1",
        )?
        .query_row(params![playlist_id], |row| {
            Ok(PlaylistCounts {
                items: row.get::<_, i64>(0)?.max(0) as u64,
                selected: row.get::<_, i64>(1)?.max(0) as u64,
                completed: row.get::<_, i64>(2)?.max(0) as u64,
                failed: row.get::<_, i64>(3)?.max(0) as u64,
                queued: row.get::<_, i64>(4)?.max(0) as u64,
            })
        })?;
    Ok(counted)
}
