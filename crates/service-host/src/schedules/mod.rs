//! The schedules (docs/phase-6-plan.md, section 4.3; docs/roadmap.md, D102 and D106): when the
//! queues of a schedule start and stop, in the time the clock on the wall shows, and what a
//! start holds in force while its window lasts.
//!
//! This module is the part that reads the clock and the calendar, with `jiff`, which no other
//! crate of the workspace names (section 4.1 of the plan; the architecture check holds the
//! rule): the evaluation of a day ([`day`]), the judgement of what is due of a schedule at a
//! moment ([`judge`]), the holds in force ([`holds`]), and the slices the timer sleeps in. What
//! a firing does to the queues, the engine and the record is the download service's
//! (`downloads/schedule_commands.rs`), which asks here what is due and when to wake.
//!
//! **The judgement** reads a schedule's record, and beside it one thing the service knows:
//! its times, whether it is enabled, when its start and its stop last fired, and when its
//! times were written in this run, if they were. The occurrence that began last is the one
//! that counts. Its start is due while its window is open and the start has not fired for it
//! (`last_start_fired_at` before the occurrence's start); past its window, the occurrence is
//! skipped, once, with a line in the log, unless the schedule's times were written after the
//! window had ended, in which case the occurrence was never the schedule's and nothing is said
//! (the fifty-fifth run of the workflow saw a schedule made two minutes before its start warn
//! of the day before). Its stop is due when its window has ended, the start
//! had fired for it and the stop has not. A window without a stop is open from its start until
//! the queues have nothing left to do, which the service judges, and ends then: that end is
//! written as the stop's firing. Because the judgement is of the record, a start of the engine
//! inside a window, a slice that ends after the machine slept, and a change of the schedule
//! are all the same case: what the record says is due, is due.
//!
//! **The timer** is one sleep, towards the earliest moment of interest of any enabled schedule,
//! in slices of at most sixty seconds: a machine that sleeps may not move its monotonic clock,
//! so after each slice the clock on the wall is read again (docs/download-engine.md, section
//! 17). With no schedule enabled there is no timer at all.

pub(crate) mod day;
pub(crate) mod holds;

use std::time::Duration;

use ipc_protocol::Recurrence;
use jiff::Timestamp;
use jiff::tz::TimeZone;

pub(crate) use day::{Occurrence, Times};
pub(crate) use holds::Holds;

/// The longest the timer sleeps at a stretch.
pub(crate) const SLICE: Duration = Duration::from_secs(60);

/// The clock on the wall and the zone of the machine, as the schedules read them: the
/// system's, or a test's own.
pub(crate) trait Wall: Send + Sync {
    fn now(&self) -> Timestamp;
    fn zone(&self) -> TimeZone;

    /// The day the clock shows, as `YYYY-MM-DD`: the `{date}` of a rule for the name of a file
    /// (docs/phase-6-plan.md, section 4.6).
    fn today(&self) -> String {
        let day = self.zone().to_datetime(self.now()).date();
        format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
    }
}

/// The system's clock and its zone. The zone is read from the system, and read again at most
/// five minutes after it was last read (`jiff` keeps it that long): a machine whose zone changes
/// is evaluated in the new zone from the first slice after that.
pub(crate) struct SystemWall;

impl Wall for SystemWall {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn zone(&self) -> TimeZone {
        TimeZone::system()
    }
}

/// What is known of a schedule's firings, in milliseconds since 1970: what its record says,
/// and when its times were written in this run of the engine, if they were.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Fired {
    pub(crate) start: Option<i64>,
    pub(crate) stop: Option<i64>,
    /// When the schedule was made, or its times were last changed, in this run of the engine;
    /// `None` for a schedule read from the record at the start. An occurrence whose window had
    /// ended by then is not the schedule's: nothing of it was missed, and nothing is said of
    /// it. (The record does not hold the moment, so a schedule made and left before its first
    /// occurrence, with the engine started again in between, may have the occurrence before
    /// its making called skipped once at that start.)
    pub(crate) written: Option<i64>,
}

impl Fired {
    /// Whether a firing is on record at or after `moment`.
    fn at_or_after(fired: Option<i64>, moment: Timestamp) -> bool {
        fired.is_some_and(|fired| fired >= moment.as_millisecond())
    }

    /// Whether the schedule's times were written in this run at or after `moment`, so that an
    /// occurrence that had ended by `moment` was never the schedule's.
    fn written_at_or_after(self, moment: Timestamp) -> bool {
        Self::at_or_after(self.written, moment)
    }
}

/// What is due of a schedule now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Due {
    /// Its start: the window of this occurrence is open, and the start has not fired for it.
    Start(Occurrence),
    /// Its stop: the window of this occurrence has ended, the start had fired for it and the
    /// stop has not.
    Stop(Occurrence),
}

/// What the judgement found of a schedule at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Judgement {
    pub(crate) due: Option<Due>,
    /// An occurrence whose window passed with its start unfired: the start is skipped.
    pub(crate) skipped: Option<Occurrence>,
    /// The occurrence whose window is open: its start fired, and its stop has not; a window
    /// without a stop ends when the queues have nothing left, which the service watches for.
    pub(crate) open: Option<Occurrence>,
    /// The next moment the start fires, after what is due now.
    pub(crate) next_start: Option<Timestamp>,
    /// The next moment the stop fires: the open window's, or the next occurrence's.
    pub(crate) next_stop: Option<Timestamp>,
}

impl Judgement {
    /// The moment the timer wakes for this schedule: the stop of its open window, or its next
    /// start, whichever comes first. What is due now wakes it at once.
    pub(crate) fn wake_at(&self) -> Option<Timestamp> {
        if self.due.is_some() {
            return Some(Timestamp::MIN);
        }
        let stop = self.open.and_then(|open| open.stop);
        match (stop, self.next_start) {
            (Some(stop), Some(start)) => Some(stop.min(start)),
            (Some(moment), None) | (None, Some(moment)) => Some(moment),
            (None, None) => None,
        }
    }
}

/// Judges what is due of a schedule at `now`, in `zone`, from its times and the record of its
/// firings. A schedule that is disabled is not judged: nothing of it is due.
pub(crate) fn judge(times: &Times, fired: Fired, zone: &TimeZone, now: Timestamp) -> Judgement {
    let (latest, next) = times.around(zone, now);
    let mut judgement = Judgement {
        next_start: next.map(|occurrence| occurrence.start),
        next_stop: next.and_then(|occurrence| occurrence.stop),
        ..Judgement::default()
    };
    let Some(latest) = latest else {
        return judgement;
    };
    let start_fired = Fired::at_or_after(fired.start, latest.start);
    // The window ended: the stop fired, or the queues had nothing left; written at or after the
    // start in either case.
    let window_ended = Fired::at_or_after(fired.stop, latest.start);
    match latest.stop {
        Some(stop) => {
            if !start_fired {
                if now < stop {
                    judgement.due = Some(Due::Start(latest));
                    judgement.next_stop = Some(stop);
                } else if !fired.written_at_or_after(stop) {
                    // The window passed with the start unfired, and the schedule had it: one
                    // whose times were written after the window had ended never had it.
                    judgement.skipped = Some(latest);
                }
            } else if !window_ended {
                if now >= stop {
                    judgement.due = Some(Due::Stop(latest));
                } else {
                    judgement.open = Some(latest);
                    judgement.next_stop = Some(stop);
                }
            }
        }
        None => {
            if !start_fired {
                judgement.due = Some(Due::Start(latest));
            } else if !window_ended {
                judgement.open = Some(latest);
            }
        }
    }
    judgement
}

/// Whether a schedule fires once and is done: fired, or skipped, for good.
pub(crate) fn is_done_for_good(recurrence: &Recurrence, judgement: &Judgement) -> bool {
    matches!(recurrence, Recurrence::Once)
        && judgement.due.is_none()
        && judgement.open.is_none()
        && judgement.next_start.is_none()
}

/// How long the timer sleeps towards `wake_at`: until then, and at most one slice.
pub(crate) fn slice(now: Timestamp, wake_at: Timestamp) -> Duration {
    let until = wake_at.duration_since(now);
    if until.is_negative() {
        return Duration::ZERO;
    }
    Duration::try_from(until).unwrap_or(SLICE).min(SLICE)
}

#[cfg(test)]
mod tests {
    use super::day::{at, shown};
    use super::*;

    fn berlin() -> TimeZone {
        jiff::tz::db().get("Europe/Berlin").expect("Europe/Berlin")
    }

    fn daily(start: &str, stop: Option<&str>) -> Times {
        Times::of(start, stop, &Recurrence::Daily).expect("the times")
    }

    fn fired_at(zone: &TimeZone, start: Option<&str>, stop: Option<&str>) -> Fired {
        Fired {
            start: start.map(|clock| at(zone, clock).as_millisecond()),
            stop: stop.map(|clock| at(zone, clock).as_millisecond()),
            written: None,
        }
    }

    #[test]
    fn a_start_is_due_inside_its_window_until_it_has_fired_and_the_stop_when_the_window_ends() {
        let zone = berlin();
        let times = daily("23:00", Some("02:00"));
        // Before the window: nothing is due; the timer wakes for the start.
        let before = judge(&times, Fired::default(), &zone, at(&zone, "2027-06-10T22:00"));
        assert_eq!(before.due, None);
        assert_eq!(shown(&zone, before.wake_at().unwrap()), "2027-06-10T23:00");
        assert_eq!(shown(&zone, before.next_stop.unwrap()), "2027-06-11T02:00");
        // Inside it, unfired: the start is due, however late it is found (a minute, or two hours).
        for now in ["2027-06-10T23:00", "2027-06-10T23:01", "2027-06-11T01:00"] {
            let inside = judge(&times, Fired::default(), &zone, at(&zone, now));
            assert!(matches!(inside.due, Some(Due::Start(_))), "{now}: {inside:?}");
            assert_eq!(inside.wake_at(), Some(Timestamp::MIN));
        }
        // Fired at its start: the window is open; the timer wakes for the stop.
        let fired = fired_at(&zone, Some("2027-06-10T23:00"), None);
        let open = judge(&times, fired, &zone, at(&zone, "2027-06-11T01:00"));
        assert_eq!(open.due, None);
        assert_eq!(shown(&zone, open.open.unwrap().start), "2027-06-10T23:00");
        assert_eq!(shown(&zone, open.wake_at().unwrap()), "2027-06-11T02:00");
        assert_eq!(shown(&zone, open.next_start.unwrap()), "2027-06-11T23:00");
        // The window ended: the stop is due, now and until it has fired.
        for now in ["2027-06-11T02:00", "2027-06-11T09:00"] {
            let ended = judge(&times, fired, &zone, at(&zone, now));
            assert!(matches!(ended.due, Some(Due::Stop(_))), "{now}: {ended:?}");
        }
        // Both fired: nothing is due until the next start, and the stop before it is the next
        // occurrence's.
        let done = fired_at(&zone, Some("2027-06-10T23:00"), Some("2027-06-11T02:00"));
        let rest = judge(&times, done, &zone, at(&zone, "2027-06-11T09:00"));
        assert_eq!(
            rest,
            Judgement {
                next_start: Some(at(&zone, "2027-06-11T23:00")),
                next_stop: Some(at(&zone, "2027-06-12T02:00")),
                ..Judgement::default()
            }
        );
        // The next evening the start is due again: yesterday's firing was before this start.
        let again = judge(&times, done, &zone, at(&zone, "2027-06-11T23:30"));
        assert!(matches!(again.due, Some(Due::Start(_))), "{again:?}");
    }

    #[test]
    fn a_schedule_written_after_a_window_had_ended_never_had_that_window() {
        let zone = berlin();
        // Made at 16:06 for 16:08 to 16:10 every day: the day before's window is nobody's,
        // and nothing is skipped; the start to wake for is today's.
        let times = daily("16:08", Some("16:10"));
        let written = Fired {
            written: Some(at(&zone, "2027-06-10T16:06").as_millisecond()),
            ..Fired::default()
        };
        let fresh = judge(&times, written, &zone, at(&zone, "2027-06-10T16:06"));
        assert_eq!((fresh.due, fresh.skipped, fresh.open), (None, None, None));
        assert_eq!(shown(&zone, fresh.wake_at().unwrap()), "2027-06-10T16:08");
        // Read from the record at a start, with no word of when it was written, the same
        // moment finds the window of the day before passed unfired: that one is skipped.
        let read = judge(&times, Fired::default(), &zone, at(&zone, "2027-06-10T16:06"));
        assert_eq!(shown(&zone, read.skipped.unwrap().start), "2027-06-09T16:08");
        // Written while today's window is open: the start is due, as for a schedule without a
        // stop whose start has passed today (docs/roadmap.md, D106, point 1).
        let open = judge(&times, written, &zone, at(&zone, "2027-06-10T16:09"));
        assert!(matches!(open.due, Some(Due::Start(_))), "{open:?}");
        // Written after today's window too: today's is nobody's either, and tomorrow's is the
        // one to wake for.
        let later = Fired {
            written: Some(at(&zone, "2027-06-10T16:30").as_millisecond()),
            ..Fired::default()
        };
        let past = judge(&times, later, &zone, at(&zone, "2027-06-10T16:30"));
        assert_eq!((past.due, past.skipped), (None, None));
        assert_eq!(shown(&zone, past.wake_at().unwrap()), "2027-06-11T16:08");
        // A window that passed after the times were written is the schedule's, and skipped.
        let missed = judge(&times, written, &zone, at(&zone, "2027-06-11T09:00"));
        assert_eq!(shown(&zone, missed.skipped.unwrap().start), "2027-06-10T16:08");
    }

    #[test]
    fn a_window_that_passed_unfired_is_skipped_and_one_without_a_stop_stays_open_until_it_ends() {
        let zone = berlin();
        let times = daily("23:00", Some("02:00"));
        // Found after the window, unfired: skipped, and the next start is the one to wake for.
        let late = judge(&times, Fired::default(), &zone, at(&zone, "2027-06-11T09:00"));
        assert_eq!(late.due, None);
        assert_eq!(shown(&zone, late.skipped.unwrap().start), "2027-06-10T23:00");
        assert_eq!(shown(&zone, late.wake_at().unwrap()), "2027-06-11T23:00");

        // Without a stop, the start is due whenever it is found unfired, and the window stays
        // open, with nothing to wake for but the next start, until its end is written.
        let endless = daily("23:00", None);
        let late = judge(&endless, Fired::default(), &zone, at(&zone, "2027-06-11T09:00"));
        assert!(matches!(late.due, Some(Due::Start(_))), "{late:?}");
        let fired = fired_at(&zone, Some("2027-06-11T09:00"), None);
        let open = judge(&endless, fired, &zone, at(&zone, "2027-06-11T10:00"));
        assert_eq!(open.due, None);
        assert_eq!(shown(&zone, open.open.unwrap().start), "2027-06-10T23:00");
        assert_eq!(open.next_stop, None);
        assert_eq!(shown(&zone, open.wake_at().unwrap()), "2027-06-11T23:00");
        let ended = fired_at(&zone, Some("2027-06-11T09:00"), Some("2027-06-11T11:00"));
        let closed = judge(&endless, ended, &zone, at(&zone, "2027-06-11T12:00"));
        assert_eq!(closed.due, None);
        assert_eq!(closed.open, None);
    }

    #[test]
    fn a_schedule_that_fires_once_is_done_for_good_when_it_has_fired_or_was_skipped() {
        let zone = berlin();
        let once = Times::of("2027-06-10T23:00", Some("2027-06-11T02:00"), &Recurrence::Once).unwrap();
        let before = judge(&once, Fired::default(), &zone, at(&zone, "2027-06-10T12:00"));
        assert!(!is_done_for_good(&Recurrence::Once, &before));
        assert_eq!(shown(&zone, before.wake_at().unwrap()), "2027-06-10T23:00");
        let fired = fired_at(&zone, Some("2027-06-10T23:00"), None);
        let open = judge(&once, fired, &zone, at(&zone, "2027-06-11T01:00"));
        assert!(!is_done_for_good(&Recurrence::Once, &open));
        let done = fired_at(&zone, Some("2027-06-10T23:00"), Some("2027-06-11T02:00"));
        let after = judge(&once, done, &zone, at(&zone, "2027-06-11T03:00"));
        assert!(is_done_for_good(&Recurrence::Once, &after));
        assert_eq!(after.wake_at(), None);
        let skipped = judge(&once, Fired::default(), &zone, at(&zone, "2027-06-11T03:00"));
        assert!(skipped.skipped.is_some());
        assert!(is_done_for_good(&Recurrence::Once, &skipped));
        // A daily schedule is never done for good.
        let daily = judge(
            &daily("23:00", Some("02:00")),
            done,
            &zone,
            at(&zone, "2027-06-11T03:00"),
        );
        assert!(!is_done_for_good(&Recurrence::Daily, &daily));
    }

    #[test]
    fn the_timer_sleeps_towards_the_next_moment_and_at_most_one_slice() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        let soon = now.checked_add(jiff::Span::new().seconds(15)).unwrap();
        let late = now.checked_add(jiff::Span::new().hours(5)).unwrap();
        assert_eq!(slice(now, soon), Duration::from_secs(15));
        assert_eq!(slice(now, late), SLICE);
        assert_eq!(slice(now, now), Duration::ZERO);
        assert_eq!(slice(soon, now), Duration::ZERO);
        assert_eq!(slice(now, Timestamp::MIN), Duration::ZERO);
    }
}
