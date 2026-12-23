//! The commands of the queues: `queues.list`, `.create`, `.update`, `.delete`, `.reorder`,
//! `.start` and `.stop` (docs/phase-6-plan.md, sections 4.2 and 4.7; docs/api.md, section
//! 1.12), served since subphase 6B.
//!
//! A queue is written on record first, and the service's own copy follows what was written
//! ([`super::queues::Queues`]). What became of the queue is told as `queue.added`,
//! `queue.updated` or `queue.removed`, with the queue as `queues.list` gives it; a download
//! whose queue or place changed is told of as every write to its record is, from the record.
//! A write that changes the places of more downloads than are read back with it
//! (`storage::ROWS_READ_BACK`) is followed by `queue.updated` for the queue, so that whoever
//! shows the queue knows to read it again.

use std::sync::Arc;

use ipc_protocol::{
    CreateQueueParams, DeleteQueueParams, ErrorBody, ErrorCode, Event, IdsResult, Nothing, Priority, Queue,
    QueueClear, QueueCounts, QueuesResult, RefusedId, ReorderQueueParams, UpdateQueueParams, limits,
};
use serde_json::Value;
use storage::{NewQueue, QueuePatch, QueueRow, StorageError};

use super::commands::each_once;
use super::{Service, Tell, encode, number, unsigned};
use crate::router::Responder;

/// A queue as a client is told it: its record, and how many downloads it holds.
fn queue_said(row: &QueueRow, counts: storage::QueueCounts) -> Queue {
    Queue {
        id: unsigned(row.id),
        name: row.name.clone(),
        priority: row.priority,
        max_active: row.max_active,
        speed_limit: row.speed_limit,
        enabled: row.enabled,
        running: row.running,
        is_default: row.is_default,
        counts: QueueCounts {
            waiting: counts.waiting,
            active: counts.active,
            all: counts.all,
        },
    }
}

/// The counts of one queue among those read: a queue that holds nothing is not among them.
fn counts_of(counted: &[(i64, storage::QueueCounts)], queue: i64) -> storage::QueueCounts {
    counted
        .iter()
        .find(|(id, _)| *id == queue)
        .map_or_else(storage::QueueCounts::default, |(_, counts)| *counts)
}

/// There is no queue of this number.
fn no_such_queue(id: u64) -> ErrorBody {
    ErrorBody::new(ErrorCode::NotFound, format!("there is no queue {id}"))
}

impl Service {
    /// What the record refuses of a request for a queue, as the client is told it; anything
    /// else is an internal error with its reference.
    pub(super) fn refusal_of_a_queue(&self, operation: &str, error: StorageError) -> ErrorBody {
        match error {
            StorageError::NameTaken { name, .. } => {
                ErrorBody::conflict(format!("a queue is called {name:?} already"))
            }
            StorageError::NoSuchQueue(id) => no_such_queue(unsigned(id)),
            StorageError::DefaultQueue => {
                ErrorBody::conflict("the default queue cannot be disabled or removed")
            }
            StorageError::QueueHoldsDownloads { queue, count } => ErrorBody::conflict(format!(
                "queue {} holds {count} download(s): move_to has to say where they go",
                unsigned(queue)
            )),
            StorageError::NotInTheQueue { download, queue } => ErrorBody::bad_request(format!(
                "download {} is not in queue {}",
                unsigned(download),
                unsigned(queue)
            )),
            StorageError::NoSuchDownload(id) => ErrorBody::not_found(unsigned(id)),
            error => self.faults.internal(operation, &error),
        }
    }

    /// How many downloads each queue holds, as one moment of the record.
    async fn queue_counts(&self, operation: &str) -> Result<Vec<(i64, storage::QueueCounts)>, ErrorBody> {
        self.database
            .queue_counts()
            .await
            .map_err(|error| self.faults.internal(operation, &error))
    }

    /// Tells the subscribers of each of `queues` as it is now, with its counts: for a queue
    /// whose record changed, and for one whose downloads changed in a way its counts show.
    pub(super) async fn say_queues_updated(&mut self, queues: &[i64]) {
        let counted = match self.queue_counts("counting the downloads of the queues").await {
            Ok(counted) => counted,
            // The reference is in the log; the queue's record is as it is, and whoever asks
            // for the list of the queues is told it.
            Err(_) => return,
        };
        let mut said = Vec::new();
        for queue in queues {
            if said.contains(queue) {
                continue;
            }
            said.push(*queue);
            if let Some(row) = self.queues.row(*queue) {
                let event = Event::QueueUpdated(queue_said(row, counts_of(&counted, *queue)));
                self.publish(event);
            }
        }
    }

    /// `queues.list`: every queue, the default first, each with how many downloads it holds.
    /// The counts are read beside this task, as a list is.
    pub(super) fn queues_list(&mut self, respond: Responder) {
        let database = Arc::clone(&self.database);
        let faults = self.faults.clone();
        let rows = self.queues.rows();
        self.beside(async move {
            let answer = match database.queue_counts().await {
                Ok(counted) => encode(QueuesResult {
                    queues: rows
                        .iter()
                        .map(|row| queue_said(row, counts_of(&counted, row.id)))
                        .collect(),
                }),
                Err(error) => Err(faults.internal("queues.list", &error)),
            };
            drop(database);
            respond.answer(answer);
        });
    }

    /// `queues.create`: a queue with a name no other has. It is running unless the request
    /// says otherwise, and holds nothing yet.
    pub(super) async fn queues_create(&mut self, params: CreateQueueParams) -> Result<Value, ErrorBody> {
        let new = NewQueue {
            name: params.name,
            priority: params.priority.unwrap_or(Priority::Normal),
            // Without a ceiling of its own the mode's alone decides, as for the default queue.
            max_active: params.max_active.unwrap_or(limits::ACTIVE_DOWNLOADS),
            speed_limit: params.speed_limit,
            enabled: params.enabled.unwrap_or(true),
            running: params.running.unwrap_or(true),
        };
        let row = self
            .database
            .add_queue(new)
            .await
            .map_err(|error| self.refusal_of_a_queue("queues.create", error))?;
        self.queues.put(row.clone());
        let said = queue_said(&row, storage::QueueCounts::default());
        self.publish(Event::QueueAdded(said.clone()));
        encode(said)
    }

    /// `queues.update`: what is to change of one queue. A ceiling that rises, or a queue
    /// that is enabled again, gives free places at once; a queue that is disabled holds its
    /// downloads back from here on, and those at work give their places back, as a stop
    /// does. Its priority holds from the next place given.
    pub(super) async fn queues_update(&mut self, params: UpdateQueueParams) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        let Some(before) = self.queues.row(id).cloned() else {
            return Err(no_such_queue(params.id));
        };
        if params.is_empty() {
            let counted = self.queue_counts("queues.update").await?;
            return encode(queue_said(&before, counts_of(&counted, id)));
        }
        let patch = QueuePatch {
            name: params.name.clone(),
            priority: params.priority,
            max_active: params.max_active,
            speed_limit: if params.clears(QueueClear::SpeedLimit) {
                Some(None)
            } else {
                params.speed_limit.map(Some)
            },
            enabled: params.enabled,
            running: None,
        };
        let row = self
            .database
            .update_queue(id, patch)
            .await
            .map_err(|error| self.refusal_of_a_queue("queues.update", error))?
            .ok_or_else(|| no_such_queue(params.id))?;
        self.take_the_record_of_a_queue(row).await;
        let counted = self.queue_counts("queues.update").await?;
        let said = queue_said(self.queues.row(id).unwrap_or(&before), counts_of(&counted, id));
        self.publish(Event::QueueUpdated(said.clone()));
        self.give_places().await;
        encode(said)
    }

    /// Takes the record of a queue as a write left it. A queue that ran and does not any
    /// more takes its downloads at work out of their places: they are `queued` again, first
    /// in its line (docs/phase-6-plan.md, section 4.2); and it holds back those the user had
    /// started by hand, with the rest of its line: the user's word for the queue goes before
    /// the user's earlier word for a download of it (docs/roadmap.md, D110).
    async fn take_the_record_of_a_queue(&mut self, row: QueueRow) {
        let id = row.id;
        let ran = self.queues.is_running(id);
        self.queues.put(row);
        if ran && !self.queues.is_running(id) {
            self.give_back_the_places_of(id);
            self.queues.stopped(id);
        }
        // The downloads of the engine share the queue's limit as it is; a delegated transfer
        // of the queue starts its tool again where the limit changed (subphase 8E).
        self.tell_delegated_the_limits(Some(id));
    }

    /// Tells every download at work of `queue` to give its place back.
    fn give_back_the_places_of(&self, queue: i64) {
        for active in self.active.values().filter(|active| active.queue == queue) {
            let _ = active.tell.send(Tell::GiveBack);
        }
    }

    /// `queues.delete`: the queue goes, and its downloads go to the end of `move_to`, in the
    /// order they had. A queue that holds downloads is refused without one; the default queue
    /// in any case. A download of the queue that is at work keeps its place, counted for the
    /// other queue from here on.
    pub(super) async fn queues_delete(&mut self, params: DeleteQueueParams) -> Result<Value, ErrorBody> {
        let id = number(params.id);
        if self.queues.row(id).is_none() {
            return Err(no_such_queue(params.id));
        }
        let move_to = params.move_to.map(number);
        if let Some(to) = move_to
            && self.queues.row(to).is_none()
        {
            return Err(no_such_queue(unsigned(to)));
        }
        let removed = self
            .database
            .remove_queue(id, move_to)
            .await
            .map_err(|error| self.refusal_of_a_queue("queues.delete", error))?
            .ok_or_else(|| no_such_queue(params.id))?;
        let to = move_to.unwrap_or(self.queues.default_queue());
        self.queues.remove_queue(id, to);
        let limit = self.queues.limit_of(to);
        for active in self.active.values_mut().filter(|active| active.queue == id) {
            active.queue = to;
            let _ = active.tell.send(Tell::QueueLimit(limit.clone()));
        }
        self.publish(Event::QueueRemoved(queue_said(
            &removed.queue,
            storage::QueueCounts::default(),
        )));
        if removed.moved.changed > 0 {
            // The other queue holds more now, whether or not every row was read back.
            self.say_queues_updated(&[to]).await;
            self.give_places().await;
        }
        // The schedules that named the queue name it no more (docs/phase-6-plan.md, section
        // 4.10).
        self.schedules_lost_a_queue(id).await;
        encode(Nothing {})
    }

    /// `queues.reorder`: the downloads of a queue in another order, all of them or one moved
    /// to a place. The line of the queue follows the record: a download that waits stands
    /// among those of its rank as the record has it (docs/phase-6-plan.md, section 4.2).
    pub(super) async fn queues_reorder(&mut self, params: ReorderQueueParams) -> Result<Value, ErrorBody> {
        let queue = number(params.id);
        if self.queues.row(queue).is_none() {
            return Err(no_such_queue(params.id));
        }
        let moved = match (params.ids, params.moved) {
            (Some(ids), _) => {
                let ids = ids.into_iter().map(number).collect();
                self.database.reorder_queue(queue, ids).await
            }
            (None, Some(moved)) => {
                self.database
                    .move_within_queue(queue, number(moved.download), moved.to)
                    .await
            }
            // The words refuse a request that says neither.
            (None, None) => {
                return Err(ErrorBody::bad_request(
                    "exactly one of ids and move has to be given",
                ));
            }
        }
        .map_err(|error| self.refusal_of_a_queue("queues.reorder", error))?;
        if moved.changed > 0 {
            let order = self
                .database
                .queued_in_queue(queue)
                .await
                .map_err(|error| self.faults.internal("queues.reorder", &error))?;
            let order: Vec<u64> = order.iter().map(|waiting| unsigned(waiting.id)).collect();
            self.queues.follow_the_record(queue, &order);
            if moved.changed > u64::try_from(moved.rows.len()).unwrap_or(u64::MAX) {
                self.say_queues_updated(&[queue]).await;
            }
        }
        encode(Nothing {})
    }

    /// `queues.start` and `queues.stop`: the one word of each queue named. A queue that is
    /// where the command leads already is taken, and nothing is done to it. A stop takes the
    /// queue's downloads at work out of their places; a start gives the free places at once.
    pub(super) async fn queues_run(&mut self, ids: Vec<u64>, start: bool) -> Result<Value, ErrorBody> {
        let mut result = IdsResult::default();
        let mut changed = Vec::new();
        for id in each_once(ids) {
            match self.set_running(number(id), start).await {
                Ok(true) => changed.push(number(id)),
                Ok(false) => {}
                Err(error) => {
                    result.refused.push(RefusedId { id, error });
                    continue;
                }
            }
            result.accepted.push(id);
        }
        self.queues_changed_their_word(&changed).await;
        encode(result)
    }

    /// Gives one queue its word, running or idle, as a start or a stop does. Returns whether
    /// that is another word than it had: a queue that is where the word leads already is left
    /// as it is.
    ///
    /// # Errors
    ///
    /// For a queue that is not there, and for what the record refuses.
    pub(super) async fn set_running(&mut self, queue: i64, running: bool) -> Result<bool, ErrorBody> {
        let Some(row) = self.queues.row(queue) else {
            return Err(no_such_queue(unsigned(queue)));
        };
        if row.running == running {
            return Ok(false);
        }
        let patch = QueuePatch {
            running: Some(running),
            ..QueuePatch::default()
        };
        let operation = if running { "queues.start" } else { "queues.stop" };
        match self.database.update_queue(queue, patch).await {
            Ok(Some(row)) => {
                self.take_the_record_of_a_queue(row).await;
                Ok(true)
            }
            Ok(None) => Err(no_such_queue(unsigned(queue))),
            Err(error) => Err(self.refusal_of_a_queue(operation, error)),
        }
    }

    /// After the word of each of `changed` was changed: the subscribers hear of the queues,
    /// and the free places are given.
    pub(super) async fn queues_changed_their_word(&mut self, changed: &[i64]) {
        if !changed.is_empty() {
            self.say_queues_updated(changed).await;
            self.give_places().await;
        }
    }
}
