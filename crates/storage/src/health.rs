//! The check of a database whose last run did not close it (docs/database.md, section 8).
//!
//! A database that was closed in order leaves no write-ahead log behind. One whose program ended
//! without warning does, and SQLite takes the log back in when the file is opened next. Before
//! the application uses such a database, it is checked. A database that fails the check is moved
//! aside under a name with the time, and a new one takes its place: the partial files of its
//! downloads stay where they are, but without their records they cannot be taken up again, and the
//! caller is told so that it can say so.
//!
//! **A database is moved aside only when SQLite says that what the file holds is damaged:** the
//! check has findings, or SQLite answers that the file is no database or is malformed. A check
//! that could not be made, because the file is in use, cannot be opened or cannot be read,
//! says nothing of what the file holds: it is an error, and nothing is renamed. A database that
//! a newer build wrote passes the check, is refused where it is opened, and is never moved.
//!
//! A database that was closed in order is looked at as well, since Phase 11, subphase 11D
//! (docs/roadmap.md, section 2.1, the row of the damage that was not looked for): at every
//! start its beginning and its schema are read, which costs little, and a file that SQLite says
//! is no database, or whose schema it cannot read, is moved aside like a database that failed
//! its check (the first since the owner's decision of 2026-12-08, D72; the second since 11D).
//! On the first start of a day, the day a snapshot is made, the whole file is read with the
//! same check as after a run that did not end in order, so that damage further in is found
//! within a day, and the snapshots are offered then. Damage the daily check has not reached yet
//! is met where the file is read, as before. Whatever else SQLite says of such a file, that it
//! is in use, or cannot be opened or read, is left to whoever opens the file for use.
//!
//! The snapshots of a database that is moved aside go with it, under a name with the same time
//! (`snapshots.rs`): they are what is left of its records. The database that takes its place
//! begins with snapshots of its own.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};

use crate::{StorageError, connection, snapshots};

/// What opening a database found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Opened {
    /// The run before this one did not close the database.
    pub after_unclean_end: bool,
    /// The database failed its check. It was moved here, and a new, empty one was made.
    pub moved_aside: Option<PathBuf>,
    /// The folder of the snapshots of the database that was moved aside, where they are now.
    /// `None` if it had none, or if they could not be moved and are where they were.
    pub snapshots_moved_aside: Option<PathBuf>,
    /// What this start made of the user's word that a snapshot was to be put in the
    /// database's place (Phase 11, subphase 11D; `snapshots.rs`). `None` where no word was
    /// given.
    pub restored: Option<snapshots::Restore>,
}

/// What a look at a database came to.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Sound,
    /// What the file holds is not a sound database. The words are for the log.
    Damaged(String),
}

/// The file SQLite keeps beside a database in write-ahead logging, with `suffix` `-wal` or `-shm`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Whether the write-ahead log of the database at `path` holds anything.
fn has_a_log(path: &Path) -> bool {
    std::fs::metadata(beside(path, "-wal")).is_ok_and(|metadata| metadata.len() > 0)
}

/// Whether what SQLite answered says that the content of the file is not that of a sound
/// database: it is no database at all, or its pages do not fit together. Everything else it can
/// say of a file, that it is busy, cannot be opened or cannot be read, says nothing of what the
/// file holds.
fn says_damage(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    )
}

/// What SQLite's quick check says of the database at `path`, with its log taken in, in the
/// lines it answers with. The file is opened as it is opened for use: a log whose database is
/// gone is taken into a new file, which the check then finds wanting.
fn findings_of(path: &Path) -> rusqlite::Result<Vec<String>> {
    let as_for_use =
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(path, as_for_use)?;
    // Something else that reads the file for a moment, a scanner or a backup, is waited for.
    connection.busy_timeout(connection::BUSY_TIMEOUT)?;
    // As on every connection of the application: nothing of the database is written to a
    // temporary file outside its folder.
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    let mut statement = connection.prepare("PRAGMA quick_check")?;
    let findings = statement.query_map([], |row| row.get::<_, String>(0))?;
    findings.collect()
}

/// The check of the database at `path`: sound where SQLite finds nothing, damaged where it
/// says so, and an error where it could not be asked.
fn quick_check(path: &Path) -> Result<Verdict, StorageError> {
    match findings_of(path) {
        Ok(findings) if matches!(findings.as_slice(), [only] if only == "ok") => Ok(Verdict::Sound),
        Ok(findings) => Ok(Verdict::Damaged(format!(
            "its check has findings, the first of them: {}",
            findings.first().map_or("none that is named", String::as_str)
        ))),
        Err(error) if says_damage(&error) => Ok(Verdict::Damaged(error.to_string())),
        Err(error) => Err(StorageError::Sqlite(error)),
    }
}

/// The look a file without a log gets at every start, which costs little: SQLite reads its
/// beginning, which says what the file is, and its schema, which is the first page and what
/// hangs off it. The file is opened as it is, and nothing is made where none is.
///
/// Damaged where SQLite says the file is no database at all (since D72) or that it is
/// malformed (since Phase 11, subphase 11D), which its schema shows for damage behind the
/// first hundred bytes. Whatever else SQLite says of it, that it is in use, or cannot be
/// opened or read, is left to whoever opens the file for use, as before: such a file is not
/// moved, and the look is sound.
fn schema_check(path: &Path) -> Verdict {
    let as_it_is = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let read = Connection::open_with_flags(path, as_it_is).and_then(|connection| {
        connection.busy_timeout(connection::BUSY_TIMEOUT)?;
        connection.pragma_update(None, "temp_store", "MEMORY")?;
        connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })
    });
    match read {
        Err(error) if error.sqlite_error_code() == Some(rusqlite::ErrorCode::NotADatabase) => {
            Verdict::Damaged("the file is no database".to_owned())
        }
        Err(error) if error.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseCorrupt) => {
            Verdict::Damaged(format!("its schema cannot be read: {error}"))
        }
        _ => Verdict::Sound,
    }
}

/// Whether the file at `path` is a sound database, by the two looks a start gives its own: the
/// schema first, then every page (`PRAGMA quick_check`). For the copy of a snapshot before it
/// is put in the database's place (Phase 11, subphase 11D; `snapshots.rs`): a copy that is no
/// database, or is damaged, or cannot be read, is not put in the place of a database that works.
///
/// # Errors
///
/// The words that say what is wrong with it.
pub(crate) fn soundness_of(path: &Path) -> Result<(), String> {
    if let Verdict::Damaged(why) = schema_check(path) {
        return Err(why);
    }
    match quick_check(path) {
        Ok(Verdict::Sound) => Ok(()),
        Ok(Verdict::Damaged(why)) => Err(why),
        Err(error) => Err(format!("it could not be checked: {error}")),
    }
}

/// Renames the database and what lies beside it, so that nothing of it is lost and nothing of it
/// is used. Returns where the database is now, and where its snapshots are if it had any.
fn move_aside(path: &Path, now: SystemTime) -> Result<(PathBuf, Option<PathBuf>), StorageError> {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let snapshots = snapshots::folder_beside(path);
    let mut mark = format!(".damaged-{seconds}");
    let mut attempt = 1;
    // One mark for the two: neither name is taken.
    while beside(path, &mark).exists() || beside(&snapshots, &mark).exists() {
        attempt += 1;
        mark = format!(".damaged-{seconds}-{attempt}");
    }
    let aside = beside(path, &mark);
    std::fs::rename(path, &aside).map_err(StorageError::MoveAside)?;
    for suffix in ["-wal", "-shm"] {
        let side_file = beside(path, suffix);
        if side_file.exists() {
            // Without the database these are of no use to the new one. If one cannot be moved it
            // is removed; if that fails too, opening the new database reports it.
            if std::fs::rename(&side_file, beside(&aside, suffix)).is_err() {
                let _ = std::fs::remove_file(&side_file);
            }
        }
    }
    // The snapshots are of the database that goes, and go with it: what is made beside the new
    // one from here on must not push them out.
    let snapshots_aside = beside(&snapshots, &mark);
    let moved = snapshots.is_dir()
        && match std::fs::rename(&snapshots, &snapshots_aside) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(
                    %error,
                    "the snapshots of the damaged database could not be moved aside with it; they stay \
                     where they are"
                );
                false
            }
        };
    Ok((aside, moved.then_some(snapshots_aside)))
}

/// Whether the whole file is to be read at this start, although the run before closed it in
/// order: on the first start of a day, when a snapshot is due (Phase 11, subphase 11D). A
/// folder of snapshots that cannot be read decides nothing: the look stays the cheap one.
fn whole_file_is_due(path: &Path, now: SystemTime) -> bool {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    snapshots::is_due(&snapshots::folder_beside(path), seconds).unwrap_or(false)
}

/// Looks at the database at `path` before it is opened for use.
pub(crate) fn examine(path: &Path, now: SystemTime) -> Result<Opened, StorageError> {
    let restored = snapshots::restore_if_asked(path, now).map_err(StorageError::Snapshot)?;
    match &restored {
        Some(snapshots::Restore::Done { snapshot, replaced }) => {
            let replaced = replaced
                .as_ref()
                .map_or_else(|| "none was there".to_owned(), |path| path.display().to_string());
            tracing::warn!(
                snapshot = %snapshot.display(),
                replaced = %replaced,
                "a snapshot was put in the database's place, as asked; the database of before is beside it"
            );
        }
        Some(snapshots::Restore::NotDone { snapshot, why }) => tracing::warn!(
            snapshot = %snapshot.display(),
            why,
            "the snapshot that was to be put in the database's place was not: the database is as it was"
        ),
        None => {}
    }
    let after_unclean_end = has_a_log(path);
    let verdict = if after_unclean_end {
        quick_check(path)?
    } else if !path.is_file() {
        // Not there yet, or no file: whoever opens it for use says what it is.
        return Ok(Opened {
            restored,
            ..Opened::default()
        });
    } else if whole_file_is_due(path, now) {
        // The first start of a day: every page is read, as the snapshot that follows reads it.
        match quick_check(path) {
            Ok(verdict) => verdict,
            // In use, or cannot be read: nothing of what the file holds, which whoever opens
            // it for use meets, as before.
            Err(_) => Verdict::Sound,
        }
    } else {
        schema_check(path)
    };
    match verdict {
        Verdict::Sound => {
            if after_unclean_end {
                tracing::info!("the database was not closed by the run before; it passed its check");
            }
            Ok(Opened {
                after_unclean_end,
                restored,
                ..Opened::default()
            })
        }
        Verdict::Damaged(why) => {
            let (aside, snapshots_moved_aside) = move_aside(path, now)?;
            tracing::warn!(
                why,
                aside = %aside.display(),
                "the database failed its check and was moved aside; a new one takes its place"
            );
            Ok(Opened {
                after_unclean_end,
                moved_aside: Some(aside),
                snapshots_moved_aside,
                restored,
            })
        }
    }
}
