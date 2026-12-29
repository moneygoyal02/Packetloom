//! The media manager's record (Phase 8, subphase 8A): the metadata of a download read back and
//! gone with it, a playlist with its items in the order of its source, the selection, the states,
//! the line's next item, a refresh that keeps what was there, and every limit.

use std::path::PathBuf;

use ipc_protocol::{ConflictPolicy, MediaKind, PlaylistItemState, Priority};

use crate::{
    Database, DownloadPatch, Durability, ItemFailure, MediaMetadataRow, NewDownload, NewPlaylist,
    NewPlaylistItem, PLAYLIST_ITEMS_LIMIT, PlaylistCounts, RequestedBy, SourceKind, StorageError,
};

fn scratch_database() -> (test_support::TempDir, PathBuf) {
    let folder = test_support::scratch_dir();
    let path = folder.path().join("test.sqlite3");
    (folder, path)
}

fn download(url: &str) -> NewDownload {
    NewDownload {
        url: url.to_owned(),
        wanted_name: None,
        name_from_address: None,
        destination: "C:\\Downloads".to_owned(),
        requested_by: RequestedBy::Typed,
        referrer: None,
        conflict_policy: ConflictPolicy::Ask,
        expected_digest: None,
        size_cap: None,
        max_connections: None,
        speed_limit: None,
        priority: Priority::Normal,
        paused: true,
        queue: None,
        category: None,
        browser: None,
        source_kind: SourceKind::Http,
    }
}

fn metadata(download_id: i64) -> MediaMetadataRow {
    MediaMetadataRow {
        download_id,
        title: Some("A film about weaving".to_owned()),
        creator: Some("A weaver".to_owned()),
        duration: Some(1234),
        format: Some("mp4".to_owned()),
        resolution: Some("1920x1080".to_owned()),
        thumbnail_path: None,
        kind: MediaKind::Video,
        source_page: Some("https://media.example/watch?v=1".to_owned()),
        extractor: Some("example".to_owned()),
        extractor_id: Some("v1".to_owned()),
        format_id: Some("22".to_owned()),
        video_codec: Some("avc1".to_owned()),
        audio_codec: Some("mp4a".to_owned()),
        chapters: Some("[{\"start\":0,\"title\":\"Warp\"}]".to_owned()),
    }
}

fn playlist(url: &str) -> NewPlaylist {
    NewPlaylist {
        source_url: url.to_owned(),
        extractor: Some("example".to_owned()),
        title: Some("Looms".to_owned()),
        creator: Some("A weaver".to_owned()),
        thumbnail_path: None,
        imported_at: 1_000,
    }
}

fn item(url: &str, title: &str) -> NewPlaylistItem {
    NewPlaylistItem {
        source_url: url.to_owned(),
        title: Some(title.to_owned()),
        creator: None,
        duration: Some(60),
    }
}

fn items(count: usize) -> Vec<NewPlaylistItem> {
    (0..count)
        .map(|index| {
            item(
                &format!("https://media.example/v{index}"),
                &format!("Item {index}"),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_metadata_of_a_download_is_read_back_written_over_and_gone_with_the_download() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();
    assert_eq!(database.media_metadata(id).await.unwrap(), None);

    database.write_media_metadata(metadata(id)).await.unwrap();
    assert_eq!(database.media_metadata(id).await.unwrap(), Some(metadata(id)));

    // Written over, as one row for the download.
    let mut changed = metadata(id);
    changed.title = Some("Another title".to_owned());
    changed.kind = MediaKind::Audio;
    changed.resolution = None;
    database.write_media_metadata(changed.clone()).await.unwrap();
    assert_eq!(database.media_metadata(id).await.unwrap(), Some(changed.clone()));
    assert!(
        database
            .set_media_thumbnail(id, Some("C:\\thumbs\\a.jpg".to_owned()))
            .await
            .unwrap()
    );
    assert_eq!(
        database
            .media_metadata(id)
            .await
            .unwrap()
            .unwrap()
            .thumbnail_path
            .as_deref(),
        Some("C:\\thumbs\\a.jpg")
    );

    // Of many: those that have a row, in the order asked.
    let other = database
        .add_download(download("https://media.example/b"))
        .await
        .unwrap();
    let found = database
        .media_metadata_of_many(vec![other, id, 999])
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].download_id, id);
    assert!(!database.set_media_thumbnail(other, None).await.unwrap());

    // The rows of the lists: the five fields of every download that is media, by number
    // (subphase 8D).
    database.write_media_metadata(metadata(other)).await.unwrap();
    let rows = database.media_rows().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].download_id, id);
    assert_eq!(rows[0].title.as_deref(), Some("Another title"));
    assert_eq!(rows[0].kind, MediaKind::Audio);
    assert_eq!(rows[0].resolution, None);
    assert_eq!(rows[0].duration, Some(1234));
    assert_eq!(rows[1].download_id, other);
    assert_eq!(rows[1].creator.as_deref(), Some("A weaver"));
    assert_eq!(rows[1].resolution.as_deref(), Some("1920x1080"));
    // Whether the transfer is the tool's is the download's own row's to say (subphase 8E).
    assert!(!rows[0].delegated && !rows[1].delegated);
    database
        .update_download(
            other,
            DownloadPatch::new().source_kind(SourceKind::MediaDelegated),
            Durability::Full,
        )
        .await
        .unwrap();
    let rows = database.media_rows().await.unwrap();
    assert!(!rows[0].delegated && rows[1].delegated);

    // A download that is not on record takes no metadata; a download that goes takes its
    // metadata with it.
    assert!(matches!(
        database.write_media_metadata(metadata(999)).await,
        Err(StorageError::NoSuchDownload(999))
    ));
    database.remove_downloads(vec![id]).await.unwrap();
    assert_eq!(database.media_metadata(id).await.unwrap(), None);
    assert_eq!(database.media_rows().await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_texts_of_the_metadata_are_held_to_their_columns() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();

    let mut long_title = metadata(id);
    long_title.title = Some("t".repeat(1025));
    assert!(matches!(
        database.write_media_metadata(long_title).await,
        Err(StorageError::TooLong {
            column: "title",
            limit: 1024,
            length: 1025
        })
    ));
    let mut long_chapters = metadata(id);
    long_chapters.chapters = Some("c".repeat(65537));
    assert!(matches!(
        database.write_media_metadata(long_chapters).await,
        Err(StorageError::TooLong {
            column: "chapters",
            ..
        })
    ));
    let mut negative = metadata(id);
    negative.duration = Some(-1);
    assert!(matches!(
        database.write_media_metadata(negative).await,
        Err(StorageError::OutOfRange {
            column: "duration",
            value: 1
        })
    ));
    assert_eq!(
        database.media_metadata(id).await.unwrap(),
        None,
        "nothing was written"
    );
    let mut at_the_limit = metadata(id);
    at_the_limit.title = Some("t".repeat(1024));
    database.write_media_metadata(at_the_limit).await.unwrap();
}

#[tokio::test]
async fn a_playlist_is_recorded_with_its_items_in_order_and_read_back_in_windows() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    assert!(database.list_playlists().await.unwrap().is_empty());

    let recorded = database
        .add_playlist(playlist("https://media.example/list"), items(7))
        .await
        .unwrap();
    assert_eq!(recorded.source_url, "https://media.example/list");
    assert_eq!(recorded.title.as_deref(), Some("Looms"));
    assert_eq!(recorded.item_count, 7);
    assert_eq!(recorded.imported_at, 1_000);
    assert_eq!(recorded.refreshed_at, None);
    assert_eq!(
        database.playlist(recorded.id).await.unwrap(),
        Some(recorded.clone())
    );
    assert_eq!(database.playlist(recorded.id + 1).await.unwrap(), None);

    // The items, in the order of the source, every one selected and new.
    let all = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    assert_eq!(all.len(), 7);
    for (index, row) in all.iter().enumerate() {
        assert_eq!(row.position as usize, index);
        assert_eq!(row.source_url, format!("https://media.example/v{index}"));
        assert_eq!(row.title.as_deref(), Some(format!("Item {index}").as_str()));
        assert_eq!(row.duration, Some(60));
        assert!(row.selected);
        assert_eq!(row.state, PlaylistItemState::New);
        assert_eq!(row.download_id, None);
    }
    // A window from an offset, and a window beyond the end.
    let window = database.playlist_items(recorded.id, 5, 10).await.unwrap();
    assert_eq!(window.iter().map(|row| row.position).collect::<Vec<_>>(), [5, 6]);
    assert!(
        database
            .playlist_items(recorded.id, 7, 10)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        database.playlist_items(recorded.id, 0, 501).await,
        Err(StorageError::WindowTooLong {
            limit: 500,
            length: 501
        })
    ));
    assert_eq!(
        database.playlist_counts(recorded.id).await.unwrap(),
        PlaylistCounts {
            items: 7,
            selected: 7,
            completed: 0,
            failed: 0,
            queued: 0,
        }
    );

    // The newest import first.
    let later = database
        .add_playlist(
            NewPlaylist {
                imported_at: 2_000,
                ..playlist("https://media.example/other")
            },
            items(1),
        )
        .await
        .unwrap();
    assert_eq!(
        database
            .list_playlists()
            .await
            .unwrap()
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [later.id, recorded.id]
    );

    // Gone with its items; the other stays.
    assert_eq!(
        database.remove_playlist(recorded.id).await.unwrap(),
        Some(recorded.clone())
    );
    assert_eq!(database.remove_playlist(recorded.id).await.unwrap(), None);
    assert!(
        database
            .playlist_items(recorded.id, 0, 500)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(database.playlist_items(later.id, 0, 500).await.unwrap().len(), 1);
}

#[tokio::test]
async fn the_items_are_selected_queued_and_counted_and_the_line_finds_the_next() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let recorded = database
        .add_playlist(playlist("https://media.example/list"), items(5))
        .await
        .unwrap();

    // Deselect two by their positions; one position that is not there changes nothing.
    assert_eq!(
        database
            .select_playlist_items(recorded.id, Some(vec![1, 3, 99]), false)
            .await
            .unwrap(),
        2
    );
    let selected = |rows: &[crate::PlaylistItemRow]| rows.iter().map(|row| row.selected).collect::<Vec<_>>();
    let rows = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    assert_eq!(selected(&rows), [true, false, true, false, true]);
    assert_eq!(database.playlist_counts(recorded.id).await.unwrap().selected, 3);

    // The line takes the first selected item that is new, and marks it queued with its
    // download; the next is the one after.
    let first = database
        .next_playlist_item_to_queue(recorded.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.position, 0);
    let download_id = database
        .add_download(download("https://media.example/v0"))
        .await
        .unwrap();
    assert!(
        database
            .set_playlist_item_state(first.id, PlaylistItemState::Queued, Some(download_id), None)
            .await
            .unwrap()
    );
    let second = database
        .next_playlist_item_to_queue(recorded.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.position, 2);
    assert_eq!(
        database
            .playlist_item_of_download(download_id)
            .await
            .unwrap()
            .map(|row| row.position),
        Some(0)
    );
    assert_eq!(
        database.playlist_item_of_download(download_id + 7).await.unwrap(),
        None
    );
    assert!(
        !database
            .set_playlist_item_state(first.id + 1_000, PlaylistItemState::Failed, None, None)
            .await
            .unwrap()
    );

    // Completed and failed are counted; a download that goes leaves the item without one and
    // in its state.
    assert!(
        database
            .set_playlist_item_state(first.id, PlaylistItemState::Completed, Some(download_id), None)
            .await
            .unwrap()
    );
    // Why it failed goes on record with the state (Phase 11, subphase 11D), and goes with
    // every other state.
    let why = ItemFailure {
        code: "media_unavailable".to_owned(),
        detail: Some("the video is private".to_owned()),
    };
    assert!(
        database
            .set_playlist_item_state(second.id, PlaylistItemState::Failed, None, Some(why.clone()))
            .await
            .unwrap()
    );
    assert_eq!(
        database.playlist_counts(recorded.id).await.unwrap(),
        PlaylistCounts {
            items: 5,
            selected: 3,
            completed: 1,
            failed: 1,
            queued: 0,
        }
    );
    database.remove_downloads(vec![download_id]).await.unwrap();
    let rows = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    assert_eq!(rows[0].state, PlaylistItemState::Completed);
    assert_eq!(rows[0].download_id, None);
    assert_eq!(rows[0].failure, None);
    assert_eq!(rows[2].state, PlaylistItemState::Failed);
    assert_eq!(rows[2].failure, Some(why.clone()));
    // A reason with any other state is not written; one that is too long is refused.
    database
        .set_playlist_item_state(second.id, PlaylistItemState::New, None, Some(why.clone()))
        .await
        .unwrap();
    let rows = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    assert_eq!(
        (rows[2].state, rows[2].failure.clone()),
        (PlaylistItemState::New, None)
    );
    let too_long = ItemFailure {
        code: "x".repeat(65),
        detail: None,
    };
    assert!(matches!(
        database
            .set_playlist_item_state(second.id, PlaylistItemState::Failed, None, Some(too_long))
            .await,
        Err(StorageError::TooLong {
            column: "failure_code",
            ..
        })
    ));
    // Every item selected again, in one word.
    assert_eq!(
        database
            .select_playlist_items(recorded.id, None, true)
            .await
            .unwrap(),
        2
    );
    assert_eq!(database.playlist_counts(recorded.id).await.unwrap().selected, 5);
    // The next the line queues is the one that is new and selected.
    assert_eq!(
        database
            .next_playlist_item_to_queue(recorded.id)
            .await
            .unwrap()
            .map(|row| row.position),
        Some(1)
    );
}

#[tokio::test]
async fn a_refresh_keeps_what_was_there_adds_what_is_new_and_keeps_what_went_as_unavailable() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let recorded = database
        .add_playlist(playlist("https://media.example/list"), items(4))
        .await
        .unwrap();
    let rows = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    database
        .select_playlist_items(recorded.id, Some(vec![1]), false)
        .await
        .unwrap();
    let download_id = database
        .add_download(download("https://media.example/v2"))
        .await
        .unwrap();
    database
        .set_playlist_item_state(rows[2].id, PlaylistItemState::Completed, Some(download_id), None)
        .await
        .unwrap();

    // The source lists v3, v2 and a new v9 now, and no longer v0 and v1.
    let listed = vec![
        item("https://media.example/v3", "Item 3 renamed"),
        item("https://media.example/v2", "Item 2"),
        item("https://media.example/v9", "Item 9"),
    ];
    let refreshed = database
        .refresh_playlist(
            recorded.id,
            Some("Looms, refreshed".to_owned()),
            None,
            listed,
            5_000,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.title.as_deref(), Some("Looms, refreshed"));
    assert_eq!(
        refreshed.creator.as_deref(),
        Some("A weaver"),
        "kept where nothing new was said"
    );
    assert_eq!(refreshed.item_count, 3);
    assert_eq!(refreshed.refreshed_at, Some(5_000));

    let rows = database.playlist_items(recorded.id, 0, 500).await.unwrap();
    let seen: Vec<(u64, &str, bool, PlaylistItemState, Option<i64>)> = rows
        .iter()
        .map(|row| {
            (
                row.position,
                row.source_url.as_str(),
                row.selected,
                row.state,
                row.download_id,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            (0, "https://media.example/v3", true, PlaylistItemState::New, None),
            (
                1,
                "https://media.example/v2",
                true,
                PlaylistItemState::Completed,
                Some(download_id)
            ),
            (2, "https://media.example/v9", true, PlaylistItemState::New, None),
            (
                3,
                "https://media.example/v0",
                true,
                PlaylistItemState::Unavailable,
                None
            ),
            (
                4,
                "https://media.example/v1",
                false,
                PlaylistItemState::Unavailable,
                None
            ),
        ]
    );
    assert_eq!(rows[0].title.as_deref(), Some("Item 3 renamed"));
    assert_eq!(
        database
            .refresh_playlist(recorded.id + 9, None, None, vec![], 5_000)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn a_playlist_and_its_items_are_held_to_their_limits() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    assert!(matches!(
        database.add_playlist(playlist(""), items(1)).await,
        Err(StorageError::TooLong {
            column: "source_url",
            ..
        })
    ));
    assert!(matches!(
        database
            .add_playlist(
                NewPlaylist {
                    title: Some("t".repeat(1025)),
                    ..playlist("https://media.example/list")
                },
                items(1)
            )
            .await,
        Err(StorageError::TooLong {
            column: "title",
            limit: 1024,
            length: 1025
        })
    ));
    assert!(matches!(
        database
            .add_playlist(playlist("https://media.example/list"), vec![item("", "x")])
            .await,
        Err(StorageError::TooLong {
            column: "source_url",
            ..
        })
    ));
    assert!(matches!(
        database
            .add_playlist(
                playlist("https://media.example/list"),
                items(PLAYLIST_ITEMS_LIMIT + 1)
            )
            .await,
        Err(StorageError::OutOfRange {
            column: "position",
            ..
        })
    ));
    assert!(
        database.list_playlists().await.unwrap().is_empty(),
        "nothing was written"
    );

    // At the limit, every item is there and a window reads from the end.
    let recorded = database
        .add_playlist(
            playlist("https://media.example/list"),
            items(PLAYLIST_ITEMS_LIMIT),
        )
        .await
        .unwrap();
    assert_eq!(recorded.item_count as usize, PLAYLIST_ITEMS_LIMIT);
    let last = database
        .playlist_items(recorded.id, PLAYLIST_ITEMS_LIMIT as u64 - 2, 500)
        .await
        .unwrap();
    assert_eq!(
        last.iter().map(|row| row.position).collect::<Vec<_>>(),
        [4_998, 4_999]
    );
    assert_eq!(
        database.playlist_counts(recorded.id).await.unwrap().items as usize,
        PLAYLIST_ITEMS_LIMIT
    );
}
