use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    AddBatchParams, AddParams, AddUrlsParams, BrowserParams, CaptureParams, CheckToolParams,
    ComputeDigestParams, CreateCategoryParams, CreateQueueParams, CreateScheduleParams, DeleteQueueParams,
    ErrorBody, FetchChecksumParams, GetParams, HelloParams, IdParams, IdsParams, InstallToolParams,
    ListParams, MediaConvertParams, MediaEnqueueParams, MediaOperationsParams, MediaProbeParams,
    MediaThumbnailParams, OfferMediaParams, PlaylistImportParams, PlaylistItemsParams, PlaylistSelectParams,
    ProbeParams, RefreshUrlParams, RemoveParams, RemoveToolParams, ReorderQueueParams, ResolveParams, Role,
    SetModeParams, SettingsPatch, ShutdownParams, SnapshotsRestoreParams, TopicsParams, UpdateCategoryParams,
    UpdateParams, UpdateQueueParams, UpdateScheduleParams, UseOwnToolParams,
};

/// Method names as they appear on the wire.
pub mod method {
    pub const ENGINE_HELLO: &str = "engine.hello";
    pub const ENGINE_INFO: &str = "engine.info";
    pub const ENGINE_SET_MODE: &str = "engine.set_mode";
    pub const ENGINE_SHUTDOWN: &str = "engine.shutdown";
    pub const SETTINGS_GET: &str = "settings.get";
    pub const SETTINGS_SET: &str = "settings.set";
    pub const DOWNLOADS_PROBE: &str = "downloads.probe";
    pub const DOWNLOADS_ADD: &str = "downloads.add";
    pub const DOWNLOADS_ADD_BATCH: &str = "downloads.add_batch";
    pub const DOWNLOADS_LIST: &str = "downloads.list";
    pub const DOWNLOADS_COUNTS: &str = "downloads.counts";
    pub const DOWNLOADS_GET: &str = "downloads.get";
    pub const DOWNLOADS_START: &str = "downloads.start";
    pub const DOWNLOADS_PAUSE: &str = "downloads.pause";
    pub const DOWNLOADS_RESUME: &str = "downloads.resume";
    pub const DOWNLOADS_STOP: &str = "downloads.stop";
    pub const DOWNLOADS_REMOVE: &str = "downloads.remove";
    pub const DOWNLOADS_UPDATE: &str = "downloads.update";
    pub const DOWNLOADS_RESOLVE: &str = "downloads.resolve";
    pub const DOWNLOADS_REFRESH_URL: &str = "downloads.refresh_url";
    pub const DOWNLOADS_COMPUTE_DIGEST: &str = "downloads.compute_digest";
    pub const DOWNLOADS_FETCH_CHECKSUM: &str = "downloads.fetch_checksum";
    pub const QUEUES_LIST: &str = "queues.list";
    pub const QUEUES_CREATE: &str = "queues.create";
    pub const QUEUES_UPDATE: &str = "queues.update";
    pub const QUEUES_DELETE: &str = "queues.delete";
    pub const QUEUES_REORDER: &str = "queues.reorder";
    pub const QUEUES_START: &str = "queues.start";
    pub const QUEUES_STOP: &str = "queues.stop";
    pub const SCHEDULES_LIST: &str = "schedules.list";
    pub const SCHEDULES_CREATE: &str = "schedules.create";
    pub const SCHEDULES_UPDATE: &str = "schedules.update";
    pub const SCHEDULES_DELETE: &str = "schedules.delete";
    pub const CATEGORIES_LIST: &str = "categories.list";
    pub const CATEGORIES_CREATE: &str = "categories.create";
    pub const CATEGORIES_UPDATE: &str = "categories.update";
    pub const CATEGORIES_DELETE: &str = "categories.delete";
    pub const EVENTS_SUBSCRIBE: &str = "events.subscribe";
    pub const EVENTS_UNSUBSCRIBE: &str = "events.unsubscribe";
    // Phase 7, subphase 7D (docs/phase-7-plan.md, section 4.7): the words of the browser's
    // bridge, for the role `browser` and no other.
    pub const BRIDGE_CAPTURE: &str = "bridge.capture";
    pub const BRIDGE_ADD_URLS: &str = "bridge.add_urls";
    pub const BRIDGE_STATUS: &str = "bridge.status";
    // Phase 7, subphase 7F (docs/phase-7-plan.md, sections 4.9 and 16): the registration of
    // the bridge with the browsers of the user, for the page of the settings.
    pub const BROWSERS_LIST: &str = "browsers.list";
    pub const BROWSERS_REGISTER: &str = "browsers.register";
    pub const BROWSERS_UNREGISTER: &str = "browsers.unregister";
    // Phase 8, subphase 8A (docs/phase-8-plan.md, section 4.6): the tools of the media manager,
    // served from subphase 8C; the media manager, served from 8D to 8F; and the media a browser
    // offers, for the role `browser`, served from 8G. Until the subphase that serves a word,
    // every host answers it with `unsupported`.
    pub const TOOLS_LIST: &str = "tools.list";
    pub const TOOLS_INSTALL: &str = "tools.install";
    pub const TOOLS_REMOVE: &str = "tools.remove";
    pub const TOOLS_USE_OWN: &str = "tools.use_own";
    pub const TOOLS_CHECK: &str = "tools.check";
    pub const MEDIA_PROBE: &str = "media.probe";
    pub const MEDIA_ENQUEUE: &str = "media.enqueue";
    pub const MEDIA_THUMBNAIL: &str = "media.thumbnail";
    pub const MEDIA_PLAYLIST_IMPORT: &str = "media.playlist.import";
    pub const MEDIA_PLAYLIST_LIST: &str = "media.playlist.list";
    pub const MEDIA_PLAYLIST_ITEMS: &str = "media.playlist.items";
    pub const MEDIA_PLAYLIST_SELECT: &str = "media.playlist.select";
    pub const MEDIA_PLAYLIST_ENQUEUE: &str = "media.playlist.enqueue";
    pub const MEDIA_PLAYLIST_REFRESH: &str = "media.playlist.refresh";
    pub const MEDIA_PLAYLIST_DELETE: &str = "media.playlist.delete";
    pub const BRIDGE_OFFER_MEDIA: &str = "bridge.offer_media";
    // Phase 9, subphase 9A (docs/phase-9-plan.md, section 4.2): the jobs of the media manager,
    // served from 9B (the line, the merge of a pair, the list and the cancel) and 9C (the
    // operations). Until then every host answers each with `unsupported`.
    pub const MEDIA_OPERATIONS: &str = "media.operations";
    pub const MEDIA_CONVERT: &str = "media.convert";
    pub const MEDIA_JOBS_LIST: &str = "media.jobs.list";
    pub const MEDIA_JOB_CANCEL: &str = "media.job.cancel";
    // Phase 10, subphase 10A (docs/phase-10-plan.md, section 4.1): one sample of the resource
    // monitor, which api.md reserved in Phase 5A (section 1.6).
    pub const STATS_GET: &str = "stats.get";
    // Phase 11, subphase 11D (docs/phase-11-plan.md, section 4.6; D85): the snapshots of the
    // database, listed, and one of them put in the database's place at the next start.
    pub const SNAPSHOTS_LIST: &str = "snapshots.list";
    pub const SNAPSHOTS_RESTORE: &str = "snapshots.restore";
}

/// One row of the method table: who may call a method, and the names of its parameter and result
/// types. The table drives the role check and the generated TypeScript declarations.
pub struct MethodSpec {
    pub name: &'static str,
    /// Name of the parameter type, or `None` when the method takes no parameters.
    pub params: Option<&'static str>,
    pub result: &'static str,
    pub roles: &'static [Role],
}

const FULL_CONTROL: &[Role] = &[Role::Ui, Role::Cli];
const EVERY_ROLE: &[Role] = &[Role::Ui, Role::Cli, Role::Browser];
/// The browser's bridge alone: what it asks, the shell and the command-line client have no
/// business asking (docs/api.md, section 1.5).
const BROWSER_ONLY: &[Role] = &[Role::Browser];

/// A method that the desktop shell and the command-line client may call, and the browser bridge
/// may not.
const fn full_control(name: &'static str, params: Option<&'static str>, result: &'static str) -> MethodSpec {
    MethodSpec {
        name,
        params,
        result,
        roles: FULL_CONTROL,
    }
}

/// Every method of the protocol, in the order of docs/api.md, section 1.6.
pub const METHODS: &[MethodSpec] = &[
    MethodSpec {
        name: method::ENGINE_HELLO,
        params: Some("HelloParams"),
        result: "HelloResult",
        roles: EVERY_ROLE,
    },
    full_control(method::ENGINE_INFO, None, "EngineInfo"),
    full_control(method::ENGINE_SET_MODE, Some("SetModeParams"), "ModeChanged"),
    full_control(method::ENGINE_SHUTDOWN, Some("ShutdownParams"), "ShutdownResult"),
    full_control(method::SETTINGS_GET, None, "Settings"),
    full_control(method::SETTINGS_SET, Some("SettingsPatch"), "Settings"),
    full_control(method::DOWNLOADS_PROBE, Some("ProbeParams"), "ProbeResult"),
    full_control(method::DOWNLOADS_ADD, Some("AddParams"), "DownloadSummary"),
    full_control(
        method::DOWNLOADS_ADD_BATCH,
        Some("AddBatchParams"),
        "AddBatchResult",
    ),
    full_control(method::DOWNLOADS_LIST, Some("ListParams"), "ListResult"),
    full_control(method::DOWNLOADS_COUNTS, None, "DownloadCounts"),
    full_control(method::DOWNLOADS_GET, Some("GetParams"), "DownloadDetail"),
    full_control(method::DOWNLOADS_START, Some("IdsParams"), "IdsResult"),
    full_control(method::DOWNLOADS_PAUSE, Some("IdsParams"), "IdsResult"),
    full_control(method::DOWNLOADS_RESUME, Some("IdsParams"), "IdsResult"),
    full_control(method::DOWNLOADS_STOP, Some("IdsParams"), "IdsResult"),
    full_control(method::DOWNLOADS_REMOVE, Some("RemoveParams"), "IdsResult"),
    full_control(method::DOWNLOADS_UPDATE, Some("UpdateParams"), "DownloadSummary"),
    full_control(
        method::DOWNLOADS_RESOLVE,
        Some("ResolveParams"),
        "DownloadSummary",
    ),
    full_control(
        method::DOWNLOADS_REFRESH_URL,
        Some("RefreshUrlParams"),
        "DownloadSummary",
    ),
    full_control(
        method::DOWNLOADS_COMPUTE_DIGEST,
        Some("ComputeDigestParams"),
        "ComputedDigest",
    ),
    full_control(
        method::DOWNLOADS_FETCH_CHECKSUM,
        Some("FetchChecksumParams"),
        "ChecksumText",
    ),
    // Phase 6 (docs/phase-6-plan.md, section 4.7): the queues, the schedules and the categories.
    full_control(method::QUEUES_LIST, None, "QueuesResult"),
    full_control(method::QUEUES_CREATE, Some("CreateQueueParams"), "Queue"),
    full_control(method::QUEUES_UPDATE, Some("UpdateQueueParams"), "Queue"),
    full_control(method::QUEUES_DELETE, Some("DeleteQueueParams"), "Nothing"),
    full_control(method::QUEUES_REORDER, Some("ReorderQueueParams"), "Nothing"),
    full_control(method::QUEUES_START, Some("IdsParams"), "IdsResult"),
    full_control(method::QUEUES_STOP, Some("IdsParams"), "IdsResult"),
    full_control(method::SCHEDULES_LIST, None, "SchedulesResult"),
    full_control(method::SCHEDULES_CREATE, Some("CreateScheduleParams"), "Schedule"),
    full_control(method::SCHEDULES_UPDATE, Some("UpdateScheduleParams"), "Schedule"),
    full_control(method::SCHEDULES_DELETE, Some("IdParams"), "Nothing"),
    full_control(method::CATEGORIES_LIST, None, "CategoriesResult"),
    full_control(
        method::CATEGORIES_CREATE,
        Some("CreateCategoryParams"),
        "Category",
    ),
    full_control(
        method::CATEGORIES_UPDATE,
        Some("UpdateCategoryParams"),
        "Category",
    ),
    full_control(method::CATEGORIES_DELETE, Some("IdParams"), "Nothing"),
    full_control(method::EVENTS_SUBSCRIBE, Some("TopicsParams"), "TopicsResult"),
    full_control(method::EVENTS_UNSUBSCRIBE, Some("TopicsParams"), "TopicsResult"),
    // Phase 7, subphase 7D: the words of the browser's bridge.
    MethodSpec {
        name: method::BRIDGE_CAPTURE,
        params: Some("CaptureParams"),
        result: "CaptureResult",
        roles: BROWSER_ONLY,
    },
    MethodSpec {
        name: method::BRIDGE_ADD_URLS,
        params: Some("AddUrlsParams"),
        result: "AddUrlsResult",
        roles: BROWSER_ONLY,
    },
    MethodSpec {
        name: method::BRIDGE_STATUS,
        params: None,
        result: "BridgeStatus",
        roles: BROWSER_ONLY,
    },
    // Phase 7, subphase 7F: the registration with the browsers.
    full_control(method::BROWSERS_LIST, None, "BrowsersResult"),
    full_control(method::BROWSERS_REGISTER, Some("BrowserParams"), "BrowsersResult"),
    full_control(
        method::BROWSERS_UNREGISTER,
        Some("BrowserParams"),
        "BrowsersResult",
    ),
    // Phase 8, subphase 8A: the tools and the media manager (docs/phase-8-plan.md, §4.6).
    full_control(method::TOOLS_LIST, None, "ToolsResult"),
    full_control(method::TOOLS_INSTALL, Some("InstallToolParams"), "ToolsResult"),
    full_control(method::TOOLS_REMOVE, Some("RemoveToolParams"), "ToolsResult"),
    full_control(method::TOOLS_USE_OWN, Some("UseOwnToolParams"), "ToolsResult"),
    full_control(method::TOOLS_CHECK, Some("CheckToolParams"), "ToolCheck"),
    full_control(method::MEDIA_PROBE, Some("MediaProbeParams"), "MediaProbeResult"),
    full_control(
        method::MEDIA_ENQUEUE,
        Some("MediaEnqueueParams"),
        "DownloadSummary",
    ),
    full_control(method::MEDIA_THUMBNAIL, Some("MediaThumbnailParams"), "Thumbnail"),
    full_control(
        method::MEDIA_PLAYLIST_IMPORT,
        Some("PlaylistImportParams"),
        "Playlist",
    ),
    full_control(method::MEDIA_PLAYLIST_LIST, None, "PlaylistsResult"),
    full_control(
        method::MEDIA_PLAYLIST_ITEMS,
        Some("PlaylistItemsParams"),
        "PlaylistItemsResult",
    ),
    full_control(
        method::MEDIA_PLAYLIST_SELECT,
        Some("PlaylistSelectParams"),
        "Playlist",
    ),
    full_control(method::MEDIA_PLAYLIST_ENQUEUE, Some("IdParams"), "Playlist"),
    full_control(method::MEDIA_PLAYLIST_REFRESH, Some("IdParams"), "Playlist"),
    full_control(method::MEDIA_PLAYLIST_DELETE, Some("IdParams"), "Nothing"),
    MethodSpec {
        name: method::BRIDGE_OFFER_MEDIA,
        params: Some("OfferMediaParams"),
        result: "AddUrlsResult",
        roles: BROWSER_ONLY,
    },
    // Phase 9, subphase 9A: the jobs of the media manager (docs/phase-9-plan.md, §4.2).
    full_control(
        method::MEDIA_OPERATIONS,
        Some("MediaOperationsParams"),
        "MediaOperations",
    ),
    full_control(method::MEDIA_CONVERT, Some("MediaConvertParams"), "MediaJob"),
    full_control(method::MEDIA_JOBS_LIST, None, "MediaJobsResult"),
    full_control(method::MEDIA_JOB_CANCEL, Some("IdParams"), "MediaJob"),
    // Phase 10, subphase 10A: the resource monitor (docs/phase-10-plan.md, section 4.1).
    full_control(method::STATS_GET, None, "StatsSample"),
    // Phase 11, subphase 11D: the snapshots of the database (docs/phase-11-plan.md, section 4.6).
    full_control(method::SNAPSHOTS_LIST, None, "SnapshotsResult"),
    full_control(
        method::SNAPSHOTS_RESTORE,
        Some("SnapshotsRestoreParams"),
        "SnapshotsRestoreResult",
    ),
];

/// True when `role` may call `method_name`. Unknown methods are never allowed.
pub fn role_allows(role: Role, method_name: &str) -> bool {
    METHODS
        .iter()
        .any(|spec| spec.name == method_name && spec.roles.contains(&role))
}

/// A request whose parameters have been decoded and validated.
///
/// `{:?}` of a command prints no address, no referrer, no user and no password: the types that
/// carry them do not print them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    EngineHello(HelloParams),
    EngineInfo,
    EngineSetMode(SetModeParams),
    EngineShutdown(ShutdownParams),
    SettingsGet,
    SettingsSet(SettingsPatch),
    DownloadsProbe(ProbeParams),
    DownloadsAdd(AddParams),
    DownloadsAddBatch(AddBatchParams),
    DownloadsList(ListParams),
    DownloadsCounts,
    DownloadsGet(GetParams),
    DownloadsStart(IdsParams),
    DownloadsPause(IdsParams),
    DownloadsResume(IdsParams),
    DownloadsStop(IdsParams),
    DownloadsRemove(RemoveParams),
    DownloadsUpdate(UpdateParams),
    DownloadsResolve(ResolveParams),
    DownloadsRefreshUrl(RefreshUrlParams),
    DownloadsComputeDigest(ComputeDigestParams),
    DownloadsFetchChecksum(FetchChecksumParams),
    QueuesList,
    QueuesCreate(CreateQueueParams),
    QueuesUpdate(UpdateQueueParams),
    QueuesDelete(DeleteQueueParams),
    QueuesReorder(ReorderQueueParams),
    QueuesStart(IdsParams),
    QueuesStop(IdsParams),
    SchedulesList,
    SchedulesCreate(CreateScheduleParams),
    SchedulesUpdate(UpdateScheduleParams),
    SchedulesDelete(IdParams),
    CategoriesList,
    CategoriesCreate(CreateCategoryParams),
    CategoriesUpdate(UpdateCategoryParams),
    CategoriesDelete(IdParams),
    EventsSubscribe(TopicsParams),
    EventsUnsubscribe(TopicsParams),
    BridgeCapture(CaptureParams),
    BridgeAddUrls(AddUrlsParams),
    BridgeStatus,
    BrowsersList,
    BrowsersRegister(BrowserParams),
    BrowsersUnregister(BrowserParams),
    ToolsList,
    ToolsInstall(InstallToolParams),
    ToolsRemove(RemoveToolParams),
    ToolsUseOwn(UseOwnToolParams),
    ToolsCheck(CheckToolParams),
    MediaProbe(MediaProbeParams),
    MediaEnqueue(MediaEnqueueParams),
    MediaThumbnail(MediaThumbnailParams),
    MediaPlaylistImport(PlaylistImportParams),
    MediaPlaylistList,
    MediaPlaylistItems(PlaylistItemsParams),
    MediaPlaylistSelect(PlaylistSelectParams),
    MediaPlaylistEnqueue(IdParams),
    MediaPlaylistRefresh(IdParams),
    MediaPlaylistDelete(IdParams),
    BridgeOfferMedia(OfferMediaParams),
    MediaOperations(MediaOperationsParams),
    MediaConvert(MediaConvertParams),
    MediaJobsList,
    MediaJobCancel(IdParams),
    StatsGet,
    SnapshotsList,
    SnapshotsRestore(SnapshotsRestoreParams),
}

impl Command {
    /// Decodes the parameters of `method_name`. Unknown methods and invalid parameters become the
    /// matching protocol error, so the caller never has to inspect a serde message.
    pub fn decode(method_name: &str, params: Value) -> Result<Self, ErrorBody> {
        match method_name {
            method::ENGINE_HELLO => checked(params, HelloParams::validate).map(Self::EngineHello),
            method::ENGINE_INFO => no_parameters(params).map(|()| Self::EngineInfo),
            method::ENGINE_SET_MODE => typed(params).map(Self::EngineSetMode),
            method::ENGINE_SHUTDOWN => typed(params).map(Self::EngineShutdown),
            method::SETTINGS_GET => no_parameters(params).map(|()| Self::SettingsGet),
            method::SETTINGS_SET => checked(params, SettingsPatch::validate).map(Self::SettingsSet),
            method::DOWNLOADS_PROBE => typed(params).map(Self::DownloadsProbe),
            method::DOWNLOADS_ADD => checked(params, AddParams::validate).map(Self::DownloadsAdd),
            method::DOWNLOADS_ADD_BATCH => {
                checked(params, AddBatchParams::validate).map(Self::DownloadsAddBatch)
            }
            method::DOWNLOADS_LIST => checked(params, ListParams::validate).map(Self::DownloadsList),
            method::DOWNLOADS_COUNTS => no_parameters(params).map(|()| Self::DownloadsCounts),
            method::DOWNLOADS_GET => checked(params, GetParams::validate).map(Self::DownloadsGet),
            method::DOWNLOADS_START => checked(params, IdsParams::validate).map(Self::DownloadsStart),
            method::DOWNLOADS_PAUSE => checked(params, IdsParams::validate).map(Self::DownloadsPause),
            method::DOWNLOADS_RESUME => checked(params, IdsParams::validate).map(Self::DownloadsResume),
            method::DOWNLOADS_STOP => checked(params, IdsParams::validate).map(Self::DownloadsStop),
            method::DOWNLOADS_REMOVE => checked(params, RemoveParams::validate).map(Self::DownloadsRemove),
            method::DOWNLOADS_UPDATE => checked(params, UpdateParams::validate).map(Self::DownloadsUpdate),
            method::DOWNLOADS_RESOLVE => checked(params, ResolveParams::validate).map(Self::DownloadsResolve),
            method::DOWNLOADS_REFRESH_URL => {
                checked(params, RefreshUrlParams::validate).map(Self::DownloadsRefreshUrl)
            }
            method::DOWNLOADS_COMPUTE_DIGEST => {
                checked(params, ComputeDigestParams::validate).map(Self::DownloadsComputeDigest)
            }
            method::DOWNLOADS_FETCH_CHECKSUM => typed(params).map(Self::DownloadsFetchChecksum),
            method::QUEUES_LIST => no_parameters(params).map(|()| Self::QueuesList),
            method::QUEUES_CREATE => checked(params, CreateQueueParams::validate).map(Self::QueuesCreate),
            method::QUEUES_UPDATE => checked(params, UpdateQueueParams::validate).map(Self::QueuesUpdate),
            method::QUEUES_DELETE => checked(params, DeleteQueueParams::validate).map(Self::QueuesDelete),
            method::QUEUES_REORDER => checked(params, ReorderQueueParams::validate).map(Self::QueuesReorder),
            method::QUEUES_START => checked(params, IdsParams::validate).map(Self::QueuesStart),
            method::QUEUES_STOP => checked(params, IdsParams::validate).map(Self::QueuesStop),
            method::SCHEDULES_LIST => no_parameters(params).map(|()| Self::SchedulesList),
            method::SCHEDULES_CREATE => {
                checked(params, CreateScheduleParams::validate).map(Self::SchedulesCreate)
            }
            method::SCHEDULES_UPDATE => {
                checked(params, UpdateScheduleParams::validate).map(Self::SchedulesUpdate)
            }
            method::SCHEDULES_DELETE => checked(params, IdParams::validate).map(Self::SchedulesDelete),
            method::CATEGORIES_LIST => no_parameters(params).map(|()| Self::CategoriesList),
            method::CATEGORIES_CREATE => {
                checked(params, CreateCategoryParams::validate).map(Self::CategoriesCreate)
            }
            method::CATEGORIES_UPDATE => {
                checked(params, UpdateCategoryParams::validate).map(Self::CategoriesUpdate)
            }
            method::CATEGORIES_DELETE => checked(params, IdParams::validate).map(Self::CategoriesDelete),
            method::EVENTS_SUBSCRIBE => topics(params).map(Self::EventsSubscribe),
            method::EVENTS_UNSUBSCRIBE => topics(params).map(Self::EventsUnsubscribe),
            method::BRIDGE_CAPTURE => checked(params, CaptureParams::validate).map(Self::BridgeCapture),
            method::BRIDGE_ADD_URLS => checked(params, AddUrlsParams::validate).map(Self::BridgeAddUrls),
            method::BRIDGE_STATUS => no_parameters(params).map(|()| Self::BridgeStatus),
            method::BROWSERS_LIST => no_parameters(params).map(|()| Self::BrowsersList),
            method::BROWSERS_REGISTER => checked(params, BrowserParams::validate).map(Self::BrowsersRegister),
            method::BROWSERS_UNREGISTER => {
                checked(params, BrowserParams::validate).map(Self::BrowsersUnregister)
            }
            method::TOOLS_LIST => no_parameters(params).map(|()| Self::ToolsList),
            method::TOOLS_INSTALL => checked(params, InstallToolParams::validate).map(Self::ToolsInstall),
            method::TOOLS_REMOVE => checked(params, RemoveToolParams::validate).map(Self::ToolsRemove),
            method::TOOLS_USE_OWN => checked(params, UseOwnToolParams::validate).map(Self::ToolsUseOwn),
            method::TOOLS_CHECK => typed(params).map(Self::ToolsCheck),
            method::MEDIA_PROBE => checked(params, MediaProbeParams::validate).map(Self::MediaProbe),
            method::MEDIA_ENQUEUE => checked(params, MediaEnqueueParams::validate).map(Self::MediaEnqueue),
            method::MEDIA_THUMBNAIL => {
                checked(params, MediaThumbnailParams::validate).map(Self::MediaThumbnail)
            }
            method::MEDIA_PLAYLIST_IMPORT => {
                checked(params, PlaylistImportParams::validate).map(Self::MediaPlaylistImport)
            }
            method::MEDIA_PLAYLIST_LIST => no_parameters(params).map(|()| Self::MediaPlaylistList),
            method::MEDIA_PLAYLIST_ITEMS => {
                checked(params, PlaylistItemsParams::validate).map(Self::MediaPlaylistItems)
            }
            method::MEDIA_PLAYLIST_SELECT => {
                checked(params, PlaylistSelectParams::validate).map(Self::MediaPlaylistSelect)
            }
            method::MEDIA_PLAYLIST_ENQUEUE => {
                checked(params, IdParams::validate).map(Self::MediaPlaylistEnqueue)
            }
            method::MEDIA_PLAYLIST_REFRESH => {
                checked(params, IdParams::validate).map(Self::MediaPlaylistRefresh)
            }
            method::MEDIA_PLAYLIST_DELETE => {
                checked(params, IdParams::validate).map(Self::MediaPlaylistDelete)
            }
            method::BRIDGE_OFFER_MEDIA => {
                checked(params, OfferMediaParams::validate).map(Self::BridgeOfferMedia)
            }
            method::MEDIA_OPERATIONS => {
                checked(params, MediaOperationsParams::validate).map(Self::MediaOperations)
            }
            method::MEDIA_CONVERT => checked(params, MediaConvertParams::validate).map(Self::MediaConvert),
            method::MEDIA_JOBS_LIST => no_parameters(params).map(|()| Self::MediaJobsList),
            method::MEDIA_JOB_CANCEL => checked(params, IdParams::validate).map(Self::MediaJobCancel),
            method::STATS_GET => no_parameters(params).map(|()| Self::StatsGet),
            method::SNAPSHOTS_LIST => no_parameters(params).map(|()| Self::SnapshotsList),
            method::SNAPSHOTS_RESTORE => {
                checked(params, SnapshotsRestoreParams::validate).map(Self::SnapshotsRestore)
            }
            other => Err(ErrorBody::unknown_method(other)),
        }
    }

    pub const fn method(&self) -> &'static str {
        match self {
            Self::EngineHello(_) => method::ENGINE_HELLO,
            Self::EngineInfo => method::ENGINE_INFO,
            Self::EngineSetMode(_) => method::ENGINE_SET_MODE,
            Self::EngineShutdown(_) => method::ENGINE_SHUTDOWN,
            Self::SettingsGet => method::SETTINGS_GET,
            Self::SettingsSet(_) => method::SETTINGS_SET,
            Self::DownloadsProbe(_) => method::DOWNLOADS_PROBE,
            Self::DownloadsAdd(_) => method::DOWNLOADS_ADD,
            Self::DownloadsAddBatch(_) => method::DOWNLOADS_ADD_BATCH,
            Self::DownloadsList(_) => method::DOWNLOADS_LIST,
            Self::DownloadsCounts => method::DOWNLOADS_COUNTS,
            Self::DownloadsGet(_) => method::DOWNLOADS_GET,
            Self::DownloadsStart(_) => method::DOWNLOADS_START,
            Self::DownloadsPause(_) => method::DOWNLOADS_PAUSE,
            Self::DownloadsResume(_) => method::DOWNLOADS_RESUME,
            Self::DownloadsStop(_) => method::DOWNLOADS_STOP,
            Self::DownloadsRemove(_) => method::DOWNLOADS_REMOVE,
            Self::DownloadsUpdate(_) => method::DOWNLOADS_UPDATE,
            Self::DownloadsResolve(_) => method::DOWNLOADS_RESOLVE,
            Self::DownloadsRefreshUrl(_) => method::DOWNLOADS_REFRESH_URL,
            Self::DownloadsComputeDigest(_) => method::DOWNLOADS_COMPUTE_DIGEST,
            Self::DownloadsFetchChecksum(_) => method::DOWNLOADS_FETCH_CHECKSUM,
            Self::QueuesList => method::QUEUES_LIST,
            Self::QueuesCreate(_) => method::QUEUES_CREATE,
            Self::QueuesUpdate(_) => method::QUEUES_UPDATE,
            Self::QueuesDelete(_) => method::QUEUES_DELETE,
            Self::QueuesReorder(_) => method::QUEUES_REORDER,
            Self::QueuesStart(_) => method::QUEUES_START,
            Self::QueuesStop(_) => method::QUEUES_STOP,
            Self::SchedulesList => method::SCHEDULES_LIST,
            Self::SchedulesCreate(_) => method::SCHEDULES_CREATE,
            Self::SchedulesUpdate(_) => method::SCHEDULES_UPDATE,
            Self::SchedulesDelete(_) => method::SCHEDULES_DELETE,
            Self::CategoriesList => method::CATEGORIES_LIST,
            Self::CategoriesCreate(_) => method::CATEGORIES_CREATE,
            Self::CategoriesUpdate(_) => method::CATEGORIES_UPDATE,
            Self::CategoriesDelete(_) => method::CATEGORIES_DELETE,
            Self::EventsSubscribe(_) => method::EVENTS_SUBSCRIBE,
            Self::EventsUnsubscribe(_) => method::EVENTS_UNSUBSCRIBE,
            Self::BridgeCapture(_) => method::BRIDGE_CAPTURE,
            Self::BridgeAddUrls(_) => method::BRIDGE_ADD_URLS,
            Self::BridgeStatus => method::BRIDGE_STATUS,
            Self::BrowsersList => method::BROWSERS_LIST,
            Self::BrowsersRegister(_) => method::BROWSERS_REGISTER,
            Self::BrowsersUnregister(_) => method::BROWSERS_UNREGISTER,
            Self::ToolsList => method::TOOLS_LIST,
            Self::ToolsInstall(_) => method::TOOLS_INSTALL,
            Self::ToolsRemove(_) => method::TOOLS_REMOVE,
            Self::ToolsUseOwn(_) => method::TOOLS_USE_OWN,
            Self::ToolsCheck(_) => method::TOOLS_CHECK,
            Self::MediaProbe(_) => method::MEDIA_PROBE,
            Self::MediaEnqueue(_) => method::MEDIA_ENQUEUE,
            Self::MediaThumbnail(_) => method::MEDIA_THUMBNAIL,
            Self::MediaPlaylistImport(_) => method::MEDIA_PLAYLIST_IMPORT,
            Self::MediaPlaylistList => method::MEDIA_PLAYLIST_LIST,
            Self::MediaPlaylistItems(_) => method::MEDIA_PLAYLIST_ITEMS,
            Self::MediaPlaylistSelect(_) => method::MEDIA_PLAYLIST_SELECT,
            Self::MediaPlaylistEnqueue(_) => method::MEDIA_PLAYLIST_ENQUEUE,
            Self::MediaPlaylistRefresh(_) => method::MEDIA_PLAYLIST_REFRESH,
            Self::MediaPlaylistDelete(_) => method::MEDIA_PLAYLIST_DELETE,
            Self::BridgeOfferMedia(_) => method::BRIDGE_OFFER_MEDIA,
            Self::MediaOperations(_) => method::MEDIA_OPERATIONS,
            Self::MediaConvert(_) => method::MEDIA_CONVERT,
            Self::MediaJobsList => method::MEDIA_JOBS_LIST,
            Self::MediaJobCancel(_) => method::MEDIA_JOB_CANCEL,
            Self::StatsGet => method::STATS_GET,
            Self::SnapshotsList => method::SNAPSHOTS_LIST,
            Self::SnapshotsRestore(_) => method::SNAPSHOTS_RESTORE,
        }
    }
}

/// The longest text about parameters that are not taken. What is passed on of the decoder's
/// words is made of names of the protocol, so it is short by itself; this holds it to that.
const LONGEST_DECODING_ERROR: usize = 400;

fn typed<T: DeserializeOwned>(params: Value) -> Result<T, ErrorBody> {
    serde_json::from_value(params).map_err(|error| {
        let shown: String = without_what_was_sent(&error.to_string())
            .chars()
            .take(LONGEST_DECODING_ERROR)
            .collect();
        ErrorBody::bad_request(format!("invalid parameters: {shown}"))
    })
}

/// What the decoder says about parameters it does not take, without what the request said.
///
/// The decoder names the value it stumbled over: the text it found where it expected a number,
/// the word that is none of the vocabulary, the field it does not know. A request that is wrong
/// can be wrong by having a secret in the wrong place, and the refusal goes back to a client
/// that may write it to a log. So of such a message the kind of the mistake stays, and what was
/// expected, which is made of names of the protocol; what was sent is not repeated.
fn without_what_was_sent(message: &str) -> String {
    for (said_with_the_value, kind) in [
        ("invalid type: ", "invalid type"),
        ("invalid value: ", "invalid value"),
        ("unknown variant `", "unknown variant"),
        ("unknown field `", "unknown field"),
    ] {
        if let Some(rest) = message.strip_prefix(said_with_the_value) {
            // What was expected stands last, behind whatever the value was.
            return match rest.rfind(", expected ") {
                Some(at) => format!("{kind}{}", &rest[at..]),
                None => kind.to_owned(),
            };
        }
    }
    // A field that is missing or there twice is named by its name in the protocol, and the
    // words of this crate's own checks name fields and limits.
    message.to_owned()
}

/// Decodes parameters and holds them to the limits their type cannot express.
fn checked<T: DeserializeOwned>(
    params: Value,
    validate: fn(&T) -> Result<(), ErrorBody>,
) -> Result<T, ErrorBody> {
    let parsed: T = typed(params)?;
    validate(&parsed)?;
    Ok(parsed)
}

fn topics(params: Value) -> Result<TopicsParams, ErrorBody> {
    let parsed: TopicsParams = typed(params)?;
    if parsed.topics.len() > TopicsParams::MAX_TOPICS {
        return Err(ErrorBody::bad_request("too many topics"));
    }
    Ok(parsed)
}

fn no_parameters(params: Value) -> Result<(), ErrorBody> {
    match params {
        Value::Null => Ok(()),
        Value::Object(fields) if fields.is_empty() => Ok(()),
        _ => Err(ErrorBody::bad_request("this method takes no parameters")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_decoder_says_is_passed_on_without_what_was_sent() {
        for (said, passed_on) in [
            (
                "invalid type: string \"me:secret\", expected struct Credentials",
                "invalid type, expected struct Credentials",
            ),
            (
                "invalid type: string \"a, expected b\", expected u64",
                "invalid type, expected u64",
            ),
            (
                "invalid value: integer `-1`, expected u64",
                "invalid value, expected u64",
            ),
            (
                "unknown variant `secret`, expected one of `low`, `normal`, `high`",
                "unknown variant, expected one of `low`, `normal`, `high`",
            ),
            (
                "unknown field `secret`, expected `user` or `password`",
                "unknown field, expected `user` or `password`",
            ),
            ("unknown field `secret`, there are no fields", "unknown field"),
            ("missing field `url`", "missing field `url`"),
            (
                "invalid length 3, expected a tuple of size 4",
                "invalid length 3, expected a tuple of size 4",
            ),
            (
                "an answer of the kind `rename` takes no user and no password",
                "an answer of the kind `rename` takes no user and no password",
            ),
        ] {
            assert_eq!(without_what_was_sent(said), passed_on);
        }
    }
}
