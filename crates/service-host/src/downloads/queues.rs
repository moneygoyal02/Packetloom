//! The queues as the service holds them (docs/phase-6-plan.md, section 4.2; docs/roadmap.md,
//! D103): each queue as it is on record, with its line of the downloads that wait for a place,
//! how many of its downloads are at work, and when it last got a place. A free place goes to
//! the queue the chooser names ([`super::chooser`]), and within a queue to the download whose
//! turn it is ([`super::waiting`]).
//!
//! A queue that is running hands its waiting downloads to the chooser; one that is idle keeps
//! them, and hands out only those the user started by hand. A queue that is disabled is idle.

use std::collections::{BTreeMap, HashMap};

use download_engine::SharedLimit;
#[cfg(test)]
use ipc_protocol::Priority;
use storage::QueueRow;

use super::chooser::{self, Candidate};
use super::waiting::{How, Next, Rank, Waiting};

/// One queue as the service holds it.
#[derive(Debug)]
struct Queue {
    row: QueueRow,
    line: Waiting,
    /// How many of its downloads are at work.
    active: usize,
    /// When it last got a place: a number that grows with every giving, 0 for never.
    last_given: u64,
    /// The queue's limit on bytes a second, which every download of it at work reserves from
    /// (docs/phase-6-plan.md, section 4.4). It is the record's limit, or none, and follows
    /// the record.
    limit: SharedLimit,
}

impl Queue {
    fn of(row: QueueRow) -> Self {
        let limit = SharedLimit::new(row.speed_limit);
        Self {
            row,
            line: Waiting::new(),
            active: 0,
            last_given: 0,
            limit,
        }
    }
}

impl Queue {
    const fn is_running(&self) -> bool {
        self.row.running && self.row.enabled
    }

    /// Its own ceiling, as the record has it: the mode's and the user's hold beside it.
    fn ceiling(&self) -> usize {
        usize::try_from(self.row.max_active).unwrap_or(usize::MAX).max(1)
    }
}

/// Which downloads their queues hold back, as one moment: for the rows of a list, which are
/// read beside the service's task and say of each download whether it waits for its queue
/// (`held_by_queue`; docs/phase-6-plan.md, section 4.2).
#[derive(Debug, Clone, Default)]
pub(crate) struct HeldBack {
    /// The queues that hold their downloads back.
    idle: Vec<i64>,
    /// Downloads of those queues that ask all the same, because the user started them by
    /// hand: they wait for a place, not for their queue.
    asking: Vec<u64>,
}

impl HeldBack {
    /// Whether a download of `queue` that is `queued` waits for its queue.
    pub(crate) fn holds(&self, queue: i64, id: u64) -> bool {
        self.idle.contains(&queue) && !self.asking.contains(&id)
    }
}

/// Every queue, with its line.
#[derive(Debug)]
pub(crate) struct Queues {
    queues: BTreeMap<i64, Queue>,
    /// The queue each waiting download stands in line for.
    in_line: HashMap<u64, i64>,
    /// Grows with every place given.
    givings: u64,
    default: i64,
}

impl Queues {
    /// The queues as they are on record. One of them is the default; without one, which the
    /// table prevents, the first is taken for it.
    pub(crate) fn from_record(rows: Vec<QueueRow>) -> Self {
        let default = rows
            .iter()
            .find(|row| row.is_default)
            .or_else(|| rows.first())
            .map_or(1, |row| row.id);
        let queues = rows.into_iter().map(|row| (row.id, Queue::of(row))).collect();
        Self {
            queues,
            in_line: HashMap::new(),
            givings: 0,
            default,
        }
    }

    /// The number of the default queue.
    pub(crate) const fn default_queue(&self) -> i64 {
        self.default
    }

    /// The queue a download of `queue` stands in: that one, or the default where there is no
    /// such queue any more.
    fn queue_or_default(&self, queue: i64) -> i64 {
        if self.queues.contains_key(&queue) {
            queue
        } else {
            self.default
        }
    }

    /// The record of a queue, as the service holds it.
    pub(crate) fn row(&self, id: i64) -> Option<&QueueRow> {
        self.queues.get(&id).map(|queue| &queue.row)
    }

    /// Every queue's record: the default first, then in the order of their numbers.
    pub(crate) fn rows(&self) -> Vec<QueueRow> {
        let mut rows: Vec<QueueRow> = self.queues.values().map(|queue| queue.row.clone()).collect();
        rows.sort_by_key(|row| (!row.is_default, row.id));
        rows
    }

    /// Whether a queue runs: it hands its waiting downloads out. One that is not there does
    /// not.
    pub(crate) fn is_running(&self, id: i64) -> bool {
        self.queues.get(&id).is_some_and(Queue::is_running)
    }

    /// Which downloads their queues hold back at this moment.
    pub(crate) fn held_back(&self) -> HeldBack {
        let idle: Vec<&Queue> = self.queues.values().filter(|queue| !queue.is_running()).collect();
        HeldBack {
            idle: idle.iter().map(|queue| queue.row.id).collect(),
            asking: idle
                .iter()
                .flat_map(|queue| queue.line.ids_asking_while_idle())
                .collect(),
        }
    }

    /// Whether a download of `queue` that is `queued` waits for its queue: the queue is idle,
    /// and the user has not started the download by hand.
    pub(crate) fn holds(&self, queue: i64, id: u64) -> bool {
        self.queues
            .get(&queue)
            .is_some_and(|held| !held.is_running() && !held.line.ids_asking_while_idle().contains(&id))
    }

    /// Takes a queue's record as it is after a write: made, or changed. Its limit follows the
    /// record, for every download of it at work.
    pub(crate) fn put(&mut self, row: QueueRow) {
        match self.queues.get_mut(&row.id) {
            Some(queue) => {
                if queue.limit.rate() != row.speed_limit {
                    queue.limit.set(row.speed_limit);
                }
                queue.row = row;
            }
            None => {
                self.queues.insert(row.id, Queue::of(row));
            }
        }
    }

    /// The limit of a queue, which its downloads reserve from: the one thing shared by all of
    /// them, with or without a rate set. `None` for a queue that is not there.
    pub(crate) fn limit_of(&self, id: i64) -> Option<SharedLimit> {
        self.queues.get(&id).map(|queue| queue.limit.clone())
    }

    /// Takes a queue away: whoever waited in its line waits in `to` now, behind those who
    /// waited there, in the order they had. Its downloads at work are counted for `to` from
    /// here on.
    pub(crate) fn remove_queue(&mut self, id: i64, to: i64) {
        let Some(mut gone) = self.queues.remove(&id) else {
            return;
        };
        let to = self.queue_or_default(to);
        for (download, standing) in gone.line.drain() {
            self.in_line.insert(download, to);
            if let Some(target) = self.queues.get_mut(&to) {
                target.line.push_as_it_stood(download, standing);
            }
        }
        if let Some(target) = self.queues.get_mut(&to) {
            target.active += gone.active;
        }
    }

    /// Puts a download at the end of the line of its queue (`super::waiting::Waiting::push`).
    pub(crate) fn push(&mut self, queue: i64, id: u64, rank: Rank, by_user: bool) {
        let queue = self.queue_or_default(queue);
        self.leave_another_line(id, queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.push(id, rank, by_user);
            self.in_line.insert(id, queue);
        }
    }

    /// Puts a download in the line of its queue with the user's answer
    /// (`super::waiting::Waiting::push_answered`).
    pub(crate) fn push_answered(&mut self, queue: i64, id: u64, rank: Rank, how: How) {
        let queue = self.queue_or_default(queue);
        self.leave_another_line(id, queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.push_answered(id, rank, how);
            self.in_line.insert(id, queue);
        }
    }

    /// Puts a download in the line of its queue as one the user started by hand, `own` being
    /// the rank of its priority (`super::waiting::Waiting::push_by_hand`).
    pub(crate) fn push_by_hand(&mut self, queue: i64, id: u64, own: Rank) {
        let queue = self.queue_or_default(queue);
        self.leave_another_line(id, queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.push_by_hand(id, own);
            self.in_line.insert(id, queue);
        }
    }

    /// A queue was stopped, or disabled: those the user started by hand in its line are held
    /// back with the rest, each among those of its own rank, until the queue runs or the user
    /// starts it by hand once more (`super::waiting::Waiting::stopped`).
    pub(crate) fn stopped(&mut self, queue: i64) {
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.stopped();
        }
    }

    /// Puts a download at the head of the line of its queue
    /// (`super::waiting::Waiting::push_at_the_head`).
    pub(crate) fn push_at_the_head(&mut self, queue: i64, id: u64, rank: Rank) {
        let queue = self.queue_or_default(queue);
        self.leave_another_line(id, queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.push_at_the_head(id, rank);
            self.in_line.insert(id, queue);
        }
    }

    /// A download that waits in the line of another queue than the one it is put in leaves it
    /// first: its record moved it.
    fn leave_another_line(&mut self, id: u64, queue: i64) {
        if let Some(elsewhere) = self.in_line.get(&id).copied()
            && elsewhere != queue
        {
            self.remove(id);
        }
    }

    /// Takes a download out of the line it waits in. Returns whether it waited.
    pub(crate) fn remove(&mut self, id: u64) -> bool {
        let Some(queue) = self.in_line.remove(&id) else {
            return false;
        };
        self.queues
            .get_mut(&queue)
            .is_some_and(|line| line.line.remove(id))
    }

    pub(crate) fn contains(&self, id: u64) -> bool {
        self.in_line.contains_key(&id)
    }

    /// Gives a download that waits another rank (`super::waiting::Waiting::rank`).
    pub(crate) fn rank(&mut self, id: u64, rank: Rank) {
        if let Some(queue) = self.in_line.get(&id).copied()
            && let Some(line) = self.queues.get_mut(&queue)
        {
            line.line.rank(id, rank);
        }
    }

    /// Moves a download that waits to the line of another queue, at its end: its record
    /// moved it there.
    pub(crate) fn move_to(&mut self, id: u64, queue: i64) {
        let Some(from) = self.in_line.get(&id).copied() else {
            return;
        };
        let queue = self.queue_or_default(queue);
        if from == queue {
            return;
        }
        let Some(taken) = self
            .queues
            .get_mut(&from)
            .and_then(|line| line.line.drain_one(id))
        else {
            return;
        };
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.push_as_it_stood(id, taken);
            self.in_line.insert(id, queue);
        } else {
            self.in_line.remove(&id);
        }
    }

    /// Has the line of a queue follow the order of the queue on record after it changed:
    /// `ids` are the queue's waiting downloads in the order of their places
    /// (`super::waiting::Waiting::follow`).
    pub(crate) fn follow_the_record(&mut self, queue: i64, ids: &[u64]) {
        if let Some(line) = self.queues.get_mut(&queue) {
            line.line.follow(ids);
        }
    }

    /// The downloads that wait in the line of a queue, in the order of their turns.
    #[cfg(test)]
    pub(crate) fn waiting_in(&self, queue: i64) -> Vec<u64> {
        self.queues
            .get(&queue)
            .map(|line| line.line.ids())
            .unwrap_or_default()
    }

    /// Whether `queue` has nothing left to do: nobody waits in its line, held back or not, and
    /// none of its downloads has a place (docs/phase-6-plan.md, section 4.3: the end of a
    /// schedule's window that names no stop). A queue that is not there has nothing to do.
    pub(crate) fn has_nothing_left(&self, queue: i64) -> bool {
        self.queues
            .get(&queue)
            .is_none_or(|line| line.active == 0 && line.line.is_empty())
    }

    /// How many downloads wait in the lines of the queues together, held back or not (the
    /// resource monitor, Phase 10).
    pub(crate) fn waiting_count(&self) -> usize {
        self.in_line.len()
    }

    /// Whether nobody asks for a place in any line: the lines of the running queues are
    /// empty, and in those of the idle queues nobody stands whom the user started by hand.
    pub(crate) fn nobody_asks(&self) -> bool {
        self.queues
            .values()
            .all(|queue| queue.line.eligible(queue.is_running()) == 0)
    }

    /// A download of `queue` took a place.
    pub(crate) fn took_a_place(&mut self, queue: i64) {
        let queue = self.queue_or_default(queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.active += 1;
            self.givings += 1;
            line.last_given = self.givings;
        }
    }

    /// A download of `queue` gave its place back.
    pub(crate) fn gave_a_place_back(&mut self, queue: i64) {
        let queue = self.queue_or_default(queue);
        if let Some(line) = self.queues.get_mut(&queue) {
            line.active = line.active.saturating_sub(1);
        }
    }

    /// A download at work moved from one queue to another: its place is counted for the
    /// other from here on, and nobody's turn changes.
    pub(crate) fn moved_a_place(&mut self, from: i64, to: i64) {
        let from = self.queue_or_default(from);
        let to = self.queue_or_default(to);
        if from == to {
            return;
        }
        if let Some(line) = self.queues.get_mut(&from) {
            line.active = line.active.saturating_sub(1);
        }
        if let Some(line) = self.queues.get_mut(&to) {
            line.active += 1;
        }
    }

    /// The queue the next free place goes to, and the download of it whose turn it is, taken
    /// out of its line; `None` where no place is free or nobody waits for one. `whole` is the
    /// ceiling on everything at work, and `at_work` how many are.
    pub(crate) fn next(&mut self, whole: usize, at_work: usize) -> Option<(i64, Next)> {
        let candidates: Vec<Candidate> = self
            .queues
            .values()
            .map(|queue| Candidate {
                id: queue.row.id,
                priority: queue.row.priority,
                ceiling: queue.ceiling(),
                active: queue.active,
                waiting: queue.line.eligible(queue.is_running()),
                last_given: queue.last_given,
                finishing_next: queue.line.next_is_finishing(queue.is_running()),
            })
            .collect();
        let chosen = chooser::choose(whole, at_work, &candidates)?;
        let queue = self.queues.get_mut(&chosen)?;
        let next = queue.line.pop(queue.is_running())?;
        self.in_line.remove(&next.id);
        Some((chosen, next))
    }

    /// The priority of a queue, for a row's rank where its own is not known.
    #[cfg(test)]
    pub(crate) fn priority_of(&self, queue: i64) -> Option<Priority> {
        self.queues.get(&queue).map(|queue| queue.row.priority)
    }

    #[cfg(test)]
    pub(crate) fn active_in(&self, queue: i64) -> usize {
        self.queues.get(&queue).map_or(0, |queue| queue.active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::downloads::waiting::How;

    fn row(id: i64, priority: Priority, max_active: u32, running: bool) -> QueueRow {
        QueueRow {
            id,
            name: format!("queue {id}"),
            priority,
            max_active,
            speed_limit: None,
            enabled: true,
            running,
            is_default: id == 1,
        }
    }

    /// Gives every free place, as the service does, and returns (queue, download) in the
    /// order the places went.
    fn give_every_place(queues: &mut Queues, whole: usize, at_work: &mut usize) -> Vec<(i64, u64)> {
        let mut given = Vec::new();
        while let Some((queue, next)) = queues.next(whole, *at_work) {
            queues.took_a_place(queue);
            *at_work += 1;
            given.push((queue, next.id));
            assert!(given.len() <= 64, "the giving does not end");
        }
        given
    }

    #[test]
    fn the_default_queue_is_found_and_rows_are_listed_with_it_first() {
        let queues = Queues::from_record(vec![
            row(3, Priority::Low, 5, true),
            row(1, Priority::Normal, 5, true),
            row(2, Priority::High, 5, false),
        ]);
        assert_eq!(queues.default_queue(), 1);
        assert_eq!(
            queues.rows().iter().map(|row| row.id).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert!(queues.is_running(1));
        assert!(!queues.is_running(2));
        assert!(!queues.is_running(99));
        assert_eq!(queues.priority_of(2), Some(Priority::High));
        // Without any queue on record the default is taken to be number 1.
        assert_eq!(Queues::from_record(Vec::new()).default_queue(), 1);
    }

    #[test]
    fn places_go_by_priority_between_queues_with_turns_and_the_floor_and_each_queues_ceiling() {
        let mut queues = Queues::from_record(vec![
            row(1, Priority::Normal, 5, true),
            row(2, Priority::High, 2, true),
            row(3, Priority::Normal, 5, true),
        ]);
        for id in 10..15 {
            queues.push(1, id, Rank::Normal, false);
        }
        for id in 20..25 {
            queues.push(2, id, Rank::Normal, false);
        }
        for id in 30..35 {
            queues.push(3, id, Rank::Normal, false);
        }
        let mut at_work = 0;
        // Five places: the floor gives each queue one, the high one first; then the high
        // queue is at its ceiling of two, and the two normal ones take turns.
        assert_eq!(
            give_every_place(&mut queues, 5, &mut at_work),
            [(2, 20), (1, 10), (3, 30), (2, 21), (1, 11)]
        );
        assert_eq!(
            (queues.active_in(1), queues.active_in(2), queues.active_in(3)),
            (2, 2, 1)
        );
        // A place comes back from queue 1: queue 3 waited the longest among the normal ones.
        queues.gave_a_place_back(1);
        at_work -= 1;
        assert_eq!(give_every_place(&mut queues, 5, &mut at_work), [(3, 31)]);
        // In Economy, with one place, nothing is given until it is free; then priority alone.
        assert_eq!(queues.next(1, 1), None);
        assert!(!queues.nobody_asks());
        assert_eq!(queues.waiting_in(2), [22, 23, 24]);
    }

    #[test]
    fn an_idle_queue_holds_its_downloads_back_unless_the_user_started_them_by_hand() {
        let mut queues = Queues::from_record(vec![
            row(1, Priority::Normal, 5, true),
            row(2, Priority::High, 5, false),
        ]);
        queues.push(1, 10, Rank::Normal, false);
        queues.push(2, 20, Rank::High, false);
        queues.push_by_hand(2, 21, Rank::High);
        assert!(queues.holds(2, 20));
        assert!(!queues.holds(2, 21));
        assert!(!queues.holds(1, 10));
        let held = queues.held_back();
        assert!(held.holds(2, 20) && !held.holds(2, 21) && !held.holds(1, 10));
        let mut at_work = 0;
        // The user's download of the idle queue goes, even before the running queue's.
        assert_eq!(give_every_place(&mut queues, 5, &mut at_work), [(2, 21), (1, 10)]);
        assert!(queues.nobody_asks());
        assert!(queues.contains(20));
        // The queue runs: what it held goes.
        queues.put(row(2, Priority::High, 5, true));
        assert!(!queues.nobody_asks());
        assert_eq!(give_every_place(&mut queues, 5, &mut at_work), [(2, 20)]);
        assert!(!queues.contains(20));

        // Two more started by hand in the running queue, and the queue is stopped: the stop
        // holds them back with the rest, and the next free place goes to nobody of it.
        queues.push(2, 22, Rank::High, false);
        queues.push_by_hand(2, 23, Rank::High);
        queues.push_by_hand(2, 24, Rank::Low);
        assert_eq!(queues.waiting_in(2), [23, 24, 22]);
        queues.put(row(2, Priority::High, 5, false));
        queues.stopped(2);
        assert!(queues.holds(2, 23) && queues.holds(2, 24) && queues.holds(2, 22));
        assert_eq!(queues.waiting_in(2), [22, 23, 24]);
        assert!(queues.nobody_asks());
        assert_eq!(queues.next(5, at_work), None);
        // Started by hand once more, one of them goes although the queue is idle.
        queues.push_by_hand(2, 24, Rank::Low);
        assert!(!queues.holds(2, 24));
        assert_eq!(give_every_place(&mut queues, 5, &mut at_work), [(2, 24)]);
        assert!(queues.nobody_asks());
        assert_eq!(queues.waiting_in(2), [22, 23]);
    }

    #[test]
    fn a_download_moves_between_lines_and_a_queue_that_goes_hands_its_line_on() {
        let mut queues = Queues::from_record(vec![
            row(1, Priority::Normal, 5, true),
            row(2, Priority::Normal, 5, true),
        ]);
        queues.push(1, 10, Rank::Normal, false);
        queues.push(1, 11, Rank::High, false);
        queues.push_answered(
            2,
            20,
            Rank::Normal,
            How {
                start_over: true,
                keep_despite_mismatch: false,
            },
        );
        queues.push(2, 21, Rank::Normal, false);
        // Moved to the other queue: at the end of its rank there, with what was said of it.
        queues.move_to(20, 1);
        assert_eq!(queues.waiting_in(1), [11, 10, 20]);
        assert_eq!(queues.waiting_in(2), [21]);
        // Pushed into a line while it stands in another: it leaves the first.
        queues.push(2, 10, Rank::Normal, false);
        assert_eq!(queues.waiting_in(1), [11, 20]);
        assert_eq!(queues.waiting_in(2), [21, 10]);
        // The record's order is followed within the ranks.
        queues.follow_the_record(2, &[10, 21]);
        assert_eq!(queues.waiting_in(2), [10, 21]);
        // One at work in queue 2 is counted for queue 1 after it moves.
        queues.took_a_place(2);
        queues.moved_a_place(2, 1);
        assert_eq!((queues.active_in(1), queues.active_in(2)), (1, 0));
        // The queue goes: its line and its places go to the other, behind what is there.
        queues.took_a_place(2);
        queues.remove_queue(2, 1);
        assert_eq!(queues.row(2), None);
        assert_eq!(queues.waiting_in(1), [11, 20, 10, 21]);
        assert_eq!(queues.active_in(1), 2);
        let mut at_work = 2;
        let (queue, next) = queues.next(5, at_work).unwrap();
        assert_eq!((queue, next.id, next.by_user), (1, 11, false));
        at_work += 1;
        queues.took_a_place(queue);
        // The one that was answered comes with its answer, wherever it went meanwhile.
        let (queue, next) = queues.next(5, at_work).unwrap();
        assert_eq!(
            (queue, next.id, next.by_user, next.how.start_over),
            (1, 20, true, true)
        );
        at_work += 1;
        queues.took_a_place(queue);
        assert_eq!(give_every_place(&mut queues, 5, &mut at_work), [(1, 10)]);
        // A download of a queue that is gone is put in the default queue's line.
        queues.push(2, 30, Rank::Normal, false);
        assert_eq!(queues.waiting_in(1), [21, 30]);
        assert!(queues.remove(30));
        assert!(!queues.remove(30));
        queues.rank(21, Rank::High);
        queues.push_at_the_head(1, 31, Rank::Low);
        assert_eq!(queues.waiting_in(1), [21, 31]);
    }

    #[test]
    fn a_file_that_is_only_to_be_finished_goes_before_every_queue() {
        let mut queues = Queues::from_record(vec![
            row(1, Priority::Low, 5, true),
            row(2, Priority::High, 5, true),
        ]);
        queues.push(1, 10, Rank::Finishing, false);
        queues.push(2, 20, Rank::High, false);
        let mut at_work = 0;
        assert_eq!(give_every_place(&mut queues, 1, &mut at_work), [(1, 10)]);
    }
}
