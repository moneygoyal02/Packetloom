//! Snapshots of the database (docs/database.md, section 8; docs/phase-5a-plan.md, section 4.3).
//!
//! A snapshot is a copy of the whole database as it is at one moment, made by SQLite itself
//! (`VACUUM INTO`) on the connection that writes: no second connection that could write is
//! opened for it. It holds what the database holds: metadata, and the secrets only in their
//! sealed form. It is written into the folder `snapshots` beside the database and nowhere else.
//!
//! - **At most one a day.** None is made while there is one whose name says a moment within the
//!   last day. A name that says a moment that has not come, as a clock that was wrong leaves
//!   one, does not count, and is the first to go.
//! - **Three are kept.** When one has been made, all but the three newest are removed. Only a
//!   file that has the name of a snapshot is ever removed: whatever else is in the folder is
//!   not this crate's.
//! - **A file under the name of a snapshot is a whole one.** A snapshot is written under another
//!   name, handed to the disk, and given its name then. What an attempt left that did not end
//!   is removed by the next.
//! - **The snapshots of a database that is moved aside go with it** (`health.rs`).
//!
//! **A snapshot is put back at the next start, on the user's word** (Phase 11, subphase 11D;
//! docs/roadmap.md, D85 and D165): the word is kept as a small file beside the database, which
//! names the snapshot; the next start finds it, moves the database of now aside under a name
//! with the time (`<name>.replaced-<seconds>`, as a damaged one is moved with `damaged`), copies
//! the snapshot into the database's place, and removes the word, whether or not the copy could
//! be made. The snapshot itself stays where it is, and the folder of snapshots stays with the
//! database: the one put back is an earlier moment of the same records. A snapshot that is
//! gone, or is not in one of the two folders snapshots are kept in, is not put back, and the
//! start says so. A listing says what snapshots there are, by name, moment and length.

use std::cmp::Reverse;
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::StorageError;

/// The folder of the snapshots, beside the database.
const FOLDER: &str = "snapshots";
/// A snapshot is `snapshot-`, the moment it was made at in seconds since 1970, and `.sqlite3`.
const PREFIX: &str = "snapshot-";
const SUFFIX: &str = ".sqlite3";
/// What stands behind the name of a snapshot until all of it is on the disk.
const UNFINISHED: &str = ".tmp";
/// The longest moment a name is read with: enough for every moment of the next thirty
/// thousand years, and short enough to be a number.
const LONGEST_MOMENT: usize = 12;

/// How many snapshots are kept: the newest.
pub const SNAPSHOTS_KEPT: usize = 3;
/// No snapshot is made while there is one younger than this.
pub const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// What became of a snapshot that was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snapshot {
    /// One was made.
    Made {
        /// Where it is.
        path: PathBuf,
        /// How long the file is.
        bytes: u64,
        /// How many older ones were removed, so that no more than three are left.
        removed: usize,
    },
    /// None was made: this one is younger than a day.
    NotDue { newest: PathBuf },
}

/// The folder in which the snapshots of the database at `database` are kept.
pub(crate) fn folder_beside(database: &Path) -> PathBuf {
    database
        .parent()
        .map_or_else(|| PathBuf::from(FOLDER), |folder| folder.join(FOLDER))
}

/// The file beside the database that holds the user's word that a snapshot is to be put back
/// at the next start: `<database>.restore`, with the path of the snapshot as its text.
pub(crate) fn restore_marker(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".restore");
    PathBuf::from(name)
}

/// One snapshot, as a listing says it (Phase 11, subphase 11D).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotFile {
    /// Its name, which says the moment it was made at.
    pub name: String,
    pub path: PathBuf,
    /// The moment its name says, in seconds since 1970.
    pub made_at: u64,
    pub bytes: u64,
}

/// The snapshots in `folder`, the newest first. A folder that is not there holds none; a file
/// whose length cannot be read is left out.
///
/// # Errors
///
/// If the folder cannot be read.
pub fn list_in(folder: &Path) -> io::Result<Vec<SnapshotFile>> {
    let mut found: Vec<SnapshotFile> = snapshots_in(folder)?
        .into_iter()
        .filter_map(|(made_at, path)| {
            let bytes = std::fs::metadata(&path).ok()?.len();
            let name = path.file_name()?.to_str()?.to_owned();
            Some(SnapshotFile {
                name,
                path,
                made_at,
                bytes,
            })
        })
        .collect();
    found.sort_by_key(|snapshot| Reverse(snapshot.made_at));
    Ok(found)
}

/// Whether the name is one a snapshot has.
pub fn is_a_snapshot_name(name: &str) -> bool {
    moment_of(name).is_some()
}

/// Keeps the word that `snapshot` is to be put in the database's place at the next start.
/// `snapshot` is a path this crate's listing gave: the caller has checked that it names a
/// snapshot, and the start checks it again.
///
/// # Errors
///
/// If the word cannot be written.
pub(crate) fn ask_restore(database: &Path, snapshot: &Path) -> io::Result<()> {
    let text = snapshot.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the snapshot has a name that is no text",
        )
    })?;
    std::fs::write(restore_marker(database), text)
}

/// The snapshot the user asked to have put back at the next start, if any.
///
/// # Errors
///
/// If the word is there and cannot be read.
pub(crate) fn restore_asked(database: &Path) -> io::Result<Option<PathBuf>> {
    match std::fs::read_to_string(restore_marker(database)) {
        Ok(text) => Ok(Some(PathBuf::from(text.trim()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Takes the word back: nothing is put back at the next start.
///
/// # Errors
///
/// If the word is there and cannot be removed.
pub(crate) fn withdraw_restore(database: &Path) -> io::Result<()> {
    match std::fs::remove_file(restore_marker(database)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// What a start made of the word that a snapshot was to be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restore {
    /// The snapshot is in the database's place; the database that was there is at `replaced`,
    /// or there was none to move aside.
    Done {
        snapshot: PathBuf,
        replaced: Option<PathBuf>,
    },
    /// The snapshot was not put back, and the database is as it was. The words say why.
    NotDone { snapshot: PathBuf, why: String },
}

/// Whether `snapshot` lies where snapshots of the database at `database` are kept: in the
/// folder beside it, or in a folder of snapshots that was moved aside with a damaged
/// database, beside it too. Nothing else is put in a database's place, whatever the word says.
fn is_in_a_snapshots_folder(database: &Path, snapshot: &Path) -> bool {
    let Some(data_folder) = database.parent() else {
        return false;
    };
    let Some(folder) = snapshot.parent() else {
        return false;
    };
    if folder.parent() != Some(data_folder) {
        return false;
    }
    folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name == FOLDER || name.starts_with(&format!("{FOLDER}.damaged-")))
}

/// Copies the file at `from` to a new file at `to`, and puts it on the disk before returning:
/// a read and a write at a time, through a buffer of this function's own, and not with the
/// standard library's copy, which on each system asks the kernel to copy the file for it with
/// a call that no program of this project imports yet (`copy_file_range` and `sendfile` on
/// Linux, `fcopyfile` on macOS, `CopyFileExW` on Windows); the import audit of each program
/// stays as it is, and a database of a few megabytes is copied in a moment either way.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    use std::io::{Read, Write};
    let mut source = std::fs::File::open(from)?;
    // What a start that ended in the middle left under this name is written over.
    let mut target = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(to)?;
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        target.write_all(&buffer[..read])?;
    }
    target.sync_all()
}

/// The file beside the database that a start writes while it puts a snapshot in the database's
/// place: `<database>.restoring-from`, with the path of the snapshot on its first line and,
/// on its second, the name the database of now is given. It stands from the moment the copy
/// is whole and checked until the copy has the database's name, so that a start which ends
/// in between is finished by the next (`finish_what_a_start_left`).
pub(crate) fn restore_note(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".restoring-from");
    PathBuf::from(name)
}

/// The file the copy of a snapshot is written to before it is given the database's name:
/// `<database>.restoring`.
pub(crate) fn restore_staging(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".restoring");
    PathBuf::from(name)
}

/// Puts the snapshot the user asked for in the database's place, if the user asked for one:
/// before the database is opened for use, at a start (Phase 11, subphase 11D). First, what a
/// start before this one left in the middle of the same is finished or cleared away
/// (`finish_what_a_start_left`); then the word is read.
///
/// The order of the steps is what makes a start that ends anywhere in them safe: the snapshot
/// is copied beside the database's place and the copy is checked as a database is checked
/// (its schema, then every page) before anything is moved; the word is taken away, and a note
/// of what is being done is written, before the database of now goes aside; and the copy is
/// given the database's name last. A word that was taken away is never acted on twice, so a
/// snapshot is never put over a database that has been written to since; a note is acted on
/// by the next start, which finds the copy whole and checked.
///
/// # Errors
///
/// If the word or the note cannot be read or removed. What the copy came to is said in the
/// outcome, not as an error: a start goes on with the database it has.
pub(crate) fn restore_if_asked(database: &Path, now: SystemTime) -> io::Result<Option<Restore>> {
    if let Some(finished) = finish_what_a_start_left(database, now)? {
        // A word given since is read by the next start, so that one start does one thing.
        return Ok(Some(finished));
    }
    let Some(snapshot) = restore_asked(database)? else {
        return Ok(None);
    };
    let staging = restore_staging(database);
    let not_done = |why: String| -> io::Result<Option<Restore>> {
        let _ = std::fs::remove_file(&staging);
        withdraw_restore(database)?;
        Ok(Some(Restore::NotDone {
            snapshot: snapshot.clone(),
            why,
        }))
    };
    let names_a_snapshot = snapshot
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_a_snapshot_name);
    if !names_a_snapshot || !is_in_a_snapshots_folder(database, &snapshot) {
        return not_done("it is not a snapshot of this database, by its name or by where it lies".to_owned());
    }
    if !snapshot.is_file() {
        return not_done("it is not there any more".to_owned());
    }
    // 1. The copy, made beside the database's place and put on the disk.
    if let Err(error) = copy_whole(&snapshot, &staging) {
        return not_done(format!("it could not be copied: {error}"));
    }
    // 2. The copy is looked at as a database is looked at before it is used: a snapshot that
    //    is damaged, or is no database, is not put in the place of one that works.
    if let Err(why) = crate::health::soundness_of(&staging) {
        return not_done(format!("the snapshot is damaged: {why}"));
    }
    // 3. The word is taken away and the note written, before anything is moved.
    let replaced = database.exists().then(|| replaced_name(database, now));
    let note = format!(
        "{}\n{}\n",
        snapshot.display(),
        replaced
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default()
    );
    if let Err(error) = std::fs::write(restore_note(database), note) {
        return not_done(format!("the note of the restore could not be written: {error}"));
    }
    if let Err(error) = withdraw_restore(database) {
        let _ = std::fs::remove_file(&staging);
        let _ = std::fs::remove_file(restore_note(database));
        return Err(error);
    }
    // 4. The database of now goes aside under a name with the time, with what lies beside it;
    //    the snapshots stay, since they are earlier moments of the same records. 5. The copy
    //    takes its name.
    Ok(Some(put_in_place(database, &snapshot, replaced)))
}

/// Finishes a restore that a start before this one began and did not end: the note says what
/// was being done, and the copy, where it is still there, is whole and checked. A copy without
/// a note is one a start left before it took the word, and is removed; the word, if it is
/// still there, has the next start copy anew.
///
/// # Errors
///
/// If the note cannot be read or removed.
fn finish_what_a_start_left(database: &Path, now: SystemTime) -> io::Result<Option<Restore>> {
    let note = restore_note(database);
    let staging = restore_staging(database);
    let text = match std::fs::read_to_string(&note) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if staging.is_file() {
                tracing::warn!(
                    copy = %staging.display(),
                    "a copy of a snapshot that an earlier start left before it took the word is removed"
                );
                std::fs::remove_file(&staging)?;
            }
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let mut lines = text.lines();
    let snapshot = PathBuf::from(lines.next().unwrap_or_default().trim());
    let replaced = lines
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from);
    tracing::warn!(
        snapshot = %snapshot.display(),
        "a start before this one ended while it put a snapshot in the database's place; it is finished now"
    );
    if staging.is_file() {
        // The copy had not been given the database's name. The database of now is in its
        // place still, and goes aside under the name the note says, or a fresh one where that
        // name was taken meanwhile; or it is aside already, where the note says.
        let replaced = if database.exists() {
            Some(match replaced {
                Some(aside) if !aside.exists() => aside,
                _ => replaced_name(database, now),
            })
        } else {
            replaced.filter(|aside| aside.exists())
        };
        return Ok(Some(put_in_place(database, &snapshot, replaced)));
    }
    std::fs::remove_file(&note)?;
    if database.exists() {
        // The copy has the database's name; only the note was left.
        return Ok(Some(Restore::Done {
            snapshot,
            replaced: replaced.filter(|aside| aside.exists()),
        }));
    }
    Ok(Some(Restore::NotDone {
        snapshot,
        why:
            "a start before this one ended in the middle, and neither the copy nor the database is there now"
                .to_owned(),
    }))
}

/// Steps 4 and 5: the database of now goes aside under `replaced`, where there is one to
/// move, and the copy is given the database's name; the note goes last. A step that fails
/// puts back what it can and says why.
fn put_in_place(database: &Path, snapshot: &Path, replaced: Option<PathBuf>) -> Restore {
    let staging = restore_staging(database);
    let note = restore_note(database);
    let not_done = |why: String| {
        let _ = std::fs::remove_file(&staging);
        let _ = std::fs::remove_file(&note);
        Restore::NotDone {
            snapshot: snapshot.to_path_buf(),
            why,
        }
    };
    let mut moved = None;
    if let Some(aside) = &replaced
        && database.exists()
    {
        if let Err(error) = move_replaced(database, aside) {
            return not_done(format!("the database of now could not be moved aside: {error}"));
        }
        moved = Some(aside.clone());
    }
    if let Err(error) = std::fs::rename(&staging, database) {
        // The database of now is at `replaced` and nothing is in its place: put it back.
        if let Some(aside) = &moved {
            let _ = std::fs::rename(aside, database);
        }
        return not_done(format!(
            "the copy could not be given the database's name: {error}"
        ));
    }
    if let Err(error) = std::fs::remove_file(&note) {
        // The next start finds the note without the copy and takes it away, saying what was
        // done once more.
        tracing::warn!(%error, "the note of a restore that is done could not be removed");
    }
    Restore::Done {
        snapshot: snapshot.to_path_buf(),
        replaced: replaced.filter(|aside| aside.exists()),
    }
}

/// The name the database of now is given when a snapshot takes its place: the database's name
/// with the time and `replaced` behind it, where nothing has that name yet.
fn replaced_name(database: &Path, now: SystemTime) -> PathBuf {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let beside = |suffix: &str| {
        let mut name = database.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut mark = format!(".replaced-{seconds}");
    let mut attempt = 1;
    while beside(&mark).exists() {
        attempt += 1;
        mark = format!(".replaced-{seconds}-{attempt}");
    }
    beside(&mark)
}

/// Renames the database at `database` to `aside`, with the log and the shared memory beside it.
fn move_replaced(database: &Path, aside: &Path) -> io::Result<()> {
    std::fs::rename(database, aside)?;
    for suffix in ["-wal", "-shm"] {
        let mut side_file = database.as_os_str().to_owned();
        side_file.push(suffix);
        let side_file = PathBuf::from(side_file);
        if side_file.exists() {
            let mut moved = aside.as_os_str().to_owned();
            moved.push(suffix);
            if std::fs::rename(&side_file, PathBuf::from(moved)).is_err() {
                let _ = std::fs::remove_file(&side_file);
            }
        }
    }
    Ok(())
}

/// Whether a snapshot is due in `folder` at `now`, in seconds since 1970: there is none whose
/// name says a moment within the last day. The first start of a day is one where it is, and
/// the check of the database at a start reads the whole file then (`health.rs`).
pub(crate) fn is_due(folder: &Path, now: u64) -> io::Result<bool> {
    let existing = snapshots_in(folder)?;
    Ok(!existing
        .iter()
        .any(|(at, _)| *at <= now && now - *at < SNAPSHOT_INTERVAL.as_secs()))
}

/// The moment the name of a file says a snapshot was made at. `None` for a name that is not
/// the name of a snapshot.
fn moment_of(name: &str) -> Option<u64> {
    let digits = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let is_a_moment = !digits.is_empty()
        && digits.len() <= LONGEST_MOMENT
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    if !is_a_moment {
        return None;
    }
    digits.parse().ok()
}

/// The files of `folder` that have the name `named` picks, each with what it picked. A folder
/// that is not there holds none. Only files count: no folder, and no link, whatever it is
/// called.
fn files_named<T>(folder: &Path, named: impl Fn(&str) -> Option<T>) -> io::Result<Vec<(T, PathBuf)>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        if let Some(picked) = name.to_str().and_then(&named) {
            found.push((picked, entry.path()));
        }
    }
    Ok(found)
}

/// The snapshots in `folder`, each with the moment its name says.
fn snapshots_in(folder: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    files_named(folder, moment_of)
}

/// What attempts that did not end left in `folder`: files that have the name of a snapshot,
/// and behind it the mark of one that is not finished.
fn unfinished_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let left = files_named(folder, |name| name.strip_suffix(UNFINISHED).and_then(moment_of))?;
    Ok(left.into_iter().map(|(_, path)| path).collect())
}

/// Makes a snapshot of the database of `connection` in `folder`, unless there is one that is
/// younger than a day, and removes all but the newest three.
///
/// # Errors
///
/// If the folder cannot be read or made, or the snapshot cannot be written: by SQLite, to the
/// disk, or under its name. Nothing is left under the name of a snapshot then, and no snapshot
/// that was there is removed.
pub(crate) fn make_if_due(
    connection: &Connection,
    folder: &Path,
    now: SystemTime,
) -> Result<Snapshot, StorageError> {
    let now = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let existing = snapshots_in(folder).map_err(StorageError::Snapshot)?;
    let young = existing
        .iter()
        .filter(|(at, _)| *at <= now && now - *at < SNAPSHOT_INTERVAL.as_secs())
        .max_by_key(|(at, _)| *at);
    if let Some((_, newest)) = young {
        return Ok(Snapshot::NotDue {
            newest: newest.clone(),
        });
    }

    std::fs::create_dir_all(folder).map_err(StorageError::Snapshot)?;
    for left in unfinished_in(folder).map_err(StorageError::Snapshot)? {
        std::fs::remove_file(&left).map_err(StorageError::Snapshot)?;
    }
    let name = format!("{PREFIX}{now}{SUFFIX}");
    let path = folder.join(&name);
    let unfinished = folder.join(format!("{name}{UNFINISHED}"));
    let written = write_whole(connection, &unfinished, &path);
    if written.is_err() {
        // What was begun is no snapshot. If it cannot be removed now, the next attempt does it.
        let _ = std::fs::remove_file(&unfinished);
    }
    let bytes = written?;

    // The newest first. A name that says a moment that has not come stands behind all others.
    let mut all = snapshots_in(folder).map_err(StorageError::Snapshot)?;
    all.sort_by_key(|(at, _)| (*at > now, Reverse(*at)));
    let mut removed = 0;
    for (_, old) in all.iter().skip(SNAPSHOTS_KEPT) {
        match std::fs::remove_file(old) {
            Ok(()) => removed += 1,
            // It stays one more day. The snapshot that was made is made.
            Err(error) => tracing::warn!(%error, "an old snapshot of the database could not be removed"),
        }
    }
    Ok(Snapshot::Made { path, bytes, removed })
}

/// Has SQLite write the whole database into `unfinished`, hands the file to the disk, and gives
/// it its name. Returns how long it is.
fn write_whole(connection: &Connection, unfinished: &Path, path: &Path) -> Result<u64, StorageError> {
    let target = unfinished.to_str().ok_or_else(|| {
        StorageError::Snapshot(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the folder of the snapshots has a name that is no text",
        ))
    })?;
    connection.execute("VACUUM INTO ?1", [target])?;
    // On the disk before it has its name: a file under the name of a snapshot is a whole one.
    let file = OpenOptions::new()
        .write(true)
        .open(unfinished)
        .map_err(StorageError::Snapshot)?;
    file.sync_all().map_err(StorageError::Snapshot)?;
    let bytes = file.metadata().map_err(StorageError::Snapshot)?.len();
    drop(file);
    std::fs::rename(unfinished, path).map_err(StorageError::Snapshot)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_snapshot_says_when_it_was_made_and_no_other_name_does() {
        assert_eq!(moment_of("snapshot-1796672400.sqlite3"), Some(1_796_672_400));
        assert_eq!(moment_of("snapshot-0.sqlite3"), Some(0));
        assert_eq!(moment_of("snapshot-999999999999.sqlite3"), Some(999_999_999_999));
        for other in [
            "snapshot-.sqlite3",
            "snapshot-1796672400.sqlite3.tmp",
            "snapshot-1796672400.sqlite3-wal",
            "snapshot-1796672400.db",
            "snapshot-17966724oo.sqlite3",
            "snapshot--5.sqlite3",
            "snapshot-+5.sqlite3",
            "snapshot- 5.sqlite3",
            "snapshot-1.5.sqlite3",
            // Longer than any moment is written.
            "snapshot-1000000000000.sqlite3",
            "Snapshot-1796672400.sqlite3",
            "my-snapshot-1796672400.sqlite3",
            "records.sqlite3",
            "",
        ] {
            assert_eq!(moment_of(other), None, "{other:?}");
        }
    }

    #[test]
    fn the_snapshots_are_kept_in_a_folder_beside_the_database() {
        let database = Path::new("data").join("records.sqlite3");
        assert_eq!(folder_beside(&database), Path::new("data").join("snapshots"));
        assert_eq!(
            folder_beside(Path::new("records.sqlite3")),
            Path::new("snapshots")
        );
    }
}
