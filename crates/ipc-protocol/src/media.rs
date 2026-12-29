//! The words of the tools and of the media manager (Phase 8, subphase 8A; docs/phase-8-plan.md,
//! sections 4.4 to 4.10; docs/api.md, section 1.21): what the window and the command-line client
//! ask about yt-dlp, the JavaScript runtime, FFmpeg and FFprobe, and what they ask of a page's
//! media, and what the engine answers.
//!
//! Declared in 8A with the ninth migration, so that the protocol changes once; served subphase by
//! subphase, each with its capability (`tools` in 8C, `media` in 8D to 8F), and refused as
//! `unsupported` until then. Nothing here can hold a secret: a tool is named by its path and its
//! version, a media item by what its source states of it, and a cookie travels in no word of this
//! file.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{BrowserName, ErrorBody, MediaJobBrief, Priority, browser_address, limits};

vocabulary! {
    /// A program the media manager runs or finds. Each is one row of `tools.list`.
    pub enum Tool {
        /// yt-dlp, which probes a source and transfers what the engine delegates to it.
        YtDlp => "yt_dlp",
        /// The JavaScript runtime yt-dlp solves a source's challenges with (Decision E).
        JsRuntime => "js_runtime",
        /// FFmpeg, found and reported in Phase 8, run in Phase 9.
        Ffmpeg => "ffmpeg",
        /// FFprobe, the same.
        Ffprobe => "ffprobe",
    }
}

vocabulary! {
    /// Which JavaScript runtime a found program is.
    pub enum JsRuntime {
        Deno => "deno",
        Node => "node",
        /// QuickJS or QuickJS-NG, `qjs`.
        Quickjs => "quickjs",
    }
}

vocabulary! {
    /// The runtime the user chose for yt-dlp, or none chosen: the first found, in the order
    /// Deno, Node, QuickJS (the setting `media.js_runtime`).
    pub enum JsRuntimeChoice {
        Auto => "auto",
        Deno => "deno",
        Node => "node",
        Quickjs => "quickjs",
    }
}

vocabulary! {
    /// Where a found tool came from.
    pub enum ToolSource {
        /// The program fetched it from its official release into its own tools folder.
        Fetched => "fetched",
        /// The user named their own copy (`tools.use_own`).
        Own => "own",
        /// Found on the user's `PATH`, by an absolute path the engine resolved itself.
        Path => "path",
    }
}

vocabulary! {
    /// The policy a playlist's items are queued under (the setting `media.playlist_policy`).
    pub enum PlaylistPolicy {
        /// The best format that is one file (Decision G).
        BestFile => "best_file",
        /// Audio alone.
        AudioOnly => "audio_only",
    }
}

vocabulary! {
    /// What a media item is.
    pub enum MediaKind {
        Video => "video",
        Audio => "audio",
    }
}

vocabulary! {
    /// What a probe found at an address.
    pub enum ProbeKind {
        /// One item, with its formats.
        Single => "single",
        /// A playlist: `media.playlist.import` takes it.
        Playlist => "playlist",
    }
}

vocabulary! {
    /// What a format of the source holds (Decision G).
    pub enum FormatShape {
        /// One file with picture and sound.
        File => "file",
        /// A silent video stream.
        VideoOnly => "video_only",
        /// Sound alone.
        AudioOnly => "audio_only",
        /// A video stream and an audio stream that would have to be merged: Phase 9's.
        Pair => "pair",
    }
}

vocabulary! {
    /// How a format would be transferred (docs/phase-8-plan.md, section 4.8).
    pub enum TransferWay {
        /// By the engine, as an ordinary download.
        Native => "native",
        /// By yt-dlp's downloader, labelled "handled by yt-dlp".
        Delegated => "delegated",
    }
}

vocabulary! {
    /// Where an item of a playlist stands (docs/database.md, section 3).
    pub enum PlaylistItemState {
        New => "new",
        Queued => "queued",
        Completed => "completed",
        Failed => "failed",
        /// The source no longer lists it.
        Unavailable => "unavailable",
    }
}

vocabulary! {
    /// The kind of picture a thumbnail is.
    pub enum ThumbnailKind {
        Jpeg => "jpeg",
        Png => "png",
        Webp => "webp",
    }
}

/// What the program would fetch of a tool: its pinned release (docs/phase-8-plan.md, §4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ToolPin {
    /// The version, as the project writes it.
    pub version: String,
    /// The size of the asset, in bytes.
    pub size: u64,
    /// Whether this build fetches it on request. FFmpeg and FFprobe are found and reported in
    /// Phase 8 and fetched in Phase 9.
    pub fetchable: bool,
}

/// One tool as `tools.list` reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ToolState {
    pub tool: Tool,
    /// A copy was found, and answered `--version`.
    pub found: bool,
    /// Where it is, as an absolute path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Its version, as it says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ToolSource>,
    /// Which runtime it is, for `js_runtime`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<JsRuntime>,
    /// Found, but older than the floor the program names: not used.
    pub too_old: bool,
    pub pin: ToolPin,
}

/// The answer to `tools.list`, `tools.install`, `tools.remove` and `tools.use_own`, and what
/// `tools.changed` carries: every tool as it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ToolsResult {
    pub tools: Vec<ToolState>,
    /// The folder the program keeps fetched tools in.
    pub folder: String,
    /// What that folder holds, in bytes.
    pub folder_bytes: u64,
}

/// The parameters of `tools.install`: the pinned version, or a newer one `tools.check` named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct InstallToolParams {
    pub tool: Tool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl InstallToolParams {
    /// # Errors
    ///
    /// `bad_request` naming the field: a version that is empty, too long, or not written as
    /// a version.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if let Some(version) = &self.version {
            tool_version("version", version)?;
        }
        Ok(())
    }
}

/// The parameters of `tools.remove`: a version the program fetched, and never a copy of the
/// user's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct RemoveToolParams {
    pub tool: Tool,
    pub version: String,
}

impl RemoveToolParams {
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        tool_version("version", &self.version)
    }
}

/// The parameters of `tools.use_own`: the user's own copy, by its absolute path. The engine
/// judges the path: a plain file of the expected name, run once with `--version`. Left out
/// (since subphase 8C), the copy the user named before is forgotten, and the tool is found
/// as it is without one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct UseOwnToolParams {
    pub tool: Tool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl UseOwnToolParams {
    /// # Errors
    ///
    /// `bad_request` naming the field: a path that is empty, too long, or holds a control
    /// character.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if let Some(path) = &self.path {
            limits::text("path", path, limits::FOLDER_BYTES)?;
            if path.chars().any(char::is_control) {
                return Err(ErrorBody::bad_request("path must not contain control characters"));
            }
        }
        Ok(())
    }
}

/// The parameters of `tools.check`: which tool to ask the release page about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct CheckToolParams {
    pub tool: Tool,
}

/// The answer to `tools.check`: the latest release the project names, and whether it is newer
/// than what is installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ToolCheck {
    pub tool: Tool,
    pub latest: String,
    pub newer: bool,
    /// The version that is installed, where one is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
}

/// What `tools.progress` carries: how far a fetch has come, at most twice a second.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ToolProgress {
    pub tool: Tool,
    pub version: String,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// The longest version of a tool, in bytes.
pub const TOOL_VERSION_BYTES: usize = 64;

/// A version as a project writes one: 1 to 64 bytes of letters, digits, dots, dashes and
/// underscores.
fn tool_version(field: &str, version: &str) -> Result<(), ErrorBody> {
    limits::text(field, version, TOOL_VERSION_BYTES)?;
    if !version
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be written as a version: letters, digits, dots, dashes and underscores"
        )));
    }
    Ok(())
}

/// The parameters of `media.probe`: one address, as the user gave it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MediaProbeParams {
    pub url: String,
}

impl MediaProbeParams {
    /// # Errors
    ///
    /// `bad_request` naming the field: not an address of `http` or `https`.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        browser_address("url", &self.url)
    }
}

impl std::fmt::Debug for MediaProbeParams {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("MediaProbeParams(..)")
    }
}

/// One format as the source reports it (docs/phase-8-plan.md, section 4.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaFormat {
    /// The source's own name for it, which `media.enqueue` names.
    pub id: String,
    pub shape: FormatShape,
    /// The container: `mp4`, `webm`, `m4a`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// `1920x1080`; left out for sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<String>,
    /// In bytes, where the source states or estimates one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// The size is the source's estimate, shown as "about".
    pub size_is_estimate: bool,
    /// Bits a second, where the source states them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u64>,
    pub transfer: TransferWay,
    /// What the source notes of it, in its own words, at most a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One item as a probe describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaItem {
    /// The page of the item, as the source names it.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extractor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extractor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// In whole seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    pub kind: MediaKind,
    /// The source names a thumbnail; `media.thumbnail` fetches it once the item is on record.
    pub has_thumbnail: bool,
    /// How many chapters the source names, for a long mix.
    pub chapters: u32,
    pub formats: Vec<MediaFormat>,
}

/// A playlist as a probe sees it, before it is imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PlaylistPreview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// How many items the source counts, where it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

/// The answer to `media.probe`: one item with its formats, or a playlist to import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaProbeResult {
    pub kind: ProbeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<MediaItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist: Option<PlaylistPreview>,
}

/// The parameters of `media.enqueue`: the item of a probe, by its address, with the format the
/// user chose, and what the Add dialog gives a download besides (docs/phase-8-plan.md, §4.8).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct MediaEnqueueParams {
    pub url: String,
    /// The format, by the source's name for it; left out for the best file (Decision G).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Sound alone, whatever `format` says.
    #[serde(default)]
    pub audio_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_paused: Option<bool>,
}

/// The longest name of a format, in bytes.
pub const FORMAT_ID_BYTES: usize = 64;

/// A name of a format as the wrapper hands it to the tool (docs/phase-8-plan.md, §4.5): 1 to
/// 64 bytes of letters, digits, `_`, `.`, `+`, `/` and `-`, the first a letter, a digit or `_`,
/// so that it never begins with a dash.
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn format_id(field: &str, id: &str) -> Result<(), ErrorBody> {
    limits::text(field, id, FORMAT_ID_BYTES)?;
    let mut bytes = id.bytes();
    let first_is_right = bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    let rest_is_right =
        bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'+' | b'/' | b'-'));
    if !first_is_right || !rest_is_right {
        return Err(ErrorBody::bad_request(format!(
            "{field} must name a format: letters, digits, _ . + / and -, and not a dash first"
        )));
    }
    Ok(())
}

impl MediaEnqueueParams {
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        browser_address("url", &self.url)?;
        if let Some(format) = &self.format {
            format_id("format", format)?;
        }
        limits::optional_text("folder", self.folder.as_deref(), limits::FOLDER_BYTES)?;
        limits::optional_text("file_name", self.file_name.as_deref(), limits::FILE_NAME_BYTES)?;
        if let Some(queue) = self.queue {
            limits::whole("queue", queue)?;
        }
        if let Some(category) = self.category {
            limits::whole("category", category)?;
        }
        limits::speed_limit("speed_limit", self.speed_limit)
    }
}

impl std::fmt::Debug for MediaEnqueueParams {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaEnqueueParams")
            .field("format", &self.format)
            .field("audio_only", &self.audio_only)
            .field("queue", &self.queue)
            .field("category", &self.category)
            .finish_non_exhaustive()
    }
}

/// The parameters of `media.thumbnail`: the download or the playlist whose thumbnail is asked
/// for, one of the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct MediaThumbnailParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist: Option<u64>,
}

impl MediaThumbnailParams {
    /// # Errors
    ///
    /// `bad_request`: neither or both named, or a number beyond the wire.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        match (self.download, self.playlist) {
            (Some(download), None) => limits::whole("download", download),
            (None, Some(playlist)) => limits::whole("playlist", playlist),
            _ => Err(ErrorBody::bad_request(
                "one of download and playlist must be named, and not both",
            )),
        }
    }
}

/// The answer to `media.thumbnail`: the picture, as base64.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Thumbnail {
    pub kind: ThumbnailKind,
    pub bytes: String,
}

impl std::fmt::Debug for Thumbnail {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Thumbnail({}, {} bytes of base64)",
            self.kind,
            self.bytes.len()
        )
    }
}

/// The parameters of `media.playlist.import`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct PlaylistImportParams {
    pub url: String,
}

impl PlaylistImportParams {
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        browser_address("url", &self.url)
    }
}

impl std::fmt::Debug for PlaylistImportParams {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("PlaylistImportParams(..)")
    }
}

/// A playlist on record (docs/phase-8-plan.md, section 4.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Playlist {
    pub id: u64,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extractor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// How many items are on record.
    pub count: u64,
    /// How many of them are selected.
    pub selected: u64,
    /// How many are completed.
    pub completed: u64,
    /// How many failed, or are no longer listed by the source.
    pub failed: u64,
    /// How many are queued: a download is on record for each, or will be as the line reaches it.
    pub queued: u64,
    pub has_thumbnail: bool,
    /// In milliseconds since 1970.
    pub imported_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refreshed_at: Option<u64>,
}

/// The answer to `media.playlist.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlaylistsResult {
    pub playlists: Vec<Playlist>,
}

/// The parameters of `media.playlist.items`: one window of a playlist's items, in the
/// playlist's order, as `downloads.list` is windowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct PlaylistItemsParams {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<u32>,
}

impl PlaylistItemsParams {
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(offset) = self.offset {
            limits::whole("offset", offset)?;
        }
        limits::between_one_and("length", self.length, limits::LIST_WINDOW)
    }
}

/// One item of a playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct PlaylistItem {
    /// Its place in the source's order, counted from 0.
    pub position: u64,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    /// In whole seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    pub selected: bool,
    pub state: PlaylistItemState,
    /// The download that was made of it, where one was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<u64>,
    /// Why it failed, where it did (Phase 11, subphase 11D): the code of the refusal or the
    /// failure, one of section 1.8's, and the words that went with it, as the line wrote them
    /// to the log before. Left out for an item that did not fail, and for one that failed
    /// before the reason went on record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_detail: Option<String>,
}

/// The answer to `media.playlist.items`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlaylistItemsResult {
    pub id: u64,
    /// How many items the playlist has in all.
    pub total: u64,
    pub items: Vec<PlaylistItem>,
}

/// The parameters of `media.playlist.select`: the items named by their positions are selected,
/// or deselected; no positions named means every item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct PlaylistSelectParams {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub positions: Option<Vec<u64>>,
    pub selected: bool,
}

/// The most items a playlist holds, and the most positions one request names.
pub const PLAYLIST_ITEMS_MOST: usize = 5_000;

impl PlaylistSelectParams {
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(positions) = &self.positions {
            if positions.is_empty() || positions.len() > PLAYLIST_ITEMS_MOST {
                return Err(ErrorBody::bad_request(format!(
                    "positions must name between 1 and {PLAYLIST_ITEMS_MOST}; leave it out for every item"
                )));
            }
            for position in positions {
                limits::whole("positions", *position)?;
            }
        }
        Ok(())
    }
}

/// What a row of the list says of a download that has metadata (docs/phase-8-plan.md, §4.6 and
/// §4.7): the title, the creator, the kind, the duration and the resolution, for the columns of
/// the Videos and Music views. `creator` was added in subphase 8D, when the row was first
/// served, for the column §4.7 names; §4.6 had counted four fields. `delegated` was added in
/// subphase 8E, for the row's state text "handled by yt-dlp" (§4.8). `job` was added in
/// Phase 9, subphase 9A, for the state of the download's job on its row (docs/phase-9-plan.md,
/// Decision E), served from 9B.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    pub kind: MediaKind,
    /// In whole seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// The transfer is handled by yt-dlp, not by the engine's own connections (§4.8): `true`
    /// where it is, left out where it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegated: Option<bool>,
    /// The download's active job, or its latest where none is active (Phase 9, Decision E);
    /// left out where it has none, and never a thumbnail job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<MediaJobBrief>,
}

/// A chapter of a long mix, as its source divides it (docs/phase-8-plan.md, §4.9): shown in
/// the details of a download; splitting by chapter is Phase 9's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaChapter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Where it begins, in whole seconds.
    pub start: u64,
    /// Where it ends, in whole seconds, where the source says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
}

/// The parameters of `bridge.offer_media`: the media a page holds, found on the user's click
/// (docs/phase-8-plan.md, section 4.10), for the window's Media dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct OfferMediaParams {
    pub browser: BrowserName,
    /// The page, to probe.
    pub page: String,
    /// Its title, at most 255 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The addresses of its media elements, at most a hundred, each of `http` or `https`.
    #[serde(default)]
    pub urls: Vec<String>,
}

/// The most addresses an offer of media holds.
pub const MEDIA_URLS_MOST: usize = 100;

/// The longest title an offer of media holds, in bytes.
pub const OFFER_TITLE_BYTES: usize = 255;

impl OfferMediaParams {
    /// # Errors
    ///
    /// `bad_request` naming the field: a page that is no address, too many addresses or one
    /// that is none, a title that is too long or holds a control character.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        browser_address("page", &self.page)?;
        if self.urls.len() > MEDIA_URLS_MOST {
            return Err(ErrorBody::bad_request(format!(
                "urls must name at most {MEDIA_URLS_MOST}"
            )));
        }
        for url in &self.urls {
            browser_address("urls", url)?;
        }
        if let Some(title) = &self.title {
            limits::text("title", title, OFFER_TITLE_BYTES)?;
            if title.chars().any(char::is_control) {
                return Err(ErrorBody::bad_request(
                    "title must not contain control characters",
                ));
            }
        }
        Ok(())
    }
}

/// The event `browser.media_offered`, for the role `ui`: what `bridge.offer_media` offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaOffered {
    pub browser: BrowserName,
    pub page: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub urls: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_written_as_the_page_reads_them() {
        assert_eq!(serde_json::to_value(Tool::YtDlp).unwrap(), "yt_dlp");
        assert_eq!(serde_json::to_value(Tool::JsRuntime).unwrap(), "js_runtime");
        assert_eq!(serde_json::to_value(JsRuntimeChoice::Auto).unwrap(), "auto");
        assert_eq!(serde_json::to_value(ToolSource::Fetched).unwrap(), "fetched");
        assert_eq!(
            serde_json::to_value(PlaylistPolicy::BestFile).unwrap(),
            "best_file"
        );
        assert_eq!(serde_json::to_value(FormatShape::Pair).unwrap(), "pair");
        assert_eq!(serde_json::to_value(TransferWay::Delegated).unwrap(), "delegated");
        assert_eq!(
            serde_json::to_value(PlaylistItemState::Unavailable).unwrap(),
            "unavailable"
        );
        assert_eq!(serde_json::to_value(ThumbnailKind::Webp).unwrap(), "webp");
        assert_eq!(serde_json::to_value(ProbeKind::Playlist).unwrap(), "playlist");
    }

    #[test]
    fn a_version_is_held_to_its_form() {
        for right in ["2026.12.12", "2026.12.12.232000", "v24.11.0", "0.12.0", "n7.1"] {
            assert!(tool_version("version", right).is_ok(), "{right}");
        }
        for wrong in ["", "2026 12", "../x", "v1\n", &"9".repeat(65)] {
            let refused = tool_version("version", wrong).unwrap_err();
            assert!(refused.message.starts_with("version"), "{wrong:?}: {refused:?}");
        }
        assert!(
            InstallToolParams {
                tool: Tool::YtDlp,
                version: None
            }
            .validate()
            .is_ok()
        );
        assert!(
            RemoveToolParams {
                tool: Tool::YtDlp,
                version: "2026.12.12".to_owned()
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn a_format_name_never_begins_with_a_dash() {
        for right in ["137", "22", "hls-1080p", "dash_a1+b2", "x/y", "_x"] {
            assert!(format_id("format", right).is_ok(), "{right}");
        }
        // A selector with its own grammar (`bv*+ba`) is no name of a format: the wrapper hands
        // the tool names and never selectors.
        for wrong in [
            "",
            "-o",
            "--exec",
            " 137",
            "a b",
            "bv*",
            "1\n",
            "é",
            &"1".repeat(65),
        ] {
            let refused = format_id("format", wrong).unwrap_err();
            assert!(refused.message.starts_with("format"), "{wrong:?}: {refused:?}");
        }
    }

    #[test]
    fn an_enqueue_is_held_to_the_limits_of_a_download() {
        let params = |format: Option<&str>| MediaEnqueueParams {
            url: "https://media.example/watch?v=1".to_owned(),
            format: format.map(str::to_owned),
            audio_only: false,
            folder: None,
            file_name: None,
            queue: None,
            category: None,
            priority: None,
            speed_limit: None,
            start_paused: None,
        };
        assert!(params(None).validate().is_ok());
        assert!(params(Some("137")).validate().is_ok());
        assert!(
            params(Some("-f"))
                .validate()
                .unwrap_err()
                .message
                .starts_with("format")
        );
        let mut limited = params(None);
        limited.speed_limit = Some(1);
        assert!(limited.validate().unwrap_err().message.starts_with("speed_limit"));
        let mut elsewhere = params(None);
        elsewhere.url = "ftp://media.example/x".to_owned();
        assert!(elsewhere.validate().unwrap_err().message.starts_with("url"));
        // Nothing of the address is printed.
        assert_eq!(
            format!("{:?}", params(Some("137"))),
            "MediaEnqueueParams { format: Some(\"137\"), audio_only: false, queue: None, category: None, .. }"
        );
        assert_eq!(
            format!(
                "{:?}",
                MediaProbeParams {
                    url: "https://media.example/secret?token=1".to_owned()
                }
            ),
            "MediaProbeParams(..)"
        );
    }

    #[test]
    fn a_thumbnail_is_asked_for_one_thing() {
        let asked =
            |download: Option<u64>, playlist: Option<u64>| MediaThumbnailParams { download, playlist };
        assert!(asked(Some(1), None).validate().is_ok());
        assert!(asked(None, Some(1)).validate().is_ok());
        assert!(asked(None, None).validate().is_err());
        assert!(asked(Some(1), Some(1)).validate().is_err());
        assert!(asked(Some(u64::MAX), None).validate().is_err());
        assert_eq!(
            format!(
                "{:?}",
                Thumbnail {
                    kind: ThumbnailKind::Jpeg,
                    bytes: "abcd".to_owned()
                }
            ),
            "Thumbnail(jpeg, 4 bytes of base64)"
        );
    }

    #[test]
    fn a_window_of_items_and_a_selection_are_held_to_their_limits() {
        let window = |length: Option<u32>| PlaylistItemsParams {
            id: 3,
            offset: None,
            length,
        };
        assert!(window(None).validate().is_ok());
        assert!(window(Some(limits::LIST_WINDOW)).validate().is_ok());
        assert!(window(Some(limits::LIST_WINDOW + 1)).validate().is_err());
        assert!(window(Some(0)).validate().is_err());

        let select = |positions: Option<Vec<u64>>| PlaylistSelectParams {
            id: 3,
            positions,
            selected: true,
        };
        assert!(select(None).validate().is_ok());
        assert!(select(Some(vec![0, 4, 9])).validate().is_ok());
        assert!(select(Some(vec![])).validate().is_err());
        assert!(select(Some(vec![0; PLAYLIST_ITEMS_MOST + 1])).validate().is_err());
        assert!(select(Some(vec![u64::MAX])).validate().is_err());
    }

    #[test]
    fn an_offer_of_media_is_held_to_a_hundred_addresses_and_a_short_title() {
        let offer = |count: usize, title: Option<&str>| OfferMediaParams {
            browser: BrowserName::Edge,
            page: "https://media.example/page".to_owned(),
            title: title.map(str::to_owned),
            urls: (0..count)
                .map(|index| format!("https://cdn.media.example/{index}.mp4"))
                .collect(),
        };
        assert!(offer(0, None).validate().is_ok());
        assert!(offer(MEDIA_URLS_MOST, Some("A page")).validate().is_ok());
        assert!(
            offer(MEDIA_URLS_MOST + 1, None)
                .validate()
                .unwrap_err()
                .message
                .starts_with("urls")
        );
        assert!(
            offer(1, Some(&"t".repeat(OFFER_TITLE_BYTES + 1)))
                .validate()
                .unwrap_err()
                .message
                .starts_with("title")
        );
        assert!(
            offer(1, Some("a\nb"))
                .validate()
                .unwrap_err()
                .message
                .starts_with("title")
        );
        assert!(
            offer(1, Some(""))
                .validate()
                .unwrap_err()
                .message
                .starts_with("title")
        );
        let mut wrong = offer(2, None);
        wrong.urls[1] = "blob:https://media.example/x".to_owned();
        assert!(wrong.validate().unwrap_err().message.starts_with("urls"));
        let mut no_page = offer(1, None);
        no_page.page = "about:blank".to_owned();
        assert!(no_page.validate().unwrap_err().message.starts_with("page"));
    }

    #[test]
    fn a_use_of_the_users_own_copy_names_a_path_or_forgets_one() {
        let own = |path: &str| UseOwnToolParams {
            tool: Tool::Ffmpeg,
            path: Some(path.to_owned()),
        };
        assert!(own("C:\\Tools\\ffmpeg\\bin\\ffmpeg.exe").validate().is_ok());
        assert!(own("").validate().is_err());
        assert!(own("C:\\x\n").validate().is_err());
        assert!(own(&"p".repeat(limits::FOLDER_BYTES + 1)).validate().is_err());
        let forgets = UseOwnToolParams {
            tool: Tool::Ffmpeg,
            path: None,
        };
        assert!(forgets.validate().is_ok());
        assert_eq!(serde_json::to_string(&forgets).unwrap(), "{\"tool\":\"ffmpeg\"}");
    }
}
