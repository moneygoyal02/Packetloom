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
pub mod limits;
mod methods;
mod queues;
mod records;
mod schedules;
mod settings;

pub use adding::{
    AddBatchParams, AddBatchResult, AddOptions, AddParams, BatchItem, ChecksumText, Credentials,
    FetchChecksumParams, ProbeParams, ProbeResult,
};
pub use bridge::{
    AddUrlsParams, AddUrlsResult, BridgeStatus, BrowserName, BrowserParams, BrowserRegistration,
    BrowsersResult, CaptureItem, CaptureParams, CaptureRefusal, CaptureResult, DownloadOrigin, MIME_BYTES,
    URL_BYTES, UrlsOffered, address as browser_address, file_name as browser_file_name,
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
    InterfaceSettings, InterfaceSettingsPatch, NamedProxy, ProxyChange, ProxyChoice, Settings, SettingsClear,
    SettingsPatch, Theme,
};

/// The protocol version this build speaks.
pub const PROTOCOL_VERSION: u32 = 1;

/// Every protocol version this build can speak.
pub const SUPPORTED_PROTOCOLS: &[u32] = &[PROTOCOL_VERSION];

/// Integers on the wire stay at or below this bound so that they are exact as JavaScript numbers.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
