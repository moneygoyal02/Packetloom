//! The schedules: when the queues of a schedule start and stop, and what a start holds in
//! force (docs/phase-6-plan.md, sections 4.3 and 4.7; docs/roadmap.md, D98 and D102). One row of
//! `schedules` each, and the queues it is for as rows of `schedule_queues`, which go with the
//! schedule and with the queue.
//!
//! A time is kept as the clock shows it, `HH:MM`, or `YYYY-MM-DDTHH:MM` for a schedule that
//! fires once; which instant that is, the service decides with the machine's zone when the
//! time comes. The recurrence is one word, `once` or `daily`, or `weekly:` with the days as
//! numbers, Monday 1 to Sunday 7, in that order. What the start does is two typed columns:
//! the limit it holds and the mode it holds.

use ipc_protocol::{OnComplete, Recurrence, ResourceMode, Weekday};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use crate::StorageError;

/// Everything that is recorded of a schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRow {
    pub id: i64,
    pub name: String,
    pub start: String,
    pub stop: Option<String>,
    pub recurrence: Recurrence,
    pub enabled: bool,
    /// The limit on bytes a second the start holds while the window lasts.
    pub start_speed_limit: Option<u64>,
    /// The mode the start holds while the window lasts.
    pub start_mode: Option<ResourceMode>,
    pub on_complete: OnComplete,
    /// Milliseconds since 1970, UTC. `None`: never.
    pub last_start_fired_at: Option<i64>,
    pub last_stop_fired_at: Option<i64>,
    /// The queues the schedule starts and stops, in the order of their numbers.
    pub queues: Vec<i64>,
}

/// A schedule that is about to be recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSchedule {
    pub name: String,
    pub start: String,
    pub stop: Option<String>,
    pub recurrence: Recurrence,
    pub enabled: bool,
    pub start_speed_limit: Option<u64>,
    pub start_mode: Option<ResourceMode>,
    pub on_complete: OnComplete,
    /// At least one queue, each of which must be there.
    pub queues: Vec<i64>,
}

/// Changes to the record of one schedule: what is named is written, the rest stays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SchedulePatch {
    pub name: Option<String>,
    pub start: Option<String>,
    /// `Some(None)` takes the stop away.
    pub stop: Option<Option<String>>,
    pub recurrence: Option<Recurrence>,
    pub enabled: Option<bool>,
    pub start_speed_limit: Option<Option<u64>>,
    pub start_mode: Option<Option<ResourceMode>>,
    pub on_complete: Option<OnComplete>,
    pub queues: Option<Vec<i64>>,
}

/// Which of a schedule's two moments fired, for the record of when it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fired {
    Start,
    Stop,
}

/// The limits in bytes of the columns that take text from outside, as the table has them.
pub const SCHEDULE_TEXT_LIMITS: &[(&str, usize)] = &[
    ("name", 256),
    ("start_time", 16),
    ("stop_time", 16),
    ("recurrence", 32),
];

const COLUMNS: &str = "id, name, start_time, stop_time, recurrence, enabled, start_speed_limit, start_mode, \
     on_complete, last_start_fired_at, last_stop_fired_at";

const WEEKDAYS: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

fn check_text(column: &'static str, value: &str) -> Result<(), StorageError> {
    let limit = SCHEDULE_TEXT_LIMITS
        .iter()
        .find(|(name, _)| *name == column)
        .map_or(usize::MAX, |(_, limit)| *limit);
    if value.len() > limit {
        return Err(StorageError::TooLong {
            column,
            limit,
            length: value.len(),
        });
    }
    Ok(())
}

/// The recurrence as its column holds it. The days of a weekly schedule are written as numbers
/// in the order of the week, each once.
pub(crate) fn recurrence_text(recurrence: &Recurrence) -> String {
    match recurrence {
        Recurrence::Once => "once".to_owned(),
        Recurrence::Daily => "daily".to_owned(),
        Recurrence::Weekly { days } => {
            let mut numbers: Vec<usize> = days
                .iter()
                .filter_map(|day| WEEKDAYS.iter().position(|candidate| candidate == day))
                .map(|position| position + 1)
                .collect();
            numbers.sort_unstable();
            numbers.dedup();
            let numbers: Vec<String> = numbers.iter().map(ToString::to_string).collect();
            format!("weekly:{}", numbers.join(","))
        }
    }
}

/// The recurrence read back from its column.
pub(crate) fn recurrence_of(text: &str) -> Result<Recurrence, StorageError> {
    let unreadable = || StorageError::Unreadable {
        column: "recurrence",
        value: text.to_owned(),
    };
    match text {
        "once" => Ok(Recurrence::Once),
        "daily" => Ok(Recurrence::Daily),
        weekly => {
            let numbers = weekly.strip_prefix("weekly:").ok_or_else(unreadable)?;
            let mut days = Vec::new();
            for number in numbers.split(',') {
                let number: usize = number.parse().map_err(|_| unreadable())?;
                let day = *WEEKDAYS.get(number.wrapping_sub(1)).ok_or_else(unreadable)?;
                days.push(day);
            }
            if days.is_empty() {
                return Err(unreadable());
            }
            Ok(Recurrence::Weekly { days })
        }
    }
}

fn word<T: Copy>(
    column: &'static str,
    value: &str,
    all: &[T],
    as_str: impl Fn(T) -> &'static str,
) -> Result<T, StorageError> {
    all.iter()
        .copied()
        .find(|candidate| as_str(*candidate) == value)
        .ok_or_else(|| StorageError::Unreadable {
            column,
            value: value.to_owned(),
        })
}

fn read_row(row: &Row<'_>) -> Result<ScheduleRow, StorageError> {
    let recurrence: String = row.get(4)?;
    let start_speed_limit: Option<i64> = row.get(6)?;
    let start_mode: Option<String> = row.get(7)?;
    let on_complete: String = row.get(8)?;
    Ok(ScheduleRow {
        id: row.get(0)?,
        name: row.get(1)?,
        start: row.get(2)?,
        stop: row.get(3)?,
        recurrence: recurrence_of(&recurrence)?,
        enabled: row.get::<_, i64>(5)? != 0,
        start_speed_limit: start_speed_limit
            .map(|limit| {
                u64::try_from(limit).map_err(|_| StorageError::Unreadable {
                    column: "start_speed_limit",
                    value: limit.to_string(),
                })
            })
            .transpose()?,
        start_mode: start_mode
            .map(|mode| word("start_mode", &mode, ResourceMode::ALL, ResourceMode::as_str))
            .transpose()?,
        on_complete: word("on_complete", &on_complete, OnComplete::ALL, OnComplete::as_str)?,
        last_start_fired_at: row.get(9)?,
        last_stop_fired_at: row.get(10)?,
        queues: Vec::new(),
    })
}

fn mapped(row: &Row<'_>) -> rusqlite::Result<Result<ScheduleRow, StorageError>> {
    Ok(read_row(row))
}

/// The queues of a schedule, in the order of their numbers.
fn queues_of(connection: &Connection, schedule: i64) -> Result<Vec<i64>, StorageError> {
    let mut statement = connection
        .prepare_cached("SELECT queue_id FROM schedule_queues WHERE schedule_id = ?1 ORDER BY queue_id")?;
    let rows = statement.query_map(params![schedule], |row| row.get(0))?;
    let mut queues = Vec::new();
    for row in rows {
        queues.push(row?);
    }
    Ok(queues)
}

/// Writes the queues of a schedule in place of those it had. Each must be there.
fn write_queues(transaction: &Transaction<'_>, schedule: i64, queues: &[i64]) -> Result<(), StorageError> {
    transaction
        .prepare_cached("DELETE FROM schedule_queues WHERE schedule_id = ?1")?
        .execute(params![schedule])?;
    let mut insert = transaction
        .prepare_cached("INSERT OR IGNORE INTO schedule_queues (schedule_id, queue_id) VALUES (?1, ?2)")?;
    for queue in queues {
        crate::queues::must_exist(transaction, *queue)?;
        insert.execute(params![schedule, queue])?;
    }
    Ok(())
}

/// The row of one schedule, with its queues. `None` if there is no such schedule.
pub(crate) fn row(connection: &Connection, id: i64) -> Result<Option<ScheduleRow>, StorageError> {
    let found = connection
        .prepare_cached(&format!("SELECT {COLUMNS} FROM schedules WHERE id = ?1"))?
        .query_row(params![id], mapped)
        .optional()?
        .transpose()?;
    match found {
        Some(mut schedule) => {
            schedule.queues = queues_of(connection, id)?;
            Ok(Some(schedule))
        }
        None => Ok(None),
    }
}

/// Every schedule, in the order they were made, each with its queues.
pub(crate) fn list(connection: &Connection) -> Result<Vec<ScheduleRow>, StorageError> {
    let mut statement = connection.prepare_cached(&format!("SELECT {COLUMNS} FROM schedules ORDER BY id"))?;
    let rows = statement.query_map([], mapped)?;
    let mut schedules = Vec::new();
    for row in rows {
        let mut schedule: ScheduleRow = row??;
        schedule.queues = queues_of(connection, schedule.id)?;
        schedules.push(schedule);
    }
    Ok(schedules)
}

/// A limit on bytes a second as its column takes it: a whole number SQLite can hold.
fn limit_value(limit: Option<u64>) -> Result<Option<i64>, StorageError> {
    limit
        .map(|limit| {
            i64::try_from(limit).map_err(|_| StorageError::OutOfRange {
                column: "start_speed_limit",
                value: limit,
            })
        })
        .transpose()
}

fn check_texts(name: &str, start: &str, stop: Option<&str>, recurrence: &str) -> Result<(), StorageError> {
    check_text("name", name)?;
    check_text("start_time", start)?;
    if let Some(stop) = stop {
        check_text("stop_time", stop)?;
    }
    check_text("recurrence", recurrence)
}

/// Records a schedule with its queues, in one transaction: a queue that is not there refuses
/// the whole.
pub(crate) fn add(connection: &mut Connection, new: &NewSchedule) -> Result<ScheduleRow, StorageError> {
    let recurrence = recurrence_text(&new.recurrence);
    check_texts(&new.name, &new.start, new.stop.as_deref(), &recurrence)?;
    let transaction = connection.transaction()?;
    transaction
        .prepare_cached(
            "INSERT INTO schedules (name, start_time, stop_time, recurrence, enabled, start_speed_limit,
                                    start_mode, on_complete)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            new.name,
            new.start,
            new.stop,
            recurrence,
            i64::from(new.enabled),
            limit_value(new.start_speed_limit)?,
            new.start_mode.map(ResourceMode::as_str),
            new.on_complete.as_str(),
        ])?;
    let id = transaction.last_insert_rowid();
    write_queues(&transaction, id, &new.queues)?;
    let written = row(&transaction, id)?.ok_or(StorageError::NoSuchSchedule(id))?;
    transaction.commit()?;
    Ok(written)
}

/// Writes `patch` to the record of one schedule. Returns the row as the write left it; `None`
/// for a number that names no schedule.
pub(crate) fn update(
    connection: &mut Connection,
    id: i64,
    patch: &SchedulePatch,
) -> Result<Option<ScheduleRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    let after = ScheduleRow {
        id,
        name: patch.name.clone().unwrap_or(before.name),
        start: patch.start.clone().unwrap_or(before.start),
        stop: patch.stop.clone().unwrap_or(before.stop),
        recurrence: patch.recurrence.clone().unwrap_or(before.recurrence),
        enabled: patch.enabled.unwrap_or(before.enabled),
        start_speed_limit: patch.start_speed_limit.unwrap_or(before.start_speed_limit),
        start_mode: patch.start_mode.unwrap_or(before.start_mode),
        on_complete: patch.on_complete.unwrap_or(before.on_complete),
        last_start_fired_at: before.last_start_fired_at,
        last_stop_fired_at: before.last_stop_fired_at,
        queues: patch.queues.clone().unwrap_or(before.queues),
    };
    let recurrence = recurrence_text(&after.recurrence);
    check_texts(&after.name, &after.start, after.stop.as_deref(), &recurrence)?;
    transaction
        .prepare_cached(
            "UPDATE schedules SET name = ?2, start_time = ?3, stop_time = ?4, recurrence = ?5, enabled = ?6,
                                  start_speed_limit = ?7, start_mode = ?8, on_complete = ?9
             WHERE id = ?1",
        )?
        .execute(params![
            id,
            after.name,
            after.start,
            after.stop,
            recurrence,
            i64::from(after.enabled),
            limit_value(after.start_speed_limit)?,
            after.start_mode.map(ResourceMode::as_str),
            after.on_complete.as_str(),
        ])?;
    if patch.queues.is_some() {
        write_queues(&transaction, id, &after.queues)?;
    }
    let written = row(&transaction, id)?.ok_or(StorageError::NoSuchSchedule(id))?;
    transaction.commit()?;
    Ok(Some(written))
}

/// Writes down when a schedule's start or stop fired. Returns whether the schedule was there.
pub(crate) fn fired(connection: &Connection, id: i64, what: Fired, at: i64) -> Result<bool, StorageError> {
    let statement = match what {
        Fired::Start => "UPDATE schedules SET last_start_fired_at = ?2 WHERE id = ?1",
        Fired::Stop => "UPDATE schedules SET last_stop_fired_at = ?2 WHERE id = ?1",
    };
    let changed = connection.prepare_cached(statement)?.execute(params![id, at])?;
    Ok(changed > 0)
}

/// Takes a schedule off the record, with its queues. Returns the row as it was; `None` for a
/// number that names no schedule.
pub(crate) fn remove(connection: &mut Connection, id: i64) -> Result<Option<ScheduleRow>, StorageError> {
    let transaction = connection.transaction()?;
    let Some(before) = row(&transaction, id)? else {
        return Ok(None);
    };
    transaction
        .prepare_cached("DELETE FROM schedules WHERE id = ?1")?
        .execute(params![id])?;
    transaction.commit()?;
    Ok(Some(before))
}
