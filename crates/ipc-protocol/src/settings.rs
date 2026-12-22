//! The settings (docs/api.md, sections 1.6 and 1.9): those of the window, since Phase 3,
//! those of the download engine, since step 8 of Phase 5A (docs/phase-5a-plan.md, section 4.8),
//! and what the interface remembers of its list, since step 1 of Phase 5B
//! (docs/phase-5b-plan.md, section 4.9).
//!
//! A setting is here only when it has an effect. `settings.get` answers with every setting as it
//! is in force. `settings.set` takes a patch, in which what is left out stays as it is, and
//! answers with the settings as they are afterwards.
//!
//! One thing that is written through `settings.set` is no setting, and is never read back: the
//! user and the password of the proxy. The engine asks the proxy with them and stores them
//! sealed, where a key is kept for it (docs/security.md, section 8). `settings.get` says that
//! they are stored, and has no field for what they are.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::adding::{Credentials, NotShown};
use crate::downloads::vocabulary;
use crate::{
    ErrorBody, JsRuntimeChoice, ListColumn, ListOrder, ListSort, PlaylistPolicy, ResourceMode, limits,
};

/// Every setting the application has. A setting is added here only when it has an effect.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub general: GeneralSettings,
    /// The settings of the download engine. An engine that runs no downloads has none, and
    /// leaves the field out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineSettings>,
    /// What the interface remembers of its list. Left out while it remembers nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<InterfaceSettings>,
    /// What a schedule holds in force beside the settings, where one does (docs/phase-6-plan.md,
    /// section 4.3). Left out while nothing is held: the settings alone hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_force: Option<InForce>,
    /// What the browser's bridge is held to (Phase 7, subphase 7D; docs/phase-7-plan.md,
    /// section 4.7). An engine that serves no browser leaves the field out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserSettings>,
    /// The settings of the media manager (Phase 8, subphase 8A; docs/phase-8-plan.md, section
    /// 2.13). An engine without the media manager leaves the field out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaSettings>,
}

/// The settings of the media manager: whether the user acknowledged what the media features
/// are for, which JavaScript runtime yt-dlp is given, and how a playlist's items are queued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct MediaSettings {
    /// When the user acknowledged the Media page's words, in milliseconds since 1970. Left out
    /// until they have: until then `media.probe`, `media.enqueue` and the words of the
    /// playlists answer `not_acknowledged`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledged: Option<u64>,
    pub js_runtime: JsRuntimeChoice,
    pub playlist_policy: PlaylistPolicy,
}

impl Default for MediaSettings {
    fn default() -> Self {
        Self {
            acknowledged: None,
            js_runtime: JsRuntimeChoice::Auto,
            playlist_policy: PlaylistPolicy::BestFile,
        }
    }
}

/// What is to change of the settings of the media manager. A field that is left out stays as
/// it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct MediaSettingsPatch {
    /// `true` records the acknowledgement now, with the engine's clock; `false` takes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledged: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub js_runtime: Option<JsRuntimeChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_policy: Option<PlaylistPolicy>,
}

impl MediaSettingsPatch {
    /// True when applying the patch would change nothing.
    pub const fn is_empty(&self) -> bool {
        self.acknowledged.is_none() && self.js_runtime.is_none() && self.playlist_policy.is_none()
    }
}

/// Whether downloads are captured from the browser, and the rules a capture is held to: the
/// extension reads them through `bridge.status` and applies them before it asks, and the
/// engine applies them again to what it is asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct BrowserSettings {
    /// Whether captures are taken at all. Off, every capture is refused as `capture_disabled`
    /// and the browser keeps its downloads.
    pub enabled: bool,
    pub rules: BrowserRules,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: BrowserRules::default(),
        }
    }
}

/// The rules of capture (docs/phase-7-plan.md, section 4.7): which kinds of file, from which
/// size, from which sites not, whether from a private window, and whether from the local
/// network.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct BrowserRules {
    /// The endings of the names of the files that are captured, without their dot and in
    /// lower case, at most 64: a list of none captures every kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_types: Vec<String>,
    /// The least size, in bytes, of a file that is captured, where the browser knows the
    /// size. Left out: every size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<u64>,
    /// The sites whose downloads are left to the browser: host names, at most 256, each of at
    /// most 253 bytes; a site covers the hosts below it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_sites: Vec<String>,
    /// Whether downloads of a private window are captured. Left out: they are not (D121).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private_windows: bool,
    /// Whether a download from the machine itself or from the local network is captured
    /// (Phase 7, subphase 7F; docs/roadmap.md, D127). Left out: it is not, and stays with the
    /// browser. A download that is handed over reaches such an address only on the user's
    /// word, which nobody can give in the second a capture has; with this rule the user has
    /// given it for every download the browser itself began.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub local_network: bool,
}

impl BrowserRules {
    /// Checks the limits that the type cannot express (docs/phase-7-plan.md, section 4.7).
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field: more types or sites than the limit, an ending that is
    /// no ending, a site that is no host name, or a size beyond a number of the wire.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if self.file_types.len() > limits::BROWSER_FILE_TYPES {
            return Err(ErrorBody::bad_request(format!(
                "browser.rules.file_types must not name more than {} kinds",
                limits::BROWSER_FILE_TYPES
            )));
        }
        for ending in &self.file_types {
            let is_an_ending = !ending.is_empty()
                && ending.len() <= limits::EXTENSION_BYTES
                && ending
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit());
            if !is_an_ending {
                return Err(ErrorBody::bad_request(format!(
                    "browser.rules.file_types holds `{}`, which is no ending of a file name: letters and digits, in lower case, at most {} of them",
                    ending.chars().take(40).collect::<String>(),
                    limits::EXTENSION_BYTES
                )));
            }
        }
        if let Some(size) = self.min_size {
            limits::whole("browser.rules.min_size", size)?;
        }
        if self.excluded_sites.len() > limits::BROWSER_SITES {
            return Err(ErrorBody::bad_request(format!(
                "browser.rules.excluded_sites must not name more than {} sites",
                limits::BROWSER_SITES
            )));
        }
        for site in &self.excluded_sites {
            if !is_a_host_name(site) {
                return Err(ErrorBody::bad_request(format!(
                    "browser.rules.excluded_sites holds `{}`, which is no host name",
                    site.chars().take(60).collect::<String>()
                )));
            }
        }
        Ok(())
    }
}

/// Whether `text` is a host name as a rule may name one: 1 to 253 bytes of letters, digits,
/// hyphens and dots, no dot at either end and no two together.
fn is_a_host_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= limits::SITE_BYTES
        && !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-' || character == '.')
}

/// What a schedule holds in force while its window lasts, in the place of the settings it
/// stands beside: `settings.get` says it, and `settings.changed` where it changes. What the
/// user set is untouched by it, and holds again when the window ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct InForce {
    /// The schedule that holds it.
    pub schedule: u64,
    /// A limit on bytes a second for everything, in the place of `engine.speed_limit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// A mode, in the place of `engine.mode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ResourceMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct GeneralSettings {
    pub theme: Theme,
    pub close_button: CloseButton,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Follow the operating system.
    #[default]
    System,
    Light,
    Dark,
}

/// What the window's close button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CloseButton {
    /// Close the window and keep running in the tray.
    #[default]
    Tray,
    /// Quit the application.
    Quit,
}

/// The settings of the download engine (docs/phase-5a-plan.md, section 4.8), as they are in
/// force. Each has a value, but the three a user may have none of: a folder for downloads, and
/// a ceiling of the user's own on the downloads at work and on the connections of one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct EngineSettings {
    /// How much of the machine the engine may use. `engine.set_mode` changes the same setting.
    pub mode: ResourceMode,
    /// The folder a download goes into that names none of its own, as an absolute path. Left
    /// out: there is none, and a download has to name its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_folder: Option<String>,
    /// Which way the connections of the downloads go.
    pub proxy: ProxyChoice,
    /// What a download does that holds part of a file and finds another one at its source.
    pub changed_source: ChangedSource,
    /// The most downloads that are at work at once, where that is fewer than the mode allows.
    /// Left out: as many as the mode allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active_downloads: Option<u32>,
    /// The most connections one download has, where that is fewer than the mode allows. Left
    /// out: as many as the mode allows. A download can be given a number of its own below it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_connections_per_download: Option<u32>,
    /// How much of the history of the downloads is kept.
    pub history: HistoryRetention,
    /// Whether a start of the engine makes a snapshot of its database, at most once a day
    /// (docs/database.md, section 8). The three newest are kept, beside the database.
    pub snapshots: bool,
    /// Whether the engine keeps downloading after the desktop program is quit (Phase 7;
    /// docs/roadmap.md, D117): the quit then offers to leave the engine at work, and the
    /// engine ends by itself when it has nothing more to do. Off, the quit ends the engine
    /// with the program, and what was at work goes on at the next start.
    pub background: bool,
    /// The most bytes a second every download takes together (docs/roadmap.md, D99). Left
    /// out: no limit. A schedule can hold another in its place for a while (`in_force`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
}

/// Which way the connections of the downloads go (docs/download-engine.md, section 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxyChoice {
    /// The way the setting of the system says, read when a download starts.
    System,
    /// To the source, through no proxy.
    None,
    /// Through the proxy that is named.
    Named {
        /// The proxy: its kind, its host and its port, as in `http://proxy.example:3128`. No
        /// user and no password are part of it.
        address: String,
        /// The hosts that are reached without the proxy, separated by commas. A text of no
        /// characters: every host is reached through it.
        exceptions: String,
        /// Whether a user and a password are stored for the proxy. What they are is not said.
        credentials_stored: bool,
    },
}

vocabulary! {
    /// What a download does that holds part of a file and finds that its source has another
    /// file now (docs/download-engine.md, section 10).
    #[derive(Default)]
    pub enum ChangedSource {
        /// It gives up what it holds and begins with the first byte, by itself.
        #[default]
        StartOver => "start_over",
        /// It keeps what it holds and waits, under `source_changed`, for the user to say.
        Ask => "ask",
    }
}

/// How much of the history of the downloads is kept (docs/database.md, section 8). The history
/// is cut to it when the engine starts. The records of the downloads are not touched by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct HistoryRetention {
    /// Entries older than this many days go: between 1 and 3,650.
    pub days: u32,
    /// Of the rest, the newest this many stay: at most 1,000,000. None stays of a count of
    /// none.
    pub entries: u32,
}

impl Default for HistoryRetention {
    /// Thirty days and ten thousand entries.
    fn default() -> Self {
        Self {
            days: 30,
            entries: 10_000,
        }
    }
}

impl HistoryRetention {
    /// Checks the limits that the type cannot express.
    ///
    /// # Errors
    ///
    /// If the number of days or of entries is one the engine does not keep a history by.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if self.days == 0 || self.days > limits::HISTORY_DAYS {
            return Err(ErrorBody::bad_request(format!(
                "engine.history.days must be between 1 and {}",
                limits::HISTORY_DAYS
            )));
        }
        if self.entries > limits::HISTORY_KEPT {
            return Err(ErrorBody::bad_request(format!(
                "engine.history.entries must not exceed {}",
                limits::HISTORY_KEPT
            )));
        }
        Ok(())
    }
}

/// What the interface remembers of its list of the downloads (docs/phase-5b-plan.md, section
/// 4.9): which columns it shows, in which order and how wide, and what the list is sorted by.
///
/// The engine keeps these values and does nothing with them. They are settings, and not
/// something the interface keeps for itself, because the interface has no place of its own
/// that lasts: the files of its web view are a cache that may be emptied. Each part is left
/// out until the interface has remembered it, and the interface then shows what it shows by
/// itself.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct InterfaceSettings {
    /// The columns of the list in their order from the first, each with its width and whether
    /// it is shown: at most 16, and none of them twice. A column that is not named is one the
    /// interface places by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnSetting>>,
    /// What the list is sorted by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<ListSort>,
    /// The direction of the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<ListOrder>,
    /// The last limit on bytes a second the user turned on, so that the button of the status
    /// bar and the tray can turn it on again (Phase 6, subphase 6F; docs/phase-6-plan.md,
    /// sections 4.8 and 4.9). Between 8 KiB and a tebibyte, as `engine.speed_limit` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_last: Option<u64>,
    /// Whether the groups of the queues are shown beside those of the states. Left out: they
    /// are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<bool>,
}

impl InterfaceSettings {
    /// Whether nothing is remembered.
    pub const fn is_empty(&self) -> bool {
        self.columns.is_none()
            && self.sort.is_none()
            && self.order.is_none()
            && self.limit_last.is_none()
            && self.groups.is_none()
    }
}

/// One column of the list, as the interface remembers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct ColumnSetting {
    pub id: ListColumn,
    /// How wide it is, in the pixels the interface measures in: between 40 and 2,000.
    pub width: u32,
    /// Whether it is shown. A column that is hidden keeps its place and its width.
    pub shown: bool,
}

impl ColumnSetting {
    /// Checks the columns the interface remembers against the limits their type cannot
    /// express.
    ///
    /// # Errors
    ///
    /// If there are more than [`limits::INTERFACE_COLUMNS`] of them, one is named twice, or a
    /// width is outside its range.
    pub fn validate_all(columns: &[Self]) -> Result<(), ErrorBody> {
        if columns.len() > limits::INTERFACE_COLUMNS {
            return Err(ErrorBody::bad_request(format!(
                "interface.columns must not name more than {} columns",
                limits::INTERFACE_COLUMNS
            )));
        }
        for (place, column) in columns.iter().enumerate() {
            if columns[..place].iter().any(|earlier| earlier.id == column.id) {
                return Err(ErrorBody::bad_request(format!(
                    "interface.columns names the column `{}` more than once",
                    column.id
                )));
            }
            if !(limits::COLUMN_WIDTH_LEAST..=limits::COLUMN_WIDTH_MOST).contains(&column.width) {
                return Err(ErrorBody::bad_request(format!(
                    "the width of the column `{}` must be between {} and {}",
                    column.id,
                    limits::COLUMN_WIDTH_LEAST,
                    limits::COLUMN_WIDTH_MOST
                )));
            }
        }
        Ok(())
    }
}

/// A partial update. Fields that are absent keep their current value.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub general: Option<GeneralSettingsPatch>,
    /// What is to change of the settings of the download engine. An engine that runs no
    /// downloads refuses it as `unsupported`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<EngineSettingsPatch>,
    /// What the interface remembers from now on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<InterfaceSettingsPatch>,
    /// What is to change of what the browser's bridge is held to. An engine that serves no
    /// browser refuses it as `unsupported`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserSettingsPatch>,
    /// What is to change of the settings of the media manager. An engine without it refuses
    /// the patch as `unsupported`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaSettingsPatch>,
}

/// What is to change of the settings of the browser. A field that is left out stays as it is;
/// the rules are replaced as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct BrowserSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<BrowserRules>,
}

impl BrowserSettingsPatch {
    /// What [`BrowserRules::validate`] refuses.
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        self.rules.as_ref().map_or(Ok(()), BrowserRules::validate)
    }

    /// True when applying the patch would change nothing.
    pub const fn is_empty(&self) -> bool {
        self.enabled.is_none() && self.rules.is_none()
    }
}

/// What is to change of what the interface remembers. A field that is left out stays as it
/// is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct InterfaceSettingsPatch {
    /// The columns, as a whole: those that were remembered are replaced by them. A list of no
    /// columns remembers none any more, and the interface shows its own again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnSetting>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<ListSort>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<ListOrder>,
    /// The last limit the user turned on, bytes a second: between 8 KiB and a tebibyte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_last: Option<u64>,
    /// Whether the groups of the queues are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<bool>,
}

impl InterfaceSettingsPatch {
    /// Checks the limits that the types cannot express.
    ///
    /// # Errors
    ///
    /// What [`ColumnSetting::validate_all`] refuses, and a last limit outside the range of a
    /// limit.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        self.columns
            .as_deref()
            .map_or(Ok(()), ColumnSetting::validate_all)?;
        limits::speed_limit("interface.limit_last", self.limit_last)
    }

    /// True when applying the patch would change nothing.
    pub const fn is_empty(&self) -> bool {
        self.columns.is_none()
            && self.sort.is_none()
            && self.order.is_none()
            && self.limit_last.is_none()
            && self.groups.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct GeneralSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_button: Option<CloseButton>,
}

impl GeneralSettingsPatch {
    /// True when applying the patch would change nothing.
    pub const fn is_empty(&self) -> bool {
        self.theme.is_none() && self.close_button.is_none()
    }
}

/// What is to change of the settings of the download engine. A field that is left out stays as
/// it is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct EngineSettingsPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ResourceMode>,
    /// The folder a download goes into that names none of its own: an absolute path of a
    /// folder that is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_folder: Option<String>,
    /// Which way the connections go from now on, as a whole: the way that was in force is
    /// replaced by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxyChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_source: Option<ChangedSource>,
    /// Between 1 and 5: the most downloads at work at once, where that is fewer than the mode
    /// allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active_downloads: Option<u32>,
    /// Between 1 and 16: the most connections of one download, where that is fewer than the
    /// mode allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_connections_per_download: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<HistoryRetention>,
    /// Whether a start of the engine makes a snapshot of its database. It holds from the next
    /// start: nothing is made, and nothing is removed, while the engine runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots: Option<bool>,
    /// Whether the engine keeps downloading after the desktop program is quit. It holds at
    /// once, for the next quit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<bool>,
    /// Bytes a second for everything, at least 8 KiB. It holds at once, for the next piece
    /// every download takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// What the engine is to have none of any more. Taking a value away is said here, by name:
    /// a field that is left out, or `null`, says nothing in any request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<Vec<SettingsClear>>,
}

vocabulary! {
    /// What `settings.set` can take away from the settings of the engine, so that it has none
    /// of its own.
    pub enum SettingsClear {
        /// The folder for downloads: a download has to name its folder.
        DownloadFolder => "download_folder",
        /// The ceiling on the downloads at work: as many as the mode allows.
        MaxActiveDownloads => "max_active_downloads",
        /// The ceiling on the connections of one download: as many as the mode allows.
        MaxConnectionsPerDownload => "max_connections_per_download",
        /// The user and the password of the proxy, in the engine's memory and in what is
        /// stored. The proxy stays the way of the connections.
        ProxyCredentials => "proxy_credentials",
        /// The limit on bytes a second for everything: no limit (Phase 6).
        SpeedLimit => "speed_limit",
    }
}

/// Which way the connections are to go, as `settings.set` takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxyChange {
    /// The way the setting of the system says. An engine on a system whose setting it does not
    /// read refuses this as `unsupported`.
    System,
    /// To the source, through no proxy.
    None,
    /// Through the proxy that is named.
    Named(NamedProxy),
}

/// A proxy as `settings.set` names it.
// What it holds is not for logs: see `Debug` below.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct NamedProxy {
    /// The kind of the proxy, its host and its port: `http://`, `https://` or `socks5://`,
    /// then `host:port`. A user and a password may stand in front of the host, as in the
    /// address of a download; they are taken out of it, and no setting holds them.
    pub address: String,
    /// The hosts that are reached without the proxy, separated by commas
    /// (docs/download-engine.md, section 12). Left out: every host is reached through it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exceptions: Option<String>,
    /// The user and the password the proxy is given. Left out: those the engine holds stay,
    /// if the proxy is the one it was; a proxy at another address is given none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<Credentials>,
}

impl NamedProxy {
    /// Checks the limits that the type cannot express. Whether the address is one of a proxy,
    /// and the list one of hosts, is for the engine to say, which reads them.
    ///
    /// # Errors
    ///
    /// If the address is empty or too long, the list is too long, or the credentials are
    /// refused.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if self.address.is_empty() {
            return Err(ErrorBody::bad_request("engine.proxy.address must not be empty"));
        }
        limits::text_within("engine.proxy.address", &self.address, limits::PROXY_ADDRESS_BYTES)?;
        if let Some(exceptions) = &self.exceptions {
            limits::text_within(
                "engine.proxy.exceptions",
                exceptions,
                limits::PROXY_EXCEPTIONS_BYTES,
            )?;
        }
        if let Some(credentials) = &self.credentials {
            credentials.validate("engine.proxy.credentials")?;
        }
        Ok(())
    }
}

impl fmt::Debug for NamedProxy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NamedProxy")
            // A password may be written into it.
            .field("address", &NotShown)
            .field("exceptions", &self.exceptions)
            .field("credentials", &self.credentials)
            .finish()
    }
}

/// The three ways, as a request says them.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Way {
    System,
    None,
    Named,
}

/// A way of the connections as a request carries it: its word, and beside the word only what
/// that word calls for. It is read through this, as an answer is (`commands.rs`), so that a
/// request that says more than it should is refused and not taken for the part of it that is
/// understood.
#[derive(Deserialize)]
#[serde(rename = "ProxyChange", deny_unknown_fields)]
struct ProxyChangeAsSent {
    kind: Way,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    exceptions: Option<String>,
    #[serde(default)]
    credentials: Option<Credentials>,
}

impl TryFrom<ProxyChangeAsSent> for ProxyChange {
    type Error = &'static str;

    fn try_from(sent: ProxyChangeAsSent) -> Result<Self, Self::Error> {
        let says_more = sent.address.is_some() || sent.exceptions.is_some() || sent.credentials.is_some();
        match (sent.kind, sent.address) {
            (Way::Named, Some(address)) => Ok(Self::Named(NamedProxy {
                address,
                exceptions: sent.exceptions,
                credentials: sent.credentials,
            })),
            (Way::Named, None) => Err("a proxy of the kind `named` names its address"),
            (Way::System | Way::None, _) if says_more => {
                Err("only a proxy of the kind `named` takes an address, exceptions and credentials")
            }
            (Way::System, _) => Ok(Self::System),
            (Way::None, _) => Ok(Self::None),
        }
    }
}

impl<'de> Deserialize<'de> for ProxyChange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let sent = ProxyChangeAsSent::deserialize(deserializer)?;
        Self::try_from(sent).map_err(serde::de::Error::custom)
    }
}

impl SettingsPatch {
    /// Checks the limits that the types cannot express.
    ///
    /// # Errors
    ///
    /// What [`EngineSettingsPatch::validate`] and [`InterfaceSettingsPatch::validate`] refuse.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        self.engine
            .as_ref()
            .map_or(Ok(()), EngineSettingsPatch::validate)?;
        self.interface
            .as_ref()
            .map_or(Ok(()), InterfaceSettingsPatch::validate)?;
        self.browser
            .as_ref()
            .map_or(Ok(()), BrowserSettingsPatch::validate)
    }

    /// True when applying the patch would change nothing.
    pub fn is_empty(&self) -> bool {
        self.general.is_none_or(|general| general.is_empty())
            && self.engine.as_ref().is_none_or(EngineSettingsPatch::is_empty)
            && self
                .interface
                .as_ref()
                .is_none_or(InterfaceSettingsPatch::is_empty)
            && self.browser.as_ref().is_none_or(BrowserSettingsPatch::is_empty)
            && self.media.as_ref().is_none_or(MediaSettingsPatch::is_empty)
    }
}

impl EngineSettingsPatch {
    /// Checks the limits that the types cannot express. What only the engine can judge, it
    /// judges: whether the folder is there, and whether the proxy and its list can be read.
    ///
    /// # Errors
    ///
    /// If a number is outside its range, a text is empty or too long, or something is both
    /// given a value and taken away.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::optional_text(
            "engine.download_folder",
            self.download_folder.as_deref(),
            limits::FOLDER_BYTES,
        )?;
        limits::between_one_and(
            "engine.max_active_downloads",
            self.max_active_downloads,
            limits::ACTIVE_DOWNLOADS,
        )?;
        limits::between_one_and(
            "engine.max_connections_per_download",
            self.max_connections_per_download,
            limits::CONNECTIONS_PER_DOWNLOAD,
        )?;
        if let Some(history) = &self.history {
            history.validate()?;
        }
        if let Some(ProxyChange::Named(named)) = &self.proxy {
            named.validate()?;
        }
        limits::speed_limit("engine.speed_limit", self.speed_limit)?;

        let cleared = self.clear.as_deref().unwrap_or_default();
        // More entries than there is to take away can only be repetition.
        if cleared.len() > SettingsClear::ALL.len() {
            return Err(ErrorBody::bad_request(
                "engine.clear names something more than once",
            ));
        }
        for what in cleared {
            let given_a_value = match what {
                SettingsClear::DownloadFolder => self.download_folder.is_some(),
                SettingsClear::MaxActiveDownloads => self.max_active_downloads.is_some(),
                SettingsClear::MaxConnectionsPerDownload => self.max_connections_per_download.is_some(),
                SettingsClear::ProxyCredentials => {
                    matches!(&self.proxy, Some(ProxyChange::Named(named)) if named.credentials.is_some())
                }
                SettingsClear::SpeedLimit => self.speed_limit.is_some(),
            };
            if given_a_value {
                return Err(ErrorBody::bad_request(format!(
                    "{what} cannot be given a value and be cleared in one request"
                )));
            }
        }
        Ok(())
    }

    /// Whether the request takes `what` away from the settings.
    pub fn clears(&self, what: SettingsClear) -> bool {
        self.clear.as_ref().is_some_and(|cleared| cleared.contains(&what))
    }

    /// True when applying the patch would change nothing.
    pub fn is_empty(&self) -> bool {
        self.mode.is_none()
            && self.download_folder.is_none()
            && self.proxy.is_none()
            && self.changed_source.is_none()
            && self.max_active_downloads.is_none()
            && self.max_connections_per_download.is_none()
            && self.history.is_none()
            && self.snapshots.is_none()
            && self.background.is_none()
            && self.speed_limit.is_none()
            && self.clear.as_ref().is_none_or(Vec::is_empty)
    }
}

impl Settings {
    /// Returns a copy with the general part of the patch applied.
    ///
    /// What a patch makes of the settings of the engine is the engine's to say: it writes an
    /// address and a folder in the form it reads them in, and only it knows whether the user
    /// and the password of a proxy are stored. `settings.set` answers with the settings as
    /// they are afterwards.
    #[must_use]
    pub fn with(mut self, patch: &SettingsPatch) -> Self {
        if let Some(general) = &patch.general {
            if let Some(theme) = general.theme {
                self.general.theme = theme;
            }
            if let Some(close_button) = general.close_button {
                self.general.close_button = close_button;
            }
        }
        self
    }
}
