//! The jobs of the media manager on record (Phase 9, subphase 9A; docs/phase-9-plan.md, sections
//! 4.3, 4.4 and 4.11; docs/database.md, section 3): one row of `media_jobs` for each job the
//! worker was asked for, with what it reads, what it writes, where it stands and why it failed.
//!
//! The paths come from the engine and are held to the limits of their columns, which the table
//! holds them to as well; the kind and the status are words of the protocol's vocabulary; the
//! inputs are a JSON list of paths within 64 KiB and the options a JSON object within 16 KiB,
//! both checked to be what they say before they are written. Nothing here is a file's content,
//! and nothing here is a secret: a job's failure is a code of the vocabulary and the words the
//! engine made of the tool's last line, with every address and path left out.

use ipc_protocol::{JobKind, JobState};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::StorageError;

/// A job as it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRow {
    pub id: i64,
    /// The download the job is of, while that is on record.
    pub download_id: Option<i64>,
    pub kind: JobKind,
    /// The paths the job reads, as a JSON list.
    pub input_paths: String,
    /// The name the output is given at the end.
    pub output_path: Option<String>,
    /// The file the job writes while it runs; removed on failure, on cancel, and by the sweep
    /// at a start.
    pub temp_path: Option<String>,
    /// The job's own, as a JSON object.
    pub options: String,
    pub status: JobState,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    /// In milliseconds since 1970.
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

/// A job that is about to be recorded, queued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJob {
    pub download_id: Option<i64>,
    pub kind: JobKind,
    /// The paths the job reads, as a JSON list of texts.
    pub input_paths: String,
    pub output_path: Option<String>,
    pub temp_path: Option<String>,
    /// The job's own, as a JSON object; `{}` for none.
    pub options: String,
    pub created_at: i64,
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobEnd {
    /// `completed`, `failed` or `cancelled`.
    pub status: JobState,
    /// For a job that completed: the output as it was named, where that differs from what was
    /// recorded at the start (the next free number was given).
    pub output_path: Option<String>,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub finished_at: i64,
}

/// The job of a download as its row says it: the latest job that is not a thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobOfDownload {
    pub download_id: i64,
    pub id: i64,
    pub kind: JobKind,
    pub status: JobState,
}

/// The limits in bytes of the columns that take text, as the table has them.
pub const JOB_TEXT_LIMITS: &[(&str, usize)] = &[
    ("input_paths", 65536),
    ("output_path", 32768),
    ("temp_path", 32768),
    ("options", 16384),
    ("error_code", 1024),
    ("error_detail", 4096),
];

/// The most jobs that ended that are kept on record; older ones are removed by [`prune_ended`].
pub const ENDED_JOBS_KEPT: usize = 1_000;

fn limit_of(column: &'static str) -> usize {
    JOB_TEXT_LIMITS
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

/// A path column takes a path that says something.
fn check_path(column: &'static str, value: Option<&str>) -> Result<(), StorageError> {
    if let Some(path) = value {
        if path.is_empty() {
            return Err(StorageError::Unreadable {
                column,
                value: String::new(),
            });
        }
        check_text(column, path)?;
    }
    Ok(())
}

/// The inputs are a JSON list of texts, and the options a JSON object: checked before they
/// are written, so that what is read back is what the worker wrote.
fn check_json(column: &'static str, value: &str, a_list: bool) -> Result<(), StorageError> {
    check_text(column, value)?;
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|_| StorageError::Unreadable {
        column,
        value: excerpt(value),
    })?;
    let well_formed = if a_list {
        parsed
            .as_array()
            .is_some_and(|paths| paths.iter().all(serde_json::Value::is_string))
    } else {
        parsed.is_object()
    };
    if !well_formed {
        return Err(StorageError::Unreadable {
            column,
            value: excerpt(value),
        });
    }
    Ok(())
}

/// The first bytes of a text, for the words of a refusal: never a path in full.
fn excerpt(value: &str) -> String {
    value.chars().take(32).collect()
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

const COLUMNS: &str = "id, download_id, kind, input_paths, output_path, temp_path, options, status,
                       error_code, error_detail, created_at, finished_at";

fn read_job(row: &Row<'_>) -> Result<JobRow, StorageError> {
    let kind: String = row.get(2)?;
    let status: String = row.get(7)?;
    Ok(JobRow {
        id: row.get(0)?,
        download_id: row.get(1)?,
        kind: word("kind", JobKind::ALL, JobKind::as_str, &kind)?,
        input_paths: row.get(3)?,
        output_path: row.get(4)?,
        temp_path: row.get(5)?,
        options: row.get(6)?,
        status: word("status", JobState::ALL, JobState::as_str, &status)?,
        error_code: row.get(8)?,
        error_detail: row.get(9)?,
        created_at: row.get(10)?,
        finished_at: row.get(11)?,
    })
}

fn job_mapped(row: &Row<'_>) -> rusqlite::Result<Result<JobRow, StorageError>> {
    Ok(read_job(row))
}

fn is_a_missing_reference(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
                && failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
    )
}

/// Records a job, queued. A download that is named must be on record
/// ([`StorageError::NoSuchDownload`]).
pub(crate) fn add(connection: &Connection, new: &NewJob) -> Result<JobRow, StorageError> {
    check_json("input_paths", &new.input_paths, true)?;
    check_json("options", &new.options, false)?;
    check_path("output_path", new.output_path.as_deref())?;
    check_path("temp_path", new.temp_path.as_deref())?;
    let written = connection
        .prepare_cached(
            "INSERT INTO media_jobs (download_id, kind, input_paths, output_path, temp_path, options, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', ?7)",
        )?
        .execute(params![
            new.download_id,
            new.kind.as_str(),
            new.input_paths,
            new.output_path,
            new.temp_path,
            new.options,
            new.created_at,
        ]);
    match written {
        Ok(_) => {}
        Err(error) if is_a_missing_reference(&error) => {
            return Err(StorageError::NoSuchDownload(new.download_id.unwrap_or(0)));
        }
        Err(error) => return Err(error.into()),
    }
    Ok(JobRow {
        id: connection.last_insert_rowid(),
        download_id: new.download_id,
        kind: new.kind,
        input_paths: new.input_paths.clone(),
        output_path: new.output_path.clone(),
        temp_path: new.temp_path.clone(),
        options: new.options.clone(),
        status: JobState::Queued,
        error_code: None,
        error_detail: None,
        created_at: new.created_at,
        finished_at: None,
    })
}

/// One job by its number. `None` where there is none.
pub(crate) fn job(connection: &Connection, id: i64) -> Result<Option<JobRow>, StorageError> {
    connection
        .prepare_cached(&format!("SELECT {COLUMNS} FROM media_jobs WHERE id = ?1"))?
        .query_row(params![id], job_mapped)
        .optional()?
        .transpose()
}

/// Marks a queued job running, with the file it writes where one is named. `false` where the
/// job is not there or not queued.
pub(crate) fn start(connection: &Connection, id: i64, temp_path: Option<&str>) -> Result<bool, StorageError> {
    check_path("temp_path", temp_path)?;
    let changed = connection
        .prepare_cached(
            "UPDATE media_jobs SET status = 'running', temp_path = coalesce(?2, temp_path)
             WHERE id = ?1 AND status = 'queued'",
        )?
        .execute(params![id, temp_path])?;
    Ok(changed == 1)
}

/// Marks a job ended: completed, failed or cancelled, with its moment and, for a failure, its
/// reason. A job that is not queued or running is left as it is (`false`).
pub(crate) fn end(connection: &Connection, id: i64, end: &JobEnd) -> Result<bool, StorageError> {
    if !matches!(
        end.status,
        JobState::Completed | JobState::Failed | JobState::Cancelled
    ) {
        return Err(StorageError::Unreadable {
            column: "status",
            value: end.status.as_str().to_owned(),
        });
    }
    check_path("output_path", end.output_path.as_deref())?;
    check_optional("error_code", end.error_code.as_deref())?;
    check_optional("error_detail", end.error_detail.as_deref())?;
    let changed = connection
        .prepare_cached(
            "UPDATE media_jobs
             SET status = ?2, output_path = coalesce(?3, output_path), error_code = ?4, error_detail = ?5,
                 finished_at = ?6
             WHERE id = ?1 AND status IN ('queued', 'running')",
        )?
        .execute(params![
            id,
            end.status.as_str(),
            end.output_path,
            end.error_code,
            end.error_detail,
            end.finished_at,
        ])?;
    Ok(changed == 1)
}

/// The job of a download that is queued or running and is not a thumbnail (docs/phase-9-plan.md,
/// section 4.11): the one that refuses a second with `job_active`. The oldest where there are
/// several, which there should never be.
pub(crate) fn active_of_download(
    connection: &Connection,
    download_id: i64,
) -> Result<Option<JobRow>, StorageError> {
    connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM media_jobs
             WHERE download_id = ?1 AND status IN ('queued', 'running') AND kind != 'thumbnail'
             ORDER BY created_at, id LIMIT 1"
        ))?
        .query_row(params![download_id], job_mapped)
        .optional()?
        .transpose()
}

/// The latest job of a download that is not a thumbnail, whatever its state: what the row
/// shows where no job is active (Decision E).
pub(crate) fn latest_of_download(
    connection: &Connection,
    download_id: i64,
) -> Result<Option<JobRow>, StorageError> {
    connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM media_jobs
             WHERE download_id = ?1 AND kind != 'thumbnail'
             ORDER BY id DESC LIMIT 1"
        ))?
        .query_row(params![download_id], job_mapped)
        .optional()?
        .transpose()
}

/// The job of every download that has one, as the rows say it at a start: the latest that is
/// not a thumbnail, by download.
pub(crate) fn of_every_download(connection: &Connection) -> Result<Vec<JobOfDownload>, StorageError> {
    let mut statement = connection.prepare_cached(
        "SELECT download_id, id, kind, status FROM media_jobs
         WHERE id IN (
           SELECT max(id) FROM media_jobs
           WHERE download_id IS NOT NULL AND kind != 'thumbnail'
           GROUP BY download_id
         )
         ORDER BY download_id",
    )?;
    let rows = statement.query_map([], |row| {
        let kind: String = row.get(2)?;
        let status: String = row.get(3)?;
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, kind, status))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (download_id, id, kind, status) = row?;
        found.push(JobOfDownload {
            download_id,
            id,
            kind: word("kind", JobKind::ALL, JobKind::as_str, &kind)?,
            status: word("status", JobState::ALL, JobState::as_str, &status)?,
        });
    }
    Ok(found)
}

/// Every job that is queued or running, in the order they were made: the line at a start, and
/// the sweep's candidates.
pub(crate) fn unfinished(connection: &Connection) -> Result<Vec<JobRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM media_jobs WHERE status IN ('queued', 'running') ORDER BY created_at, id"
    ))?;
    let rows = statement.query_map([], job_mapped)?;
    let mut found = Vec::new();
    for row in rows {
        found.push(row??);
    }
    Ok(found)
}

/// What `media.jobs.list` answers with: every job that is queued or running, oldest first, then
/// the last `ended_most` that ended, newest first.
pub(crate) fn for_listing(connection: &Connection, ended_most: usize) -> Result<Vec<JobRow>, StorageError> {
    let mut jobs = unfinished(connection)?;
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM media_jobs
         WHERE status IN ('completed', 'failed', 'cancelled')
         ORDER BY finished_at DESC, id DESC LIMIT ?1"
    ))?;
    let limit = i64::try_from(ended_most).unwrap_or(i64::MAX);
    let rows = statement.query_map(params![limit], job_mapped)?;
    for row in rows {
        jobs.push(row??);
    }
    Ok(jobs)
}

/// Marks every job the run before left queued or running as failed, at `finished_at` with the
/// reason given, and returns them as they were, so that the file each was writing can be
/// removed (the sweep at a start; docs/phase-9-plan.md, section 4.4).
pub(crate) fn fail_every_unfinished(
    connection: &Connection,
    finished_at: i64,
    error_code: &str,
    error_detail: &str,
) -> Result<Vec<JobRow>, StorageError> {
    check_text("error_code", error_code)?;
    check_text("error_detail", error_detail)?;
    let left = unfinished(connection)?;
    if left.is_empty() {
        return Ok(left);
    }
    connection
        .prepare_cached(
            "UPDATE media_jobs SET status = 'failed', error_code = ?1, error_detail = ?2, finished_at = ?3
             WHERE status IN ('queued', 'running')",
        )?
        .execute(params![error_code, error_detail, finished_at])?;
    Ok(left)
}

/// Removes the oldest jobs that ended beyond the newest `keep`, so that the table stays small;
/// how many went.
pub(crate) fn prune_ended(connection: &Connection, keep: usize) -> Result<u64, StorageError> {
    let keep = i64::try_from(keep).unwrap_or(i64::MAX);
    let removed = connection
        .prepare_cached(
            "DELETE FROM media_jobs
             WHERE status IN ('completed', 'failed', 'cancelled')
               AND id NOT IN (
                 SELECT id FROM media_jobs WHERE status IN ('completed', 'failed', 'cancelled')
                 ORDER BY finished_at DESC, id DESC LIMIT ?1
               )",
        )?
        .execute(params![keep])?;
    Ok(u64::try_from(removed).unwrap_or(u64::MAX))
}
