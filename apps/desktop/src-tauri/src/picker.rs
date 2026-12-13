//! Choosing a folder in the system's own dialog (docs/phase-5b-plan.md, Decision B;
//! docs/roadmap.md, D80 and D91).
//!
//! This file is the one place where the shell shows a dialog of the system, and it shows the one
//! for choosing a folder: `cargo xtask check-architecture` holds the rest of the shell to that.
//! The page reaches it through one command, `shell_pick_folder`, and gets back the folder the
//! user chose, as text, or nothing. It names no file, opens nothing and writes nothing; whether
//! a download may go into the folder is the engine's to say, when it is asked to put one there.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Runtime, WebviewWindow};

/// The longest title the dialog is given, in characters. A title is a few words of the page's.
const LONGEST_TITLE: usize = 120;

/// That a dialog is open. The shell shows one at a time: a second one would lie under the first.
#[derive(Debug, Default)]
pub struct OneDialog {
    open: AtomicBool,
}

impl OneDialog {
    /// Takes the one place there is, until what it returns is dropped. `None`: a dialog is open.
    pub fn begin(&self) -> Option<Open<'_>> {
        self.open
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Open { place: self })
    }
}

/// A dialog that is open, or about to be: the place is free again when this is dropped.
#[derive(Debug)]
pub struct Open<'place> {
    place: &'place OneDialog,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.place.open.store(false, Ordering::SeqCst);
    }
}

/// The title as the dialog is given it: one line, without characters that are not drawn, and no
/// longer than a title is.
pub fn title_of(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(LONGEST_TITLE)
        .collect()
}

/// The folder the dialog opens in, where the page names one that is there: a folder the user
/// has typed or was shown. Anything else, and the dialog opens where the system has it open.
pub fn starting_folder(text: Option<&str>) -> Option<PathBuf> {
    let folder = Path::new(text?.trim());
    (folder.is_absolute() && folder.is_dir()).then(|| folder.to_path_buf())
}

/// A folder that was chosen, as the text the page and the engine take.
///
/// # Errors
///
/// If its path is not Unicode text: a record of it would name another folder.
pub fn as_text(folder: &Path) -> Result<String, String> {
    folder.to_str().map(str::to_owned).ok_or_else(|| {
        "the path of the folder that was chosen is not Unicode text, and no download can be put on \
         record with it"
            .to_owned()
    })
}

/// Shows the system's dialog for choosing a folder above `window`, and hands `done` what the
/// user chose: the folder, or nothing where the dialog was closed without a choice. It returns
/// at once; `done` is called when the user has answered.
///
/// # Errors
///
/// If the main thread, which shows the dialog, could not be reached.
pub fn ask<R: Runtime>(
    window: &WebviewWindow<R>,
    title: String,
    start_in: Option<PathBuf>,
    done: impl FnOnce(Option<PathBuf>) + Send + 'static,
) -> tauri::Result<()> {
    let parent = window.clone();
    // A dialog of the system is made on the thread that runs the windows.
    window.run_on_main_thread(move || {
        let mut dialog = rfd::AsyncFileDialog::new().set_title(title).set_parent(&parent);
        if let Some(folder) = start_in {
            dialog = dialog.set_directory(folder);
        }
        let chosen = dialog.pick_folder();
        // And waited for beside that thread, which the dialog needs while it is open.
        std::thread::spawn(move || {
            let chosen = tauri::async_runtime::block_on(chosen);
            done(chosen.map(PathBuf::from));
        });
    })
}

/// A native question only the user can answer. The caller cannot supply buttons or
/// instruction text. A dismissed or unavailable dialog is never consent.
pub async fn confirm_program<R: Runtime>(window: &WebviewWindow<R>, name: &str, disguised: bool) -> bool {
    let warning = if disguised {
        "The name hides a program behind another extension."
    } else {
        "Opening this file can run a program or change your computer."
    };
    let message = format!("{warning} Only continue if you trust the source.\n\n{name}\n\nOpen this file?");
    let choice = rfd::AsyncMessageDialog::new()
        .set_parent(window)
        .set_title("Open a downloaded program?")
        .set_buttons(rfd::MessageButtons::YesNo)
        .set_level(rfd::MessageLevel::Warning)
        .set_description(message)
        .show()
        .await;
    choice == rfd::MessageDialogResult::Yes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_dialog_is_open_at_a_time_and_the_place_is_free_when_it_has_closed() {
        let place = OneDialog::default();
        let first = place.begin();
        assert!(first.is_some());
        assert!(place.begin().is_none());
        drop(first);
        assert!(place.begin().is_some());
    }

    #[test]
    fn the_dialog_opens_in_a_folder_that_is_there_and_nowhere_the_page_merely_names() {
        let scratch = test_support::scratch_dir();
        let there = scratch.path().join("downloads");
        std::fs::create_dir(&there).unwrap();
        let a_file = scratch.path().join("notes.txt");
        std::fs::write(&a_file, "text").unwrap();

        assert_eq!(starting_folder(there.to_str()), Some(there.clone()));
        // With the spaces a field may hold around it.
        let padded = format!("  {}  ", there.display());
        assert_eq!(starting_folder(Some(&padded)), Some(there));
        for not_one in [
            None,
            Some(""),
            Some("downloads"),
            Some("..\\downloads"),
            scratch.path().join("not-there").to_str(),
            a_file.to_str(),
        ] {
            assert_eq!(starting_folder(not_one), None, "{not_one:?}");
        }
    }

    #[test]
    fn a_title_is_one_line_of_a_few_words() {
        assert_eq!(title_of("Choose the folder"), "Choose the folder");
        assert_eq!(title_of("Choose\r\nthe\tfolder\u{0}"), "Choosethefolder");
        assert_eq!(title_of(&"n".repeat(500)).chars().count(), LONGEST_TITLE);
    }

    #[test]
    fn a_chosen_folder_is_said_as_the_text_of_its_path() {
        let folder = Path::new("D:\\Films\\Neu");
        assert_eq!(as_text(folder).unwrap(), "D:\\Films\\Neu");
    }
}
