use serde::{Deserialize, Serialize};

use crate::{Capability, DatabaseRestored, ResourceMode};

/// What the diagnostics panel shows about the running engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct EngineInfo {
    pub engine_version: String,
    pub protocol: u32,
    pub capabilities: Vec<Capability>,
    /// Version of the local database schema.
    pub schema_version: u32,
    pub paths: PathsInfo,
    /// The resource mode the engine is in. Left out by an engine that runs no downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ResourceMode>,
    /// The limit on bytes a second for everything, as it is in force: the user's setting
    /// (`engine.speed_limit`), or what a schedule holds in its place (docs/phase-6-plan.md,
    /// sections 4.3 and 4.4). Left out where none is in force, and by an engine that runs no
    /// downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// Whether this engine keeps the user and the password of a download, and those of the
    /// proxy, for its next run: sealed in its database, under a key that this system keeps for
    /// its user. `false` where it does not: they are then held in memory until the engine
    /// ends, and a download that needs them asks again after that. Left out by an engine that
    /// runs no downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_kept: Option<bool>,
    /// Who keeps the key the credentials are sealed under, in the words of the system the
    /// engine runs on (Phase 11, subphase 11C): the system, sealed for the user (Windows); the
    /// keychain (macOS); the program, in a file the user alone may read (Linux). Left out by
    /// an engine that runs no downloads, and where credentials are not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials_keeper: Option<String>,
    /// Where the database of the run before was moved to, if this engine found at its start
    /// that it was damaged and began with a new, empty one (docs/database.md, section 8). The
    /// records of the downloads and the settings that were in it are not in use any more; the
    /// files it knew of are where they were. Said for as long as this engine runs, and left
    /// out by an engine whose database was in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_moved_aside: Option<String>,
    /// What this start made of a snapshot the user asked to have put in the database's place
    /// (Phase 11, subphase 11D; `snapshots.restore`): the snapshot, and where the database of
    /// before is now, or why it was not put back. Said for as long as this engine runs, and
    /// left out by an engine that was asked for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_restored: Option<DatabaseRestored>,
}

/// Where the application keeps its own files. All of them are on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PathsInfo {
    pub data_dir: String,
    pub logs_dir: String,
    pub cache_dir: String,
    pub database_file: String,
    /// The folder this system names for what its user downloads, where whoever hosts the
    /// engine has asked the system for it. It is a proposal for the interface to show: no
    /// download goes there unless a request or a setting names the folder. Left out where the
    /// system names none, or was not asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads_dir: Option<String>,
}
