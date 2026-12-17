//! The queues, the categories and the schedules (Phase 6, subphase 6A): each kind of row read
//! back, what refuses, and the places of the downloads in their queues: dense from 0, closed up
//! when a download goes, carried along when a queue goes.

use std::path::PathBuf;

use ipc_protocol::{ConflictPolicy, OnComplete, Priority, Recurrence, ResourceMode, Weekday};

use crate::{
    CategoryPatch, Database, Fired, NewCategory, NewDownload, NewQueue, NewSchedule, QueueCounts, QueuePatch,
    QueueRow, RequestedBy, SchedulePatch, StorageError,
};

fn scratch_database() -> (test_support::TempDir, PathBuf) {
    let folder = test_support::scratch_dir();
    let path = folder.path().join("test.sqlite3");
    (folder, path)
}

fn download(url: &str, queue: Option<i64>) -> NewDownload {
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
        priority: Priority::Normal,
        paused: true,
        queue,
        category: None,
    }
}

fn queue(name: &str) -> NewQueue {
    NewQueue {
        name: name.to_owned(),
        priority: Priority::Normal,
        max_active: 5,
        speed_limit: None,
        enabled: true,
        running: true,
    }
}

/// The queue and the place of every download, by number.
async fn places(database: &Database) -> Vec<(i64, i64, u64)> {
    let mut rows: Vec<(i64, i64, u64)> = database
        .downloads()
        .await
        .unwrap()
        .iter()
        .map(|row| (row.id, row.queue_id, row.queue_position))
        .collect();
    rows.sort_unstable();
    rows
}

#[tokio::test]
async fn the_default_queue_is_there_from_the_start_and_takes_every_download_that_names_none() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    assert_eq!(database.default_queue().await.unwrap(), 1);
    assert_eq!(
        database.list_queues().await.unwrap(),
        [QueueRow {
            id: 1,
            name: "Downloads".to_owned(),
            priority: Priority::Normal,
            max_active: 5,
            speed_limit: None,
            enabled: true,
            running: true,
            is_default: true,
        }]
    );
    // Nothing on record, so no queue is counted.
    assert!(database.queue_counts().await.unwrap().is_empty());

    // Each download goes to the end of the default queue, in the order of adding, whether the
    // downloads come one at a time or together.
    let first = database
        .add_downloads(vec![download("https://files.example/a", None)])
        .await
        .unwrap();
    let more = database
        .add_downloads(vec![
            download("https://files.example/b", None),
            download("https://files.example/c", None),
        ])
        .await
        .unwrap();
    assert_eq!((first[0].queue_id, first[0].queue_position), (1, 0));
    assert_eq!((more[0].queue_id, more[0].queue_position), (1, 1));
    assert_eq!((more[1].queue_id, more[1].queue_position), (1, 2));
    assert_eq!(first[0].category_id, None);
    assert_eq!(
        database.queue_counts().await.unwrap(),
        [(
            1,
            QueueCounts {
                waiting: 0,
                active: 0,
                all: 3
            }
        )]
    );
}

#[tokio::test]
async fn a_download_goes_into_the_queue_it_names_and_a_queue_that_is_not_there_refuses_it() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let night = database.add_queue(queue("Night")).await.unwrap();
    assert_eq!(night.id, 2);
    assert!(!night.is_default);

    let rows = database
        .add_downloads(vec![
            download("https://files.example/a", None),
            download("https://files.example/b", Some(night.id)),
            download("https://files.example/c", Some(night.id)),
        ])
        .await
        .unwrap();
    assert_eq!(places(&database).await, [(1, 1, 0), (2, 2, 0), (3, 2, 1)]);
    assert_eq!(rows[2].queue_id, night.id);

    // A queue that is not there refuses the download, and nothing of the call is written.
    let refused = database
        .add_downloads(vec![
            download("https://files.example/d", None),
            download("https://files.example/e", Some(77)),
        ])
        .await;
    assert!(
        matches!(refused, Err(StorageError::NoSuchQueue(77))),
        "{refused:?}"
    );
    assert_eq!(places(&database).await, [(1, 1, 0), (2, 2, 0), (3, 2, 1)]);
}

#[tokio::test]
async fn a_download_that_goes_takes_its_place_with_it_and_the_others_close_up_behind_it() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let night = database.add_queue(queue("Night")).await.unwrap();
    database
        .add_downloads(vec![
            download("https://files.example/a", None),
            download("https://files.example/b", None),
            download("https://files.example/c", None),
            download("https://files.example/d", None),
            download("https://files.example/e", Some(night.id)),
            download("https://files.example/f", Some(night.id)),
        ])
        .await
        .unwrap();

    // The first of the default queue and the first of the other go together: in each queue
    // the rest keep their order, dense from 0 again.
    database.remove_downloads(vec![1, 5]).await.unwrap();
    assert_eq!(
        places(&database).await,
        [(2, 1, 0), (3, 1, 1), (4, 1, 2), (6, 2, 0)]
    );
    // One from the middle, and a number that names nothing.
    database.remove_downloads(vec![3, 99]).await.unwrap();
    assert_eq!(places(&database).await, [(2, 1, 0), (4, 1, 1), (6, 2, 0)]);
    // The next one added stands behind the last.
    let added = database
        .add_downloads(vec![download("https://files.example/g", None)])
        .await
        .unwrap();
    assert_eq!((added[0].queue_id, added[0].queue_position), (1, 2));
}

#[tokio::test]
async fn a_queue_is_written_changed_and_removed_with_its_downloads_carried_to_another() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    let night = database
        .add_queue(NewQueue {
            name: "Night".to_owned(),
            priority: Priority::High,
            max_active: 2,
            speed_limit: Some(1_048_576),
            enabled: true,
            running: false,
        })
        .await
        .unwrap();
    assert_eq!(
        night,
        QueueRow {
            id: 2,
            name: "Night".to_owned(),
            priority: Priority::High,
            max_active: 2,
            speed_limit: Some(1_048_576),
            enabled: true,
            running: false,
            is_default: false,
        }
    );
    // A name is there once.
    let taken = database.add_queue(queue("Night")).await;
    assert!(
        matches!(&taken, Err(StorageError::NameTaken { kind: "queue", name }) if name == "Night"),
        "{taken:?}"
    );
    let too_long = database.add_queue(queue(&"n".repeat(257))).await;
    assert!(matches!(
        too_long,
        Err(StorageError::TooLong { column: "name", .. })
    ));

    // What is named changes, the rest stays; the limit can be taken away.
    let changed = database
        .update_queue(
            night.id,
            QueuePatch {
                name: Some("Late".to_owned()),
                speed_limit: Some(None),
                running: Some(true),
                ..QueuePatch::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        changed,
        QueueRow {
            name: "Late".to_owned(),
            speed_limit: None,
            running: true,
            ..night.clone()
        }
    );
    assert_eq!(
        database.update_queue(99, QueuePatch::default()).await.unwrap(),
        None
    );
    let renamed_to_a_taken_name = database
        .update_queue(
            night.id,
            QueuePatch {
                name: Some("Downloads".to_owned()),
                ..QueuePatch::default()
            },
        )
        .await;
    assert!(matches!(
        renamed_to_a_taken_name,
        Err(StorageError::NameTaken { .. })
    ));
    // The default queue is always enabled; another can be disabled.
    let default_disabled = database
        .update_queue(
            1,
            QueuePatch {
                enabled: Some(false),
                ..QueuePatch::default()
            },
        )
        .await;
    assert!(matches!(default_disabled, Err(StorageError::DefaultQueue)));
    assert!(
        !database
            .update_queue(
                night.id,
                QueuePatch {
                    enabled: Some(false),
                    ..QueuePatch::default()
                }
            )
            .await
            .unwrap()
            .unwrap()
            .enabled
    );
    // The default first, then the others in the order they were made.
    let day = database.add_queue(queue("Day")).await.unwrap();
    assert_eq!(
        database
            .list_queues()
            .await
            .unwrap()
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [1, night.id, day.id]
    );

    // A queue that holds downloads goes only with a queue for them to go to, where they stand
    // behind what is there, in the order they had.
    database
        .add_downloads(vec![
            download("https://files.example/a", Some(day.id)),
            download("https://files.example/b", Some(night.id)),
            download("https://files.example/c", Some(night.id)),
        ])
        .await
        .unwrap();
    let kept = database.remove_queue(night.id, None).await;
    assert!(
        matches!(kept, Err(StorageError::QueueHoldsDownloads { queue, count: 2 }) if queue == night.id),
        "{kept:?}"
    );
    let to_itself = database.remove_queue(night.id, Some(night.id)).await;
    assert!(matches!(to_itself, Err(StorageError::QueueHoldsDownloads { .. })));
    let to_nowhere = database.remove_queue(night.id, Some(77)).await;
    assert!(matches!(to_nowhere, Err(StorageError::NoSuchQueue(77))));
    let removed = database
        .remove_queue(night.id, Some(day.id))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(removed.name, "Late");
    assert_eq!(
        places(&database).await,
        [(1, day.id, 0), (2, day.id, 1), (3, day.id, 2)]
    );
    assert_eq!(database.remove_queue(night.id, None).await.unwrap(), None);
    // An empty queue goes without a word of where its downloads would go; the default never.
    let empty = database.add_queue(queue("Empty")).await.unwrap();
    assert!(database.remove_queue(empty.id, None).await.unwrap().is_some());
    assert!(matches!(
        database.remove_queue(1, Some(day.id)).await,
        Err(StorageError::DefaultQueue)
    ));
}

#[tokio::test]
async fn a_category_is_written_changed_and_removed_and_its_downloads_are_then_of_none() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    let video = database
        .add_category(NewCategory {
            name: "Video".to_owned(),
            folder: Some("D:\\Films".to_owned()),
            extensions: vec!["mkv".to_owned(), "mp4".to_owned()],
            mime_prefixes: vec!["video/".to_owned()],
            name_rule: Some("{stem} ({host}).{ext}".to_owned()),
            conflict_policy: Some(ConflictPolicy::Rename),
            is_builtin: true,
            sort_order: 3,
        })
        .await
        .unwrap();
    assert_eq!(video.id, 1);
    assert_eq!(video.extensions, ["mkv", "mp4"]);
    assert_eq!(video.mime_prefixes, ["video/"]);
    assert_eq!(video.conflict_policy, Some(ConflictPolicy::Rename));
    assert!(video.is_builtin);
    let taken = database
        .add_category(NewCategory {
            name: "Video".to_owned(),
            folder: None,
            extensions: vec![],
            mime_prefixes: vec![],
            name_rule: None,
            conflict_policy: None,
            is_builtin: false,
            sort_order: 0,
        })
        .await;
    assert!(
        matches!(&taken, Err(StorageError::NameTaken { kind: "category", .. })),
        "{taken:?}"
    );

    let mut download_with_category = download("https://files.example/a.mkv", None);
    download_with_category.category = Some(video.id);
    let rows = database
        .add_downloads(vec![download_with_category])
        .await
        .unwrap();
    assert_eq!(rows[0].category_id, Some(video.id));
    let mut no_such = download("https://files.example/b.mkv", None);
    no_such.category = Some(99);
    assert!(matches!(
        database.add_downloads(vec![no_such]).await,
        Err(StorageError::NoSuchCategory(99))
    ));

    let changed = database
        .update_category(
            video.id,
            CategoryPatch {
                folder: Some(None),
                extensions: Some(vec!["webm".to_owned()]),
                conflict_policy: Some(None),
                sort_order: Some(1),
                ..CategoryPatch::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(changed.folder, None);
    assert_eq!(changed.extensions, ["webm"]);
    assert_eq!(changed.conflict_policy, None);
    assert_eq!(changed.sort_order, 1);
    assert_eq!(changed.name_rule.as_deref(), Some("{stem} ({host}).{ext}"));
    assert_eq!(
        database
            .update_category(99, CategoryPatch::default())
            .await
            .unwrap(),
        None
    );
    let too_many_endings = database
        .update_category(
            video.id,
            CategoryPatch {
                extensions: Some((0..2000).map(|number| format!("e{number}")).collect()),
                ..CategoryPatch::default()
            },
        )
        .await;
    assert!(matches!(
        too_many_endings,
        Err(StorageError::TooLong {
            column: "extensions",
            ..
        })
    ));

    // In their order, then in the order they were made.
    let music = database
        .add_category(NewCategory {
            name: "Music".to_owned(),
            folder: None,
            extensions: vec!["mp3".to_owned()],
            mime_prefixes: vec![],
            name_rule: None,
            conflict_policy: None,
            is_builtin: false,
            sort_order: 0,
        })
        .await
        .unwrap();
    assert_eq!(
        database
            .list_categories()
            .await
            .unwrap()
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [music.id, video.id]
    );

    // A category that goes leaves its downloads without one.
    assert_eq!(
        database.remove_category(video.id).await.unwrap().unwrap().name,
        "Video"
    );
    assert_eq!(database.remove_category(video.id).await.unwrap(), None);
    assert_eq!(database.download(1).await.unwrap().unwrap().row.category_id, None);
}

#[tokio::test]
async fn a_schedule_is_written_with_its_queues_changed_fired_and_removed() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let night = database.add_queue(queue("Night")).await.unwrap();

    let schedule = database
        .add_schedule(NewSchedule {
            name: "At night".to_owned(),
            start: "23:00".to_owned(),
            stop: Some("06:30".to_owned()),
            recurrence: Recurrence::Weekly {
                days: vec![Weekday::Friday, Weekday::Monday, Weekday::Friday],
            },
            enabled: true,
            start_speed_limit: Some(262_144),
            start_mode: Some(ResourceMode::Economy),
            on_complete: OnComplete::QuitApp,
            queues: vec![night.id, 1],
        })
        .await
        .unwrap();
    assert_eq!(schedule.id, 1);
    assert_eq!(schedule.start, "23:00");
    assert_eq!(schedule.stop.as_deref(), Some("06:30"));
    // The days come back in the order of the week, each once.
    assert_eq!(
        schedule.recurrence,
        Recurrence::Weekly {
            days: vec![Weekday::Monday, Weekday::Friday]
        }
    );
    assert_eq!(schedule.start_speed_limit, Some(262_144));
    assert_eq!(schedule.start_mode, Some(ResourceMode::Economy));
    assert_eq!(schedule.on_complete, OnComplete::QuitApp);
    assert_eq!(schedule.queues, [1, night.id]);
    assert_eq!(schedule.last_start_fired_at, None);

    // A queue that is not there refuses the whole schedule.
    let refused = database
        .add_schedule(NewSchedule {
            name: "Nowhere".to_owned(),
            start: "2026-12-31T23:00".to_owned(),
            stop: None,
            recurrence: Recurrence::Once,
            enabled: true,
            start_speed_limit: None,
            start_mode: None,
            on_complete: OnComplete::None,
            queues: vec![1, 77],
        })
        .await;
    assert!(matches!(refused, Err(StorageError::NoSuchQueue(77))));
    assert_eq!(database.list_schedules().await.unwrap().len(), 1);

    // What is named changes; the queues are written anew where they are named.
    let changed = database
        .update_schedule(
            schedule.id,
            SchedulePatch {
                stop: Some(None),
                recurrence: Some(Recurrence::Daily),
                start_mode: Some(None),
                queues: Some(vec![night.id]),
                ..SchedulePatch::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(changed.stop, None);
    assert_eq!(changed.recurrence, Recurrence::Daily);
    assert_eq!(changed.start_mode, None);
    assert_eq!(changed.start_speed_limit, Some(262_144));
    assert_eq!(changed.queues, [night.id]);
    assert_eq!(
        database
            .update_schedule(99, SchedulePatch::default())
            .await
            .unwrap(),
        None
    );

    // When it fired is written down, for each of its two moments.
    assert!(database.schedule_fired(schedule.id, Fired::Start).await.unwrap());
    assert!(!database.schedule_fired(99, Fired::Stop).await.unwrap());
    let fired = database.list_schedules().await.unwrap().remove(0);
    assert!(fired.last_start_fired_at.is_some());
    assert_eq!(fired.last_stop_fired_at, None);

    // A queue that goes takes its rows of the schedule with it; a schedule that goes takes
    // all of its rows.
    database.remove_queue(night.id, None).await.unwrap();
    assert!(database.list_schedules().await.unwrap()[0].queues.is_empty());
    assert_eq!(
        database.remove_schedule(schedule.id).await.unwrap().unwrap().name,
        "At night"
    );
    assert_eq!(database.remove_schedule(schedule.id).await.unwrap(), None);
    assert!(database.list_schedules().await.unwrap().is_empty());
}

/// What the places of the downloads cost with a hundred thousand in one queue: a hundred
/// thousand added a thousand at a time, as the end-to-end script adds them; a thousand of
/// them removed from all over the queue, which closes the gap behind the first of them; and
/// one removed from the head, which moves every other place. Run by hand with `--ignored
/// --nocapture`; the numbers are in docs/roadmap.md (D96, the forty-sixth run of the
/// workflow) and are what subphase 6B measures again as M4.
#[tokio::test]
#[ignore = "a measurement, run by hand: a hundred thousand downloads"]
async fn the_places_of_a_hundred_thousand_downloads_cost_what_the_roadmap_says() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    // How many thousands are added: a hundred, unless the environment says otherwise, so that
    // the cost can be read at two sizes and seen to grow with the size and not with its square.
    let thousands: i64 = std::env::var("DLM_PLACES_THOUSANDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);
    let adding = std::time::Instant::now();
    for thousand in 0..thousands {
        let batch: Vec<NewDownload> = (0..1000)
            .map(|number| {
                download(
                    &format!("https://files.example/part-{thousand}-{number}.bin"),
                    None,
                )
            })
            .collect();
        database.add_downloads(batch).await.unwrap();
    }
    let added_in = adding.elapsed();
    let rows = database.downloads().await.unwrap();
    let count = usize::try_from(thousands * 1000).unwrap();
    assert_eq!(rows.len(), count);
    assert!(
        rows.iter()
            .enumerate()
            .all(|(place, row)| row.queue_position == place as u64)
    );

    let spread: Vec<i64> = (0..1000).map(|number| number * thousands / 10 + 1).collect();
    let removing = std::time::Instant::now();
    database.remove_downloads(spread).await.unwrap();
    let removed_in = removing.elapsed();
    let rows = database.downloads().await.unwrap();
    assert_eq!(rows.len(), count - 1000);
    assert!(
        rows.iter()
            .enumerate()
            .all(|(place, row)| row.queue_position == place as u64)
    );

    let head = rows[0].id;
    let removing_the_head = std::time::Instant::now();
    database.remove_downloads(vec![head]).await.unwrap();
    let head_removed_in = removing_the_head.elapsed();
    let rows = database.downloads().await.unwrap();
    assert_eq!(rows.len(), count - 1001);
    assert!(
        rows.iter()
            .enumerate()
            .all(|(place, row)| row.queue_position == place as u64)
    );

    println!(
        "{thousands} thousand added a thousand at a time: {} ms; a thousand removed from all over the queue: {} ms; one removed from the head: {} ms",
        added_in.as_millis(),
        removed_in.as_millis(),
        head_removed_in.as_millis()
    );
}

/// What the statement that adds a download costs, by itself, with and without the place that
/// is read from the index: run by hand, for the comparison of the forty-sixth run of the
/// workflow (docs/roadmap.md, D96).
#[test]
#[ignore = "a measurement, run by hand"]
fn the_statement_that_adds_a_download_costs_what_it_costs() {
    let (_folder, path) = scratch_database();
    Database::open(&path).unwrap().close();
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.pragma_update(None, "foreign_keys", "ON").unwrap();
    let with_the_place = "INSERT INTO downloads
           (id, url, filename, name_folded, destination, status, created_at, updated_at, url_hash,
            queue_id, queue_position)
         VALUES (?1, ?2, '', '', 'C:\\Downloads', 'paused', 1, 1, 0, 1,
                 (SELECT coalesce(max(queue_position), -1) + 1 FROM downloads WHERE queue_id = 1))";
    let without = "INSERT INTO downloads
           (id, url, filename, name_folded, destination, status, created_at, updated_at, url_hash,
            queue_id, queue_position)
         VALUES (?1, ?2, '', '', 'C:\\Downloads', 'paused', 1, 1, 0, 1, ?1)";
    let plan: Vec<String> = connection
        .prepare("EXPLAIN QUERY PLAN SELECT coalesce(max(queue_position), -1) + 1 FROM downloads WHERE queue_id = 1")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    println!("plan of the place: {plan:?}");
    for (name, statement, first) in [
        ("with the place", with_the_place, 1_i64),
        ("without", without, 100_001_i64),
    ] {
        let started = std::time::Instant::now();
        let transaction = connection.unchecked_transaction().unwrap();
        {
            let mut insert = transaction.prepare_cached(statement).unwrap();
            for number in 0..20_000_i64 {
                let id = first + number;
                insert
                    .execute(rusqlite::params![id, format!("https://files.example/{id}")])
                    .unwrap();
            }
        }
        transaction.commit().unwrap();
        println!("{name}: twenty thousand in {} ms", started.elapsed().as_millis());
    }
}
