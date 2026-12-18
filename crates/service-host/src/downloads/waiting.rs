//! The downloads that wait for a place, in the order in which places are given
//! (docs/roadmap.md, D51; docs/phase-5a-plan.md, section 2.2).
//!
//! A place is given by priority, and among downloads of one priority to the one that asked
//! first. A download whose file is only to be finished goes before all of them: it holds every
//! byte, needs no connection, and what it needs a place for is short.

use std::collections::{BTreeSet, HashMap};

use ipc_protocol::Priority;

/// Whose turn it is before whose. The order of the variants is the order of the turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Rank {
    /// The file is on the disk and was being finished when the run before ended.
    Finishing,
    /// The user started the download by hand (`downloads.start`, `downloads.resume`): it asks
    /// before the rest of its queue, whatever its priority, and whether its queue is running
    /// or idle (docs/phase-6-plan.md, section 4.2). Among such downloads, the one the user
    /// asked for first.
    ByUser,
    High,
    Normal,
    Low,
}

impl From<Priority> for Rank {
    fn from(priority: Priority) -> Self {
        match priority {
            Priority::High => Self::High,
            Priority::Normal => Self::Normal,
            Priority::Low => Self::Low,
        }
    }
}

/// What the user's answer said of how a download is to be taken up, beside that it is to go
/// on. It waits with the download for its turn, and is the service's to remember: an answer the
/// record can hold, a policy for a file of the same name or the word for the local network, is
/// written there and is not repeated here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct How {
    /// What was fetched is given up, and the file starts from its first byte.
    pub(crate) start_over: bool,
    /// The file is kept although its digest is not the one it should have.
    pub(crate) keep_despite_mismatch: bool,
}

impl How {
    /// Both: what was said earlier still holds when something more is said.
    const fn and(self, more: Self) -> Self {
        Self {
            start_over: self.start_over || more.start_over,
            keep_despite_mismatch: self.keep_despite_mismatch || more.keep_despite_mismatch,
        }
    }
}

/// A download whose turn has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Next {
    pub(crate) id: u64,
    /// The user asked for it to run: a wait before its next attempt that is on record is not
    /// waited out.
    pub(crate) by_user: bool,
    /// What the user's answer said of how it is taken up.
    pub(crate) how: How,
}

#[derive(Debug, Clone, Copy)]
struct Place {
    rank: Rank,
    /// The rank of its own: of its priority, or `Finishing`. The one it stands in, unless the
    /// user started it by hand, and the one it stands in again when its queue is stopped.
    own: Rank,
    /// When it asked, as a number that grows with every asking.
    asked: u64,
    by_user: bool,
    how: How,
}

/// What a download stands in a line with: for one that moves to the line of another queue,
/// which takes it in as it stood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Standing {
    pub(crate) rank: Rank,
    own: Rank,
    pub(crate) by_user: bool,
    how: How,
}

/// The line of those who wait: since Phase 6, the line of one queue.
#[derive(Debug)]
pub(crate) struct Waiting {
    line: BTreeSet<(Rank, u64, u64)>,
    places: HashMap<u64, Place>,
    /// Grows with every asking: a download that asks stands behind those of its rank.
    askings: u64,
    /// Grows with every download put at the head: such a download stands in front of every
    /// download of its rank that asked, and behind those put at the head before it. The
    /// numbers of the askings begin far above, and the two never meet.
    head: u64,
}

/// Where the askings are counted from.
const FIRST_ASKING: u64 = 1 << 62;

/// Where the numbers of those put at the head are counted from: below every asking.
const FIRST_HEAD: u64 = 1 << 61;

impl Waiting {
    /// Puts a download at the end of the line of its rank. One that waits already keeps the
    /// place it has; it is noted if the user has asked for it now.
    pub(crate) fn push(&mut self, id: u64, rank: Rank, by_user: bool) {
        self.put(id, rank, rank, by_user, How::default());
    }

    /// Puts a download in the line that the user has answered: it is to run, as the answer
    /// says. One that waits already keeps the place it has, and the answer is added to what was
    /// said of it before.
    pub(crate) fn push_answered(&mut self, id: u64, rank: Rank, how: How) {
        self.put(id, rank, rank, true, how);
    }

    /// Takes in a download as it stood in the line of another queue, at the end of its rank
    /// (`drain_one`, `drain`). One that waits here already keeps the place it has.
    pub(crate) fn push_as_it_stood(&mut self, id: u64, standing: Standing) {
        self.put(id, standing.rank, standing.own, standing.by_user, standing.how);
    }

    /// Puts a download in the line that the user started by hand: among those the user
    /// started, behind the ones started before it, and before the rest of the queue whatever
    /// its priority; it asks at once when its turn comes, and its queue being idle does not
    /// hold it (docs/phase-6-plan.md, section 4.2). One that waits already moves there, with
    /// what was said of it, unless it stands there already. `own` is the rank of its
    /// priority, which it stands in again when its queue is stopped (`stopped`); one that
    /// waits already keeps the one it has.
    pub(crate) fn push_by_hand(&mut self, id: u64, own: Rank) {
        if let Some(place) = self.places.get_mut(&id) {
            place.by_user = true;
            if place.rank != Rank::ByUser {
                self.line.remove(&(place.rank, place.asked, id));
                self.askings += 1;
                place.rank = Rank::ByUser;
                place.asked = self.askings;
                self.line.insert((place.rank, place.asked, id));
            }
            return;
        }
        self.put(id, Rank::ByUser, own, true, How::default());
    }

    /// The queue was stopped, or disabled: the user's word for the queue goes before the
    /// user's earlier word for a download of it. Every download the user started by hand
    /// stands among those of its own rank again, where its asking puts it, without the
    /// user's word, and is held back with the rest until the queue runs, or the user starts
    /// it by hand once more.
    pub(crate) fn stopped(&mut self) {
        let started_by_hand: Vec<u64> = self.ids_asking_while_idle();
        for id in started_by_hand {
            if let Some(place) = self.places.get_mut(&id) {
                self.line.remove(&(place.rank, place.asked, id));
                place.rank = place.own;
                place.by_user = false;
                self.line.insert((place.rank, place.asked, id));
            }
        }
    }

    /// Puts a download at the head of the line of its rank, in front of every download of
    /// the rank that asked, and behind those put at the head before it: for the downloads of
    /// a queue that was stopped while they were at work, which a start of the queue takes up
    /// first, in the order they are put (docs/phase-6-plan.md, section 4.2). One that waits
    /// already is moved there, with what was said of it.
    pub(crate) fn push_at_the_head(&mut self, id: u64, rank: Rank) {
        let (by_user, how) = match self.places.remove(&id) {
            Some(place) => {
                self.line.remove(&(place.rank, place.asked, id));
                (place.by_user, place.how)
            }
            None => (false, How::default()),
        };
        self.head += 1;
        let asked = self.head;
        self.line.insert((rank, asked, id));
        self.places.insert(
            id,
            Place {
                rank,
                own: rank,
                asked,
                by_user,
                how,
            },
        );
    }

    fn put(&mut self, id: u64, rank: Rank, own: Rank, by_user: bool, how: How) {
        if let Some(place) = self.places.get_mut(&id) {
            place.by_user |= by_user;
            place.how = place.how.and(how);
            return;
        }
        self.askings += 1;
        let asked = self.askings;
        self.line.insert((rank, asked, id));
        self.places.insert(
            id,
            Place {
                rank,
                own,
                asked,
                by_user,
                how,
            },
        );
    }

    /// Takes a download out of the line. Returns whether it was in it.
    pub(crate) fn remove(&mut self, id: u64) -> bool {
        match self.places.remove(&id) {
            Some(place) => {
                self.line.remove(&(place.rank, place.asked, id));
                true
            }
            None => false,
        }
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, id: u64) -> bool {
        self.places.contains_key(&id)
    }

    /// Gives a download that waits another rank. Among those of its new rank it stands where
    /// its asking puts it: a download does not lose its turn by being given another priority,
    /// and does not jump those who asked before it. One whose file is only to be finished
    /// keeps its turn before all others, whatever priority it is given, and so does one the
    /// user asked for, among those; the rank of its own is the new one from here on, for
    /// when its queue is stopped.
    pub(crate) fn rank(&mut self, id: u64, rank: Rank) {
        if let Some(place) = self.places.get_mut(&id) {
            if place.own != Rank::Finishing {
                place.own = rank;
            }
            if !matches!(place.rank, Rank::Finishing | Rank::ByUser) {
                self.line.remove(&(place.rank, place.asked, id));
                place.rank = rank;
                self.line.insert((rank, place.asked, id));
            }
        }
    }

    /// Has the line follow the order of the queue on record after it was changed
    /// (`queues.reorder`): the downloads named, as far as they wait here, stand in the order
    /// named among those of their ranks, as if each had asked then. A download that is not
    /// named keeps its number, which puts it before them.
    pub(crate) fn follow(&mut self, ids: &[u64]) {
        for id in ids {
            if let Some(place) = self.places.get_mut(id) {
                self.line.remove(&(place.rank, place.asked, *id));
                self.askings += 1;
                place.asked = self.askings;
                self.line.insert((place.rank, place.asked, *id));
            }
        }
    }

    /// Those who ask for a place while the queue is idle, in the order of their turns: the
    /// downloads the user started by hand, and nobody else (docs/phase-6-plan.md, section 4.2).
    fn asking_while_idle(&self) -> impl Iterator<Item = &(Rank, u64, u64)> {
        self.line.range((Rank::ByUser, 0, 0)..(Rank::High, 0, 0))
    }

    /// The key of the download whose turn it is next.
    fn first(&self, running: bool) -> Option<(Rank, u64, u64)> {
        if running {
            self.line.first().copied()
        } else {
            self.asking_while_idle().next().copied()
        }
    }

    /// The download whose turn it is, taken out of the line: the first of all where the
    /// queue is running, and the first of those the user asked for by hand where it is idle.
    pub(crate) fn pop(&mut self, running: bool) -> Option<Next> {
        let first = self.first(running)?;
        self.line.remove(&first);
        let place = self.places.remove(&first.2)?;
        Some(Next {
            id: first.2,
            by_user: place.by_user,
            how: place.how,
        })
    }

    /// How many wait for a place at this moment: all of them where the queue is running, and
    /// those the user asked for by hand where it is idle.
    pub(crate) fn eligible(&self, running: bool) -> usize {
        if running {
            self.places.len()
        } else {
            self.asking_while_idle().count()
        }
    }

    /// Whether the download whose turn it is next has a file that is only to be finished.
    pub(crate) fn next_is_finishing(&self, running: bool) -> bool {
        self.first(running)
            .is_some_and(|(rank, _, _)| rank == Rank::Finishing)
    }

    /// The downloads that ask for a place although the queue is idle: those the user started
    /// by hand.
    pub(crate) fn ids_asking_while_idle(&self) -> Vec<u64> {
        self.asking_while_idle().map(|(_, _, id)| *id).collect()
    }

    /// The downloads that wait here, in the order of their turns.
    #[cfg(test)]
    pub(crate) fn ids(&self) -> Vec<u64> {
        self.line.iter().map(|(_, _, id)| *id).collect()
    }

    /// Takes one download out of the line, as it stood there: for a download that moves to
    /// the line of another queue (`push_as_it_stood`). `None` where it does not wait here.
    pub(crate) fn drain_one(&mut self, id: u64) -> Option<Standing> {
        let place = self.places.remove(&id)?;
        self.line.remove(&(place.rank, place.asked, id));
        Some(Self::standing_of(&place))
    }

    /// Takes every download out of the line, in the order of their turns, each as it stood:
    /// for a queue that goes, whose downloads go to another (`push_as_it_stood`).
    pub(crate) fn drain(&mut self) -> Vec<(u64, Standing)> {
        let drained: Vec<(u64, Standing)> = self
            .line
            .iter()
            .map(|(_, _, id)| (*id, Self::standing_of(&self.places[id])))
            .collect();
        self.line.clear();
        self.places.clear();
        drained
    }

    const fn standing_of(place: &Place) -> Standing {
        Standing {
            rank: place.rank,
            own: place.own,
            by_user: place.by_user,
            how: place.how,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.places.len()
    }

    /// Whether nobody waits here, held back or not.
    pub(crate) fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
}

impl Default for Waiting {
    fn default() -> Self {
        Self::new()
    }
}

impl Waiting {
    /// A line with nobody in it.
    pub(crate) fn new() -> Self {
        Self {
            line: BTreeSet::new(),
            places: HashMap::new(),
            askings: FIRST_ASKING,
            head: FIRST_HEAD,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn turns(waiting: &mut Waiting) -> Vec<u64> {
        std::iter::from_fn(|| waiting.pop(true).map(|next| next.id)).collect()
    }

    /// A download whose turn has come, with no answer of the user's that says how.
    fn next(id: u64, by_user: bool) -> Next {
        Next {
            id,
            by_user,
            how: How::default(),
        }
    }

    #[test]
    fn places_are_given_by_priority_and_then_in_the_order_of_asking() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Normal, false);
        waiting.push(2, Rank::Low, false);
        waiting.push(3, Rank::High, false);
        waiting.push(4, Rank::Normal, false);
        waiting.push(5, Rank::High, false);
        // The file of this one is only to be finished: it goes first, whoever asked before it.
        waiting.push(6, Rank::Finishing, false);
        assert_eq!(waiting.len(), 6);
        assert_eq!(waiting.eligible(true), 6);
        assert!(waiting.next_is_finishing(true));
        assert!(!waiting.next_is_finishing(false));
        assert_eq!(waiting.ids(), [6, 3, 5, 1, 4, 2]);
        assert_eq!(turns(&mut waiting), [6, 3, 5, 1, 4, 2]);
        assert!(waiting.is_empty());
        assert_eq!(waiting.pop(true), None);
    }

    #[test]
    fn a_download_the_user_starts_by_hand_goes_before_the_rest_whatever_its_priority() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::High, false);
        waiting.push(2, Rank::Normal, false);
        // Started by hand: before the one of high priority, and before the one started by
        // hand after it. A file that is only to be finished still goes first.
        waiting.push_by_hand(3, Rank::Normal);
        waiting.push_by_hand(4, Rank::Normal);
        waiting.push(5, Rank::Finishing, false);
        // Started by hand while it waits: it moves among those started by hand, behind them.
        waiting.push_by_hand(2, Rank::Normal);
        // Asked for again, by the user or not, without a start by hand: nothing moves.
        waiting.push(1, Rank::Low, true);
        waiting.push(4, Rank::Low, false);
        assert_eq!(waiting.ids(), [5, 3, 4, 2, 1]);
        assert_eq!(waiting.pop(true), Some(next(5, false)));
        assert_eq!(waiting.pop(true), Some(next(3, true)));
        assert_eq!(waiting.pop(true), Some(next(4, true)));
        assert_eq!(waiting.pop(true), Some(next(2, true)));
        assert_eq!(waiting.pop(true), Some(next(1, true)));
    }

    #[test]
    fn an_idle_queue_gives_a_turn_to_those_the_user_started_by_hand_and_to_nobody_else() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Finishing, false);
        waiting.push(2, Rank::High, false);
        waiting.push_by_hand(3, Rank::Normal);
        waiting.push_by_hand(4, Rank::Normal);
        // Answered by the user, which is not a start by hand: it waits for the queue.
        waiting.push_answered(5, Rank::Normal, How::default());
        assert_eq!(waiting.eligible(false), 2);
        assert_eq!(waiting.eligible(true), 5);
        assert!(waiting.next_is_finishing(true));
        assert!(!waiting.next_is_finishing(false));
        assert_eq!(waiting.ids_asking_while_idle(), [3, 4]);
        // Idle: the file to be finished, the one of high priority and the one answered wait;
        // those started by hand go.
        assert_eq!(waiting.pop(false), Some(next(3, true)));
        assert_eq!(waiting.pop(false), Some(next(4, true)));
        assert_eq!(waiting.pop(false), None);
        assert_eq!(waiting.eligible(false), 0);
        assert!(waiting.ids_asking_while_idle().is_empty());
        assert_eq!(waiting.len(), 3);
        // Running: the rest, in their order.
        assert_eq!(turns(&mut waiting), [1, 2, 5]);
    }

    #[test]
    fn a_stop_of_the_queue_holds_back_those_the_user_started_by_hand_until_they_are_started_again() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Normal, false);
        waiting.push(2, Rank::Low, false);
        waiting.push_by_hand(3, Rank::Low);
        // Started by hand while it waited: the rank of its own is the one it had, whatever
        // the start says.
        waiting.push_by_hand(1, Rank::High);
        // Given another priority meanwhile: that is the rank of its own from then on.
        waiting.push_by_hand(4, Rank::Normal);
        waiting.rank(4, Rank::High);
        // A file that is only to be finished, started by hand: its own rank stays that.
        waiting.push(5, Rank::Finishing, false);
        waiting.push_by_hand(5, Rank::Normal);
        assert_eq!(waiting.ids(), [3, 1, 4, 5, 2]);
        assert_eq!(waiting.ids_asking_while_idle(), [3, 1, 4, 5]);

        // The queue is stopped: nobody asks while it is idle, and each stands among those of
        // its own rank, where its asking puts it, without the user's word.
        waiting.stopped();
        assert!(waiting.ids_asking_while_idle().is_empty());
        assert_eq!(waiting.eligible(false), 0);
        assert_eq!(waiting.pop(false), None);
        assert_eq!(waiting.ids(), [5, 4, 1, 2, 3]);
        assert_eq!(waiting.eligible(true), 5);
        // Stopped again, with nobody started by hand: nothing moves.
        waiting.stopped();
        assert_eq!(waiting.ids(), [5, 4, 1, 2, 3]);
        // The user starts one by hand once more: it asks again, and it alone.
        waiting.push_by_hand(2, Rank::Low);
        assert_eq!(waiting.ids_asking_while_idle(), [2]);
        assert_eq!(waiting.pop(false), Some(next(2, true)));
        assert_eq!(waiting.pop(false), None);
        // Running: the rest, in their order, none of them with the user's word.
        assert_eq!(waiting.pop(true), Some(next(5, false)));
        assert_eq!(waiting.pop(true), Some(next(4, false)));
        assert_eq!(turns(&mut waiting), [1, 3]);
    }

    #[test]
    fn what_the_user_answered_waits_with_the_download_for_its_turn() {
        let start_over = How {
            start_over: true,
            ..How::default()
        };
        let keep = How {
            keep_despite_mismatch: true,
            ..How::default()
        };
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Normal, false);
        waiting.push_answered(2, Rank::Normal, start_over);
        // A file that is kept as it is needs no connection, and goes before the others.
        waiting.push_answered(3, Rank::Finishing, keep);
        // An answer to a download that waits in the line already: it keeps its place, the
        // user's word is noted, and so is the answer.
        waiting.push_answered(1, Rank::High, start_over);
        // Asking for it once more takes nothing of the answer away.
        waiting.push(2, Rank::Normal, true);

        assert_eq!(
            waiting.pop(true),
            Some(Next {
                id: 3,
                by_user: true,
                how: keep
            })
        );
        assert_eq!(
            waiting.pop(true),
            Some(Next {
                id: 1,
                by_user: true,
                how: start_over
            })
        );
        assert_eq!(
            waiting.pop(true),
            Some(Next {
                id: 2,
                by_user: true,
                how: start_over
            })
        );
        // A download that left the line and comes back has nothing of an answer with it.
        waiting.push_answered(4, Rank::Normal, start_over);
        assert!(waiting.remove(4));
        waiting.push(4, Rank::Normal, false);
        assert_eq!(waiting.pop(true), Some(next(4, false)));
    }

    #[test]
    fn a_download_that_is_given_another_priority_keeps_its_turn_among_those_of_the_new_one() {
        let mut waiting = Waiting::default();
        for id in 1..=4 {
            waiting.push(id, Rank::Normal, false);
        }
        waiting.push(5, Rank::High, false);
        waiting.push(6, Rank::Finishing, false);
        waiting.push_by_hand(7, Rank::Normal);
        // The third is raised. It goes before the fifth, which was high all along and asked
        // after it. The first is lowered.
        waiting.rank(3, Rank::High);
        waiting.rank(1, Rank::Low);
        // One whose file is only to be finished stays first, whatever priority it is given,
        // and one the user started by hand stays among those.
        waiting.rank(6, Rank::Low);
        waiting.rank(7, Rank::Low);
        // One that does not wait is given nothing.
        waiting.rank(99, Rank::High);
        assert_eq!(turns(&mut waiting), [6, 7, 3, 5, 2, 4, 1]);
    }

    #[test]
    fn a_download_that_leaves_the_line_is_not_given_a_place() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Normal, false);
        waiting.push(2, Rank::Normal, false);
        assert!(waiting.contains(2));
        assert!(waiting.remove(2));
        assert!(!waiting.remove(2));
        assert!(!waiting.contains(2));
        // It comes back at the end, like anybody who asks.
        waiting.push(3, Rank::Normal, false);
        waiting.push(2, Rank::Normal, false);
        assert_eq!(turns(&mut waiting), [1, 3, 2]);
    }

    #[test]
    fn downloads_put_at_the_head_go_before_those_that_asked_and_the_order_on_record_is_followed() {
        let mut waiting = Waiting::default();
        waiting.push(1, Rank::Normal, false);
        waiting.push(2, Rank::Normal, false);
        waiting.push(3, Rank::High, false);
        waiting.push_by_hand(4, Rank::Normal);
        // A queue that was stopped puts its downloads back at the head of their ranks, in the
        // order it puts them: 5 before 6, and 6 before the 1 that asked; 7 before the 3 of
        // its own rank. One that waited already moves to the head.
        waiting.push_at_the_head(5, Rank::Normal);
        waiting.push_at_the_head(6, Rank::Normal);
        waiting.push_at_the_head(7, Rank::High);
        waiting.push_at_the_head(2, Rank::Normal);
        assert_eq!(waiting.ids(), [4, 7, 3, 5, 6, 2, 1]);
        // The user starts one of them by hand: it goes among those started by hand.
        waiting.push_by_hand(6, Rank::Normal);
        assert_eq!(waiting.ids(), [4, 6, 7, 3, 5, 2, 1]);
        // The order on record changed: those named stand in the order named among their
        // ranks; one that is not named keeps its number, before them.
        waiting.follow(&[2, 99, 1, 3, 6, 7, 4]);
        assert_eq!(waiting.ids(), [6, 4, 3, 7, 5, 2, 1]);
        // Everything out, in that order, with what was said of each.
        let drained = waiting.drain();
        assert_eq!(
            drained
                .iter()
                .map(|(id, standing)| (*id, standing.rank, standing.by_user))
                .collect::<Vec<_>>(),
            [
                (6, Rank::ByUser, true),
                (4, Rank::ByUser, true),
                (3, Rank::High, false),
                (7, Rank::High, false),
                (5, Rank::Normal, false),
                (2, Rank::Normal, false),
                (1, Rank::Normal, false),
            ]
        );
        assert!(waiting.is_empty());
        // Taken in by another line as each stood: the ranks and the user's words hold, and
        // a stop there holds back those the user started by hand, among their own ranks.
        let mut other = Waiting::default();
        other.push(8, Rank::High, false);
        for (id, standing) in drained {
            other.push_as_it_stood(id, standing);
        }
        assert_eq!(other.ids(), [6, 4, 8, 3, 7, 5, 2, 1]);
        assert_eq!(other.ids_asking_while_idle(), [6, 4]);
        other.stopped();
        assert_eq!(other.ids(), [8, 3, 7, 6, 4, 5, 2, 1]);
        assert!(other.ids_asking_while_idle().is_empty());
    }

    /// One thing that happens to the line.
    #[derive(Debug, Clone)]
    enum Step {
        Push(u64, u8, bool),
        PushByHand(u64, u8),
        PushAtTheHead(u64, u8),
        Remove(u64),
        Rank(u64, u8),
        Pop(bool),
        Follow(Vec<u64>),
        Stopped,
    }

    fn rank_of(number: u8) -> Rank {
        [Rank::Finishing, Rank::High, Rank::Normal, Rank::Low][usize::from(number % 4)]
    }

    fn steps() -> impl Strategy<Value = Vec<Step>> {
        let step = prop_oneof![
            5 => (0_u64..12, any::<u8>(), any::<bool>()).prop_map(|(id, rank, by_user)| Step::Push(id, rank, by_user)),
            2 => (0_u64..12, any::<u8>()).prop_map(|(id, own)| Step::PushByHand(id, own)),
            1 => (0_u64..12, any::<u8>()).prop_map(|(id, rank)| Step::PushAtTheHead(id, rank)),
            1 => (0_u64..12).prop_map(Step::Remove),
            2 => (0_u64..12, any::<u8>()).prop_map(|(id, rank)| Step::Rank(id, rank)),
            3 => any::<bool>().prop_map(Step::Pop),
            1 => proptest::collection::vec(0_u64..12, 0..12).prop_map(Step::Follow),
            1 => Just(Step::Stopped),
        ];
        proptest::collection::vec(step, 1..80)
    }

    /// The line as a plain list: (id, rank, asked, by the user, the rank of its own).
    type Plain = Vec<(u64, Rank, i64, bool, Rank)>;

    proptest! {
        /// Whatever happens to the line, the next turn is that of the download of the first
        /// rank that asked first, among those that may ask; and a download is in the line once
        /// or not at all.
        #[test]
        fn the_line_is_the_plain_list_of_those_who_asked_sorted_by_rank(steps in steps()) {
            let mut waiting = Waiting::default();
            let mut plain: Plain = Vec::new();
            // The askings count up from 0; those put at the head count up from far below.
            let mut askings = 0_i64;
            let mut head = -1_000_000_i64;
            for step in steps {
                match step {
                    Step::Push(id, rank, by_user) => {
                        let rank = rank_of(rank);
                        waiting.push(id, rank, by_user);
                        match plain.iter_mut().find(|(known, ..)| *known == id) {
                            Some(place) => place.3 |= by_user,
                            None => {
                                askings += 1;
                                plain.push((id, rank, askings, by_user, rank));
                            }
                        }
                    }
                    Step::PushByHand(id, own) => {
                        let own = rank_of(own);
                        waiting.push_by_hand(id, own);
                        match plain.iter_mut().find(|(known, ..)| *known == id) {
                            Some(place) => {
                                place.3 = true;
                                if place.1 != Rank::ByUser {
                                    askings += 1;
                                    place.1 = Rank::ByUser;
                                    place.2 = askings;
                                }
                            }
                            None => {
                                askings += 1;
                                plain.push((id, Rank::ByUser, askings, true, own));
                            }
                        }
                    }
                    Step::PushAtTheHead(id, rank) => {
                        let rank = rank_of(rank);
                        waiting.push_at_the_head(id, rank);
                        head += 1;
                        let by_user = plain.iter().find(|(known, ..)| *known == id).is_some_and(|place| place.3);
                        plain.retain(|(known, ..)| *known != id);
                        plain.push((id, rank, head, by_user, rank));
                    }
                    Step::Stopped => {
                        waiting.stopped();
                        for place in plain.iter_mut().filter(|place| place.1 == Rank::ByUser) {
                            place.1 = place.4;
                            place.3 = false;
                        }
                    }
                    Step::Follow(ids) => {
                        waiting.follow(&ids);
                        for id in ids {
                            if let Some(place) = plain.iter_mut().find(|(known, ..)| *known == id) {
                                askings += 1;
                                place.2 = askings;
                            }
                        }
                    }
                    Step::Remove(id) => {
                        let was_there = plain.iter().any(|(known, ..)| *known == id);
                        prop_assert_eq!(waiting.remove(id), was_there);
                        plain.retain(|(known, ..)| *known != id);
                    }
                    Step::Rank(id, rank) => {
                        waiting.rank(id, rank_of(rank));
                        if let Some(place) = plain.iter_mut().find(|(known, ..)| *known == id) {
                            if place.4 != Rank::Finishing {
                                place.4 = rank_of(rank);
                            }
                            if !matches!(place.1, Rank::Finishing | Rank::ByUser) {
                                place.1 = rank_of(rank);
                            }
                        }
                    }
                    Step::Pop(running) => {
                        let may_ask = |place: &&(u64, Rank, i64, bool, Rank)| running || place.1 == Rank::ByUser;
                        let first = plain.iter().filter(may_ask).copied().min_by_key(|(_, rank, asked, ..)| (*rank, *asked));
                        prop_assert_eq!(waiting.next_is_finishing(running), first.is_some_and(|(_, rank, ..)| rank == Rank::Finishing));
                        // Those who ask while the queue is idle, in the order of their turns.
                        let mut asking: Vec<(Rank, i64, u64)> = plain
                            .iter()
                            .filter(|place| place.1 == Rank::ByUser)
                            .map(|(id, rank, asked, ..)| (*rank, *asked, *id))
                            .collect();
                        asking.sort_unstable();
                        prop_assert_eq!(waiting.ids_asking_while_idle(), asking.iter().map(|(_, _, id)| *id).collect::<Vec<_>>());
                        let expected = first.map(|(id, _, _, by_user, _)| next(id, by_user));
                        prop_assert_eq!(waiting.pop(running), expected);
                        prop_assert_eq!(waiting.eligible(running), plain.iter().filter(may_ask).count().saturating_sub(usize::from(first.is_some())));
                        if let Some((id, ..)) = first {
                            plain.retain(|(known, ..)| *known != id);
                        }
                    }
                }
                prop_assert_eq!(waiting.len(), plain.len());
                prop_assert_eq!(waiting.is_empty(), plain.is_empty());
                let mut in_order = plain.clone();
                in_order.sort_by_key(|(_, rank, asked, ..)| (*rank, *asked));
                prop_assert_eq!(waiting.ids(), in_order.iter().map(|(id, ..)| *id).collect::<Vec<_>>());
            }
        }
    }
}
