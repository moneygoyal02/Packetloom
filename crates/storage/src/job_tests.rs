//! The jobs of the media manager on record (Phase 9, subphase 9A): a job queued, started and
//! ended; the download's active and latest job; the rows at a start; the listing; the sweep of
//! what a run left unfinished; the pruning; and every limit.

use std::path::PathBuf;

use ipc_protocol::{ConflictPolicy, JobKind, JobState, Priority};

use crate::{Database, JobEnd, NewDownload, NewJob, RequestedBy, SourceKind, StorageError};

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
        source_kind: SourceKind::MediaDelegated,
    }
}

fn job(download_id: Option<i64>, kind: JobKind, created_at: i64) -> NewJob {
    NewJob {
        download_id,
        kind,
        input_paths: "[\"C:\\\\Downloads\\\\film.webm\"]".to_owned(),
        output_path: Some("C:\\Downloads\\film.mp4".to_owned()),
        temp_path: Some("C:\\Downloads\\film.mp4.part".to_owned()),
        options: "{}".to_owned(),
        created_at,
    }
}

fn ended(status: JobState, finished_at: i64) -> JobEnd {
    JobEnd {
        status,
        output_path: None,
        error_code: None,
        error_detail: None,
        finished_at,
    }
}

#[tokio::test]
async fn a_job_is_queued_started_and_ended_and_read_back_at_each_step() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();

    let queued = database
        .add_job(job(Some(id), JobKind::Remux, 1_000))
        .await
        .unwrap();
    assert_eq!(queued.status, JobState::Queued);
    assert_eq!(queued.download_id, Some(id));
    assert_eq!(queued.kind, JobKind::Remux);
    assert_eq!(queued.options, "{}");
    assert_eq!(database.job(queued.id).await.unwrap(), Some(queued.clone()));
    assert_eq!(database.job(999).await.unwrap(), None);

    // Started: running, with the file it writes named now where it was not before.
    let mut without_temp = job(Some(id), JobKind::Convert, 1_001);
    without_temp.temp_path = None;
    let second = database.add_job(without_temp).await.unwrap();
    assert!(
        database
            .start_job(second.id, Some("C:\\Downloads\\film (aac).m4a.part".to_owned()))
            .await
            .unwrap()
    );
    let running = database.job(second.id).await.unwrap().unwrap();
    assert_eq!(running.status, JobState::Running);
    assert_eq!(
        running.temp_path.as_deref(),
        Some("C:\\Downloads\\film (aac).m4a.part")
    );
    // A job that is not queued is not started again.
    assert!(!database.start_job(second.id, None).await.unwrap());
    assert!(!database.start_job(999, None).await.unwrap());

    // Ended: completed with the name the output was given, failed with its reason, cancelled.
    assert!(
        database
            .end_job(
                second.id,
                JobEnd {
                    status: JobState::Completed,
                    output_path: Some("C:\\Downloads\\film (aac) (2).m4a".to_owned()),
                    error_code: None,
                    error_detail: None,
                    finished_at: 2_000,
                },
            )
            .await
            .unwrap()
    );
    let completed = database.job(second.id).await.unwrap().unwrap();
    assert_eq!(completed.status, JobState::Completed);
    assert_eq!(
        completed.output_path.as_deref(),
        Some("C:\\Downloads\\film (aac) (2).m4a")
    );
    assert_eq!(completed.finished_at, Some(2_000));
    // Ended once: a second end changes nothing.
    assert!(
        !database
            .end_job(second.id, ended(JobState::Cancelled, 2_001))
            .await
            .unwrap()
    );
    assert_eq!(database.job(second.id).await.unwrap(), Some(completed));

    assert!(
        database
            .end_job(
                queued.id,
                JobEnd {
                    status: JobState::Failed,
                    output_path: None,
                    error_code: Some("tool_failed".to_owned()),
                    error_detail: Some("the tool ended with 1: Invalid data found".to_owned()),
                    finished_at: 2_002,
                },
            )
            .await
            .unwrap()
    );
    let failed = database.job(queued.id).await.unwrap().unwrap();
    assert_eq!(failed.status, JobState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("tool_failed"));
    assert_eq!(
        failed.output_path.as_deref(),
        Some("C:\\Downloads\\film.mp4"),
        "the name recorded at the start stays where the end names none"
    );

    // A job is ended with one of the three words that end it, and no other.
    let third = database
        .add_job(job(Some(id), JobKind::Split, 1_002))
        .await
        .unwrap();
    assert!(matches!(
        database.end_job(third.id, ended(JobState::Running, 3_000)).await,
        Err(StorageError::Unreadable { column: "status", .. })
    ));
    assert!(
        database
            .end_job(third.id, ended(JobState::Cancelled, 3_000))
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn the_active_and_the_latest_job_of_a_download_are_never_a_thumbnail() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();
    let other = database
        .add_download(download("https://media.example/b"))
        .await
        .unwrap();
    assert_eq!(database.active_job_of_download(id).await.unwrap(), None);
    assert_eq!(database.latest_job_of_download(id).await.unwrap(), None);
    assert!(database.jobs_of_every_download().await.unwrap().is_empty());

    // A thumbnail job counts for neither (docs/phase-9-plan.md, section 4.11).
    let thumbnail = database
        .add_job(job(Some(id), JobKind::Thumbnail, 1_000))
        .await
        .unwrap();
    assert_eq!(database.active_job_of_download(id).await.unwrap(), None);
    assert_eq!(database.latest_job_of_download(id).await.unwrap(), None);
    assert!(database.jobs_of_every_download().await.unwrap().is_empty());

    let remux = database
        .add_job(job(Some(id), JobKind::Remux, 1_001))
        .await
        .unwrap();
    assert_eq!(
        database.active_job_of_download(id).await.unwrap(),
        Some(remux.clone())
    );
    assert_eq!(
        database.latest_job_of_download(id).await.unwrap(),
        Some(remux.clone())
    );
    assert_eq!(database.active_job_of_download(other).await.unwrap(), None);

    // Ended, it is the latest and no longer active; the next one made is the latest then.
    assert!(
        database
            .end_job(remux.id, ended(JobState::Completed, 2_000))
            .await
            .unwrap()
    );
    assert_eq!(database.active_job_of_download(id).await.unwrap(), None);
    assert_eq!(
        database.latest_job_of_download(id).await.unwrap().unwrap().id,
        remux.id
    );
    let convert = database
        .add_job(job(Some(id), JobKind::Convert, 1_002))
        .await
        .unwrap();
    let merge_of_other = database
        .add_job(job(Some(other), JobKind::Merge, 1_003))
        .await
        .unwrap();
    assert_eq!(
        database.latest_job_of_download(id).await.unwrap().unwrap().id,
        convert.id
    );

    // The rows at a start: the latest job of every download that has one, by download.
    let rows = database.jobs_of_every_download().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].download_id, rows[0].id, rows[0].kind, rows[0].status),
        (id, convert.id, JobKind::Convert, JobState::Queued)
    );
    assert_eq!(
        (rows[1].download_id, rows[1].id, rows[1].kind, rows[1].status),
        (other, merge_of_other.id, JobKind::Merge, JobState::Queued)
    );

    // A download that goes leaves its jobs without one: on the list, off the rows.
    database.remove_downloads(vec![id]).await.unwrap();
    assert_eq!(
        database.job(thumbnail.id).await.unwrap().unwrap().download_id,
        None
    );
    assert_eq!(database.job(convert.id).await.unwrap().unwrap().download_id, None);
    let rows = database.jobs_of_every_download().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].download_id, other);
    // A job of a download that is not on record is refused.
    assert!(matches!(
        database.add_job(job(Some(9_999), JobKind::Remux, 1_004)).await,
        Err(StorageError::NoSuchDownload(9_999))
    ));
    // A job of no download at all is taken (the list stays honest once a download went).
    assert!(database.add_job(job(None, JobKind::Merge, 1_005)).await.is_ok());
}

#[tokio::test]
async fn the_listing_the_sweep_and_the_pruning_keep_the_order_and_the_bound() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();
    let mut ids = Vec::new();
    for moment in 0..6 {
        let made = database
            .add_job(job(Some(id), JobKind::Remux, 1_000 + moment))
            .await
            .unwrap();
        ids.push(made.id);
    }
    // Two ended, one running, three queued.
    assert!(
        database
            .end_job(ids[0], ended(JobState::Completed, 5_000))
            .await
            .unwrap()
    );
    assert!(
        database
            .end_job(ids[1], ended(JobState::Failed, 5_001))
            .await
            .unwrap()
    );
    assert!(database.start_job(ids[2], None).await.unwrap());

    // Unfinished, in the order they were made.
    let unfinished = database.unfinished_jobs().await.unwrap();
    assert_eq!(
        unfinished.iter().map(|job| job.id).collect::<Vec<_>>(),
        [ids[2], ids[3], ids[4], ids[5]]
    );
    assert_eq!(unfinished[0].status, JobState::Running);

    // The listing: the unfinished first, oldest first, then the ended, newest first, as many
    // as asked.
    let listed = database.jobs_for_listing(100).await.unwrap();
    assert_eq!(
        listed.iter().map(|job| job.id).collect::<Vec<_>>(),
        [ids[2], ids[3], ids[4], ids[5], ids[1], ids[0]]
    );
    let listed = database.jobs_for_listing(1).await.unwrap();
    assert_eq!(
        listed.iter().map(|job| job.id).collect::<Vec<_>>(),
        [ids[2], ids[3], ids[4], ids[5], ids[1]]
    );

    // The sweep at a start: everything the run before left unfinished is failed with the
    // reason given, and returned as it was, so that its files can be removed.
    let swept = database
        .fail_every_unfinished_job(
            6_000,
            "internal".to_owned(),
            "the engine ended while the job ran".to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(
        swept.iter().map(|job| (job.id, job.status)).collect::<Vec<_>>(),
        [
            (ids[2], JobState::Running),
            (ids[3], JobState::Queued),
            (ids[4], JobState::Queued),
            (ids[5], JobState::Queued)
        ]
    );
    assert_eq!(
        swept[0].temp_path.as_deref(),
        Some("C:\\Downloads\\film.mp4.part")
    );
    assert!(database.unfinished_jobs().await.unwrap().is_empty());
    let failed = database.job(ids[4]).await.unwrap().unwrap();
    assert_eq!(failed.status, JobState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("internal"));
    assert_eq!(failed.finished_at, Some(6_000));
    assert!(
        database
            .fail_every_unfinished_job(6_001, "internal".to_owned(), "nothing".to_owned())
            .await
            .unwrap()
            .is_empty()
    );

    // Pruning keeps the newest that ended, by the moment they ended.
    assert_eq!(database.prune_ended_jobs(3).await.unwrap(), 3);
    let kept = database.jobs_for_listing(100).await.unwrap();
    assert_eq!(
        kept.iter().map(|job| job.id).collect::<Vec<_>>(),
        [ids[5], ids[4], ids[3]]
    );
    assert_eq!(database.prune_ended_jobs(3).await.unwrap(), 0);
}

#[tokio::test]
async fn every_text_of_a_job_is_held_to_its_limit_and_its_form() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let id = database
        .add_download(download("https://media.example/a"))
        .await
        .unwrap();

    // The inputs are a JSON list of texts, within 64 KiB.
    for (inputs, taken) in [
        ("[]", true),
        ("[\"C:\\\\a.webm\", \"C:\\\\b.m4a\"]", true),
        ("", false),
        ("{}", false),
        ("[1, 2]", false),
        ("[\"C:\\\\a.webm\"", false),
        (&format!("[\"{}\"]", "p".repeat(65_540)), false),
    ] {
        let mut new = job(Some(id), JobKind::Merge, 1_000);
        new.input_paths = inputs.to_owned();
        assert_eq!(database.add_job(new).await.is_ok(), taken, "{inputs:.40}");
    }
    // The options are a JSON object, within 16 KiB.
    for (options, taken) in [
        ("{}", true),
        ("{\"quality\": 23}", true),
        ("[]", false),
        ("", false),
        (&format!("{{\"q\": \"{}\"}}", "o".repeat(16_400)), false),
    ] {
        let mut new = job(Some(id), JobKind::Convert, 1_001);
        new.options = options.to_owned();
        assert_eq!(database.add_job(new).await.is_ok(), taken, "{options:.40}");
    }
    // A path says something and is within 32 KiB.
    for (temp_path, taken) in [
        (Some("C:\\Downloads\\film.mp4.part"), true),
        (None, true),
        (Some(""), false),
        (Some(&*"p".repeat(32_769)), false),
    ] {
        let mut new = job(Some(id), JobKind::Remux, 1_002);
        new.temp_path = temp_path.map(str::to_owned);
        assert_eq!(database.add_job(new).await.is_ok(), taken, "{temp_path:.40?}");
    }
    let made = database
        .add_job(job(Some(id), JobKind::Remux, 1_003))
        .await
        .unwrap();
    assert!(matches!(
        database.start_job(made.id, Some(String::new())).await,
        Err(StorageError::Unreadable {
            column: "temp_path",
            ..
        })
    ));
    // The reason of a failure is held to its columns.
    let long_detail = JobEnd {
        status: JobState::Failed,
        output_path: None,
        error_code: Some("tool_failed".to_owned()),
        error_detail: Some("e".repeat(4_097)),
        finished_at: 2_000,
    };
    assert!(matches!(
        database.end_job(made.id, long_detail).await,
        Err(StorageError::TooLong {
            column: "error_detail",
            limit: 4096,
            ..
        })
    ));
    assert!(matches!(
        database
            .fail_every_unfinished_job(2_000, "c".repeat(1_025), "d".to_owned())
            .await,
        Err(StorageError::TooLong {
            column: "error_code",
            ..
        })
    ));
    assert_eq!(
        database.job(made.id).await.unwrap().unwrap().status,
        JobState::Queued
    );
}
