//! Who gets a free place: the chooser of Decision G (docs/phase-6-plan.md, sections 2.7 and
//! 4.5; docs/roadmap.md, D103), a pure function of what the queues are at one moment.
//!
//! A free place goes to a queue that has a download waiting for it and a place of its own left
//! under its ceiling, and only while the whole, the mode's ceiling or the user's, has one left:
//!
//! 1. A queue whose next download has a file that is only to be finished goes before every
//!    other: it holds every byte, needs no connection, and is short.
//! 2. Where the whole allows two places or more, every queue that waits gets one place before
//!    any queue gets a second, whatever the priorities: the floor.
//! 3. The higher priority goes first.
//! 4. Among queues of one priority the place goes to the one that got a place the longest ago,
//!    so that the places go round and none of them starves; and where none of them has had one,
//!    to the one with the lower number.
//!
//! In Economy, with one place, priority alone decides. What a queue's ceiling is against the
//! mode's, and what an idle queue lets ask, is the caller's to say: a candidate here is a queue
//! with its places and its waiting counted as they are to be counted.

use ipc_protocol::Priority;

/// A queue as the chooser sees it at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) id: i64,
    pub(crate) priority: Priority,
    /// The most downloads of the queue at work at once: its own ceiling.
    pub(crate) ceiling: usize,
    /// How many of its downloads are at work.
    pub(crate) active: usize,
    /// How many of its downloads may ask for a place at this moment.
    pub(crate) waiting: usize,
    /// When the queue last got a place, as a number that grows with every giving; 0 for a
    /// queue that never got one.
    pub(crate) last_given: u64,
    /// Whether the download whose turn it is next has a file that is only to be finished.
    pub(crate) finishing_next: bool,
}

impl Candidate {
    /// Whether the queue can take a place at this moment.
    const fn can_take_one(&self) -> bool {
        self.waiting > 0 && self.active < self.ceiling
    }
}

/// The weight of a priority: the higher goes first.
const fn weight(priority: Priority) -> u8 {
    match priority {
        Priority::High => 2,
        Priority::Normal => 1,
        Priority::Low => 0,
    }
}

/// The queue the next free place goes to, or `None` where no place is free or nobody can take
/// one. `whole` is the ceiling on everything at work, and `at_work` how many are.
pub(crate) fn choose(whole: usize, at_work: usize, candidates: &[Candidate]) -> Option<i64> {
    if at_work >= whole {
        return None;
    }
    let able: Vec<&Candidate> = candidates.iter().filter(|queue| queue.can_take_one()).collect();
    if able.is_empty() {
        return None;
    }
    // A file that is only to be finished first; then the floor, where the whole has room for
    // more than one; then the priority, the turn, and the number.
    let finishing: Vec<&Candidate> = able
        .iter()
        .copied()
        .filter(|queue| queue.finishing_next)
        .collect();
    let considered: Vec<&Candidate> = if !finishing.is_empty() {
        finishing
    } else if whole >= 2 && able.iter().any(|queue| queue.active == 0) {
        able.iter().copied().filter(|queue| queue.active == 0).collect()
    } else {
        able
    };
    considered
        .into_iter()
        .min_by_key(|queue| {
            (
                std::cmp::Reverse(weight(queue.priority)),
                queue.last_given,
                queue.id,
            )
        })
        .map(|queue| queue.id)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn queue(id: i64, priority: Priority, ceiling: usize, active: usize, waiting: usize) -> Candidate {
        Candidate {
            id,
            priority,
            ceiling,
            active,
            waiting,
            last_given: 0,
            finishing_next: false,
        }
    }

    /// Gives places until none is free or nobody can take one, as the service does: each
    /// giving puts one more of the queue at work and one fewer waiting, and notes the turn.
    /// A queue has at most one download whose file is only to be finished, which the first
    /// place it gets takes up. Returns the queues in the order the places went to them.
    fn give_every_place(whole: usize, at_work: usize, candidates: &mut [Candidate]) -> Vec<i64> {
        let mut given = Vec::new();
        let mut at_work = at_work;
        let mut tick = candidates.iter().map(|queue| queue.last_given).max().unwrap_or(0);
        while let Some(chosen) = choose(whole, at_work, candidates) {
            let queue = candidates.iter_mut().find(|queue| queue.id == chosen).unwrap();
            queue.active += 1;
            queue.waiting -= 1;
            queue.finishing_next = false;
            tick += 1;
            queue.last_given = tick;
            at_work += 1;
            given.push(chosen);
            assert!(given.len() <= 64, "the giving does not end");
        }
        given
    }

    #[test]
    fn no_place_is_given_where_the_whole_has_none_or_nobody_waits_or_every_ceiling_is_reached() {
        let waiting = [queue(1, Priority::High, 2, 0, 3)];
        assert_eq!(choose(0, 0, &waiting), None);
        assert_eq!(choose(3, 3, &waiting), None);
        assert_eq!(choose(3, 0, &[]), None);
        assert_eq!(choose(3, 0, &[queue(1, Priority::High, 2, 0, 0)]), None);
        assert_eq!(choose(3, 0, &[queue(1, Priority::High, 2, 2, 5)]), None);
        assert_eq!(choose(3, 0, &waiting), Some(1));
    }

    #[test]
    fn priority_decides_between_queues_and_in_economy_it_decides_alone() {
        let mut queues = [
            queue(1, Priority::Low, 5, 0, 9),
            queue(2, Priority::High, 5, 0, 9),
            queue(3, Priority::Normal, 5, 0, 9),
        ];
        // One place: the high queue, and nothing of a floor.
        assert_eq!(choose(1, 0, &queues), Some(2));
        assert_eq!(give_every_place(1, 0, &mut queues), [2]);
        // Three more places with the floor: the two others get one each first, by priority,
        // and the last place goes to the highest again.
        assert_eq!(give_every_place(4, 1, &mut queues), [3, 1, 2]);
    }

    #[test]
    fn among_one_priority_the_places_go_round_from_the_queue_that_waited_longest() {
        let mut queues = [
            queue(1, Priority::Normal, 5, 0, 9),
            queue(2, Priority::Normal, 5, 0, 9),
            queue(3, Priority::Normal, 5, 0, 9),
        ];
        assert_eq!(give_every_place(5, 0, &mut queues), [1, 2, 3, 1, 2]);
        // Two places come back, and the queue that got one the longest ago is the third.
        queues[0].active -= 1;
        queues[2].active -= 1;
        assert_eq!(give_every_place(5, 3, &mut queues), [3, 1]);
    }

    #[test]
    fn a_file_that_is_only_to_be_finished_goes_before_everything_and_a_ceiling_holds() {
        let mut finishing = queue(1, Priority::Low, 1, 0, 2);
        finishing.finishing_next = true;
        let queues = [finishing, queue(2, Priority::High, 5, 0, 5)];
        assert_eq!(choose(5, 0, &queues), Some(1));
        // Its ceiling of one is reached: the other queue gets the rest.
        let mut after = queues;
        after[0].active = 1;
        after[0].waiting = 1;
        assert_eq!(give_every_place(5, 1, &mut after), [2, 2, 2, 2]);
    }

    fn any_candidate(id: i64) -> impl Strategy<Value = Candidate> {
        (
            prop::sample::select(&[Priority::Low, Priority::Normal, Priority::High][..]),
            1_usize..=5,
            0_usize..=2,
            0_usize..=6,
            0_u64..4,
            any::<bool>(),
        )
            .prop_map(
                move |(priority, ceiling, active, waiting, last_given, finishing_next)| Candidate {
                    id,
                    priority,
                    ceiling,
                    active: active.min(ceiling),
                    waiting,
                    last_given,
                    finishing_next,
                },
            )
    }

    fn any_queues() -> impl Strategy<Value = Vec<Candidate>> {
        (1_usize..=6).prop_flat_map(|count| {
            (0..count)
                .map(|index| any_candidate(i64::try_from(index).unwrap() + 1))
                .collect::<Vec<_>>()
        })
    }

    proptest! {
        /// Whatever the queues are: no queue goes over its ceiling, the whole does not go over
        /// the mode's, every queue that waits has a place when the whole allows as many as
        /// there are such queues, and every place that can be given is given.
        #[test]
        fn the_ceilings_hold_and_the_floor_holds_and_nothing_is_left_ungiven(
            whole in 0_usize..=5,
            mut queues in any_queues(),
        ) {
            let at_work: usize = queues.iter().map(|queue| queue.active).sum();
            let waited: Vec<i64> = queues.iter().filter(|queue| queue.waiting > 0).map(|queue| queue.id).collect();
            let given = give_every_place(whole, at_work, &mut queues);
            let at_work_now: usize = queues.iter().map(|queue| queue.active).sum();
            prop_assert!(at_work_now <= whole.max(at_work));
            for queue in &queues {
                prop_assert!(queue.active <= queue.ceiling, "{queue:?}");
            }
            // The floor: with room for every queue that waited, each has a place.
            if whole >= 2 && at_work == 0 && whole >= waited.len() {
                for queue in queues.iter().filter(|queue| waited.contains(&queue.id)) {
                    prop_assert!(queue.active >= 1, "{queue:?} has no place of {whole}");
                }
            }
            // Nothing is left: either the whole is full, or nobody can take a place.
            let full = at_work_now >= whole;
            let nobody = queues.iter().all(|queue| !queue.can_take_one());
            prop_assert!(full || nobody, "{given:?} {queues:?}");
        }

        /// Among queues of one priority with room enough, the places go round: no queue has
        /// two more than another.
        #[test]
        fn among_equal_priorities_the_places_go_round(
            count in 1_usize..=5,
            whole in 1_usize..=5,
        ) {
            let mut queues: Vec<Candidate> = (1..=count)
                .map(|id| queue(i64::try_from(id).unwrap(), Priority::Normal, 5, 0, 9))
                .collect();
            give_every_place(whole, 0, &mut queues);
            let most = queues.iter().map(|queue| queue.active).max().unwrap();
            let fewest = queues.iter().map(|queue| queue.active).min().unwrap();
            prop_assert!(most - fewest <= 1, "{queues:?}");
            prop_assert_eq!(queues.iter().map(|queue| queue.active).sum::<usize>(), whole);
        }

        /// In Economy the one place goes to the highest priority that waits.
        #[test]
        fn in_economy_priority_alone_decides(mut queues in any_queues()) {
            for queue in &mut queues {
                queue.active = 0;
                queue.finishing_next = false;
            }
            let chosen = choose(1, 0, &queues);
            let highest = queues
                .iter()
                .filter(|queue| queue.can_take_one())
                .map(|queue| weight(queue.priority))
                .max();
            match (chosen, highest) {
                (Some(id), Some(weight_of_the_best)) => {
                    let queue = queues.iter().find(|queue| queue.id == id).unwrap();
                    prop_assert_eq!(weight(queue.priority), weight_of_the_best);
                }
                (None, None) => {}
                (chosen, highest) => prop_assert!(false, "{chosen:?} {highest:?} {queues:?}"),
            }
        }
    }
}
