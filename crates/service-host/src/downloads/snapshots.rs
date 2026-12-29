//! The snapshots of the database, listed and put back (Phase 11, subphase 11D;
//! docs/phase-11-plan.md, section 4.6; docs/roadmap.md, D85 and D165; docs/api.md, section
//! 1.31): `snapshots.list` and `snapshots.restore`, answered by the download service, which
//! knows whether downloads are at work. A snapshot is put in the database's place at the next
//! start of the engine and never while it runs (`storage`, `snapshots.rs`); the word is refused
//! while a download, or a job of the media manager, is at work (D165, point 1), since what
//! either writes to the records would go with the database that is moved aside.

use std::path::Path;

use ipc_protocol::{
    ErrorBody, ErrorCode, SnapshotEntry, SnapshotsRestoreParams, SnapshotsRestoreResult, SnapshotsResult,
};
use serde_json::Value;
use storage::SnapshotFile;

use super::{Service, encode};

impl Service {
    /// `snapshots.list`: the snapshots of the database in use, and of a database this start
    /// moved aside as damaged, the newest first, with the one that is to be put back at the
    /// next start where the user asked for one.
    pub(super) fn snapshots_list(&self) -> Result<Value, ErrorBody> {
        let (snapshots, asked) = self.snapshots_and_the_word()?;
        let restore_at_next_start = asked.and_then(|asked| {
            snapshots
                .iter()
                .find(|snapshot| snapshot.path == asked)
                .map(|snapshot| self.entry_of(snapshot))
        });
        encode(SnapshotsResult {
            snapshots: snapshots.iter().map(|snapshot| self.entry_of(snapshot)).collect(),
            restore_at_next_start,
        })
    }

    /// `snapshots.restore`: the word that the snapshot named is to be put in the database's
    /// place at the next start, kept beside the database; or the word taken back, where no
    /// name is given. Refused with `not_found` for a name the list does not have, which is
    /// judged first, and with `conflict` while a download or a job of the media manager is
    /// at work.
    pub(super) fn snapshots_restore(&self, params: SnapshotsRestoreParams) -> Result<Value, ErrorBody> {
        let Some(name) = params.name else {
            self.database
                .withdraw_restore()
                .map_err(|error| self.faults.internal("taking the word of a restore back", &error))?;
            return encode(SnapshotsRestoreResult {
                restore_at_next_start: None,
            });
        };
        // The name is judged first, as the parameters of every word are: a name the list does
        // not have is wrong whatever is at work. Then what is at work: a download keeps its
        // place a moment after its record says it is at rest, until the engine has let go of
        // it, and the word is refused for that moment too.
        let (snapshots, _) = self.snapshots_and_the_word()?;
        let chosen = snapshots
            .iter()
            .find(|snapshot| {
                snapshot.name == name
                    && self.is_of_the_database_moved_aside(&snapshot.path)
                        == params.of_the_database_moved_aside
            })
            .ok_or_else(|| ErrorBody::new(ErrorCode::NotFound, format!("no snapshot is named {name}")))?;
        let at_work = match (self.active.len(), self.jobs_at_work) {
            (0, 0) => None,
            (downloads, 0) => Some(format!("{downloads} download(s) are at work")),
            (0, jobs) => Some(format!("{jobs} job(s) of the media manager are at work")),
            (downloads, jobs) => Some(format!(
                "{downloads} download(s) and {jobs} job(s) of the media manager are at work"
            )),
        };
        if let Some(at_work) = at_work {
            return Err(ErrorBody::conflict(format!(
                "{at_work}; a snapshot is put back once nothing writes to the records"
            )));
        }
        self.database
            .ask_restore(&chosen.path)
            .map_err(|error| self.faults.internal("keeping the word of a restore", &error))?;
        encode(SnapshotsRestoreResult {
            restore_at_next_start: Some(self.entry_of(chosen)),
        })
    }

    fn snapshots_and_the_word(&self) -> Result<(Vec<SnapshotFile>, Option<std::path::PathBuf>), ErrorBody> {
        let snapshots = self.database.list_snapshots().map_err(|error| {
            self.faults
                .internal("listing the snapshots of the database", &error)
        })?;
        let asked = self
            .database
            .restore_asked()
            .map_err(|error| self.faults.internal("reading the word of a restore", &error))?;
        Ok((snapshots, asked))
    }

    /// Whether a snapshot lies in the folder that went aside with a damaged database at this
    /// start, rather than in the folder of the database in use.
    fn is_of_the_database_moved_aside(&self, path: &Path) -> bool {
        self.database
            .opened()
            .snapshots_moved_aside
            .as_deref()
            .is_some_and(|aside| path.parent() == Some(aside))
    }

    fn entry_of(&self, snapshot: &SnapshotFile) -> SnapshotEntry {
        SnapshotEntry {
            name: snapshot.name.clone(),
            made_at: snapshot.made_at.saturating_mul(1000),
            bytes: snapshot.bytes,
            of_the_database_moved_aside: self.is_of_the_database_moved_aside(&snapshot.path),
        }
    }
}
