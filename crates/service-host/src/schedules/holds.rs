//! What the schedules hold in force (docs/phase-6-plan.md, section 4.3): a limit on bytes a
//! second for everything, and a mode, each in the place of the setting it stands beside while
//! a window lasts. The settings are untouched by it, and hold again when the window ends.
//!
//! Two windows may be open at once. Each is in the order its start fired, and the one that
//! started last holds: its limit where it holds one, and its mode where it holds one; where it
//! holds only one of the two, the other is the last window's that holds it. When a window ends,
//! its hold goes, and the windows before it hold again.

use ipc_protocol::{InForce, ResourceMode, StartActions};

/// The windows that are open, in the order their starts fired, each with what its start holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Holds {
    open: Vec<(u64, StartActions)>,
}

impl Holds {
    /// The open windows, each as the schedule that holds it and what it holds, from the one
    /// that started first to the one that started last. A window that holds nothing is left
    /// out: nothing of it is in force.
    pub(crate) fn of(windows: impl IntoIterator<Item = (u64, StartActions)>) -> Self {
        Self {
            open: windows
                .into_iter()
                .filter(|(_, actions)| actions.speed_limit.is_some() || actions.mode.is_some())
                .collect(),
        }
    }

    /// The limit in force by a schedule, where one holds one: the last window's that does.
    pub(crate) fn speed_limit(&self) -> Option<u64> {
        self.open
            .iter()
            .rev()
            .find_map(|(_, actions)| actions.speed_limit)
    }

    /// The mode in force by a schedule, where one holds one: the last window's that does.
    pub(crate) fn mode(&self) -> Option<ResourceMode> {
        self.open.iter().rev().find_map(|(_, actions)| actions.mode)
    }

    /// What holds in force beside the settings, as `settings.get` says it: the schedule whose
    /// window started last, with the limit and the mode in force. `None` while the settings
    /// alone hold.
    pub(crate) fn in_force(&self) -> Option<InForce> {
        let (schedule, _) = self.open.last()?;
        Some(InForce {
            schedule: *schedule,
            speed_limit: self.speed_limit(),
            mode: self.mode(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds(speed_limit: Option<u64>, mode: Option<ResourceMode>) -> StartActions {
        StartActions { speed_limit, mode }
    }

    #[test]
    fn the_window_that_started_last_holds_and_the_one_before_holds_again_when_it_ends() {
        assert_eq!(Holds::of([]).in_force(), None);
        // A window that holds nothing puts nothing in force.
        assert_eq!(Holds::of([(7, holds(None, None))]).in_force(), None);

        let first = (3, holds(Some(1 << 20), Some(ResourceMode::Economy)));
        let second = (5, holds(Some(1 << 21), None));
        let both = Holds::of([first, second]);
        // The second holds the limit; the mode is the first's, which the second does not hold.
        assert_eq!(
            both.in_force(),
            Some(InForce {
                schedule: 5,
                speed_limit: Some(1 << 21),
                mode: Some(ResourceMode::Economy),
            })
        );
        // The first window ends: the second holds alone, and no mode is held.
        assert_eq!(
            Holds::of([second]).in_force(),
            Some(InForce {
                schedule: 5,
                speed_limit: Some(1 << 21),
                mode: None,
            })
        );
        // The second ends instead: the first holds again, both of its things.
        assert_eq!(
            Holds::of([first]).in_force(),
            Some(InForce {
                schedule: 3,
                speed_limit: Some(1 << 20),
                mode: Some(ResourceMode::Economy),
            })
        );
    }
}
