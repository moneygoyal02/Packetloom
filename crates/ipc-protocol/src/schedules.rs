//! Schedules: when queues start and stop, in the time the clock on the wall shows, and what a
//! start holds in force while its window lasts (docs/phase-6-plan.md, sections 4.3 and 4.7).
//!
//! A time is written as the clock shows it, `HH:MM`, and a schedule that fires once names its
//! day with it, `YYYY-MM-DDTHH:MM`. Whether a day has that time, and which instant it is, the
//! engine decides with the zone the machine is in when the time comes (docs/roadmap.md,
//! D102); here the form is checked, and the ranges of its numbers.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{ErrorBody, ResourceMode, limits};

vocabulary! {
    /// A day of the week, as a weekly schedule names its days.
    pub enum Weekday {
        Monday => "monday",
        Tuesday => "tuesday",
        Wednesday => "wednesday",
        Thursday => "thursday",
        Friday => "friday",
        Saturday => "saturday",
        Sunday => "sunday",
    }
}

/// How often a schedule fires.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Recurrence {
    /// Once, on the day its start names. A schedule that has fired is disabled by its firing.
    Once,
    /// Every day.
    Daily,
    /// On the days named, at least one.
    Weekly { days: Vec<Weekday> },
}

vocabulary! {
    /// What happens when a schedule's window ends with nothing left for its queues to do.
    /// `sleep` and `shutdown` are words of the vocabulary that no engine serves yet: a schedule
    /// that names one is refused as `unsupported` until the installer of Phase 12 brings them
    /// (docs/roadmap.md, D98).
    #[derive(Default)]
    pub enum OnComplete {
        #[default]
        None => "none",
        /// The program quits, as `--quit` has it quit with nothing at work.
        QuitApp => "quit_app",
        Sleep => "sleep",
        Shutdown => "shutdown",
    }
}

/// What a start holds in force for as long as the window lasts, beside starting the queues.
/// Both may be left out. What is held is not written into the settings: `settings.get` says
/// it as `in_force`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct StartActions {
    /// A limit on bytes a second for everything, held while the window lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// A mode, held while the window lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ResourceMode>,
}

impl StartActions {
    fn validate(&self) -> Result<(), ErrorBody> {
        limits::speed_limit("on_start.speed_limit", self.speed_limit)
    }
}

/// A schedule as the engine says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Schedule {
    pub id: u64,
    pub name: String,
    /// When the window begins: `HH:MM`, or `YYYY-MM-DDTHH:MM` for a schedule that fires once.
    pub start: String,
    /// When the window ends, in the same form. Left out: when the queues have nothing left to
    /// do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    pub recurrence: Recurrence,
    /// The queues the schedule starts and stops, at least one.
    pub queues: Vec<u64>,
    pub on_start: StartActions,
    pub on_complete: OnComplete,
    pub enabled: bool,
    /// The next moment the start fires, in milliseconds since 1970, as the engine computes it
    /// with the machine's zone. Left out for a schedule that is disabled or has fired for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_start: Option<u64>,
    /// The next moment the stop fires, likewise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_stop: Option<u64>,
    /// When the start last fired. Left out: never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_start_fired_at: Option<u64>,
    /// When the stop last fired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_stop_fired_at: Option<u64>,
}

/// What `schedules.list` answers with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SchedulesResult {
    /// Every schedule, in the order they were made.
    pub schedules: Vec<Schedule>,
}

/// The parameters of `schedules.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct CreateScheduleParams {
    /// 1 to 64 characters.
    pub name: String,
    /// `HH:MM`; for a schedule that fires once, `YYYY-MM-DDTHH:MM`, a moment that has not
    /// passed.
    pub start: String,
    /// In the form of the start. Left out: the window ends when the queues have nothing left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    pub recurrence: Recurrence,
    /// At least one queue, at most 64, none of them twice.
    pub queues: Vec<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_start: Option<StartActions>,
    /// Left out: nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_complete: Option<OnComplete>,
    /// Left out: enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl CreateScheduleParams {
    /// Checks the limits that the types cannot express.
    ///
    /// # Errors
    ///
    /// If the name is empty or too long, a time is not in its form, the recurrence names no
    /// day, no queue or too many are named, or a number is outside its range.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::name("name", &self.name)?;
        check_recurrence(&self.recurrence)?;
        check_time("start", &self.start, &self.recurrence)?;
        if let Some(stop) = &self.stop {
            check_time("stop", stop, &self.recurrence)?;
            check_window(&self.start, stop)?;
        }
        check_queues(&self.queues)?;
        if let Some(actions) = &self.on_start {
            actions.validate()?;
        }
        Ok(())
    }
}

vocabulary! {
    /// What `schedules.update` can take away from a schedule.
    pub enum ScheduleClear {
        /// The stop: the window ends when the queues have nothing left to do.
        Stop => "stop",
        /// The limit the start holds.
        SpeedLimit => "speed_limit",
        /// The mode the start holds.
        Mode => "mode",
    }
}

/// The parameters of `schedules.update`: what is to change of one schedule. A field that is
/// left out stays as it is. `on_start` replaces what the start holds as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct UpdateScheduleParams {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<Recurrence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queues: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_start: Option<StartActions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_complete: Option<OnComplete>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// What the schedule is to have none of any more. Taking a value away is said here, by
    /// name: a field that is left out, or `null`, says nothing in any request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<Vec<ScheduleClear>>,
}

impl UpdateScheduleParams {
    /// A request that changes nothing of schedule `id`, to be filled in.
    pub const fn of(id: u64) -> Self {
        Self {
            id,
            name: None,
            start: None,
            stop: None,
            recurrence: None,
            queues: None,
            on_start: None,
            on_complete: None,
            enabled: None,
            clear: None,
        }
    }

    /// Checks the limits that the types cannot express. A time is checked against the
    /// recurrence the request names, or as a time of any recurrence where it names none: the
    /// engine checks it again against the recurrence on record.
    ///
    /// # Errors
    ///
    /// As for `schedules.create`, and if something is both given a value and taken away.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(name) = &self.name {
            limits::name("name", name)?;
        }
        if let Some(recurrence) = &self.recurrence {
            check_recurrence(recurrence)?;
        }
        if let Some(start) = &self.start {
            check_time_of_any("start", start, self.recurrence.as_ref())?;
        }
        if let Some(stop) = &self.stop {
            check_time_of_any("stop", stop, self.recurrence.as_ref())?;
        }
        if let (Some(start), Some(stop)) = (&self.start, &self.stop) {
            check_window(start, stop)?;
        }
        if let Some(queues) = &self.queues {
            check_queues(queues)?;
        }
        if let Some(actions) = &self.on_start {
            actions.validate()?;
        }
        let cleared = self.clear.as_deref().unwrap_or_default();
        if cleared.len() > ScheduleClear::ALL.len() {
            return Err(ErrorBody::bad_request("clear names something more than once"));
        }
        for what in cleared {
            let given_a_value = match what {
                ScheduleClear::Stop => self.stop.is_some(),
                ScheduleClear::SpeedLimit => {
                    self.on_start.is_some_and(|actions| actions.speed_limit.is_some())
                }
                ScheduleClear::Mode => self.on_start.is_some_and(|actions| actions.mode.is_some()),
            };
            if given_a_value {
                return Err(ErrorBody::bad_request(format!(
                    "{what} cannot be given a value and be cleared in one request"
                )));
            }
        }
        Ok(())
    }

    /// Whether the request takes `what` away from the schedule.
    pub fn clears(&self, what: ScheduleClear) -> bool {
        self.clear.as_ref().is_some_and(|cleared| cleared.contains(&what))
    }

    /// True when applying the request would change nothing.
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.start.is_none()
            && self.stop.is_none()
            && self.recurrence.is_none()
            && self.queues.is_none()
            && self.on_start.is_none()
            && self.on_complete.is_none()
            && self.enabled.is_none()
            && self.clear.as_ref().is_none_or(Vec::is_empty)
    }
}

/// A time of the clock, read from its form: `HH:MM`, or `YYYY-MM-DDTHH:MM` with a day. The
/// day is one the calendar can have; whether its month has that day, the engine decides with
/// the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTime {
    /// The day, as year, month and day of the month, where the time names one.
    pub day: Option<(u16, u8, u8)>,
    pub hour: u8,
    pub minute: u8,
}

impl ClockTime {
    /// Reads a time from its form. `None` where the text is not in the form.
    pub fn parse(text: &str) -> Option<Self> {
        let (day, clock) = match text.len() {
            5 => (None, text),
            16 => {
                let (date, clock) = text.split_at(10);
                let clock = clock.strip_prefix('T')?;
                let (year, rest) = date.split_at(4);
                let (month, rest) = rest.strip_prefix('-')?.split_at(2);
                let day_of_month = rest.strip_prefix('-')?;
                let year = digits(year)?;
                let month = digits(month)?;
                let day_of_month = digits(day_of_month)?;
                if !(1..=12).contains(&month) || !(1..=31).contains(&day_of_month) || year < 1970 {
                    return None;
                }
                (
                    Some((
                        u16::try_from(year).ok()?,
                        u8::try_from(month).ok()?,
                        u8::try_from(day_of_month).ok()?,
                    )),
                    clock,
                )
            }
            _ => return None,
        };
        let (hour, minute) = clock.split_at(2);
        let minute = minute.strip_prefix(':')?;
        let hour = digits(hour)?;
        let minute = digits(minute)?;
        if hour > 23 || minute > 59 {
            return None;
        }
        Some(Self {
            day,
            hour: u8::try_from(hour).ok()?,
            minute: u8::try_from(minute).ok()?,
        })
    }
}

/// A run of decimal digits as a number; `None` for anything else.
fn digits(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn check_recurrence(recurrence: &Recurrence) -> Result<(), ErrorBody> {
    if let Recurrence::Weekly { days } = recurrence {
        if days.is_empty() {
            return Err(ErrorBody::bad_request(
                "recurrence.days must name at least one day",
            ));
        }
        if days.len() > Weekday::ALL.len() {
            return Err(ErrorBody::bad_request(
                "recurrence.days names a day more than once",
            ));
        }
    }
    Ok(())
}

/// A time in the form its recurrence asks for: with a day for a schedule that fires once, and
/// without one otherwise.
fn check_time(field: &str, text: &str, recurrence: &Recurrence) -> Result<(), ErrorBody> {
    let time = ClockTime::parse(text).ok_or_else(|| {
        ErrorBody::bad_request(format!(
            "{field} must be a time of the clock, HH:MM, or a day with one, YYYY-MM-DDTHH:MM"
        ))
    })?;
    let fires_once = matches!(recurrence, Recurrence::Once);
    if fires_once != time.day.is_some() {
        return Err(ErrorBody::bad_request(if fires_once {
            format!("{field} must name its day for a schedule that fires once")
        } else {
            format!("{field} must name no day for a schedule that fires again")
        }));
    }
    Ok(())
}

/// A time of a request that may name no recurrence: in the form of the recurrence it names,
/// or in either form where it names none.
fn check_time_of_any(field: &str, text: &str, recurrence: Option<&Recurrence>) -> Result<(), ErrorBody> {
    match recurrence {
        Some(recurrence) => check_time(field, text, recurrence),
        None => ClockTime::parse(text).map(|_| ()).ok_or_else(|| {
            ErrorBody::bad_request(format!(
                "{field} must be a time of the clock, HH:MM, or a day with one, YYYY-MM-DDTHH:MM"
            ))
        }),
    }
}

/// A window that is a window: the stop is not the start, and a window with days ends after it
/// begins. A stop before the start of a schedule that fires again spans midnight, and is
/// a window too. The engine checks a request that names one of the two against the other on
/// record, with the same rule ([`check_window`] is `pub` for it).
///
/// # Errors
///
/// `bad_request` where the two are one moment, or the stop of a schedule that fires once
/// comes before its start.
pub fn check_window(start: &str, stop: &str) -> Result<(), ErrorBody> {
    let (Some(begins), Some(ends)) = (ClockTime::parse(start), ClockTime::parse(stop)) else {
        // Each has been held to its form before this.
        return Ok(());
    };
    if begins == ends {
        return Err(ErrorBody::bad_request("stop must be another time than start"));
    }
    if let (Some(first), Some(last)) = (begins.day, ends.day)
        && (last, ends.hour, ends.minute) < (first, begins.hour, begins.minute)
    {
        return Err(ErrorBody::bad_request(
            "stop must come after start for a schedule that fires once",
        ));
    }
    Ok(())
}

fn check_queues(queues: &[u64]) -> Result<(), ErrorBody> {
    if queues.is_empty() || queues.len() > limits::SCHEDULE_QUEUES_MOST {
        return Err(ErrorBody::bad_request(format!(
            "queues must name between 1 and {}",
            limits::SCHEDULE_QUEUES_MOST
        )));
    }
    for (index, queue) in queues.iter().enumerate() {
        limits::whole("queues", *queue)?;
        if queues[..index].contains(queue) {
            return Err(ErrorBody::bad_request("queues names a queue more than once"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn daily(start: &str, stop: Option<&str>) -> CreateScheduleParams {
        CreateScheduleParams {
            name: "Nights".to_owned(),
            start: start.to_owned(),
            stop: stop.map(str::to_owned),
            recurrence: Recurrence::Daily,
            queues: vec![1],
            on_start: None,
            on_complete: None,
            enabled: None,
        }
    }

    fn refused(error: ErrorBody) -> String {
        assert_eq!(error.code, ErrorCode::BadRequest);
        error.message
    }

    #[test]
    fn a_time_of_the_clock_is_read_from_its_form_and_from_nothing_else() {
        assert_eq!(
            ClockTime::parse("02:30"),
            Some(ClockTime {
                day: None,
                hour: 2,
                minute: 30
            })
        );
        assert_eq!(
            ClockTime::parse("2027-03-28T02:30"),
            Some(ClockTime {
                day: Some((2027, 3, 28)),
                hour: 2,
                minute: 30
            })
        );
        for wrong in [
            "2:30",
            "24:00",
            "23:60",
            "02-30",
            "02:30:00",
            "2027-13-01T02:30",
            "2027-03-00T02:30",
            "2027-03-28 02:30",
            "1969-12-31T23:59",
            "",
            "aa:bb",
            "２３:００",
        ] {
            assert_eq!(ClockTime::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_form_of_a_time_follows_the_recurrence() {
        assert!(daily("23:00", Some("02:00")).validate().is_ok());
        assert_eq!(
            refused(daily("2027-03-28T02:30", None).validate().unwrap_err()),
            "start must name no day for a schedule that fires again"
        );
        let once = CreateScheduleParams {
            recurrence: Recurrence::Once,
            ..daily("02:30", None)
        };
        assert_eq!(
            refused(once.validate().unwrap_err()),
            "start must name its day for a schedule that fires once"
        );
        let once_with_a_day = CreateScheduleParams {
            recurrence: Recurrence::Once,
            ..daily("2027-03-28T02:30", Some("2027-03-28T06:00"))
        };
        assert!(once_with_a_day.validate().is_ok());
        // A window is a window: the stop is another time, and for a schedule that fires once
        // it comes after the start. A stop before the start of a daily schedule spans
        // midnight.
        assert_eq!(
            refused(daily("23:00", Some("23:00")).validate().unwrap_err()),
            "stop must be another time than start"
        );
        assert!(daily("23:00", Some("02:00")).validate().is_ok());
        let ends_first = CreateScheduleParams {
            recurrence: Recurrence::Once,
            ..daily("2027-03-28T02:30", Some("2027-03-27T06:00"))
        };
        assert_eq!(
            refused(ends_first.validate().unwrap_err()),
            "stop must come after start for a schedule that fires once"
        );
        let both_in_an_update = UpdateScheduleParams {
            start: Some("08:00".to_owned()),
            stop: Some("08:00".to_owned()),
            ..UpdateScheduleParams::of(4)
        };
        assert_eq!(
            refused(both_in_an_update.validate().unwrap_err()),
            "stop must be another time than start"
        );
        assert_eq!(
            refused(daily("2:30", None).validate().unwrap_err()),
            "start must be a time of the clock, HH:MM, or a day with one, YYYY-MM-DDTHH:MM"
        );
    }

    #[test]
    fn a_weekly_schedule_names_its_days_once_and_a_schedule_its_queues() {
        let weekly = CreateScheduleParams {
            recurrence: Recurrence::Weekly { days: vec![] },
            ..daily("02:30", None)
        };
        assert_eq!(
            refused(weekly.validate().unwrap_err()),
            "recurrence.days must name at least one day"
        );
        let no_queue = CreateScheduleParams {
            queues: vec![],
            ..daily("02:30", None)
        };
        assert_eq!(
            refused(no_queue.validate().unwrap_err()),
            "queues must name between 1 and 64"
        );
        let twice = CreateScheduleParams {
            queues: vec![1, 2, 1],
            ..daily("02:30", None)
        };
        assert_eq!(
            refused(twice.validate().unwrap_err()),
            "queues names a queue more than once"
        );
    }

    #[test]
    fn what_is_cleared_cannot_be_given_a_value_in_the_same_request() {
        let mut update = UpdateScheduleParams::of(4);
        assert!(update.is_empty());
        update.clear = Some(vec![ScheduleClear::Mode]);
        update.on_start = Some(StartActions {
            speed_limit: Some(65536),
            mode: None,
        });
        assert!(update.validate().is_ok());
        update.on_start = Some(StartActions {
            speed_limit: None,
            mode: Some(ResourceMode::Economy),
        });
        assert_eq!(
            refused(update.validate().unwrap_err()),
            "mode cannot be given a value and be cleared in one request"
        );
        // A time of an update that names no recurrence is taken in either form.
        let either = UpdateScheduleParams {
            start: Some("2027-03-28T02:30".to_owned()),
            ..UpdateScheduleParams::of(4)
        };
        assert!(either.validate().is_ok());
    }

    #[test]
    fn the_recurrence_and_the_end_of_a_window_are_written_as_words() {
        let weekly = Recurrence::Weekly {
            days: vec![Weekday::Monday, Weekday::Sunday],
        };
        assert_eq!(
            serde_json::to_string(&weekly).unwrap(),
            r#"{"kind":"weekly","days":["monday","sunday"]}"#
        );
        assert_eq!(
            serde_json::to_string(&Recurrence::Once).unwrap(),
            r#"{"kind":"once"}"#
        );
        assert_eq!(OnComplete::default(), OnComplete::None);
        assert_eq!(OnComplete::QuitApp.as_str(), "quit_app");
        assert!(serde_json::from_str::<Recurrence>(r#"{"kind":"weekly"}"#).is_err());
    }
}
