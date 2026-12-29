use serde::{Deserialize, Serialize};

use crate::{ErrorBody, SUPPORTED_PROTOCOLS};

/// What a client is allowed to do. A client asks for a role; the engine enforces its method list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The desktop shell.
    Ui,
    /// The command-line client.
    Cli,
    /// The browser bridge. It may only hand downloads over.
    Browser,
}

/// A feature this engine build actually implements on this platform.
///
/// Clients show only what is listed. A variant is added when the feature works, never before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Settings,
    /// The download service: the methods `downloads.*`, `engine.set_mode` and
    /// `engine.shutdown`, and the topics `downloads` and `progress`. An engine that does not
    /// list it answers them with `unsupported`.
    Downloads,
    /// The queues: the methods `queues.*`, the queue of a download in its row and its
    /// options, and the topic `queues` (docs/phase-6-plan.md, section 4.7). An engine that
    /// does not list it answers the methods with `unsupported`.
    Queues,
    /// The schedules: the methods `schedules.*` and the events `schedule.*`.
    Scheduler,
    /// The categories: the methods `categories.*`, the category of a download in its row and
    /// its options, and the events `category.*`.
    Categories,
    /// The limits on bytes a second: the setting `engine.speed_limit`, the limit of a queue
    /// and that of a download (docs/roadmap.md, D99).
    Limits,
    /// The browser's bridge (Phase 7, subphase 7D): the methods `bridge.*` for the role
    /// `browser`, the settings `browser.*`, the origin of a download in its row, and the
    /// event `browser.urls_offered`.
    Browser,
    /// The browser's session (Phase 8, subphase 8B; docs/phase-8-plan.md, section 2.2): the
    /// fields `cookies` and `user_agent` of a capture are taken and sealed with the download,
    /// and `origin.session` says so in its row. An engine that does not list it refuses a
    /// capture that carries them.
    Session,
    /// The tools of the media manager (Phase 8, subphase 8C): the methods `tools.*` and the
    /// topic `tools`. An engine that does not list it answers them with `unsupported`.
    Tools,
    /// The media manager (Phase 8, subphases 8D to 8F): the methods `media.*`, the settings
    /// `media.*`, `media` in the row of a download, the topic `media`, and `bridge.offer_media`
    /// for the role `browser` with the event `browser.media_offered`. An engine that does not
    /// list it answers them with `unsupported`.
    Media,
    /// The jobs of the media manager (Phase 9; docs/phase-9-plan.md, section 4.2): the
    /// methods `media.operations`, `media.convert`, `media.jobs.list` and `media.job.cancel`,
    /// the topic `jobs` with the event `media.job.updated`, and `job` in the media of a
    /// download's row. An engine that does not list it answers them with `unsupported`.
    Jobs,
    /// The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1): the
    /// method `stats.get` and the topic `stats` with the event `engine.stats`. An engine that
    /// does not list it answers the method with `unsupported` and sends no sample.
    Stats,
    /// The snapshots of the database (Phase 11, subphase 11D; docs/phase-11-plan.md, section
    /// 4.6): the methods `snapshots.list` and `snapshots.restore`, and `database_restored` in
    /// `engine.info`. An engine that does not list it answers the methods with `unsupported`.
    Snapshots,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct ClientInfo {
    pub role: Role,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct HelloParams {
    /// Protocol versions the client can speak.
    pub protocols: Vec<u32>,
    pub client: ClientInfo,
}

impl HelloParams {
    const MAX_PROTOCOLS: usize = 16;
    const MAX_NAME_CHARS: usize = 64;
    const MAX_VERSION_CHARS: usize = 32;

    /// Checks the limits that the type system cannot express.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if self.protocols.is_empty() || self.protocols.len() > Self::MAX_PROTOCOLS {
            return Err(ErrorBody::bad_request(
                "protocols must list between 1 and 16 versions",
            ));
        }
        check_label("client.name", &self.client.name, Self::MAX_NAME_CHARS)?;
        check_label("client.version", &self.client.version, Self::MAX_VERSION_CHARS)
    }
}

fn check_label(field: &str, value: &str, max_chars: usize) -> Result<(), ErrorBody> {
    let length = value.chars().count();
    if length == 0 || length > max_chars {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be between 1 and {max_chars} characters"
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct HelloResult {
    /// The version both sides will use from now on.
    pub protocol: u32,
    pub engine_version: String,
    pub role: Role,
    pub capabilities: Vec<Capability>,
}

/// Picks the highest protocol version that both sides support.
pub fn negotiate(offered: &[u32]) -> Option<u32> {
    offered
        .iter()
        .copied()
        .filter(|version| SUPPORTED_PROTOCOLS.contains(version))
        .max()
}
