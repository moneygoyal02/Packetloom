//! The queues: the lines the downloads wait in, one row of `queues` each (docs/phase-6-plan.md,
//! sections 4.2 and 4.7; docs/database.md, section 3.5). Every download is in one queue, at a
//! place in it; the places of a queue are dense from 0, and a download that goes out takes its
//! place with it. The default queue is always there, number 1 since the seventh migration, and
//! cannot go.
//!
//! As everywhere in this crate, a row is typed values: a name with a limit in bytes, words of
//! the vocabulary of `ipc-protocol`, and whole numbers held to their ranges by the table.

use ipc_protocol::{DownloadState, Priority};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::StorageError;

/// Everything that is recorded of a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    pub id: i64,
    pub name: String,
    pub priority: Priority,
    /// The most downloads of this queue at work at once, 1 to 5.
    pub max_active: u32,
    /// Bytes a second for the downloads of the queue together. `None`: no limit of its own.
    pub speed_limit: Option<u64>,
    pub enabled: bool,
    /// Whether the queue hands its waiting downloads out. An idle queue keeps them.
    pub running: bool,
    pub is_default: bool,
}

/// How many downloads a queue holds, at one moment of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QueueCounts {
    /// `queued`: waiting for a place.
    pub waiting: u64,
    /// At work: connecting, downloading, waiting for a retry, verifying or processing.
    pub active: u64,
    /// Every download of the queue.
    pub all: u64,
}

/// A queue that is about to be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewQueue {
    pub name: String,
    pub priority: Priority,
    pub max_active: u32,
    pub speed_limit: Option<u64>,
    pub enabled: bool,
    pub running: bool,
}

/// Changes to the record of one queue: what is named is written, the rest stays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueuePatch {
    pub name: Option<String>,
    pub priority: Option<Priority>,
    pub max_active: Option<u32>,
    /// `Some(None)` takes the limit away.
    pub speed_limit: Option<Option<u64>>,
    pub enabled: Option<bool>,
    pub running: Option<bool>,
}

/// The columns of a queue as [`QueueRow`] holds them, in the order every statement that reads
/// one names them.
const COLUMNS: &str = "id, name, priority, max_active, speed_limit_bps, enabled, running, is_default";

/// The limit in bytes of the name of a queue, as the table has it.
pub const QUEUE_NAME_LIMIT: usize = 256;

fn read_row(row: &Row<'_>) -> Result<QueueRow, StorageError> {
    let priority: String = row.get(2)?;
    let max_active: i64 = row.get(3)?;
    let speed_limit: Option<i64> = row.get(4)?;
    Ok(QueueRow {
        id: row.get(0)?,
        name: row.get(1)?,
        priority: Priority::ALL
            .iter()
            .copied()
            .find(|candidate| candidate.as_str() == priority)
            .ok_or_else(|| StorageError::Unreadable {
                column: "priority",
                value: priority.clone(),
            })?,
        max_active: u32::try_from(max_active).map_err(|_| StorageError::Unreadable {
            column: "max_active",
            value: max_active.to_string(),
        })?,
        speed_limit: speed_limit
            .map(|limit| {
                u64::try_from(limit).map_err(|_| StorageError::Unreadable {
                    column: "speed_limit_bps",
                    value: limit.to_string(),
                })
            })
            .transpose()?,
        enabled: row.get::<_, i64>(5)? != 0,
        running: row.get::<_, i64>(6)? != 0,
        is_default: row.get::<_, i64>(7)? != 0,
    })
}

fn mapped(row: &Row<'_>) -> rusqlite::Result<Result<QueueRow, StorageError>> {
    Ok(read_row(row))
}

/// A limit on bytes a second as its column takes it: a whole number SQLite can hold.
fn limit_value(limit: Option<u64>) -> Result<Option<i64>, StorageError> {
    limit
        .map(|limit| {
            i64::try_from(limit).map_err(|_| StorageError::OutOfRange {
                column: "speed_limit_bps",
                value: limit,
            })
        })
        .transpose()
}

fn check_name(name: &str) -> Result<(), StorageError> {
    if name.len() > QUEUE_NAME_LIMIT {
        return Err(StorageError::TooLong {
            column: "name",
            limit: QUEUE_NAME_LIMIT,
            length: name.len(),
        });
    }
    Ok(())
}

/// Whether the error SQLite gave is that a name is there already.
fn is_a_taken_name(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.code == rusqlite::ErrorCode::ConstraintViolation
                && failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
    )
}

/// The number of the default queue, which is always there.
pub(crate) fn default_queue(connection: &Connection) -> Result<i64, StorageError> {
    connection
        .prepare_cached("SELECT id FROM queues WHERE is_default = 1")?
        .query_row([], |row| row.get(0))
        .optional()?
        .ok_or(StorageError::Unreadable {
            column: "is_default",
            value: "no queue is the default".to_owned(),
        })
}

/// The row of one queue. `None` if there is no such queue.
pub(crate) fn row(connection: &Connection, id: i64) -> Result<Option<QueueRow>, StorageError> {
    connection
        .prepare_cached(&format!("SELECT {COLUMNS} FROM queues WHERE id = ?1"))?
        .query_row(params![id], mapped)
        .optional()?
        .transpose()
}

/// The row of a queue that must be there.
pub(crate) fn must_exist(connection: &Connection, id: i64) -> Result<QueueRow, StorageError> {
    row(connection, id)?.ok_or(StorageError::NoSuchQueue(id))
}

/// Every queue: the default first, then in the order they were made.
pub(crate) fn list(connection: &Connection) -> Result<Vec<QueueRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM queues ORDER BY is_default DESC, id"
    ))?;
    let rows = statement.query_map([], mapped)?;
    let mut queues = Vec::new();
    for row in rows {
        queues.push(row??);
    }
    Ok(queues)
}

/// How many downloads each queue holds, by the number of the queue. A queue that holds none
/// is not in the answer. Counted in the index of the queues, as one moment of the record.
pub(crate) fn counts(connection: &Connection) -> Result<Vec<(i64, QueueCounts)>, StorageError> {
    let mut statement = connection.prepare_cached(
        "SELECT queue_id, status, count(*) FROM downloads GROUP BY queue_id, status ORDER BY queue_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut counted: Vec<(i64, QueueCounts)> = Vec::new();
    for row in rows {
        let (queue, status, count) = row?;
        let count = u64::try_from(count).unwrap_or(0);
        let state = DownloadState::ALL
            .iter()
            .copied()
            .find(|candidate| candidate.as_str() == status)
            .ok_or(StorageError::Unreadable {
                column: "status",
                value: status.clone(),
            })?;
        let entry = match counted.last_mut() {
            Some((id, counts)) if *id == queue => counts,
            _ => {
                counted.push((queue, QueueCounts::default()));
                &mut counted.last_mut().expect("just pushed").1
            }
        };
        entry.all += count;
        match state {
            DownloadState::Queued => entry.waiting += count,
            DownloadState::Connecting
            | DownloadState::Downloading
            | DownloadState::WaitingRetry
            | DownloadState::Verifying
            | DownloadState::Processing => entry.active += count,
            _ => {}
        }
    }
    Ok(counted)
}

/// Records a queue. A name that is there already refuses it.
pub(crate) fn add(connection: &mut Connection, new: &NewQueue) -> Result<QueueRow, StorageError> {
    check_name(&new.name)?;
    let speed_limit = limit_value(new.speed_limit)?;
    let transaction = connection.transaction()?;
    let written = transaction
        .prepare_cached(
            "INSERT INTO queues (name, priority, max_active, speed_limit_bps, enabled, running, is_default)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
        )?
        .execute(params![
            new.name,
            new.priority.as_str(),
            new.max_active,
            speed_limit,
            i64::from(new.enabled),
            i64::from(new.running),
        ]);
    if let Err(error) = written {
        if is_a_taken_name(&error) {
            return Err(StorageError::NameTaken {
                kind: "queue",
                name: new.name.clone(),
            });
        }
        return Err(error.into());
    }
    let id = transaction.last_insert_rowid();
    let row = must_exist(&transaction, id)?;
    transaction.commit()?;
    Ok(row)
}

/// Writes `patch` to the record of one queue. The default queue stays enabled: a patch that
/// would disable it is refused. Returns the row as the write left it; `None` for a number that
/// names no queue.
pub(crate) fn update(
    connection: &mut Connection,
    id: i64,
    patch: &QueuePatch,
) -> Result<Option<QueueRow>, StorageError> {
    if let Some(name) = &patch.name {
        check_name(name)?;
    }
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    if before.is_default && patch.enabled == Some(false) {
        return Err(StorageError::DefaultQueue);
    }
    let after = QueueRow {
        id,
        name: patch.name.clone().unwrap_or(before.name),
        priority: patch.priority.unwrap_or(before.priority),
        max_active: patch.max_active.unwrap_or(before.max_active),
        speed_limit: patch.speed_limit.unwrap_or(before.speed_limit),
        enabled: patch.enabled.unwrap_or(before.enabled),
        running: patch.running.unwrap_or(before.running),
        is_default: before.is_default,
    };
    let speed_limit = limit_value(after.speed_limit)?;
    let written = transaction
        .prepare_cached(
            "UPDATE queues SET name = ?2, priority = ?3, max_active = ?4, speed_limit_bps = ?5,
                               enabled = ?6, running = ?7
             WHERE id = ?1",
        )?
        .execute(params![
            id,
            after.name,
            after.priority.as_str(),
            after.max_active,
            speed_limit,
            i64::from(after.enabled),
            i64::from(after.running),
        ]);
    if let Err(error) = written {
        if is_a_taken_name(&error) {
            return Err(StorageError::NameTaken {
                kind: "queue",
                name: after.name,
            });
        }
        return Err(error.into());
    }
    transaction.commit()?;
    Ok(Some(after))
}

/// Takes a queue off the record. The downloads it holds go to the end of `move_to`, in the
/// order they had; without a queue to go to, a queue that holds downloads is refused, and so
/// is the default queue in any case. Returns the row as it was; `None` for a number that names
/// no queue.
pub(crate) fn remove(
    connection: &mut Connection,
    id: i64,
    move_to: Option<i64>,
) -> Result<Option<QueueRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    if before.is_default {
        return Err(StorageError::DefaultQueue);
    }
    let held: i64 = transaction
        .prepare_cached("SELECT count(*) FROM downloads WHERE queue_id = ?1")?
        .query_row(params![id], |row| row.get(0))?;
    if held > 0 {
        match move_to {
            Some(target) if target != id => {
                must_exist(&transaction, target)?;
                move_every_download(&transaction, id, target)?;
            }
            _ => {
                return Err(StorageError::QueueHoldsDownloads {
                    queue: id,
                    count: u64::try_from(held).unwrap_or(u64::MAX),
                });
            }
        }
    }
    transaction
        .prepare_cached("DELETE FROM queues WHERE id = ?1")?
        .execute(params![id])?;
    transaction.commit()?;
    Ok(Some(before))
}

/// The first free place of a queue: behind the last place it has, which is one seek in the
/// index of the queues, where the places of a queue stand in their order. 0 for a queue that
/// holds nothing.
pub(crate) fn first_free_place(connection: &Connection, queue: i64) -> Result<i64, StorageError> {
    Ok(connection
        .prepare_cached("SELECT coalesce(max(queue_position), -1) + 1 FROM downloads WHERE queue_id = ?1")?
        .query_row(params![queue], |row| row.get(0))?)
}

/// Moves every download of `from` to the end of `to`, in the order they had. The places of
/// `to` are dense, so the place behind its last is the first free place, and those of `from`
/// are dense too, so adding it keeps them so. The first free place of `to` is found once,
/// before the rows move.
fn move_every_download(transaction: &Transaction<'_>, from: i64, to: i64) -> Result<(), StorageError> {
    let first_free = first_free_place(transaction, to)?;
    transaction
        .prepare_cached(
            "UPDATE downloads SET queue_id = ?2, queue_position = queue_position + ?3 WHERE queue_id = ?1",
        )?
        .execute(params![from, to, first_free])?;
    Ok(())
}

/// Numbers the downloads of a queue again, dense from 0 and in the order they have, after some
/// of them went: one pass over the queue in the order of its index, and a write of the rows
/// behind the first gap only.
pub(crate) fn close_the_gaps(transaction: &Transaction<'_>, queue: i64) -> Result<(), StorageError> {
    transaction
        .prepare_cached(
            "WITH placed AS (
               SELECT id, row_number() OVER (ORDER BY queue_position, id) - 1 AS place
               FROM downloads WHERE queue_id = ?1
             )
             UPDATE downloads SET queue_position = placed.place
             FROM placed
             WHERE downloads.id = placed.id AND downloads.queue_position <> placed.place",
        )?
        .execute(params![queue])?;
    Ok(())
}
