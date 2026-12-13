//! Only an existing local directory or the completed regular file below it may be opened.
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// A checked destination. The caller supplies the recorded folder and name, never a path
/// taken from an open request. Check again after a native confirmation, before dispatch.
pub struct Item {
    path: PathBuf,
    length: Option<u64>,
}

fn invalid() -> io::Error {
    io::Error::other("The recorded item is missing, changed or not a plain local file or folder.")
}

fn plain(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(|_| invalid())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Also refuse junctions, cloud placeholders and other reparse points.
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
    }
    if metadata.is_symlink() {
        return Err(invalid());
    }
    Ok(metadata)
}

fn leaf(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with([' ', '.'])
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
}

impl Item {
    pub fn folder(folder: &Path) -> io::Result<Self> {
        let item = Self {
            path: folder.to_owned(),
            length: None,
        };
        item.check()?;
        Ok(item)
    }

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

    pub fn open(&self) -> io::Result<()> {
        self.check()?;
        #[cfg(windows)]
        return crate::windows::open_item(&self.path);
        #[cfg(not(windows))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Opening is only available on Windows.",
        ))
    }
}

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
}
