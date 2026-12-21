//! Which door the bridge opens: the user's, or that of a test run (docs/phase-7-plan.md,
//! section 4.6; docs/security.md, section 6).
//!
//! The installed bridge reaches the user's engine at the door named for the user alone. A test
//! run of the end-to-end script keeps to a folder of its own, and its engine serves doors named
//! with the hash of that folder ([`platform_services::endpoint::run_suffix`]); the bridge the
//! browser starts in such a run has to reach those, and it learns the suffix from a small file
//! beside its own program, [`file_name`].
//!
//! That file is for test runs alone, and three rules keep it so:
//!
//! - It may hold nothing but a suffix of the hash form, twelve hexadecimal digits. It can select
//!   no door but one of our identifier with a run's hash, never a door of another name, and the
//!   door it selects is held to the same checks as every other (the process that serves it is
//!   the user's own). A file with anything else in it is refused: the bridge answers
//!   `test_run_invalid` and opens no door.
//! - A bridge that finds the shell's own program beside its executable, as an installed bridge
//!   always does (the installer puts the three programs in one folder), ignores the file and
//!   says so in its log. A file put beside the user's bridge redirects nothing.
//! - The file is read for at most a line's worth of bytes, and what it holds is never written
//!   anywhere but the name of the door.

use std::io::Read;
use std::path::Path;

use ipc_protocol::brand;
use platform_services::endpoint::is_run_suffix;

/// The name of the file beside the bridge's program that selects a test run's doors:
/// `packetloom-bridge.test-run`.
pub fn file_name() -> String {
    format!("{}.test-run", brand::BRIDGE_PROGRAM)
}

/// The name of the shell's program as it is beside an installed bridge: `packetloom.exe` on
/// Windows, `packetloom` elsewhere.
pub fn shell_program() -> String {
    format!("{}{}", brand::SHELL_PROGRAM, std::env::consts::EXE_SUFFIX)
}

/// The most of the file that is read: more than a suffix and a line break is not a suffix.
const MOST_BYTES: u64 = 64;

/// The reason the answer carries when the file is there and is no suffix.
pub const INVALID: &str = "test_run_invalid";

/// Whose doors the bridge opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Door {
    /// The user's, named for the user alone.
    User,
    /// A test run's, named with the run's suffix.
    Run(String),
}

/// What was decided, and what there is to say about it in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// The door, or [`INVALID`] where the file is there and is no suffix.
    pub door: Result<Door, &'static str>,
    /// Lines for the log: the file ignored, or refused.
    pub notes: Vec<String>,
}

impl Choice {
    /// Whether this is a test run: the file was there, and the shell was not beside it. The
    /// bridge of a test run logs to its standard error, which the test reads, and the installed
    /// bridge to its own log file.
    pub fn is_test_run(&self) -> bool {
        !matches!(self.door, Ok(Door::User))
    }
}

/// Decides by what is beside the bridge's program in `folder`. With no folder known, or no
/// file, the door is the user's.
pub fn choose(folder: Option<&Path>) -> Choice {
    let Some(folder) = folder else {
        return Choice {
            door: Ok(Door::User),
            notes: Vec::new(),
        };
    };
    let file = folder.join(file_name());
    if !file.is_file() {
        return Choice {
            door: Ok(Door::User),
            notes: Vec::new(),
        };
    }
    if folder.join(shell_program()).is_file() {
        return Choice {
            door: Ok(Door::User),
            notes: vec![format!(
                "the file {} beside the program is ignored: the shell's program {} is beside it too, so this is the installed bridge, which reaches the user's engine and no other",
                file_name(),
                shell_program()
            )],
        };
    }
    match suffix_in(&file) {
        Some(suffix) => Choice {
            door: Ok(Door::Run(suffix)),
            notes: Vec::new(),
        },
        None => Choice {
            door: Err(INVALID),
            notes: vec![format!(
                "the file {} beside the program holds something other than the suffix of a test run, and is refused: no door is opened",
                file_name()
            )],
        },
    }
}

/// The suffix the file holds, where it holds one and nothing else but blank space around it.
fn suffix_in(file: &Path) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(file)
        .ok()?
        .take(MOST_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let suffix = text.trim();
    is_run_suffix(suffix).then(|| suffix.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_file_the_door_is_the_users_and_a_suffix_in_the_file_selects_a_run() {
        let folder = test_support::scratch_dir();
        assert_eq!(choose(None).door, Ok(Door::User));
        assert_eq!(choose(Some(folder.path())).door, Ok(Door::User));

        std::fs::write(folder.path().join(file_name()), "0123456789ab\n").unwrap();
        let chosen = choose(Some(folder.path()));
        assert_eq!(chosen.door, Ok(Door::Run("0123456789ab".to_owned())));
        assert!(chosen.notes.is_empty());
        assert!(chosen.is_test_run());
    }

    #[test]
    fn a_file_that_is_no_suffix_is_refused_and_no_door_is_named() {
        let folder = test_support::scratch_dir();
        let file = folder.path().join(file_name());
        for wrong in [
            "",
            "\n",
            "0123456789AB",
            "0123456789abc",
            "0123456789a",
            "in.moneygoyal.packetloom.0123456789ab",
            "\\\\.\\pipe\\somebody-else",
            "/tmp/somebody-else/browser.sock",
            "0123456789ab 0123456789ab",
            &"0".repeat(200),
        ] {
            std::fs::write(&file, wrong).unwrap();
            let chosen = choose(Some(folder.path()));
            assert_eq!(chosen.door, Err(INVALID), "{wrong:?}");
            assert_eq!(chosen.notes.len(), 1, "{wrong:?}");
            assert!(chosen.is_test_run());
            // The note says the file was refused, and never what it holds.
            assert!(!chosen.notes[0].contains("somebody"), "{}", chosen.notes[0]);
        }
    }

    #[test]
    fn with_the_shell_beside_the_program_the_file_is_ignored_and_said_so() {
        let folder = test_support::scratch_dir();
        std::fs::write(folder.path().join(file_name()), "0123456789ab").unwrap();
        std::fs::write(folder.path().join(shell_program()), b"not a program").unwrap();
        let chosen = choose(Some(folder.path()));
        assert_eq!(chosen.door, Ok(Door::User));
        assert!(!chosen.is_test_run());
        assert_eq!(chosen.notes.len(), 1);
        assert!(chosen.notes[0].contains("ignored"), "{}", chosen.notes[0]);
        assert!(chosen.notes[0].contains(&shell_program()), "{}", chosen.notes[0]);
    }
}
