//! The schedules in the download service (docs/phase-6-plan.md, section 4.3; docs/api.md,
//! section 1.15): the four methods, the timer that fires them, what a firing does, and what the
//! schedules hold in force. When a schedule is due is the judgement of [`crate::schedules`],
//! which reads the clock; here is what the judgement leads to.
//!
//! **A start** starts the queues of the schedule, as `queues.start` starts them, and its
//! actions are held in force from then on ([`Service::refresh_holds`]). **A stop** stops them,
//! as `queues.stop` does, and the hold goes. **A window ends with nothing left** for its queues
//! when none of their downloads waits or has a place: a window without a stop ends that way,
//! and one with a stop is judged at its stop. Then the schedule's `on_complete` happens, which
//! is the shell's to do for `quit_app`: the service says it with `schedule.fired`, with a line
//! in the log that counts the downloads at work in other queues, which the quit ends in order.
//! A schedule that fires once is disabled when its window has ended, or when its one
//! occurrence passed unfired.
//!
//! **The holds are read from the record** whenever something of the schedules changes: every
//! enabled schedule whose window is open holds, in the order the starts fired. So a start of
//! the engine inside a window, a schedule disabled or changed in the middle of one, and a
//! queue removed from under one are all the same case, and nothing of a hold is written into
//! the settings (section 4.10 of the plan).

use std::collections::HashMap;
use std::sync::Arc;

use ipc_protocol::{
    CreateScheduleParams, ErrorBody, ErrorCode, Event, FiredWhat, IdParams, Nothing, OnComplete, Recurrence,
    Schedule, ScheduleClear, ScheduleFired, SchedulesResult, StartActions, UpdateScheduleParams,
    check_window,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use storage::{Fired as Moment, NewSchedule, SchedulePatch, ScheduleRow, StorageError};

use super::{Service, encode, number, unsigned};
use crate::schedules::{self, Due, Fired, Holds, Judgement, Occurrence, Times, Wall};

/// The schedules as the service holds them: the record, read at the start and kept with every
/// write, and the timer towards the next moment of interest.
pub(super) struct Schedules {
    rows: Vec<ScheduleRow>,
    /// The occurrences found skipped, by schedule: the start of each, so that each is logged
    /// once.
    skipped: HashMap<i64, i64>,
    /// When each schedule was made or had its times changed in this run, by schedule: an
    /// occurrence whose window had ended by then is not the schedule's (`crate::schedules::Fired`).
    written: HashMap<i64, Timestamp>,
    /// Schedules whose firing the record would not take, and until when each is left alone:
    /// one slice, so that a record that refuses is not asked again and again.
    muted: HashMap<i64, Timestamp>,
    /// When the timer wakes next. `None` while no schedule is enabled: there is no timer.
    wake_at: Option<Timestamp>,
    wall: Arc<dyn Wall>,
}

impl Schedules {
    pub(super) fn new(wall: Arc<dyn Wall>) -> Self {
        Self {
            rows: Vec::new(),
            skipped: HashMap::new(),
            written: HashMap::new(),
            muted: HashMap::new(),
            wake_at: None,
            wall,
        }
    }

    pub(super) fn now(&self) -> Timestamp {
        self.wall.now()
    }

    /// The day as the clock on the wall shows it, `YYYY-MM-DD`.
    pub(super) fn today(&self) -> String {
        self.wall.today()
    }

    fn zone(&self) -> TimeZone {
        self.wall.zone()
    }

    /// How long the timer sleeps before the schedules are judged again, where a schedule is
    /// enabled: towards the next moment of interest, and at most one slice.
    pub(super) fn sleep_for(&self) -> Option<std::time::Duration> {
        self.wake_at.map(|wake_at| schedules::slice(self.now(), wake_at))
    }

    fn row(&self, id: i64) -> Option<&ScheduleRow> {
        self.rows.iter().find(|row| row.id == id)
    }

    /// Takes a row as a write left it, in the place of the row it had.
    fn take(&mut self, row: ScheduleRow) {
        match self.rows.iter_mut().find(|had| had.id == row.id) {
            Some(had) => *had = row,
            None => self.rows.push(row),
        }
    }

    /// Takes a row as a write of the user's left it, made or changed at `now`: what came
    /// before `now` of its times is nobody's.
    fn take_as_written(&mut self, row: ScheduleRow, now: Timestamp) {
        self.written.insert(row.id, now);
        self.skipped.remove(&row.id);
        self.take(row);
    }

    fn remove(&mut self, id: i64) -> Option<ScheduleRow> {
        self.skipped.remove(&id);
        self.written.remove(&id);
        self.muted.remove(&id);
        let index = self.rows.iter().position(|row| row.id == id)?;
        Some(self.rows.remove(index))
    }

    /// The judgement of one row at `now`: `None` for a row that is disabled, or whose times
    /// cannot be read.
    fn judge(&self, row: &ScheduleRow, zone: &TimeZone, now: Timestamp) -> Option<Judgement> {
        if !row.enabled || self.muted.get(&row.id).is_some_and(|until| now < *until) {
            return None;
        }
        let times = Times::of(&row.start, row.stop.as_deref(), &row.recurrence)?;
        let fired = Fired {
            start: row.last_start_fired_at,
            stop: row.last_stop_fired_at,
            written: self.written.get(&row.id).map(|written| written.as_millisecond()),
        };
        Some(schedules::judge(&times, fired, zone, now))
    }

    /// The starts found skipped so far, by schedule, for the tests.
    #[cfg(test)]
    pub(super) fn skipped_starts(&self) -> Vec<(i64, i64)> {
        let mut skipped: Vec<(i64, i64)> = self.skipped.iter().map(|(id, start)| (*id, *start)).collect();
        skipped.sort_unstable();
        skipped
    }
}

/// The patch of a request, with what it takes away.
fn patch_of(params: &UpdateScheduleParams) -> SchedulePatch {
    let on_start = params.on_start;
    SchedulePatch {
        name: params.name.clone(),
        start: params.start.clone(),
        stop: if params.clears(ScheduleClear::Stop) {
            Some(None)
        } else {
            params.stop.clone().map(Some)
        },
        recurrence: params.recurrence.clone(),
        enabled: params.enabled,
        // `on_start` replaces what the start holds as a whole; a clear takes one thing away.
        start_speed_limit: if params.clears(ScheduleClear::SpeedLimit) {
            Some(None)
        } else {
            on_start.map(|actions| actions.speed_limit)
        },
        start_mode: if params.clears(ScheduleClear::Mode) {
            Some(None)
        } else {
            on_start.map(|actions| actions.mode)
        },
        on_complete: params.on_complete,
        queues: params
            .queues
            .as_ref()
            .map(|queues| queues.iter().copied().map(number).collect()),
    }
}

fn no_such_schedule(id: u64) -> ErrorBody {
    ErrorBody::new(ErrorCode::NotFound, format!("there is no schedule {id}"))
}

/// What a window ends with for a schedule that fires once: the words of its disabling.
const FIRED_FOR_GOOD: &str = "it fires once, and has";

impl Service {
    /// What the record refuses of a request for a schedule, as the client is told it.
    fn refusal_of_a_schedule(&self, operation: &str, error: StorageError) -> ErrorBody {
        match error {
            StorageError::NoSuchQueue(id) => {
                ErrorBody::new(ErrorCode::NotFound, format!("there is no queue {}", unsigned(id)))
            }
            StorageError::NoSuchSchedule(id) => no_such_schedule(unsigned(id)),
            StorageError::TooLong {
                column,
                limit,
                length,
            } => ErrorBody::bad_request(format!(
                "{column} is {length} bytes long as it is stored; the limit is {limit}"
            )),
            error => self.faults.internal(operation, &error),
        }
    }

    /// Reads the schedules at a start. What is due of them is judged when the places have
    /// been given, with everything else of the start.
    pub(super) async fn read_the_schedules(&mut self) -> Result<(), ErrorBody> {
        let rows = self
            .database
            .list_schedules()
            .await
            .map_err(|error| self.faults.internal("reading the schedules", &error))?;
        self.schedules.rows = rows;
        Ok(())
    }

    /// A schedule as a client is told it: with the next moments of its start and its stop, as
    /// the clock and the zone of this moment have them.
    fn schedule_said(&self, row: &ScheduleRow, zone: &TimeZone, now: Timestamp) -> Schedule {
        let judged = self.schedules.judge(row, zone, now);
        let moment = |timestamp: Timestamp| u64::try_from(timestamp.as_millisecond()).unwrap_or(0);
        Schedule {
            id: unsigned(row.id),
            name: row.name.clone(),
            start: row.start.clone(),
            stop: row.stop.clone(),
            recurrence: row.recurrence.clone(),
            queues: row.queues.iter().map(|queue| unsigned(*queue)).collect(),
            on_start: StartActions {
                speed_limit: row.start_speed_limit,
                mode: row.start_mode,
            },
            on_complete: row.on_complete,
            enabled: row.enabled,
            next_start: judged.and_then(|judged| judged.next_start).map(moment),
            next_stop: judged.and_then(|judged| judged.next_stop).map(moment),
            last_start_fired_at: row.last_start_fired_at.map(unsigned),
            last_stop_fired_at: row.last_stop_fired_at.map(unsigned),
        }
    }

    /// `schedules.list`: every schedule, in the order they were made.
    pub(super) fn schedules_list(&self) -> Result<Value, ErrorBody> {
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        encode(SchedulesResult {
            schedules: self
                .schedules
                .rows
                .iter()
                .map(|row| self.schedule_said(row, &zone, now))
                .collect(),
        })
    }

    /// What this build does not serve of a schedule: the two system actions of D98, until the
    /// installer of Phase 12 brings them.
    fn check_on_complete(on_complete: Option<OnComplete>) -> Result<(), ErrorBody> {
        match on_complete {
            Some(word @ (OnComplete::Sleep | OnComplete::Shutdown)) => Err(ErrorBody::new(
                ErrorCode::Unsupported,
                format!("this engine build does not serve on_complete {word}: it serves none and quit_app"),
            )),
            _ => Ok(()),
        }
    }

    /// A schedule that fires once names a moment that has not passed: one that has could
    /// never fire.
    fn check_the_moment(
        &self,
        start: &str,
        stop: Option<&str>,
        recurrence: &Recurrence,
    ) -> Result<(), ErrorBody> {
        let Some(times) = Times::of(start, stop, recurrence) else {
            return Err(ErrorBody::bad_request(
                "start and stop must be in the form of the recurrence",
            ));
        };
        if matches!(recurrence, Recurrence::Once) {
            let (passed, _) = times.around(&self.schedules.zone(), self.schedules.now());
            if passed.is_some() {
                return Err(ErrorBody::bad_request(
                    "start has passed: a schedule that fires once names a moment to come",
                ));
            }
        }
        Ok(())
    }

    /// `schedules.create`: a schedule as the request says it, enabled unless it says not.
    /// What is due of it is judged at once: a start inside its window fires now.
    pub(super) async fn schedules_create(
        &mut self,
        params: CreateScheduleParams,
    ) -> Result<Value, ErrorBody> {
        Self::check_on_complete(params.on_complete)?;
        self.check_the_moment(&params.start, params.stop.as_deref(), &params.recurrence)?;
        for queue in &params.queues {
            if self.queues.row(number(*queue)).is_none() {
                return Err(ErrorBody::new(
                    ErrorCode::NotFound,
                    format!("there is no queue {queue}"),
                ));
            }
        }
        let actions = params.on_start.unwrap_or_default();
        let new = NewSchedule {
            name: params.name,
            start: params.start,
            stop: params.stop,
            recurrence: params.recurrence,
            enabled: params.enabled.unwrap_or(true),
            start_speed_limit: actions.speed_limit,
            start_mode: actions.mode,
            on_complete: params.on_complete.unwrap_or_default(),
            queues: params.queues.into_iter().map(number).collect(),
        };
        let row = self
            .database
            .add_schedule(new)
            .await
            .map_err(|error| self.refusal_of_a_schedule("schedules.create", error))?;
        let id = row.id;
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        // Taken as written now, and then said: the judgement behind what is said knows that
        // nothing of its times before now is its.
        self.schedules.take_as_written(row.clone(), now);
        let said = self.schedule_said(&row, &zone, now);
        self.publish(Event::ScheduleAdded(said));
        self.schedules_due().await;
        self.answer_with_the_schedule(id)
    }

    /// The schedule as it is now, after what its request led to.
    fn answer_with_the_schedule(&self, id: i64) -> Result<Value, ErrorBody> {
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let row = self
            .schedules
            .row(id)
            .ok_or_else(|| no_such_schedule(unsigned(id)))?;
        encode(self.schedule_said(row, &zone, now))
    }

    /// `schedules.update`: what is to change of one schedule. A time is held against the other
    /// on record, and the moment of a schedule that fires once against the clock. What is due
    /// after the change is judged at once; a hold the change takes away goes at once.
    pub(super) async fn schedules_update(
        &mut self,
        params: UpdateScheduleParams,
    ) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        let Some(before) = self.schedules.row(id).cloned() else {
            return Err(no_such_schedule(params.id));
        };
        if params.is_empty() {
            return self.answer_with_the_schedule(id);
        }
        Self::check_on_complete(params.on_complete)?;
        let patch = patch_of(&params);
        // The schedule as the request would leave it, held to the rules of a whole one.
        let start = patch.start.clone().unwrap_or_else(|| before.start.clone());
        let stop = match &patch.stop {
            Some(stop) => stop.clone(),
            None => before.stop.clone(),
        };
        let recurrence = patch
            .recurrence
            .clone()
            .unwrap_or_else(|| before.recurrence.clone());
        if let Some(stop) = &stop {
            check_window(&start, stop)?;
        }
        self.check_the_moment(&start, stop.as_deref(), &recurrence)?;
        if let Some(queues) = &patch.queues {
            for queue in queues {
                if self.queues.row(*queue).is_none() {
                    return Err(ErrorBody::new(
                        ErrorCode::NotFound,
                        format!("there is no queue {}", unsigned(*queue)),
                    ));
                }
            }
        }
        let row = self
            .database
            .update_schedule(id, patch)
            .await
            .map_err(|error| self.refusal_of_a_schedule("schedules.update", error))?
            .ok_or_else(|| no_such_schedule(params.id))?;
        // Written by the user now: what passed of its times before this moment is nobody's.
        self.schedules.take_as_written(row.clone(), self.schedules.now());
        self.took_the_record_of_a_schedule(row).await;
        self.answer_with_the_schedule(id)
    }

    /// Takes the record of a schedule as a write left it: the subscribers hear of it, and what
    /// is due is judged.
    async fn took_the_record_of_a_schedule(&mut self, row: ScheduleRow) {
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let said = self.schedule_said(&row, &zone, now);
        self.schedules.take(row);
        self.publish(Event::ScheduleUpdated(said));
        self.schedules_due().await;
    }

    /// `schedules.delete`: the schedule goes, with the hold of its open window, if any.
    pub(super) async fn schedules_delete(&mut self, params: IdParams) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        let removed = self
            .database
            .remove_schedule(id)
            .await
            .map_err(|error| self.refusal_of_a_schedule("schedules.delete", error))?
            .ok_or_else(|| no_such_schedule(params.id))?;
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let said = self.schedule_said(&removed, &zone, now);
        self.schedules.remove(id);
        self.publish(Event::ScheduleRemoved(said));
        self.schedules_due().await;
        encode(Nothing {})
    }

    /// A queue was removed: the schedules that named it name it no more, and one that named
    /// only it is disabled, and says so (docs/phase-6-plan.md, section 4.10).
    pub(super) async fn schedules_lost_a_queue(&mut self, queue: i64) {
        let named_it: Vec<i64> = self
            .schedules
            .rows
            .iter()
            .filter(|row| row.queues.contains(&queue))
            .map(|row| row.id)
            .collect();
        for id in named_it {
            let left: Vec<i64> = self
                .schedules
                .row(id)
                .map(|row| {
                    row.queues
                        .iter()
                        .copied()
                        .filter(|named| *named != queue)
                        .collect()
                })
                .unwrap_or_default();
            let disable = left.is_empty() && self.schedules.row(id).is_some_and(|row| row.enabled);
            if disable {
                tracing::warn!(
                    schedule = id,
                    queue,
                    "the one queue of a schedule was removed; the schedule is disabled"
                );
            }
            // The record has lost the queue already, with the queue; the schedule is read
            // back as it is, and disabled where it has no queue left.
            let patch = SchedulePatch {
                enabled: disable.then_some(false),
                ..SchedulePatch::default()
            };
            match self.database.update_schedule(id, patch).await {
                Ok(Some(row)) => self.took_the_record_of_a_schedule(row).await,
                Ok(None) => {
                    self.schedules.remove(id);
                }
                Err(error) => {
                    let _ = self
                        .faults
                        .internal("reading a schedule back after its queue was removed", &error);
                }
            }
        }
    }

    /// Judges every enabled schedule against the clock, fires what is due, puts the holds in
    /// force as the record has them, and sets the timer towards the next moment of interest.
    /// Called whenever something of the schedules changes, and when a slice of the timer ends.
    pub(super) async fn schedules_due(&mut self) {
        // A service that could not sort the records of the run before starts nothing.
        if self.broken.is_some() {
            self.schedules.wake_at = None;
            return;
        }
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let rows = self.schedules.rows.clone();
        for row in rows {
            let Some(judged) = self.schedules.judge(&row, &zone, now) else {
                continue;
            };
            match judged.due {
                Some(Due::Start(occurrence)) => self.fire_start(&row, occurrence, now).await,
                Some(Due::Stop(occurrence)) => self.fire_stop(&row, occurrence, now).await,
                None => {}
            }
            if let Some(skipped) = judged.skipped {
                self.note_a_skipped_start(&row, skipped, &zone).await;
            }
        }
        self.refresh_holds().await;
        self.watch_the_windows(now).await;
        self.set_the_timer(&zone, now);
    }

    /// The timer towards the earliest moment of interest of any enabled schedule, or none.
    fn set_the_timer(&mut self, zone: &TimeZone, now: Timestamp) {
        let rows = &self.schedules.rows;
        let wake_at = rows
            .iter()
            .filter_map(|row| self.schedules.judge(row, zone, now))
            .filter_map(|judged| judged.wake_at())
            .min();
        self.schedules.wake_at = wake_at;
    }

    /// The start of a schedule fires: its queues run, its actions are held, and the record says
    /// when. Everybody who follows the queues hears of it.
    async fn fire_start(&mut self, row: &ScheduleRow, occurrence: Occurrence, now: Timestamp) {
        if !self.record_a_firing(row.id, Moment::Start, now).await {
            return;
        }
        let late = now.duration_since(occurrence.start);
        tracing::info!(
            schedule = row.id,
            name = %row.name,
            queues = ?row.queues,
            late_seconds = late.as_secs(),
            "a schedule started"
        );
        let mut changed = Vec::new();
        for queue in &row.queues {
            match self.set_running(*queue, true).await {
                Ok(true) => changed.push(*queue),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(schedule = row.id, queue, reason = %error.message, "a schedule could not start a queue");
                }
            }
        }
        self.queues_changed_their_word(&changed).await;
        self.refresh_holds().await;
        self.publish(Event::ScheduleFired(ScheduleFired {
            id: unsigned(row.id),
            what: FiredWhat::Start,
            in_force: self.holds.in_force(),
            on_complete: None,
        }));
    }

    /// The stop of a schedule fires: its queues are idle, its hold goes, and the record says
    /// when. Where its queues have nothing left, the window ended with nothing left, and what
    /// the schedule does then follows.
    async fn fire_stop(&mut self, row: &ScheduleRow, occurrence: Occurrence, now: Timestamp) {
        if !self.record_a_firing(row.id, Moment::Stop, now).await {
            return;
        }
        let late = occurrence
            .stop
            .map_or(0, |stop| now.duration_since(stop).as_secs());
        tracing::info!(
            schedule = row.id,
            name = %row.name,
            queues = ?row.queues,
            late_seconds = late,
            "a schedule stopped"
        );
        let mut changed = Vec::new();
        for queue in &row.queues {
            match self.set_running(*queue, false).await {
                Ok(true) => changed.push(*queue),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(schedule = row.id, queue, reason = %error.message, "a schedule could not stop a queue");
                }
            }
        }
        self.queues_changed_their_word(&changed).await;
        self.refresh_holds().await;
        self.publish(Event::ScheduleFired(ScheduleFired {
            id: unsigned(row.id),
            what: FiredWhat::Stop,
            in_force: self.holds.in_force(),
            on_complete: None,
        }));
        if row
            .queues
            .iter()
            .all(|queue| self.queues.has_nothing_left(*queue))
        {
            self.say_completed(row).await;
        }
        self.disable_what_fired_for_good(row.id).await;
    }

    /// A window without a stop ended: its queues have nothing left to do. The record says when,
    /// as the stop's firing; the hold goes; and what the schedule does then follows.
    async fn fire_completed(&mut self, row: &ScheduleRow, now: Timestamp) {
        if !self.record_a_firing(row.id, Moment::Stop, now).await {
            return;
        }
        tracing::info!(
            schedule = row.id,
            name = %row.name,
            queues = ?row.queues,
            "a schedule's window ended: its queues have nothing left to do"
        );
        self.refresh_holds().await;
        self.say_completed(row).await;
        self.disable_what_fired_for_good(row.id).await;
    }

    /// Says that a window ended with nothing left, and what the schedule does then. For
    /// `quit_app` that is the shell's to do, and the log counts what the quit ends: the
    /// downloads at work in other queues, which are ended in order and go on at the next start.
    async fn say_completed(&mut self, row: &ScheduleRow) {
        if row.on_complete == OnComplete::QuitApp {
            let elsewhere = self
                .active
                .values()
                .filter(|active| !row.queues.contains(&active.queue))
                .count();
            tracing::info!(
                schedule = row.id,
                name = %row.name,
                at_work_in_other_queues = elsewhere,
                "the schedule says the program quits: the shell quits as `--quit` does, and ends what is at work in order"
            );
        }
        self.publish(Event::ScheduleFired(ScheduleFired {
            id: unsigned(row.id),
            what: FiredWhat::Completed,
            in_force: self.holds.in_force(),
            on_complete: Some(row.on_complete),
        }));
    }

    /// Writes down that a moment of a schedule fired, and takes the row as the write left it.
    /// Returns whether it was written: a firing that cannot be written is not acted on, so
    /// that it is not acted on again at the next slice.
    async fn record_a_firing(&mut self, id: i64, what: Moment, now: Timestamp) -> bool {
        let at = now.as_millisecond();
        match self.database.schedule_fired(id, what, at).await {
            Ok(true) => {
                if let Some(row) = self.schedules.rows.iter_mut().find(|row| row.id == id) {
                    match what {
                        Moment::Start => row.last_start_fired_at = Some(at),
                        Moment::Stop => row.last_stop_fired_at = Some(at),
                    }
                }
                true
            }
            Ok(false) => {
                self.schedules.remove(id);
                false
            }
            Err(error) => {
                let _ = self.faults.internal("recording that a schedule fired", &error);
                // Judged again at the next slice, and not before: the record did not take it.
                let until = now.saturating_add(schedules::SLICE).unwrap_or(now);
                self.schedules.muted.insert(id, until);
                false
            }
        }
    }

    /// A schedule that fires once has fired, or was skipped: it is disabled, and says so.
    async fn disable_what_fired_for_good(&mut self, id: i64) {
        let Some(row) = self.schedules.row(id) else {
            return;
        };
        if !matches!(row.recurrence, Recurrence::Once) || !row.enabled {
            return;
        }
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let done = self
            .schedules
            .judge(row, &zone, now)
            .is_some_and(|judged| schedules::is_done_for_good(&row.recurrence, &judged));
        if !done {
            return;
        }
        tracing::info!(schedule = id, "a schedule is disabled: {FIRED_FOR_GOOD}");
        let patch = SchedulePatch {
            enabled: Some(false),
            ..SchedulePatch::default()
        };
        match self.database.update_schedule(id, patch).await {
            Ok(Some(row)) => {
                let said = self.schedule_said(&row, &zone, now);
                self.schedules.take(row);
                self.publish(Event::ScheduleUpdated(said));
            }
            Ok(None) => {
                self.schedules.remove(id);
            }
            Err(error) => {
                let _ = self
                    .faults
                    .internal("disabling a schedule that fired for good", &error);
            }
        }
    }

    /// A start whose window passed unfired is skipped, with a line in the log, once for the
    /// occurrence; a schedule that fires once is disabled by it.
    async fn note_a_skipped_start(&mut self, row: &ScheduleRow, skipped: Occurrence, zone: &TimeZone) {
        let start = skipped.start.as_millisecond();
        if self.schedules.skipped.get(&row.id) == Some(&start) {
            return;
        }
        self.schedules.skipped.insert(row.id, start);
        let shown = zone.to_datetime(skipped.start);
        tracing::warn!(
            schedule = row.id,
            name = %row.name,
            start = %shown,
            "a schedule's window passed while the engine was not running: this start is skipped"
        );
        self.disable_what_fired_for_good(row.id).await;
    }

    /// The holds as the record has them: every enabled schedule whose window is open, in the
    /// order the starts fired. Where that is another hold than the one in force, it is put in
    /// force, and the subscribers of the settings hear what holds now.
    pub(super) async fn refresh_holds(&mut self) {
        let zone = self.schedules.zone();
        let now = self.schedules.now();
        let mut open: Vec<(i64, i64, StartActions)> = self
            .schedules
            .rows
            .iter()
            .filter_map(|row| {
                let judged = self.schedules.judge(row, &zone, now)?;
                judged.open?;
                Some((
                    row.last_start_fired_at.unwrap_or(0),
                    row.id,
                    StartActions {
                        speed_limit: row.start_speed_limit,
                        mode: row.start_mode,
                    },
                ))
            })
            .collect();
        open.sort_unstable_by_key(|(fired_at, id, _)| (*fired_at, *id));
        let holds = Holds::of(open.into_iter().map(|(_, id, actions)| (unsigned(id), actions)));
        if holds == self.holds {
            return;
        }
        self.holds = holds;
        self.put_in_force();
        // Where the settings cannot be read, the reference is in the log, and whoever asks for
        // the settings is told what holds.
        if let Ok(settings) = self.settings_now().await {
            self.publish(Event::SettingsChanged(settings));
        }
    }

    /// The windows without a stop that are open: where the queues of one have nothing left to
    /// do, the window ends.
    pub(super) async fn watch_the_windows(&mut self, now: Timestamp) {
        let zone = self.schedules.zone();
        let ended: Vec<ScheduleRow> = self
            .schedules
            .rows
            .iter()
            .filter(|row| row.stop.is_none())
            .filter(|row| {
                self.schedules
                    .judge(row, &zone, now)
                    .is_some_and(|judged| judged.open.is_some())
            })
            .filter(|row| {
                row.queues
                    .iter()
                    .all(|queue| self.queues.has_nothing_left(*queue))
            })
            .cloned()
            .collect();
        let anything_ended = !ended.is_empty();
        for row in ended {
            self.fire_completed(&row, now).await;
        }
        if anything_ended {
            self.refresh_holds().await;
        }
    }

    /// Whether any window without a stop is open: the queues are watched for its end.
    pub(super) fn watches_a_window(&self) -> bool {
        self.schedules
            .rows
            .iter()
            .any(|row| row.enabled && row.stop.is_none() && row.last_start_fired_at.is_some())
    }
}
