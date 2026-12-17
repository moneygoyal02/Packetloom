//! Queues: the lines the downloads wait in, each with a priority, a ceiling and a limit of its
//! own (docs/phase-6-plan.md, sections 4.2 and 4.7). Every download is in one queue, at a
//! position in it; a default queue is always there.
//!
//! The words of this file are the first of Phase 6. An engine that lists the capability
//! `queues` serves the methods `queues.*`; one that does not answers them with `unsupported`.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{ErrorBody, Priority, limits};

/// How many downloads a queue holds, at one moment of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct QueueCounts {
    /// Downloads of the queue that wait for a place: `queued`.
    pub waiting: u64,
    /// Downloads of the queue that are at work.
    pub active: u64,
    /// Every download of the queue, whatever its state.
    pub all: u64,
}

/// A queue as the engine says it: what `queues.list` gives for each, what `queues.create` and
/// `queues.update` answer with, and what `queue.added`, `queue.updated` and `queue.removed`
/// carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Queue {
    pub id: u64,
    pub name: String,
    /// Where the queue stands when a free place is given (docs/roadmap.md, D103).
    pub priority: Priority,
    /// The most downloads of this queue at work at once, 1 to 5. The mode's ceiling and the
    /// user's hold above it.
    pub max_active: u32,
    /// The most bytes a second the downloads of this queue take together. Left out: no limit of
    /// the queue's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// Whether the queue is in use at all. The default queue is always enabled.
    pub enabled: bool,
    /// Whether the queue hands its waiting downloads to the engine. An idle queue keeps them.
    pub running: bool,
    /// Whether this is the queue a download goes into that names none. There is one.
    pub is_default: bool,
    pub counts: QueueCounts,
}

/// What `queues.list` answers with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct QueuesResult {
    /// Every queue, the default first and then in the order they were made.
    pub queues: Vec<Queue>,
}

/// The parameters of `queues.create`. Everything but the name may be left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct CreateQueueParams {
    /// A name no other queue has, of 1 to 64 characters.
    pub name: String,
    /// Left out: normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// Between 1 and 5. Left out: 5, so that the mode's ceiling decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active: Option<u32>,
    /// Bytes a second, at least 8 KiB. Left out: no limit of the queue's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// Left out: enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Left out: running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
}

impl CreateQueueParams {
    /// Checks the limits that the type cannot express.
    ///
    /// # Errors
    ///
    /// If the name is empty, too long or holds control characters, or a number is outside its
    /// range.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::name("name", &self.name)?;
        limits::between_one_and("max_active", self.max_active, limits::ACTIVE_DOWNLOADS)?;
        limits::speed_limit("speed_limit", self.speed_limit)
    }
}

vocabulary! {
    /// What `queues.update` can take away from a queue.
    pub enum QueueClear {
        /// The queue's own limit on bytes a second: its downloads take what the whole allows.
        SpeedLimit => "speed_limit",
    }
}

/// The parameters of `queues.update`: what is to change of one queue. A field that is left out
/// stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct UpdateQueueParams {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// The default queue cannot be disabled: such a request is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// What the queue is to have none of its own of any more. Taking a value away is said here,
    /// by name: a field that is left out, or `null`, says nothing in any request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<Vec<QueueClear>>,
}

impl UpdateQueueParams {
    /// A request that changes nothing of queue `id`, to be filled in.
    pub const fn of(id: u64) -> Self {
        Self {
            id,
            name: None,
            priority: None,
            max_active: None,
            speed_limit: None,
            enabled: None,
            clear: None,
        }
    }

    /// Checks the limits that the type cannot express.
    ///
    /// # Errors
    ///
    /// If a number is outside its range, the name is empty or too long, or the limit is both
    /// given a value and taken away.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(name) = &self.name {
            limits::name("name", name)?;
        }
        limits::between_one_and("max_active", self.max_active, limits::ACTIVE_DOWNLOADS)?;
        limits::speed_limit("speed_limit", self.speed_limit)?;
        let cleared = self.clear.as_deref().unwrap_or_default();
        if cleared.len() > QueueClear::ALL.len() {
            return Err(ErrorBody::bad_request("clear names something more than once"));
        }
        if cleared.contains(&QueueClear::SpeedLimit) && self.speed_limit.is_some() {
            return Err(ErrorBody::bad_request(
                "speed_limit cannot be given a value and be cleared in one request",
            ));
        }
        Ok(())
    }

    /// Whether the request takes `what` away from the queue.
    pub fn clears(&self, what: QueueClear) -> bool {
        self.clear.as_ref().is_some_and(|cleared| cleared.contains(&what))
    }

    /// True when applying the request would change nothing.
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.priority.is_none()
            && self.max_active.is_none()
            && self.speed_limit.is_none()
            && self.enabled.is_none()
            && self.clear.as_ref().is_none_or(Vec::is_empty)
    }
}

/// What a method answers with that has nothing to say beyond that it was done: `{}` on the
/// wire, which is what `queues.delete`, `queues.reorder`, `schedules.delete` and
/// `categories.delete` answer with. What became of things follows as events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Nothing {}

/// The parameters of a method that names one thing by its number: `queues.delete`,
/// `schedules.delete` and `categories.delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct IdParams {
    pub id: u64,
}

impl IdParams {
    /// Checks the limit that the type cannot express.
    ///
    /// # Errors
    ///
    /// If the number is too large to be exact on the wire.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)
    }
}

/// The parameters of `queues.delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct DeleteQueueParams {
    pub id: u64,
    /// The queue the downloads of this one go to, at its end, in their order. Needed where the
    /// queue holds downloads: without it such a request is refused, and nothing is moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_to: Option<u64>,
}

impl DeleteQueueParams {
    /// Checks the limits that the type cannot express.
    ///
    /// # Errors
    ///
    /// If a number is too large to be exact on the wire, or the queue is to move its downloads
    /// to itself.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(move_to) = self.move_to {
            limits::whole("move_to", move_to)?;
            if move_to == self.id {
                return Err(ErrorBody::bad_request(
                    "move_to must name another queue than the one that goes",
                ));
            }
        }
        Ok(())
    }
}

/// One download moved to a position within its queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct QueueMove {
    /// The download, which has to be in the queue.
    pub download: u64,
    /// Its position from here on, counted from 0. One beyond the last is the end.
    pub to: u64,
}

/// The parameters of `queues.reorder`: either the downloads of the queue in the order they are
/// to have, all of them, or one download moved to a position. Exactly one of the two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct ReorderQueueParams {
    pub id: u64,
    /// Every download of the queue, in the order wanted, at most a thousand. A list that is not
    /// the queue's downloads, each once, is refused and nothing is moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "move")]
    pub moved: Option<QueueMove>,
}

impl ReorderQueueParams {
    /// Checks the limits that the type cannot express.
    ///
    /// # Errors
    ///
    /// If neither or both ways are given, a number is too large, or the list is empty or too
    /// long.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        match (&self.ids, &self.moved) {
            (Some(_), Some(_)) | (None, None) => Err(ErrorBody::bad_request(
                "exactly one of ids and move has to be given",
            )),
            (Some(ids), None) => limits::many_ids("ids", ids),
            (None, Some(moved)) => {
                limits::whole("move.download", moved.download)?;
                limits::whole("move.to", moved.to)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn refused(error: ErrorBody) -> String {
        assert_eq!(error.code, ErrorCode::BadRequest);
        error.message
    }

    #[test]
    fn a_queue_is_made_with_a_name_and_numbers_within_their_ranges() {
        let plain = CreateQueueParams {
            name: "Night".to_owned(),
            priority: None,
            max_active: Some(2),
            speed_limit: Some(8192),
            enabled: None,
            running: None,
        };
        assert!(plain.validate().is_ok());
        assert_eq!(
            refused(
                CreateQueueParams {
                    name: String::new(),
                    ..plain.clone()
                }
                .validate()
                .unwrap_err()
            ),
            "name must be between 1 and 64 characters"
        );
        assert_eq!(
            refused(
                CreateQueueParams {
                    max_active: Some(6),
                    ..plain.clone()
                }
                .validate()
                .unwrap_err()
            ),
            "max_active must be between 1 and 5"
        );
        assert_eq!(
            refused(
                CreateQueueParams {
                    speed_limit: Some(8191),
                    ..plain
                }
                .validate()
                .unwrap_err()
            ),
            "speed_limit must be between 8192 and 1099511627776 bytes a second"
        );
    }

    #[test]
    fn an_update_cannot_both_give_the_limit_and_take_it_away() {
        let mut update = UpdateQueueParams::of(3);
        assert!(update.is_empty());
        update.clear = Some(vec![QueueClear::SpeedLimit]);
        assert!(!update.is_empty());
        assert!(update.validate().is_ok());
        assert!(update.clears(QueueClear::SpeedLimit));
        update.speed_limit = Some(65536);
        assert_eq!(
            refused(update.validate().unwrap_err()),
            "speed_limit cannot be given a value and be cleared in one request"
        );
    }

    #[test]
    fn a_reorder_is_one_way_or_the_other() {
        let neither = ReorderQueueParams {
            id: 1,
            ids: None,
            moved: None,
        };
        assert_eq!(
            refused(neither.validate().unwrap_err()),
            "exactly one of ids and move has to be given"
        );
        let both = ReorderQueueParams {
            id: 1,
            ids: Some(vec![4]),
            moved: Some(QueueMove { download: 4, to: 0 }),
        };
        assert!(both.validate().is_err());
        let by_list = ReorderQueueParams {
            id: 1,
            ids: Some(vec![4, 2, 9]),
            moved: None,
        };
        assert!(by_list.validate().is_ok());
        let one = ReorderQueueParams {
            id: 1,
            ids: None,
            moved: Some(QueueMove { download: 4, to: 7 }),
        };
        assert!(one.validate().is_ok());
        assert_eq!(
            serde_json::to_string(&one).unwrap(),
            r#"{"id":1,"move":{"download":4,"to":7}}"#
        );
    }

    #[test]
    fn a_queue_does_not_move_its_downloads_to_itself() {
        assert!(
            DeleteQueueParams {
                id: 2,
                move_to: Some(1)
            }
            .validate()
            .is_ok()
        );
        assert_eq!(
            refused(
                DeleteQueueParams {
                    id: 2,
                    move_to: Some(2)
                }
                .validate()
                .unwrap_err()
            ),
            "move_to must name another queue than the one that goes"
        );
    }
}
