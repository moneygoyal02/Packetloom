//! `packetloom-engine register-browsers` and `unregister-browsers` (Phase 12, subphase 12D;
//! docs/phase-12-plan.md, section 4.5; docs/roadmap.md, D172, point C, and D174): the
//! registration of the bridge beside this program with the browsers of the user, as the
//! Browsers page makes it and takes it back (`browsers.register`, `browsers.unregister`), without
//! the service, the database or the endpoint. An installer's door to the same registrar: the NSIS
//! installer of Windows calls the two from its hooks, and a person calls them by hand before a
//! package is purged or a bundle is trashed. On the user's own folders the taking back leaves
//! no folder the registration alone had made ([`remove_empty_folders_of`]).
//!
//! And the registration at the first start ([`register_at_first_start`]): where no installer of
//! the user's own registers (the `.deb`, the `.rpm`, the AppImage, the `.dmg`, the MSI; D174's
//! first amendment), the engine registers the bridge for the browsers it finds the first time it
//! runs on the user's own folders from a place, once per data folder and bridge, and says so in
//! its log; the Browsers page shows the state and offers the removal as before.

use std::io::Write;
use std::path::Path;

use platform_services::AppPaths;
use platform_services::browsers::{Browser, Registrar, same_path};

use crate::run::{EXIT_COMPLETED, EXIT_FAILED};
use crate::running::{browsers_beside, layout};

/// The file below the data folder that says from where the bridge was registered at a first
/// start: the path of the bridge, so that a copy moved elsewhere registers again, and one that
/// stays where it is registers once.
pub const FIRST_START_MARK: &str = "browsers-registered-from";

/// What became of one browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The browser was told of the manifest, and the manifest written.
    Registered,
    /// No sign of the browser was found for this user: nothing was written.
    Skipped,
    /// The registration was taken back, or there was none to take back.
    Removed,
    /// The system refused, with its words.
    Failed(String),
}

impl Outcome {
    fn line(&self, browser: Browser) -> String {
        match self {
            Self::Registered => format!("{}: registered", browser.name()),
            Self::Skipped => format!(
                "{}: skipped, no sign of the browser for this user",
                browser.name()
            ),
            Self::Removed => format!("{}: removed", browser.name()),
            Self::Failed(why) => format!("{}: failed: {why}", browser.name()),
        }
    }
}

/// Registers the host of `registrar` with `browsers`, or takes the registration back, one line
/// for each on `out`, and returns the exit code: 0 where nothing failed (a browser skipped is
/// no failure), 1 where a browser failed. Registering with the bridge not where the manifest
/// would name it fails for every browser: an installer that did not place the bridge hears it.
pub fn apply(register: bool, registrar: &Registrar, browsers: &[Browser], out: &mut impl Write) -> u8 {
    let outcomes = outcomes_of(register, registrar, browsers);
    let mut failed = false;
    for (browser, outcome) in &outcomes {
        failed |= matches!(outcome, Outcome::Failed(_));
        let _ = writeln!(out, "{}", outcome.line(*browser));
    }
    if failed { EXIT_FAILED } else { EXIT_COMPLETED }
}

/// What becomes of each of `browsers` when the host is registered with them, or the
/// registration taken back.
pub fn outcomes_of(register: bool, registrar: &Registrar, browsers: &[Browser]) -> Vec<(Browser, Outcome)> {
    browsers
        .iter()
        .map(|browser| {
            let outcome = if register {
                if !registrar.program().is_file() {
                    Outcome::Failed(format!(
                        "the program a browser would start is not beside this one ({})",
                        registrar.program().display()
                    ))
                } else if !registrar.is_installed(*browser) {
                    Outcome::Skipped
                } else {
                    match registrar.register(*browser) {
                        Ok(()) => Outcome::Registered,
                        Err(error) => Outcome::Failed(error.to_string()),
                    }
                }
            } else {
                match registrar.unregister(*browser) {
                    Ok(()) => Outcome::Removed,
                    Err(error) => Outcome::Failed(error.to_string()),
                }
            };
            (*browser, outcome)
        })
        .collect()
}

/// The command as the command line asks for it: the registrar of the bridge beside this
/// program, on the user's folders or a run's, and [`apply`] on standard output.
pub fn run(register: bool, browsers: &[Browser], folders: Option<&Path>) -> u8 {
    let layout = match layout(folders) {
        Ok(layout) => layout,
        Err(why) => {
            eprintln!("packetloom-engine: {why}");
            return EXIT_FAILED;
        }
    };
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            eprintln!("packetloom-engine: this program's own path is not known: {error}");
            return EXIT_FAILED;
        }
    };
    let Some(browsers_of_this_copy) = browsers_beside(&program, &layout.paths.data_dir) else {
        eprintln!("packetloom-engine: the programs beside this one are not known");
        return EXIT_FAILED;
    };
    let chosen: Vec<Browser> = if browsers.is_empty() {
        Browser::ALL.to_vec()
    } else {
        browsers.to_vec()
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let code = apply(register, &browsers_of_this_copy.registrar, &chosen, &mut out);
    if !register && layout.of_the_user {
        remove_empty_folders_of(&layout.paths);
    }
    code
}

/// What `unregister-browsers` leaves where the registration was all the application had
/// written for this user: nothing. The folder of the manifests goes with the last manifest
/// (`Registrar::unregister`); above it the folder of the data, and above that the folder of the
/// application's own where the layout has one (Windows; `AppPaths::own_folder`), which
/// `register-browsers` made on its way to the manifests, each removed from the lowest up and
/// only where it holds nothing: `remove_dir` removes no folder that holds anything, and one that
/// is not there is passed. The user's data, where there is any, keeps its folder and the folders
/// above it. For the uninstaller, which calls the command on the user's own folders (the hooks
/// of the NSIS installer; ci #154 read the two empty folders left on the runner); a run on a
/// given folder leaves the folder it was given as it is.
pub fn remove_empty_folders_of(paths: &AppPaths) {
    for folder in std::iter::once(paths.data_dir.as_path()).chain(paths.own_folder()) {
        let _ = std::fs::remove_dir(folder);
    }
}

/// What a first start did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FirstStart {
    /// The registration was made before from this very place: nothing was done.
    pub done_before: bool,
    pub registered: Vec<Browser>,
    pub skipped: Vec<Browser>,
    pub failed: Vec<(Browser, String)>,
}

/// Registers the host of `registrar` with every browser a sign of which is found, the first
/// time the engine runs on the user's own folders with the bridge at its place: the mark below
/// `data_dir` names the bridge's path, and a mark that names the same path makes the next start
/// do nothing (the user may have taken the registration back since, on the Browsers page, and is
/// not overruled). A bridge that is not beside the program registers nothing and leaves no mark.
pub fn register_at_first_start(registrar: &Registrar, data_dir: &Path) -> FirstStart {
    let program = registrar.program();
    let mark = data_dir.join(FIRST_START_MARK);
    let named_before = std::fs::read_to_string(&mark).ok();
    if named_before.is_some_and(|before| same_path(Path::new(before.trim()), program)) {
        return FirstStart {
            done_before: true,
            ..FirstStart::default()
        };
    }
    if !program.is_file() {
        return FirstStart::default();
    }
    let mut first = FirstStart::default();
    for (browser, outcome) in outcomes_of(true, registrar, &Browser::ALL) {
        match outcome {
            Outcome::Registered => first.registered.push(browser),
            Outcome::Skipped => first.skipped.push(browser),
            Outcome::Failed(why) => first.failed.push((browser, why)),
            Outcome::Removed => {}
        }
    }
    // The mark says "registered from here" whatever a browser's folder said: a folder that
    // refused a write is the user's to look at (the log says), and is not asked again at every
    // start.
    if std::fs::create_dir_all(data_dir).is_ok()
        && let Err(error) = std::fs::write(&mark, format!("{}\n", program.display()))
    {
        tracing::warn!(%error, mark = %mark.display(), "the mark of the first start could not be written");
    }
    first
}

#[cfg(test)]
mod tests {
    use platform_services::browsers::Host;
    use platform_services::browsers::testing::TestPlaces;
    use test_support::scratch_dir;

    use super::*;

    /// A host of a test's own: a bridge below the test's folder, there or not.
    fn a_host(root: &Path, bridge_there: bool) -> Host {
        let bridge = root.join("program").join("the-bridge");
        if bridge_there {
            std::fs::create_dir_all(bridge.parent().unwrap()).unwrap();
            std::fs::write(&bridge, b"a program").unwrap();
        }
        Host {
            name: "in.example.tests".to_owned(),
            description: "A test".to_owned(),
            program: bridge,
            chromium_origins: vec!["chrome-extension://abcdefghijklmnopabcdefghijklmnop/".to_owned()],
            firefox_ids: vec!["tests@example.org".to_owned()],
        }
    }

    /// A registrar of a test's own: a bridge below the test's folder, and the places of the
    /// test (folders of its own, and on Windows a key of its own in the user's hive).
    fn a_registrar(root: &Path, places: &TestPlaces, bridge_there: bool) -> Registrar {
        Registrar::new(a_host(root, bridge_there), places.places()).unwrap()
    }

    fn lines_of(register: bool, registrar: &Registrar, browsers: &[Browser]) -> (u8, Vec<String>) {
        let mut out = Vec::new();
        let code = apply(register, registrar, browsers, &mut out);
        let lines = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        (code, lines)
    }

    #[test]
    fn with_no_browser_present_every_browser_is_skipped_nothing_is_written_and_the_code_is_0() {
        let scratch = scratch_dir();
        let places = TestPlaces::below(scratch.path());
        let registrar = a_registrar(scratch.path(), &places, true);
        let (code, lines) = lines_of(true, &registrar, &Browser::ALL);
        assert_eq!(code, EXIT_COMPLETED);
        assert_eq!(
            lines,
            [
                "chrome: skipped, no sign of the browser for this user",
                "edge: skipped, no sign of the browser for this user",
                "brave: skipped, no sign of the browser for this user",
                "firefox: skipped, no sign of the browser for this user",
            ]
        );
        for browser in Browser::ALL {
            assert!(!registrar.state(browser).unwrap().registered, "{browser:?}");
        }
    }

    #[test]
    fn a_browser_that_is_there_is_registered_and_the_others_skipped_and_the_registration_is_taken_back() {
        let scratch = scratch_dir();
        let places = TestPlaces::below(scratch.path());
        places.put_there(Browser::Edge).unwrap();
        let registrar = a_registrar(scratch.path(), &places, true);

        let (code, lines) = lines_of(true, &registrar, &Browser::ALL);
        assert_eq!(code, EXIT_COMPLETED);
        assert_eq!(lines[1], "edge: registered");
        assert!(lines[0].starts_with("chrome: skipped"));
        assert!(registrar.state(Browser::Edge).unwrap().registered);
        assert!(!registrar.state(Browser::Chrome).unwrap().registered);

        // Once more: the same, and no failure (the manifest is rewritten whole).
        let (again, _) = lines_of(true, &registrar, &[Browser::Edge]);
        assert_eq!(again, EXIT_COMPLETED);

        // Taken back, for the one that was registered and for one that never was: no failure.
        let (code, lines) = lines_of(false, &registrar, &[Browser::Edge, Browser::Firefox]);
        assert_eq!(code, EXIT_COMPLETED);
        assert_eq!(lines, ["edge: removed", "firefox: removed"]);
        assert!(!registrar.state(Browser::Edge).unwrap().registered);
        // And once more, with nothing to take back.
        assert_eq!(lines_of(false, &registrar, &[Browser::Edge]).0, EXIT_COMPLETED);
    }

    #[test]
    fn with_the_bridge_not_beside_the_program_every_browser_fails_and_the_code_is_1() {
        let scratch = scratch_dir();
        let places = TestPlaces::below(scratch.path());
        places.put_there(Browser::Chrome).unwrap();
        let registrar = a_registrar(scratch.path(), &places, false);
        let (code, lines) = lines_of(true, &registrar, &[Browser::Chrome, Browser::Firefox]);
        assert_eq!(code, EXIT_FAILED);
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert!(
                line.contains("failed: the program a browser would start is not beside this one"),
                "{line}"
            );
        }
        assert!(!registrar.state(Browser::Chrome).unwrap().registered);
        // Taking back needs no bridge.
        assert_eq!(lines_of(false, &registrar, &[Browser::Chrome]).0, EXIT_COMPLETED);
    }

    #[test]
    fn the_first_start_registers_once_from_a_place_and_again_from_another() {
        let scratch = scratch_dir();
        let places = TestPlaces::below(scratch.path());
        places.put_there(Browser::Firefox).unwrap();
        let registrar = a_registrar(scratch.path(), &places, true);
        let data_dir = scratch.path().join("data");

        let first = register_at_first_start(&registrar, &data_dir);
        assert!(!first.done_before);
        assert_eq!(first.registered, [Browser::Firefox]);
        assert_eq!(first.skipped, [Browser::Chrome, Browser::Edge, Browser::Brave]);
        assert!(first.failed.is_empty());
        assert!(registrar.state(Browser::Firefox).unwrap().registered);
        let mark = std::fs::read_to_string(data_dir.join(FIRST_START_MARK)).unwrap();
        assert_eq!(mark.trim(), registrar.program().to_string_lossy());

        // The user takes it back; the next start from the same place does not overrule that.
        registrar.unregister(Browser::Firefox).unwrap();
        let second = register_at_first_start(&registrar, &data_dir);
        assert!(second.done_before);
        assert!(!registrar.state(Browser::Firefox).unwrap().registered);

        // The same bridge from another place (a bundle moved, an AppImage renamed): registered
        // again, and the mark says the new place.
        let moved = a_registrar(&scratch.path().join("elsewhere"), &places, true);
        let third = register_at_first_start(&moved, &data_dir);
        assert!(!third.done_before);
        assert_eq!(third.registered, [Browser::Firefox]);
        assert!(moved.state(Browser::Firefox).unwrap().registered);
        assert_eq!(
            std::fs::read_to_string(data_dir.join(FIRST_START_MARK))
                .unwrap()
                .trim(),
            moved.program().to_string_lossy()
        );
        // Taken back at the end: a test leaves no registration below its key of the user's
        // hive (`TestPlaces`; the key this test left on the Windows runner was read by the
        // end-to-end script with the browsers in ci #154).
        moved.unregister(Browser::Firefox).unwrap();
        assert!(!moved.state(Browser::Firefox).unwrap().registered);
    }

    /// The folders of a copy whose registration was all it wrote, as the uninstaller of Windows
    /// finds them: the application's own folder, the data below it, the manifests below that,
    /// all made by the registration. The signs of the browser and the bridge lie outside.
    fn an_install_only_tree(root: &Path) -> (TestPlaces, Registrar, AppPaths) {
        let own = root.join("in.example.tests");
        let paths = platform_services::paths::layout_below(&own);
        let places = TestPlaces::below(root);
        places.put_there(Browser::Edge).unwrap();
        let mut of_the_copy = places.places();
        of_the_copy.manifests = paths.data_dir.join("browsers");
        let registrar = Registrar::new(a_host(root, true), of_the_copy).unwrap();
        assert!(!own.exists());
        assert_eq!(lines_of(true, &registrar, &[Browser::Edge]).0, EXIT_COMPLETED);
        assert!(registrar.state(Browser::Edge).unwrap().registered);
        // On Windows the manifest is below the folder of the data, which the registration made
        // on its way; on the other systems it is in the browser's folder, and the folder of the
        // data, made here and empty, gives the removal the same tree on every system.
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        (places, registrar, paths)
    }

    #[test]
    fn taking_the_registration_back_leaves_no_folder_where_the_registration_was_all_there_was() {
        let scratch = scratch_dir();
        let (_places, registrar, paths) = an_install_only_tree(scratch.path());

        assert_eq!(lines_of(false, &registrar, &Browser::ALL).0, EXIT_COMPLETED);
        remove_empty_folders_of(&paths);

        assert!(!paths.data_dir.exists());
        assert!(!paths.own_folder().unwrap().exists());
        assert!(scratch.path().is_dir());
        // Once more, with nothing there: nothing happens.
        remove_empty_folders_of(&paths);
    }

    #[test]
    fn taking_the_registration_back_keeps_the_folder_of_the_data_where_the_user_has_any() {
        let scratch = scratch_dir();
        let (_places, registrar, paths) = an_install_only_tree(scratch.path());
        std::fs::write(paths.database_file(), b"the user's downloads").unwrap();

        assert_eq!(lines_of(false, &registrar, &Browser::ALL).0, EXIT_COMPLETED);
        remove_empty_folders_of(&paths);

        assert!(!paths.data_dir.join("browsers").exists());
        assert_eq!(
            std::fs::read(paths.database_file()).unwrap(),
            b"the user's downloads"
        );
        assert!(paths.own_folder().unwrap().is_dir());
    }

    #[test]
    fn a_first_start_without_the_bridge_registers_nothing_and_leaves_no_mark() {
        let scratch = scratch_dir();
        let places = TestPlaces::below(scratch.path());
        places.put_there(Browser::Chrome).unwrap();
        let registrar = a_registrar(scratch.path(), &places, false);
        let data_dir = scratch.path().join("data");
        let first = register_at_first_start(&registrar, &data_dir);
        assert_eq!(first, FirstStart::default());
        assert!(!data_dir.join(FIRST_START_MARK).exists());
        assert!(!registrar.state(Browser::Chrome).unwrap().registered);
    }
}
