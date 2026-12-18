//! The evaluation of a day (docs/phase-6-plan.md, section 4.3; docs/roadmap.md, D102): when a
//! schedule's window begins and ends, as instants, from the times the clock on the wall shows
//! and the zone the machine is in.
//!
//! Three rules settle what the clock cannot: a time a day never shows, because the clock was
//! put forward over it, fires at the first instant after the hour that was skipped; a time a day
//! shows twice, because the clock was put back, fires once, at the first; and a window whose
//! stop is before its start spans midnight. The zone is given to every evaluation, so that the
//! tests run in the zones of Decision F whatever the machine's is, and so that a machine whose
//! zone changes is evaluated in the new one from the next slice on.

use ipc_protocol::{ClockTime, Recurrence, Weekday};
use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};

/// How far from today the evaluation looks for an occurrence, in days: a week and a day, so
/// that a weekly schedule with one day is found in either direction.
const DAYS_LOOKED_AT: i64 = 8;

/// The times of a schedule, as its record has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Times {
    start: ClockTime,
    stop: Option<ClockTime>,
    recurrence: Recurrence,
}

/// One occurrence of a schedule: the instant its start fires, and the instant its stop fires
/// where it has one. A schedule without a stop has a window that ends when its queues have
/// nothing left to do, which no clock says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Occurrence {
    pub(crate) start: Timestamp,
    pub(crate) stop: Option<Timestamp>,
}

impl Times {
    /// Reads the times of a record. `None` where a text is not a time in its form, which the
    /// words refuse and the table cannot: a record written by something that is not this
    /// build.
    pub(crate) fn of(start: &str, stop: Option<&str>, recurrence: &Recurrence) -> Option<Self> {
        let start = ClockTime::parse(start)?;
        let stop = match stop {
            Some(stop) => Some(ClockTime::parse(stop)?),
            None => None,
        };
        let fires_once = matches!(recurrence, Recurrence::Once);
        if start.day.is_some() != fires_once || stop.is_some_and(|stop| stop.day.is_some() != fires_once) {
            return None;
        }
        Some(Self {
            start,
            stop,
            recurrence: recurrence.clone(),
        })
    }

    /// Whether an occurrence of the schedule begins on `day`.
    fn begins_on(&self, day: Date) -> bool {
        match &self.recurrence {
            Recurrence::Once => self.start.day == Some(calendar(day)),
            Recurrence::Daily => true,
            Recurrence::Weekly { days } => days.contains(&weekday_of(day)),
        }
    }

    /// The occurrence that begins on `day`, if one does. A day the calendar skipped as a whole,
    /// as Samoa skipped 2011-12-30, has no minute at all and no occurrence: the first instant
    /// after it belongs to the next day, which has an occurrence of its own.
    fn occurrence_on(&self, zone: &TimeZone, day: Date) -> Option<Occurrence> {
        if !self.begins_on(day) {
            return None;
        }
        let start = instant_of(zone, day, time_of(self.start));
        if zone.to_datetime(start).date() != day {
            return None;
        }
        let stop = self.stop.and_then(|stop| {
            let on = match stop.day {
                // A schedule that fires once names the day its window ends.
                Some((year, month, day_of_month)) => date(year, month, day_of_month)?,
                // A stop before the start, on the clock, is on the next day.
                None if (stop.hour, stop.minute) > (self.start.hour, self.start.minute) => day,
                None => day.tomorrow().ok()?,
            };
            // The clock can bring a stop to the instant of its start, and no earlier: a window
            // from 02:30 to 02:45 on the day the clock skips that hour begins and ends at 03:00.
            Some(instant_of(zone, on, time_of(stop)).max(start))
        });
        Some(Occurrence { start, stop })
    }

    /// The occurrence that began last, at or before `now`, and the one that begins next.
    pub(crate) fn around(&self, zone: &TimeZone, now: Timestamp) -> (Option<Occurrence>, Option<Occurrence>) {
        if let Recurrence::Once = self.recurrence {
            // The one occurrence there is, on the day its start names, however long ago.
            let only = self
                .start
                .day
                .and_then(|(year, month, day_of_month)| date(year, month, day_of_month))
                .and_then(|day| self.occurrence_on(zone, day));
            return match only {
                Some(occurrence) if occurrence.start <= now => (Some(occurrence), None),
                Some(occurrence) => (None, Some(occurrence)),
                None => (None, None),
            };
        }
        let today = zone.to_datetime(now).date();
        let mut latest = None;
        let mut next = None;
        for back in 0..=DAYS_LOOKED_AT {
            let Some(day) = today.checked_sub(jiff::Span::new().days(back)).ok() else {
                break;
            };
            if let Some(occurrence) = self.occurrence_on(zone, day)
                && occurrence.start <= now
            {
                latest = Some(occurrence);
                break;
            }
        }
        for ahead in 0..=DAYS_LOOKED_AT {
            let Some(day) = today.checked_add(jiff::Span::new().days(ahead)).ok() else {
                break;
            };
            if let Some(occurrence) = self.occurrence_on(zone, day)
                && occurrence.start > now
            {
                next = Some(occurrence);
                break;
            }
        }
        (latest, next)
    }
}

/// The instant at which a day's clock shows `time` in `zone`: the one instant where the clock
/// shows it once; the first of two where the clock was put back over it; and where the clock
/// was put forward over it, so that the day never shows it, the first instant after the hour
/// that was skipped.
pub(crate) fn instant_of(zone: &TimeZone, day: Date, time: Time) -> Timestamp {
    let civil = day.to_datetime(time);
    let ambiguous = zone.to_ambiguous_timestamp(civil);
    match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { offset } => offset.to_timestamp(civil).unwrap_or(Timestamp::MAX),
        AmbiguousOffset::Fold { before, after } => {
            let first = before.to_timestamp(civil).unwrap_or(Timestamp::MAX);
            let second = after.to_timestamp(civil).unwrap_or(Timestamp::MAX);
            first.min(second)
        }
        AmbiguousOffset::Gap { before, after } => {
            // Read with the offset that holds after the jump, the time falls before it: the
            // jump is the next transition from there, and the first instant the clock shows.
            let read_after = after.to_timestamp(civil).unwrap_or(Timestamp::MAX);
            zone.following(read_after).next().map_or_else(
                || before.to_timestamp(civil).unwrap_or(Timestamp::MAX),
                |jump| jump.timestamp(),
            )
        }
    }
}

/// A day of the calendar as a time names it.
fn calendar(day: Date) -> (u16, u8, u8) {
    (
        u16::try_from(day.year()).unwrap_or(0),
        u8::try_from(day.month()).unwrap_or(0),
        u8::try_from(day.day()).unwrap_or(0),
    )
}

/// A day of the calendar, where the numbers name one.
fn date(year: u16, month: u8, day: u8) -> Option<Date> {
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()
}

/// The time of the clock, without its day.
fn time_of(clock: ClockTime) -> Time {
    Time::new(
        i8::try_from(clock.hour).unwrap_or(0),
        i8::try_from(clock.minute).unwrap_or(0),
        0,
        0,
    )
    .unwrap_or(Time::midnight())
}

fn weekday_of(day: Date) -> Weekday {
    match day.weekday() {
        jiff::civil::Weekday::Monday => Weekday::Monday,
        jiff::civil::Weekday::Tuesday => Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => Weekday::Thursday,
        jiff::civil::Weekday::Friday => Weekday::Friday,
        jiff::civil::Weekday::Saturday => Weekday::Saturday,
        jiff::civil::Weekday::Sunday => Weekday::Sunday,
    }
}

/// The clock of `zone` at `timestamp`, as a test reads it: `YYYY-MM-DDTHH:MM`.
#[cfg(test)]
pub(crate) fn shown(zone: &TimeZone, timestamp: Timestamp) -> String {
    let civil: jiff::civil::DateTime = zone.to_datetime(timestamp);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute()
    )
}

/// An instant a test names by the clock of `zone`, read as a schedule's time is, and resolved
/// as a start would be.
#[cfg(test)]
pub(crate) fn at(zone: &TimeZone, clock: &str) -> Timestamp {
    let time = ClockTime::parse(clock).expect("a time of the clock with its day");
    let (year, month, day_of_month) = time.day.expect("a day");
    instant_of(
        zone,
        date(year, month, day_of_month).expect("a day"),
        time_of(time),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str) -> TimeZone {
        jiff::tz::db().get(name).expect(name)
    }

    fn daily(start: &str, stop: Option<&str>) -> Times {
        Times::of(start, stop, &Recurrence::Daily).expect("the times of a daily schedule")
    }

    fn weekly(start: &str, stop: Option<&str>, days: &[Weekday]) -> Times {
        Times::of(start, stop, &Recurrence::Weekly { days: days.to_vec() })
            .expect("the times of a weekly schedule")
    }

    fn once(start: &str, stop: Option<&str>) -> Times {
        Times::of(start, stop, &Recurrence::Once).expect("the times of a schedule that fires once")
    }

    /// An occurrence as the clock of `zone` shows it: its start and its stop.
    fn clock_of(zone: &TimeZone, occurrence: Option<Occurrence>) -> Option<(String, Option<String>)> {
        occurrence.map(|occurrence| {
            (
                shown(zone, occurrence.start),
                occurrence.stop.map(|stop| shown(zone, stop)),
            )
        })
    }

    #[test]
    fn a_time_the_clock_skips_fires_at_the_first_instant_after_the_hour_that_was_skipped() {
        // Berlin, 2027-03-28: at 02:00 CET the clock goes to 03:00 CEST.
        let berlin = zone("Europe/Berlin");
        let times = daily("02:30", None);
        let (latest, next) = times.around(&berlin, at(&berlin, "2027-03-28T01:00"));
        assert_eq!(
            clock_of(&berlin, latest),
            Some(("2027-03-27T02:30".to_owned(), None))
        );
        let next = next.expect("the next start");
        assert_eq!(shown(&berlin, next.start), "2027-03-28T03:00");
        // Which is the instant of the jump, and not half an hour later.
        assert_eq!(
            next.start,
            at(&berlin, "2027-03-28T01:00")
                .checked_add(jiff::Span::new().hours(1))
                .unwrap()
        );
        // The day after, the clock shows 02:30 again.
        let (_, after) = times.around(&berlin, next.start);
        assert_eq!(
            shown(&berlin, after.expect("the start after").start),
            "2027-03-29T02:30"
        );

        // New York, 2027-03-14: at 02:00 EST the clock goes to 03:00 EDT. The same rule.
        let new_york = zone("America/New_York");
        let (_, next) = daily("02:30", Some("02:45")).around(&new_york, at(&new_york, "2027-03-14T00:00"));
        let next = next.expect("the next start");
        assert_eq!(shown(&new_york, next.start), "2027-03-14T03:00");
        // A window the jump swallows begins and ends at the instant of the jump.
        assert_eq!(next.stop, Some(next.start));
    }

    #[test]
    fn a_time_the_clock_shows_twice_fires_once_at_the_first_and_so_does_a_stop_between_the_two() {
        // Berlin, 2027-10-31: at 03:00 CEST the clock goes back to 02:00 CET, so 02:30 is shown
        // twice, an hour apart.
        let berlin = zone("Europe/Berlin");
        let times = daily("02:30", Some("02:45"));
        let (_, next) = times.around(&berlin, at(&berlin, "2027-10-31T00:00"));
        let next = next.expect("the next start");
        assert_eq!(shown(&berlin, next.start), "2027-10-31T02:30");
        let stop = next.stop.expect("the stop");
        assert_eq!(shown(&berlin, stop), "2027-10-31T02:45");
        // The first of the two: a quarter of an hour apart, and not an hour and a quarter.
        assert_eq!(stop.duration_since(next.start).as_mins(), 15);
        // Seen from the second 02:30, which is an hour later on the wall, the occurrence of the
        // day has begun already, and the next is the day after.
        let second_showing = next.start.checked_add(jiff::Span::new().hours(1)).unwrap();
        assert_eq!(shown(&berlin, second_showing), "2027-10-31T02:30");
        let (latest, after) = times.around(&berlin, second_showing);
        assert_eq!(latest, Some(next));
        assert_eq!(
            shown(&berlin, after.expect("the start after").start),
            "2027-11-01T02:30"
        );

        // New York, 2027-11-07: the same, at 02:00 EDT back to 01:00 EST, for 01:30.
        let new_york = zone("America/New_York");
        let (_, next) = daily("01:30", None).around(&new_york, at(&new_york, "2027-11-07T00:00"));
        let next = next.expect("the next start");
        assert_eq!(shown(&new_york, next.start), "2027-11-07T01:30");
        assert_eq!(
            next.start
                .duration_since(at(&new_york, "2027-11-07T00:00"))
                .as_mins(),
            90
        );
    }

    #[test]
    fn a_window_whose_stop_is_before_its_start_spans_midnight() {
        let kolkata = zone("Asia/Kolkata");
        let times = daily("23:00", Some("02:00"));
        // At one in the morning the window that began the evening before is the latest.
        let (latest, next) = times.around(&kolkata, at(&kolkata, "2027-06-10T01:00"));
        assert_eq!(
            clock_of(&kolkata, latest),
            Some(("2027-06-09T23:00".to_owned(), Some("2027-06-10T02:00".to_owned())))
        );
        assert_eq!(
            clock_of(&kolkata, next),
            Some(("2027-06-10T23:00".to_owned(), Some("2027-06-11T02:00".to_owned())))
        );
        // A zone without a change of the clock: every day is twenty-four hours.
        let (latest, next) = (latest.unwrap(), next.unwrap());
        assert_eq!(next.start.duration_since(latest.start).as_hours(), 24);
    }

    #[test]
    fn a_weekly_schedule_begins_on_its_days_and_a_schedule_that_fires_once_on_its_day() {
        let kolkata = zone("Asia/Kolkata");
        // 2027-06-10 is a Thursday.
        let times = weekly("09:00", Some("17:00"), &[Weekday::Monday, Weekday::Thursday]);
        let (latest, next) = times.around(&kolkata, at(&kolkata, "2027-06-10T12:00"));
        assert_eq!(
            clock_of(&kolkata, latest),
            Some(("2027-06-10T09:00".to_owned(), Some("2027-06-10T17:00".to_owned())))
        );
        assert_eq!(
            clock_of(&kolkata, next),
            Some(("2027-06-14T09:00".to_owned(), Some("2027-06-14T17:00".to_owned())))
        );
        // On a day that is not one of its days, the latest is the last of its days.
        let (latest, next) = times.around(&kolkata, at(&kolkata, "2027-06-12T12:00"));
        assert_eq!(shown(&kolkata, latest.unwrap().start), "2027-06-10T09:00");
        assert_eq!(shown(&kolkata, next.unwrap().start), "2027-06-14T09:00");
        // One day a week: found a week back and a week ahead.
        let sundays = weekly("00:30", None, &[Weekday::Sunday]);
        let (latest, next) = sundays.around(&kolkata, at(&kolkata, "2027-06-13T00:00"));
        assert_eq!(shown(&kolkata, latest.unwrap().start), "2027-06-06T00:30");
        assert_eq!(shown(&kolkata, next.unwrap().start), "2027-06-13T00:30");

        let one_night = once("2027-06-10T23:00", Some("2027-06-11T06:00"));
        let (latest, next) = one_night.around(&kolkata, at(&kolkata, "2027-06-10T12:00"));
        assert_eq!(latest, None);
        assert_eq!(
            clock_of(&kolkata, next),
            Some(("2027-06-10T23:00".to_owned(), Some("2027-06-11T06:00".to_owned())))
        );
        let (latest, next) = one_night.around(&kolkata, at(&kolkata, "2027-06-11T12:00"));
        assert_eq!(shown(&kolkata, latest.unwrap().start), "2027-06-10T23:00");
        assert_eq!(next, None);
        // Long after, it is still the latest: it is the only one there is.
        let (latest, next) = one_night.around(&kolkata, at(&kolkata, "2027-09-11T12:00"));
        assert!(latest.is_some());
        assert_eq!(next, None);
    }

    #[test]
    fn a_day_that_was_skipped_has_no_occurrence_and_the_next_day_has_one() {
        // Samoa went from 2011-12-29 to 2011-12-31: there was no 2011-12-30 at all.
        let apia = zone("Pacific/Apia");
        let times = daily("12:00", None);
        let (latest, next) = times.around(&apia, at(&apia, "2011-12-29T18:00"));
        assert_eq!(shown(&apia, latest.unwrap().start), "2011-12-29T12:00");
        let next = next.unwrap();
        assert_eq!(shown(&apia, next.start), "2011-12-31T12:00");
        // Two days of the calendar apart, and twenty-four hours of the clock apart: the day
        // that was skipped took no time, and fired nothing.
        assert_eq!(next.start.duration_since(latest.unwrap().start).as_hours(), 24);
        // The day Samoa went straight from the 29th to the 31st: the first instant after
        // the day that was skipped belongs to the 31st, and is nobody's start.
        assert_eq!(shown(&apia, at(&apia, "2011-12-30T12:00")), "2011-12-31T00:00");
    }

    #[test]
    fn the_times_of_a_record_are_read_in_their_form_and_in_no_other() {
        assert!(Times::of("02:30", Some("06:00"), &Recurrence::Daily).is_some());
        assert!(Times::of("2027-03-28T02:30", None, &Recurrence::Once).is_some());
        // A day where none belongs, none where one does, and a text that is no time.
        assert!(Times::of("2027-03-28T02:30", None, &Recurrence::Daily).is_none());
        assert!(Times::of("02:30", None, &Recurrence::Once).is_none());
        assert!(Times::of("02:30", Some("2027-03-28T06:00"), &Recurrence::Daily).is_none());
        assert!(Times::of("2:30", None, &Recurrence::Daily).is_none());
    }
}
