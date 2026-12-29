//! The snapshots of the database, listed and put back (Phase 11, subphase 11D; docs/phase-11-plan.md,
//! section 4.6; docs/roadmap.md, D85 and D165; docs/api.md, section 1.31): `snapshots.list` says
//! which snapshots there are, and `snapshots.restore` asks that one of them be put in the
//! database's place at the next start of the engine, or takes that word back. The engine moves
//! nothing while it runs: a snapshot is an earlier moment of the records, and which moment is
//! wanted is the user's to say, with the question asked first by whoever shows the list.

use serde::{Deserialize, Serialize};

use crate::ErrorBody;

/// One snapshot of the database, as `snapshots.list` says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SnapshotEntry {
    /// The name of the file, which says the moment it was made at; the name `snapshots.restore`
    /// takes.
    pub name: String,
    /// The moment it was made at, in milliseconds since 1970.
    pub made_at: u64,
    pub bytes: u64,
    /// Whether it is a snapshot of a database that this start moved aside as damaged (`engine.info`,
    /// `database_moved_aside`): the newest of those is what the user can go on from. `false` for
    /// a snapshot of the database in use.
    pub of_the_database_moved_aside: bool,
}

/// The answer to `snapshots.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct SnapshotsResult {
    /// The newest first: those of the database in use, then those of a database moved aside at
    /// this start, if any.
    pub snapshots: Vec<SnapshotEntry>,
    /// The snapshot that is to be put in the database's place at the next start, where the user
    /// asked for one and has not taken the word back. Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_at_next_start: Option<SnapshotEntry>,
}

/// The parameters of `snapshots.restore`: the snapshot that is to be put in the database's place
/// at the next start, by its name and by which list it stands in; or no name, which takes a
/// word given before back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct SnapshotsRestoreParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the name is of the list of the database moved aside at this start
    /// (`SnapshotEntry::of_the_database_moved_aside`). `false` where left out.
    #[serde(default)]
    pub of_the_database_moved_aside: bool,
}

impl SnapshotsRestoreParams {
    /// # Errors
    ///
    /// `bad_request` for a name that is empty, or that is no name of a file: a snapshot is
    /// named as the listing names it, and never by a path.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if let Some(name) = &self.name {
            if name.is_empty() || name.len() > 64 {
                return Err(ErrorBody::bad_request(
                    "`name` is the name of a snapshot, as the list says it",
                ));
            }
            if name.contains(['/', '\\', ':']) || name.contains("..") {
                return Err(ErrorBody::bad_request("`name` is a name and no path"));
            }
        }
        Ok(())
    }
}

/// The answer to `snapshots.restore`: what is to be put in the database's place at the next
/// start, as `snapshots.list` says it, or nothing where the word was taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct SnapshotsRestoreResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_at_next_start: Option<SnapshotEntry>,
}

/// What `engine.info` says of a snapshot that the user asked to have put in the database's
/// place, which this start answered: it was put there, with the database of before moved aside
/// beside it; or it was not, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct DatabaseRestored {
    /// The path of the snapshot.
    pub snapshot: String,
    /// Where the database of before is now. Left out where the snapshot was not put back, and
    /// where there was no database to move aside.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<String>,
    /// Why the snapshot was not put back. Left out where it was: `problem` says which of the
    /// two happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_name_and_no_path() {
        for fine in [None, Some("snapshot-1796644800.sqlite3".to_owned())] {
            assert!(
                SnapshotsRestoreParams {
                    name: fine.clone(),
                    of_the_database_moved_aside: false,
                }
                .validate()
                .is_ok(),
                "{fine:?}"
            );
        }
        for bad in [
            "",
            "../snapshot-1.sqlite3",
            "snapshots/snapshot-1.sqlite3",
            "C:\\x",
            "a\\b",
        ] {
            assert!(
                SnapshotsRestoreParams {
                    name: Some(bad.to_owned()),
                    of_the_database_moved_aside: true,
                }
                .validate()
                .is_err(),
                "{bad:?}"
            );
        }
        let long = "s".repeat(65);
        assert!(
            SnapshotsRestoreParams {
                name: Some(long),
                of_the_database_moved_aside: false,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn the_fields_that_are_left_out_are_left_out_on_the_wire() {
        let listed = SnapshotsResult {
            snapshots: vec![SnapshotEntry {
                name: "snapshot-1796644800.sqlite3".to_owned(),
                made_at: 1_796_644_800_000,
                bytes: 65_536,
                of_the_database_moved_aside: false,
            }],
            restore_at_next_start: None,
        };
        let json = serde_json::to_value(&listed).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "snapshots": [{
                    "name": "snapshot-1796644800.sqlite3",
                    "made_at": 1_796_644_800_000_u64,
                    "bytes": 65_536,
                    "of_the_database_moved_aside": false
                }]
            })
        );
        let back: SnapshotsResult = serde_json::from_value(json).unwrap();
        assert_eq!(back, listed);
        let withdrawn: SnapshotsRestoreParams = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(withdrawn.name, None);
        assert!(!withdrawn.of_the_database_moved_aside);
    }
}
