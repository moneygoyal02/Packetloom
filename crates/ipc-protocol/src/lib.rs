//! Versioned messages exchanged between the engine and its clients.
//!
//! This crate holds types and pure functions only. It performs no input or output and depends on no
//! other crate in the workspace, so the desktop shell, the command-line client and the browser bridge
//! can all share it. The same types are the source of the generated TypeScript declarations.

mod adding;
pub mod brand;
mod bridge;
mod categories;
mod commands;
mod digest;
mod downloads;
mod envelope;
mod error;
mod events;
mod handshake;
mod info;
mod jobs;
pub mod limits;
mod media;
mod methods;
mod queues;
mod records;
mod schedules;
mod settings;
mod snapshots;
mod stats;

pub use adding::{
    AddBatchParams, AddBatchResult, AddOptions, AddParams, BatchItem, ChecksumText, Credentials,
    FetchChecksumParams, ProbeParams, ProbeResult,
};
pub use bridge::{
    AddUrlsParams, AddUrlsResult, BridgeStatus, BrowserName, BrowserParams, BrowserRegistration,
    BrowsersResult, CaptureItem, CaptureParams, CaptureRefusal, CaptureResult, CookieRecord, DownloadOrigin,
    MIME_BYTES, URL_BYTES, UrlsOffered, address as browser_address, file_name as browser_file_name,
    session_records, user_agent as browser_user_agent,
};
pub use categories::{
    CategoriesResult, Category, CategoryClear, CreateCategoryParams, NAME_RULE_FIELDS, UpdateCategoryParams,
    fields_of_a_name_rule,
};
pub use commands::{
    Answer, ComputeDigestParams, ComputedDigest, DownloadCounts, GetParams, IdsParams, IdsResult, ListParams,
    ListResult, ModeChanged, RefreshUrlParams, RefusedId, RemoveParams, ResolveParams, SetModeParams,
    ShutdownParams, ShutdownResult, UpdateParams,
};
pub use digest::{Digest, DigestAlgorithm};
pub use downloads::{
    AnswerKind, AttentionKind, ConflictPolicy, DigestOrigin, DownloadState, HistoryKind, IdentityStrength,
    IntegrityLevel, ListColumn, ListOrder, ListSort, NoteKind, Priority, RangeSupport, ResourceMode,
    ShutdownMode, UpdateClear,
};
pub use envelope::{EventEnvelope, RequestEnvelope, ResponseEnvelope};
pub use error::{ErrorBody, ErrorCode};
pub use events::{
    AttentionRequired, DatabaseMovedAside, EVENTS, Event, EventSpec, EventsLost, FiredWhat, ProgressData,
    ProgressRow, ScheduleFired, Topic, TopicsParams, TopicsResult, event,
};
pub use handshake::{Capability, ClientInfo, HelloParams, HelloResult, Role, negotiate};
pub use info::{EngineInfo, PathsInfo};
pub use jobs::{
    AUDIO_KBPS_LEAST, AUDIO_KBPS_MOST, AudioCodec, AudioOffer, Container, ENDED_JOBS_LISTED, ExtractOffer,
    JobKind, JobState, MediaConvertParams, MediaJob, MediaJobBrief, MediaJobsResult, MediaOperation,
    MediaOperations, MediaOperationsParams, RemuxOffer, SplitOffer, VIDEO_QUALITY_MOST, VideoCodec,
    VideoOffer, output_name,
};
pub use media::{
    CheckToolParams, FORMAT_ID_BYTES, FormatShape, InstallToolParams, JsRuntime, JsRuntimeChoice,
    MEDIA_URLS_MOST, MediaChapter, MediaEnqueueParams, MediaFormat, MediaItem, MediaKind, MediaOffered,
    MediaProbeParams, MediaProbeResult, MediaRow, MediaThumbnailParams, OFFER_TITLE_BYTES, OfferMediaParams,
    PLAYLIST_ITEMS_MOST, Playlist, PlaylistImportParams, PlaylistItem, PlaylistItemState,
    PlaylistItemsParams, PlaylistItemsResult, PlaylistPolicy, PlaylistPreview, PlaylistSelectParams,
    PlaylistsResult, ProbeKind, RemoveToolParams, TOOL_VERSION_BYTES, Thumbnail, ThumbnailKind, Tool,
    ToolCheck, ToolPin, ToolProgress, ToolSource, ToolState, ToolsResult, TransferWay, UseOwnToolParams,
    format_id,
};
pub use methods::{Command, METHODS, MethodSpec, method, role_allows};
pub use queues::{
    CreateQueueParams, DeleteQueueParams, IdParams, Nothing, Queue, QueueClear, QueueCounts, QueueMove,
    QueuesResult, ReorderQueueParams, UpdateQueueParams,
};
pub use records::{DownloadDetail, DownloadSummary, FilePart, HistoryEntry, ReferenceDigest};
pub use schedules::{
    ClockTime, CreateScheduleParams, OnComplete, Recurrence, Schedule, ScheduleClear, SchedulesResult,
    StartActions, UpdateScheduleParams, Weekday, check_window,
};
pub use settings::{
    BrowserRules, BrowserSettings, BrowserSettingsPatch, ChangedSource, CloseButton, ColumnSetting,
    EngineSettings, EngineSettingsPatch, GeneralSettings, GeneralSettingsPatch, HistoryRetention, InForce,
    InterfaceSettings, InterfaceSettingsPatch, MediaSettings, MediaSettingsPatch, NamedProxy, ProxyChange,
    ProxyChoice, Settings, SettingsClear, SettingsPatch, Theme,
};
pub use snapshots::{
    DatabaseRestored, SnapshotEntry, SnapshotsRestoreParams, SnapshotsRestoreResult, SnapshotsResult,
};
pub use stats::{GpuUse, StatsSample};

/// The protocol version this build speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// Every protocol version this build can speak.
pub const SUPPORTED_PROTOCOLS: &[u32] = &[PROTOCOL_VERSION];

/// Integers on the wire stay at or below this bound so that they are exact as JavaScript numbers.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
