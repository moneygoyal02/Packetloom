//! What the system may be handed to open: the folder of a download, or its completed file.
//!
//! Opening a file with the program the system has for it runs that program, and a file that is
//! a program is run itself. So nothing is opened by a path that somebody hands over. The caller
//! gives the folder and the name that are on record for a download, and they are held to this
//! (docs/roadmap.md, D81):
//!
//! - the path is whole and, on Windows, begins with the letter of a drive: a path that names
//!   a share of another machine, or a device, is refused. A share the user has given a letter
//!   is a drive to this check;
//! - every part of it is one plain name: no `.` and no `..`, no name that ends in a dot or a
//!   space, which Windows would take for another name, and no colon, which would name a
//!   second stream of a file;
//! - every folder on the way is a folder that is there and is no link: no symbolic link, no
//!   junction and no other reparse point that the system shows this program;
//! - what is opened is a plain folder, or a plain file of exactly the length on record.
//!
//! The checks are made when an [`Item`] is made and once more when it is opened, after whatever
//! the user was asked in between. Between that second check and the moment the system opens
//! the item, another program can still put something else in its place: the checks narrow
//! that moment and do not close it. They look at names and lengths, and never at what a file
//! holds.
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The mark of a file or folder that stands for something else, such as a symbolic link or a
/// junction (`winnt.h`, `FILE_ATTRIBUTE_REPARSE_POINT`).
#[cfg(windows)]
const REPARSE_POINT: u32 = 0x400;

/// A folder or a file that passed the checks of this module, to be opened or let be.
pub struct Item {
    path: PathBuf,
    /// The length a file is to have. A folder has none.
    length: Option<u64>,
}

/// The one answer to everything that does not pass: it says nothing of the path, which the
/// page that asked is not told.
fn invalid() -> io::Error {
    io::Error::other("The recorded item is missing, changed or not a plain local file or folder.")
}

/// What the system says of `path` itself, where that is a plain file or folder and no link.
fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(|_| invalid())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return Err(invalid());
        }
    }
    if metadata.is_symlink() {
        return Err(invalid());
    }
    Ok(metadata)
}

/// Whether `name` is one plain name, as a part of a path that is opened has to be.
fn leaf(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
}

impl Item {
    /// The folder of a download, as it is on record.
    ///
    /// # Errors
    ///
    /// If the folder does not pass the checks of this module.
    pub fn folder(folder: &Path) -> io::Result<Self> {
        let item = Self {
            path: folder.to_owned(),
            length: None,
        };
        item.check()?;
        Ok(item)
    }

    /// The completed file of a download: `name` in `folder`, both as they are on record, and
    /// `length` the bytes the record says the file has.
    ///
    /// # Errors
    ///
    /// If the name is not one plain name, or the file does not pass the checks of this module.
    pub fn file(folder: &Path, name: &str, length: u64) -> io::Result<Self> {
        if !leaf(name) {
            return Err(invalid());
        }
        let item = Self {
            path: folder.join(name),
            length: Some(length),
        };
        item.check()?;
        Ok(item)
    }

    /// The checks of this module, made of what is on the disk now.
    fn check(&self) -> io::Result<()> {
        if !self.path.is_absolute() {
            return Err(invalid());
        }
        #[cfg(windows)]
        if !matches!(self.path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        {
            return Err(invalid());
        }
        let mut here = PathBuf::new();
        for component in self.path.components() {
            here.push(component);
            match component {
                Component::Prefix(_) | Component::RootDir => continue,
                Component::Normal(name) if name.to_str().is_some_and(leaf) => {}
                _ => return Err(invalid()),
            }
            if here != self.path && !plain(&here)?.is_dir() {
                return Err(invalid());
            }
        }
        let metadata = plain(&self.path)?;
        match self.length {
            Some(bytes) if metadata.is_file() && metadata.len() == bytes => Ok(()),
            None if metadata.is_dir() => Ok(()),
            _ => Err(invalid()),
        }
    }

    /// Checks the item once more and hands it to the system to be opened: on Windows through
    /// the shell's own call (`ShellExecuteW`, D81), on Linux and macOS through the system's own
    /// program for that, `xdg-open` or `open`, started with the path as its one argument and
    /// never through a shell (Phase 11, subphase 11C; docs/phase-11-plan.md, section 4.3). The
    /// program is one of a fixed few places, never looked up on a path; its process is waited
    /// for by a thread of its own, so that the system forgets it once it has ended
    /// (`Started::let_go`).
    ///
    /// # Errors
    ///
    /// If the item no longer passes the checks, if the system did not take it, or on a system
    /// where opening is not built.
    pub fn open(&self) -> io::Result<()> {
        self.check()?;
        #[cfg(windows)]
        return crate::windows::open_item(&self.path);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let Some(opener) = OPENERS.iter().map(Path::new).find(|opener| opener.is_file()) else {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "The system has no program to open a file or a folder with.",
                ));
            };
            crate::processes::start_detached(opener, &[self.path.as_os_str()])?.let_go();
            Ok(())
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Opening is not built for this system.",
        ))
    }
}

/// Whether opening is built for the system this runs on: where it is not, [`Item::open`]
/// refuses with `Unsupported`.
pub const fn is_built() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

/// Linux: the places the desktop's own opener is at, tried in this order; a system without
/// one at any of them opens nothing.
#[cfg(target_os = "linux")]
const OPENERS: &[&str] = &["/usr/bin/xdg-open", "/usr/local/bin/xdg-open"];

/// macOS: the system's own opener.
#[cfg(target_os = "macos")]
const OPENERS: &[&str] = &["/usr/bin/open"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_component() {
        for bad in ["", ".", "..", "a/b", "a\\b", "a:b", "a.", "a ", "a\0b"] {
            assert!(!leaf(bad));
        }
        assert!(leaf("report 01.pdf"));
    }

    #[test]
    fn checks_again_after_the_question_without_opening_anything() {
        let scratch = test_support::scratch_dir();
        let root = scratch.path().canonicalize().expect("absolute folder");
        let root = if cfg!(windows) {
            PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"))
        } else {
            root
        };
        let path = root.join("file.txt");
        fs::write(&path, b"abc").expect("fixture");
        assert!(Item::folder(&root).is_ok());
        assert!(Item::folder(&path).is_err());
        assert!(Item::file(&root, "file.txt", 4).is_err());
        let item = Item::file(&root, "file.txt", 3).expect("plain file");
        fs::write(&path, b"abcd").expect("changed");
        assert!(item.check().is_err());
        fs::remove_file(&path).expect("removed");
        assert!(item.check().is_err());
    }

    /// What Windows answers a user who may not make symbolic links (`winerror.h`,
    /// `ERROR_PRIVILEGE_NOT_HELD`).
    const MAY_NOT_MAKE_LINKS: i32 = 1314;

    /// Makes `link` a symbolic link to `target` and says whether it did. Windows lets only a
    /// user who has been given the right make one; where the user of the test has not, the test
    /// says so and holds what it can without.
    fn linked(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        let made = if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        };
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(target, link);
        match made {
            Ok(()) => true,
            Err(error) if error.raw_os_error() == Some(MAY_NOT_MAKE_LINKS) => {
                eprintln!("no link is made on this machine, so nothing is said of links here: {error}");
                false
            }
            Err(error) => panic!("a link could not be made: {error}"),
        }
    }

    #[test]
    fn a_link_in_the_place_of_a_file_or_of_a_folder_on_the_way_is_not_opened() {
        let scratch = test_support::scratch_dir();
        let root = scratch.path().canonicalize().expect("absolute folder");
        let root = if cfg!(windows) {
            PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"))
        } else {
            root
        };
        let folder = root.join("real");
        fs::create_dir(&folder).expect("folder");
        fs::write(folder.join("file.txt"), b"abc").expect("file");
        // What is plain passes: the refusals below are for the links and for nothing else.
        assert!(Item::folder(&folder).is_ok());
        assert!(Item::file(&folder, "file.txt", 3).is_ok());

        // A link where the file is to be, to a file of the very length.
        if !linked(&folder.join("file.txt"), &folder.join("link.txt")) {
            return;
        }
        assert!(Item::file(&folder, "link.txt", 3).is_err());

        // A link where the folder is to be, and a file that is reached through one.
        assert!(linked(&folder, &root.join("by-a-link")));
        assert!(Item::folder(&root.join("by-a-link")).is_err());
        assert!(Item::file(&root.join("by-a-link"), "file.txt", 3).is_err());
        fs::create_dir(folder.join("below")).expect("folder below");
        fs::write(folder.join("below").join("file.txt"), b"abc").expect("file below");
        assert!(Item::folder(&root.join("by-a-link").join("below")).is_err());
        assert!(Item::file(&root.join("by-a-link").join("below"), "file.txt", 3).is_err());
    }
}
