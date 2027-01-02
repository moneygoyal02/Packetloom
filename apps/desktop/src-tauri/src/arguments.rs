//! What one launch of the program was asked to do.

use std::fmt;
use std::net::Ipv4Addr;
use std::path::PathBuf;

use crate::environment;

/// The diagnostic arguments are honoured only when this environment variable is set to `1`. They
/// exist for the test and measurement scripts, and an ordinary launch cannot switch them on.
pub const DIAGNOSTICS_SWITCH: &str = "DLM_DIAGNOSTICS";

/// The variable through which a WebDriver says that it drives the program: `tauri-driver` sets it
/// to `true` in the environment of the system's driver, which starts the program with it
/// (`tauri-driver` 2.2.0, `src/webdriver.rs`), and Tauri reads it to let the driver control the
/// WebView (`tauri-runtime-wry`, `create_webview`). The program reads it too, with the
/// diagnostics switch alone (`Launch::driven_where`): the window then asks for no private mode
/// (`window`), without which no driver reaches the WebView on WebKitGTK.
pub const AUTOMATION_SWITCH: &str = "TAURI_WEBVIEW_AUTOMATION";

/// The exit code of a launch that was refused (see [`Refusal`]).
pub const REFUSED_EXIT_CODE: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Action {
    /// Show the window. This is what starting the program normally does.
    #[default]
    Show,
    /// Ask the running program to quit: with downloads at work it asks its question first.
    Quit,
    /// `--quit --now`: quit without the question, the engine taken down in order with every
    /// download at work paused and queued again, for an installer that replaces the programs
    /// (Phase 12, subphase 12D; docs/roadmap.md, row 25 of section 2.1; D93, point 5). With
    /// nothing of the program running, an engine left at work at the user's endpoint is asked
    /// to end as well.
    QuitNow,
}

/// Why a launch does nothing at all, and ends with [`REFUSED_EXIT_CODE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `--folders` came without a folder that is named by its whole path. A run that is told to
    /// keep to a folder of its own, and is not told which, must not go on in the folders of the
    /// user instead: the test that started it would then change what belongs to the user.
    NoFolderToKeepTo,
    /// A variable of the WebView's own is set in the environment of the program, and this launch
    /// did not name it as one to keep (`environment`; Phase 11, subphase 11B): the WebView would
    /// read it, and would not be the one this program starts on its own.
    WebViewEnvironment { name: String },
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The first four words are what `scripts/common.ps1` looks for in a built program before
        // it starts one: a build that does not have them does not know `--folders`, and would
        // run on the folders of the user. A test below holds the sentence to them.
        match self {
            Self::NoFolderToKeepTo => formatter.write_str(
                "--folders needs a folder named by its whole path; nothing was started, so that \
                 this run does not use the folders of the user instead",
            ),
            Self::WebViewEnvironment { name } => write!(
                formatter,
                "{name} is set in the environment, and the WebView would read it; nothing was \
                 started, so that the WebView is the one this program starts on its own. Unset \
                 it, or, for a test that sets it on purpose, name it with --webview-environment"
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    pub action: Action,
    /// Diagnostic: write the start-up timings to this file once the interface is ready.
    pub timing_report: Option<PathBuf>,
    /// Diagnostic: run the page isolation self-test against a listener on this loopback port.
    pub isolation_test_port: Option<u16>,
    /// Diagnostic: an address of this machine on its own network, beside the loopback one, at
    /// which the test's listener waits on the same port. The page makes the attempts that a
    /// WebView's proxy may treat differently by their destination against this address as well
    /// (Phase 11, subphase 11B.1; docs/roadmap.md, D167). Never the loopback or the unspecified
    /// address, which are refused as a value.
    pub isolation_test_outward: Option<Ipv4Addr>,
    /// Diagnostic: write the result of the self-test to this file.
    pub isolation_report: Option<PathBuf>,
    /// Diagnostic: keep everything this run writes below this folder, the data, the log and the
    /// files of the WebView, and ask the system for none of the folders of its user
    /// (`folders`). Named by its whole path.
    pub folders: Option<PathBuf>,
    /// Diagnostic: write to this file, when the program ends, how many events of each name were
    /// handed to the window.
    pub delivery_report: Option<PathBuf>,
    /// Diagnostic: the variables of the WebView's own that this run keeps in its environment,
    /// each named in so many words (`environment`). A test that sets one on purpose names it;
    /// one that is set and not named refuses the launch.
    pub webview_environment: Vec<String>,
    /// Diagnostic: a WebDriver drives this launch ([`AUTOMATION_SWITCH`] set to `true` in the
    /// environment, with the diagnostics switch). The window lets the driver control its WebView
    /// where the run keeps to a folder of its own as well (`webview_is_driven`).
    pub driven: bool,
    /// Set when this launch must do nothing: whoever runs the program looks here first.
    pub refused: Option<Refusal>,
}

impl Launch {
    /// Reads the arguments that follow the program name.
    ///
    /// Arguments that are not recognised are ignored, because the operating system may add its own.
    pub fn parse(arguments: impl IntoIterator<Item = String>, diagnostics_allowed: bool) -> Self {
        let mut launch = Self::default();
        let mut arguments = arguments.into_iter();
        // `--now` means something with `--quit` alone, in either order.
        let mut now = false;
        while let Some(argument) = arguments.next() {
            match argument.as_str() {
                "--quit" => {
                    launch.action = if now { Action::QuitNow } else { Action::Quit };
                }
                "--now" => {
                    now = true;
                    if launch.action == Action::Quit {
                        launch.action = Action::QuitNow;
                    }
                }
                // Each diagnostic argument takes a value, which is consumed even when diagnostics
                // are off, so that the value is never read as an argument of its own.
                "--timing-report" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        launch.timing_report = value.map(PathBuf::from);
                    }
                }
                "--isolation-test" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        launch.isolation_test_port =
                            value.and_then(|port| port.parse().ok()).filter(|port| *port != 0);
                    }
                }
                "--isolation-test-outward" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        launch.isolation_test_outward = value
                            .and_then(|address| address.parse::<Ipv4Addr>().ok())
                            .filter(|address| !address.is_loopback() && !address.is_unspecified());
                    }
                }
                "--isolation-report" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        launch.isolation_report = value.map(PathBuf::from);
                    }
                }
                "--folders" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        // A folder that is not named by its whole path would depend on where the
                        // program was started from, and no folder at all would leave the run in
                        // the folders of the user. Neither is taken, and neither is passed over.
                        match value.map(PathBuf::from).filter(|folder| folder.is_absolute()) {
                            Some(folder) => launch.folders = Some(folder),
                            None => launch.refused = Some(Refusal::NoFolderToKeepTo),
                        }
                    }
                }
                "--delivery-report" => {
                    let value = arguments.next();
                    if diagnostics_allowed {
                        launch.delivery_report = value.map(PathBuf::from);
                    }
                }
                "--webview-environment" => {
                    let value = arguments.next();
                    if diagnostics_allowed
                        && let Some(name) = value.filter(|name| environment::is_of_a_webview(name))
                    {
                        launch.webview_environment.push(name);
                    }
                }
                // `--show` is the default action, and anything else is not ours.
                _ => {}
            }
        }
        launch
    }

    /// Notes whether a WebDriver drives this launch: the environment says so (`automation`, the
    /// value of [`AUTOMATION_SWITCH`]) and the diagnostics are allowed. An ordinary launch is
    /// driven by nobody, whatever its environment says, as it honours no diagnostic argument.
    pub fn driven_where(&mut self, automation: Option<&str>, diagnostics_allowed: bool) {
        self.driven = diagnostics_allowed && automation == Some("true");
    }

    /// Whether the window lets a driver control its WebView: this launch is driven, and keeps to
    /// a folder of its own. A WebView a driver controls keeps its session on the disk rather than
    /// in memory (`window`), and that session is to lie in the folder of the run and never in the
    /// folders of the user.
    pub fn webview_is_driven(&self) -> bool {
        self.driven && self.folders.is_some()
    }

    /// Judges the environment of the program, whose variables are given by name: a variable of
    /// the WebView's own that is set and that this launch did not name refuses the launch, the
    /// first of them by name (`environment`). A launch that is refused already stays so. What was
    /// found is returned, for the log.
    pub fn judge_environment<'names>(
        &mut self,
        set: impl IntoIterator<Item = &'names str>,
    ) -> environment::Judgement {
        let judgement = environment::judge(set, &self.webview_environment);
        if self.refused.is_none()
            && let Some(name) = judgement.refused.first()
        {
            self.refused = Some(Refusal::WebViewEnvironment { name: name.clone() });
        }
        judgement
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str], diagnostics_allowed: bool) -> Launch {
        Launch::parse(
            arguments.iter().map(|argument| (*argument).to_owned()),
            diagnostics_allowed,
        )
    }

    /// A folder named by its whole path on the system the tests run on. Naming it makes nothing.
    fn whole_path() -> PathBuf {
        let scratch = test_support::scratch_dir();
        let folder = scratch.path().join("a folder of a run");
        assert!(folder.is_absolute(), "{folder:?}");
        folder
    }

    #[test]
    fn a_plain_launch_shows_the_window() {
        assert_eq!(parse(&[], false), Launch::default());
        assert_eq!(parse(&["--show"], false).action, Action::Show);
        assert_eq!(parse(&["--unknown", "value"], false), Launch::default());
    }

    #[test]
    fn quit_wins_wherever_it_appears() {
        assert_eq!(parse(&["--quit"], false).action, Action::Quit);
        assert_eq!(parse(&["--show", "--quit"], false).action, Action::Quit);
        assert_eq!(parse(&["--quit", "--show"], false).action, Action::Quit);
    }

    #[test]
    fn the_quit_that_does_not_ask_needs_both_words_in_either_order() {
        assert_eq!(parse(&["--quit", "--now"], false).action, Action::QuitNow);
        assert_eq!(parse(&["--now", "--quit"], false).action, Action::QuitNow);
        assert_eq!(
            parse(&["--show", "--now", "--quit"], false).action,
            Action::QuitNow
        );
        // `--now` alone asks for nothing; it is no diagnostic argument either, and needs no switch.
        assert_eq!(parse(&["--now"], false).action, Action::Show);
        assert_eq!(parse(&["--quit", "--now"], true).action, Action::QuitNow);
        // The value of a diagnostic argument is never read as the word.
        assert_eq!(
            parse(&["--quit", "--timing-report", "--now"], false).action,
            Action::Quit
        );
    }

    #[test]
    fn diagnostic_arguments_need_the_switch() {
        let folder = whole_path();
        let folder_as_text = folder.to_str().unwrap();
        let arguments = [
            "--timing-report",
            "timing.json",
            "--isolation-test",
            "49152",
            "--isolation-test-outward",
            "10.1.0.5",
            "--isolation-report",
            "isolation.json",
            "--folders",
            folder_as_text,
            "--delivery-report",
            "delivery.json",
        ];
        assert_eq!(parse(&arguments, false), Launch::default());

        let launch = parse(&arguments, true);
        assert_eq!(launch.timing_report, Some(PathBuf::from("timing.json")));
        assert_eq!(launch.isolation_test_port, Some(49152));
        assert_eq!(launch.isolation_test_outward, Some(Ipv4Addr::new(10, 1, 0, 5)));
        assert_eq!(launch.isolation_report, Some(PathBuf::from("isolation.json")));
        assert_eq!(launch.folders, Some(folder));
        assert_eq!(launch.delivery_report, Some(PathBuf::from("delivery.json")));
        assert_eq!(launch.refused, None);
        assert_eq!(launch.action, Action::Show);
    }

    #[test]
    fn the_value_of_an_ignored_diagnostic_argument_is_not_read_as_an_argument() {
        assert_eq!(parse(&["--timing-report", "--quit"], false).action, Action::Show);
        assert_eq!(parse(&["--folders", "--quit"], false).action, Action::Show);
        assert_eq!(
            parse(&["--delivery-report", "--quit"], false).action,
            Action::Show
        );
    }

    #[test]
    fn a_port_that_is_not_a_port_is_ignored() {
        for port in ["0", "65536", "-1", "abc", ""] {
            assert_eq!(
                parse(&["--isolation-test", port], true).isolation_test_port,
                None,
                "{port:?}"
            );
        }
        assert_eq!(parse(&["--isolation-test"], true).isolation_test_port, None);
    }

    #[test]
    fn an_outward_address_is_one_of_the_machines_own_and_never_the_loopback() {
        for address in [
            "127.0.0.1",
            "127.9.9.9",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "localhost",
            "",
            "10.1.0",
        ] {
            assert_eq!(
                parse(&["--isolation-test-outward", address], true).isolation_test_outward,
                None,
                "{address:?}"
            );
        }
        assert_eq!(
            parse(&["--isolation-test-outward"], true).isolation_test_outward,
            None
        );
        assert_eq!(
            parse(&["--isolation-test-outward", "192.168.1.20"], true).isolation_test_outward,
            Some(Ipv4Addr::new(192, 168, 1, 20))
        );
    }

    #[test]
    fn a_run_told_to_keep_to_a_folder_that_is_not_named_is_refused() {
        let folder = whole_path();
        let folder_as_text = folder.to_str().unwrap();

        // Without a value, with an empty one, with a folder that is named from wherever the
        // program happens to be started, and with the next argument taken for the folder.
        for arguments in [
            vec!["--folders"],
            vec!["--folders", ""],
            vec!["--folders", "runs"],
            vec!["--folders", "..\\runs"],
            vec!["--folders", "--delivery-report", "delivery.json"],
        ] {
            let launch = parse(&arguments, true);
            assert_eq!(launch.refused, Some(Refusal::NoFolderToKeepTo), "{arguments:?}");
            assert_eq!(launch.folders, None, "{arguments:?}");
        }

        // A good folder beside a bad one does not make the launch good, in either order.
        for arguments in [
            vec!["--folders", folder_as_text, "--folders", "runs"],
            vec!["--folders", "runs", "--folders", folder_as_text],
        ] {
            assert_eq!(
                parse(&arguments, true).refused,
                Some(Refusal::NoFolderToKeepTo),
                "{arguments:?}"
            );
        }

        // An ordinary launch is never refused: it does not read the argument at all. Neither is
        // a launch that is handed to the running program, which is read the same way.
        for arguments in [vec!["--folders"], vec!["--folders", "runs"]] {
            assert_eq!(parse(&arguments, false), Launch::default(), "{arguments:?}");
        }
    }

    #[test]
    fn a_driver_is_let_in_with_the_switch_and_the_word_on_a_folder_of_the_runs_own() {
        let folder = whole_path();
        let folder_as_text = folder.to_str().unwrap();

        // The word in the environment, the diagnostics allowed, and a folder of the run's own.
        let mut launch = parse(&["--folders", folder_as_text], true);
        launch.driven_where(Some("true"), true);
        assert!(launch.driven);
        assert!(launch.webview_is_driven());

        // Without the diagnostics the word is not read: an ordinary launch is driven by nobody.
        let mut ordinary = parse(&[], false);
        ordinary.driven_where(Some("true"), false);
        assert_eq!(ordinary, Launch::default());
        assert!(!ordinary.webview_is_driven());

        // The word is `true`, as tauri-driver sets it, and nothing else; and no word at all.
        for word in [Some("1"), Some("TRUE"), Some(""), None] {
            let mut launch = parse(&["--folders", folder_as_text], true);
            launch.driven_where(word, true);
            assert!(!launch.driven, "{word:?}");
            assert!(!launch.webview_is_driven(), "{word:?}");
        }

        // Driven, but not on a folder of its own: the driver is not let in, so that the session
        // the WebView would keep on the disk never lies in the folders of the user.
        let mut on_the_users_folders = parse(&[], true);
        on_the_users_folders.driven_where(Some("true"), true);
        assert!(on_the_users_folders.driven);
        assert!(!on_the_users_folders.webview_is_driven());
    }

    #[test]
    fn a_refusal_says_what_was_missing_and_why_nothing_was_started() {
        let said = Refusal::NoFolderToKeepTo.to_string();
        // The words the scripts look for in a built program (`scripts/common.ps1`,
        // Test-ProgramKnowsFolders).
        assert!(said.starts_with("--folders needs a folder"), "{said}");
        assert!(said.contains("whole path"), "{said}");
        assert!(said.contains("nothing was started"), "{said}");
    }

    #[test]
    fn a_variable_of_the_webview_that_is_set_refuses_the_launch_unless_it_is_named() {
        let set = ["PATH", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "DLM_DIAGNOSTICS"];

        // An ordinary launch, and one that names nothing: refused, by the variable's name, and
        // the name is in the sentence the user reads.
        let mut launch = parse(&[], false);
        let found = launch.judge_environment(set);
        assert_eq!(
            launch.refused,
            Some(Refusal::WebViewEnvironment {
                name: "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS".to_owned()
            })
        );
        assert_eq!(found.refused, ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]);
        let said = launch.refused.unwrap().to_string();
        assert!(
            said.starts_with("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS is set"),
            "{said}"
        );
        assert!(said.contains("nothing was started"), "{said}");
        assert!(said.contains("--webview-environment"), "{said}");

        // A diagnostic launch that names it keeps it; one that names it without the switch does
        // not, since the argument is not read then.
        let mut named = parse(
            &["--webview-environment", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"],
            true,
        );
        let found = named.judge_environment(set);
        assert_eq!(named.refused, None);
        assert_eq!(found.kept, ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]);
        let mut unnamed = parse(
            &["--webview-environment", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"],
            false,
        );
        unnamed.judge_environment(set);
        assert!(unnamed.refused.is_some());

        // Only a variable of a WebView can be named: anything else is passed over, and the
        // value is consumed either way.
        let launch = parse(&["--webview-environment", "PATH", "--quit"], true);
        assert!(launch.webview_environment.is_empty());
        assert_eq!(launch.action, Action::Quit);
        assert_eq!(
            parse(&["--webview-environment", "--quit"], true).action,
            Action::Show
        );

        // A refusal that stands is not replaced, and an environment without the variables
        // refuses nothing.
        let mut refused_before = parse(&["--folders"], true);
        refused_before.judge_environment(set);
        assert_eq!(refused_before.refused, Some(Refusal::NoFolderToKeepTo));
        let mut clean = parse(&[], false);
        clean.judge_environment(["PATH", "HOME"]);
        assert_eq!(clean.refused, None);
    }
}
