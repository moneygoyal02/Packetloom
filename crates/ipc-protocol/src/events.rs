use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::downloads::vocabulary;
use crate::{
    AnswerKind, AttentionKind, Category, DownloadSummary, EventEnvelope, InForce, MediaJob, MediaOffered,
    ModeChanged, OnComplete, PROTOCOL_VERSION, Playlist, Queue, Schedule, Settings, StatsSample,
    ToolProgress, ToolsResult, UrlsOffered,
};

/// Event names as they appear on the wire.
pub mod event {
    pub const SETTINGS_CHANGED: &str = "settings.changed";
    pub const DOWNLOAD_ADDED: &str = "download.added";
    pub const DOWNLOAD_UPDATED: &str = "download.updated";
    pub const DOWNLOAD_REMOVED: &str = "download.removed";
    pub const DOWNLOAD_PROGRESS: &str = "download.progress";
    pub const ATTENTION_REQUIRED: &str = "attention.required";
    pub const ENGINE_MODE_CHANGED: &str = "engine.mode_changed";
    pub const ENGINE_DATABASE_MOVED_ASIDE: &str = "engine.database_moved_aside";
    pub const EVENTS_LOST: &str = "events.lost";
    pub const QUEUE_ADDED: &str = "queue.added";
    pub const QUEUE_UPDATED: &str = "queue.updated";
    pub const QUEUE_REMOVED: &str = "queue.removed";
    pub const SCHEDULE_ADDED: &str = "schedule.added";
    pub const SCHEDULE_UPDATED: &str = "schedule.updated";
    pub const SCHEDULE_REMOVED: &str = "schedule.removed";
    pub const SCHEDULE_FIRED: &str = "schedule.fired";
    pub const CATEGORY_ADDED: &str = "category.added";
    pub const CATEGORY_UPDATED: &str = "category.updated";
    pub const CATEGORY_REMOVED: &str = "category.removed";
    // Phase 7, subphase 7D: the links a browser offers, for the window's dialog (D118).
    pub const BROWSER_URLS_OFFERED: &str = "browser.urls_offered";
    // Phase 8, subphase 8A (docs/phase-8-plan.md, section 4.6): the media a browser offers,
    // the tools as they stand, and a playlist as it changes.
    pub const BROWSER_MEDIA_OFFERED: &str = "browser.media_offered";
    pub const TOOLS_PROGRESS: &str = "tools.progress";
    pub const TOOLS_CHANGED: &str = "tools.changed";
    pub const MEDIA_PLAYLIST_UPDATED: &str = "media.playlist.updated";
    // Phase 9, subphase 9A (docs/phase-9-plan.md, section 4.2): a job of the media manager as
    // it changes.
    pub const MEDIA_JOB_UPDATED: &str = "media.job.updated";
    // Phase 10, subphase 10A (docs/phase-10-plan.md, section 4.1): one sample of the resource
    // monitor a second, under the topic `stats`, while a session follows it.
    pub const ENGINE_STATS: &str = "engine.stats";
}

/// A group of events a client can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// A setting changed, the mode among them.
    Settings,
    /// A download was added, changed or removed, or waits for a decision.
    Downloads,
    /// The numbers of the downloads at work. Nothing of it is made while no client asks for it
    /// (docs/api.md, section 1.7).
    Progress,
    /// A queue, a schedule or a category was added, changed or removed, or a schedule fired
    /// (docs/phase-6-plan.md, section 4.7).
    Queues,
    /// What a browser offers the window: links for its dialog (Phase 7, subphase 7D), and
    /// since Phase 8 the media of a page. The shell follows it; a page need not.
    Browser,
    /// The tools of the media manager (Phase 8): a fetch's progress, and the tools as they
    /// stand after a change.
    Tools,
    /// The playlists of the media manager (Phase 8): a playlist as it changes.
    Media,
    /// The jobs of the media manager (Phase 9): a job at every change of its state, and with
    /// its progress at most twice a second. Apart from `media`, so that a page that follows
    /// the playlists is not sent the progress of a transcode.
    Jobs,
    /// The resource monitor (Phase 10, subphase 10A): one sample a second of what the engine's
    /// process costs and what the engine is busy with, made only while a session follows it
    /// (docs/phase-10-plan.md, section 4.1).
    Stats,
}

impl Topic {
    /// Every topic, in the order of the enumeration.
    pub const ALL: &'static [Self] = &[
        Self::Settings,
        Self::Downloads,
        Self::Progress,
        Self::Queues,
        Self::Browser,
        Self::Tools,
        Self::Media,
        Self::Jobs,
        Self::Stats,
    ];

    /// The topic as it appears on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Downloads => "downloads",
            Self::Progress => "progress",
            Self::Queues => "queues",
            Self::Browser => "browser",
            Self::Tools => "tools",
            Self::Media => "media",
            Self::Jobs => "jobs",
            Self::Stats => "stats",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct TopicsParams {
    pub topics: Vec<Topic>,
}

impl TopicsParams {
    /// More entries than there are topics can only be repetition; refuse instead of processing it.
    pub const MAX_TOPICS: usize = 16;
}

/// Every topic the client is subscribed to after the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TopicsResult {
    pub topics: Vec<Topic>,
}

/// The numbers of one download at work, as a compact row:
/// `[id, bytes_done, bytes_per_second, connections]`.
///
/// They are the engine's own counters at the moment of the reading. `bytes_done` counts what
/// has arrived and been handed to the writer, which is ahead of what is on record as being on
/// the disk for sure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProgressRow(pub u64, pub u64, pub u64, pub u32);

impl ProgressRow {
    pub const fn id(&self) -> u64 {
        self.0
    }

    pub const fn bytes_done(&self) -> u64 {
        self.1
    }

    pub const fn bytes_per_second(&self) -> u64 {
        self.2
    }

    pub const fn connections(&self) -> u32 {
        self.3
    }
}

/// What `download.progress` carries: one row for each download whose numbers changed since the
/// message before, all of them in one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ProgressData {
    /// When the numbers were read, in milliseconds since 1970.
    pub t: u64,
    pub rows: Vec<ProgressRow>,
}

/// What `attention.required` carries: a download waits for a decision by the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AttentionRequired {
    /// The download that waits.
    pub id: u64,
    /// What it waits for.
    pub kind: AttentionKind,
    /// What `downloads.resolve` can answer it with.
    pub answers: Vec<AnswerKind>,
}

/// What `engine.database_moved_aside` carries: at its start the engine found its database
/// damaged, moved it aside and began with a new, empty one (docs/database.md, section 8). The
/// records of the downloads that were in it are not in use any more.
///
/// It is sent to a session when it begins to follow `downloads`, in a run of the engine that
/// began that way: at the start itself nobody is there to be told. `engine.info` says the same
/// for as long as that engine runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DatabaseMovedAside {
    /// Where the damaged database is now: a path on this computer, in the folder it was in.
    pub path: String,
}

/// What `events.lost` carries: the engine dropped events that were meant for this session,
/// because the session did not read as fast as they came and its queue was full
/// (docs/api.md, section 1.7).
///
/// The event stands in the place of what was dropped: every event before it was delivered,
/// `count` events after those were not, and what follows it happened later. What the session
/// shows of the downloads, of the settings or of the numbers may be out of date from that
/// place on, so it reads again what it shows.
///
/// It is sent under no topic: a session that lost events is told, whatever it follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct EventsLost {
    /// How many events were dropped, of whatever topic.
    pub count: u64,
}

vocabulary! {
    /// What of a schedule fired (`schedule.fired`).
    pub enum FiredWhat {
        /// Its start: its queues run, and what the start holds is in force.
        Start => "start",
        /// Its stop: its queues are idle, and what the start held is let go of.
        Stop => "stop",
        /// Its window ended with nothing left for its queues to do; what the schedule does then
        /// happens now.
        Completed => "completed",
    }
}

/// What `schedule.fired` carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct ScheduleFired {
    pub id: u64,
    pub what: FiredWhat,
    /// What holds in force from here on, where a schedule holds something; left out where the
    /// settings alone hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_force: Option<InForce>,
    /// What the schedule does now that its window has ended with nothing left: said with
    /// `completed`, and left out of the other two. `quit_app` is the shell's to do: it quits
    /// as `--quit` quits with nothing at work, and asks nobody (docs/api.md, section 1.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_complete: Option<OnComplete>,
}

/// Events the engine can emit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    SettingsChanged(Settings),
    /// A download was put on record.
    DownloadAdded(DownloadSummary),
    /// The state of a download changed, or something else of its row.
    DownloadUpdated(DownloadSummary),
    /// The record of a download is gone. The row is what it was.
    DownloadRemoved(DownloadSummary),
    DownloadProgress(ProgressData),
    AttentionRequired(AttentionRequired),
    ModeChanged(ModeChanged),
    /// The database of the run before was damaged and has been moved aside.
    DatabaseMovedAside(DatabaseMovedAside),
    /// Events for this session were dropped.
    EventsLost(EventsLost),
    QueueAdded(Queue),
    QueueUpdated(Queue),
    /// The queue is gone. What it carries is the queue as it was.
    QueueRemoved(Queue),
    ScheduleAdded(Schedule),
    ScheduleUpdated(Schedule),
    ScheduleRemoved(Schedule),
    ScheduleFired(ScheduleFired),
    CategoryAdded(Category),
    CategoryUpdated(Category),
    CategoryRemoved(Category),
    /// A browser offers links for the window's dialog (Phase 7, subphase 7D; D118).
    UrlsOffered(UrlsOffered),
    /// A browser offers the media of a page for the window's Media dialog (Phase 8).
    MediaOffered(MediaOffered),
    /// A fetch of a tool came further.
    ToolsProgress(ToolProgress),
    /// The tools changed: one was fetched, removed or named.
    ToolsChanged(ToolsResult),
    /// A playlist was imported, selected, queued, refreshed or removed. For a removal the
    /// playlist is as it was.
    PlaylistUpdated(Playlist),
    /// A job of the media manager changed its state, or came further (Phase 9).
    JobUpdated(MediaJob),
    /// One sample of the resource monitor (Phase 10, subphase 10A).
    Stats(StatsSample),
}

impl Event {
    pub const fn name(&self) -> &'static str {
        match self {
            Self::SettingsChanged(_) => event::SETTINGS_CHANGED,
            Self::DownloadAdded(_) => event::DOWNLOAD_ADDED,
            Self::DownloadUpdated(_) => event::DOWNLOAD_UPDATED,
            Self::DownloadRemoved(_) => event::DOWNLOAD_REMOVED,
            Self::DownloadProgress(_) => event::DOWNLOAD_PROGRESS,
            Self::AttentionRequired(_) => event::ATTENTION_REQUIRED,
            Self::ModeChanged(_) => event::ENGINE_MODE_CHANGED,
            Self::DatabaseMovedAside(_) => event::ENGINE_DATABASE_MOVED_ASIDE,
            Self::EventsLost(_) => event::EVENTS_LOST,
            Self::QueueAdded(_) => event::QUEUE_ADDED,
            Self::QueueUpdated(_) => event::QUEUE_UPDATED,
            Self::QueueRemoved(_) => event::QUEUE_REMOVED,
            Self::ScheduleAdded(_) => event::SCHEDULE_ADDED,
            Self::ScheduleUpdated(_) => event::SCHEDULE_UPDATED,
            Self::ScheduleRemoved(_) => event::SCHEDULE_REMOVED,
            Self::ScheduleFired(_) => event::SCHEDULE_FIRED,
            Self::CategoryAdded(_) => event::CATEGORY_ADDED,
            Self::CategoryUpdated(_) => event::CATEGORY_UPDATED,
            Self::CategoryRemoved(_) => event::CATEGORY_REMOVED,
            Self::UrlsOffered(_) => event::BROWSER_URLS_OFFERED,
            Self::MediaOffered(_) => event::BROWSER_MEDIA_OFFERED,
            Self::ToolsProgress(_) => event::TOOLS_PROGRESS,
            Self::ToolsChanged(_) => event::TOOLS_CHANGED,
            Self::PlaylistUpdated(_) => event::MEDIA_PLAYLIST_UPDATED,
            Self::JobUpdated(_) => event::MEDIA_JOB_UPDATED,
            Self::Stats(_) => event::ENGINE_STATS,
        }
    }

    /// The topic a session follows to be sent the event. `None` for the one event that is
    /// sent under no topic, to the session it concerns and to nobody else.
    pub const fn topic(&self) -> Option<Topic> {
        match self {
            Self::SettingsChanged(_) | Self::ModeChanged(_) => Some(Topic::Settings),
            Self::DownloadAdded(_)
            | Self::DownloadUpdated(_)
            | Self::DownloadRemoved(_)
            | Self::AttentionRequired(_)
            // What is gone with a database that was moved aside is the list of the downloads.
            | Self::DatabaseMovedAside(_) => Some(Topic::Downloads),
            Self::DownloadProgress(_) => Some(Topic::Progress),
            Self::EventsLost(_) => None,
            Self::QueueAdded(_)
            | Self::QueueUpdated(_)
            | Self::QueueRemoved(_)
            | Self::ScheduleAdded(_)
            | Self::ScheduleUpdated(_)
            | Self::ScheduleRemoved(_)
            | Self::ScheduleFired(_)
            | Self::CategoryAdded(_)
            | Self::CategoryUpdated(_)
            | Self::CategoryRemoved(_) => Some(Topic::Queues),
            Self::UrlsOffered(_) | Self::MediaOffered(_) => Some(Topic::Browser),
            Self::ToolsProgress(_) | Self::ToolsChanged(_) => Some(Topic::Tools),
            Self::PlaylistUpdated(_) => Some(Topic::Media),
            Self::JobUpdated(_) => Some(Topic::Jobs),
            Self::Stats(_) => Some(Topic::Stats),
        }
    }

    pub fn to_envelope(&self) -> EventEnvelope {
        let data = match self {
            Self::SettingsChanged(settings) => serde_json::to_value(settings),
            Self::DownloadAdded(download)
            | Self::DownloadUpdated(download)
            | Self::DownloadRemoved(download) => serde_json::to_value(download),
            Self::DownloadProgress(progress) => serde_json::to_value(progress),
            Self::AttentionRequired(attention) => serde_json::to_value(attention),
            Self::ModeChanged(mode) => serde_json::to_value(mode),
            Self::DatabaseMovedAside(moved) => serde_json::to_value(moved),
            Self::EventsLost(lost) => serde_json::to_value(lost),
            Self::QueueAdded(queue) | Self::QueueUpdated(queue) | Self::QueueRemoved(queue) => {
                serde_json::to_value(queue)
            }
            Self::ScheduleAdded(schedule)
            | Self::ScheduleUpdated(schedule)
            | Self::ScheduleRemoved(schedule) => serde_json::to_value(schedule),
            Self::ScheduleFired(fired) => serde_json::to_value(fired),
            Self::CategoryAdded(category)
            | Self::CategoryUpdated(category)
            | Self::CategoryRemoved(category) => serde_json::to_value(category),
            Self::UrlsOffered(offered) => serde_json::to_value(offered),
            Self::MediaOffered(offered) => serde_json::to_value(offered),
            Self::ToolsProgress(progress) => serde_json::to_value(progress),
            Self::ToolsChanged(tools) => serde_json::to_value(tools),
            Self::PlaylistUpdated(playlist) => serde_json::to_value(playlist),
            Self::JobUpdated(job) => serde_json::to_value(job),
            Self::Stats(sample) => serde_json::to_value(sample),
        };
        EventEnvelope {
            v: PROTOCOL_VERSION,
            event: self.name().to_owned(),
            // The payload types contain only texts, whole numbers and words of the vocabulary,
            // so encoding cannot fail; a null payload is still preferable to a panic if that
            // ever changes.
            data: data.unwrap_or(Value::Null),
        }
    }
}

/// The event table, used to generate the TypeScript declarations.
pub struct EventSpec {
    pub name: &'static str,
    /// Name of the payload type.
    pub payload: &'static str,
    /// The topic the event is sent under. `None`: under none, and to the session it concerns.
    pub topic: Option<Topic>,
}

pub const EVENTS: &[EventSpec] = &[
    EventSpec {
        name: event::SETTINGS_CHANGED,
        payload: "Settings",
        topic: Some(Topic::Settings),
    },
    EventSpec {
        name: event::DOWNLOAD_ADDED,
        payload: "DownloadSummary",
        topic: Some(Topic::Downloads),
    },
    EventSpec {
        name: event::DOWNLOAD_UPDATED,
        payload: "DownloadSummary",
        topic: Some(Topic::Downloads),
    },
    EventSpec {
        name: event::DOWNLOAD_REMOVED,
        payload: "DownloadSummary",
        topic: Some(Topic::Downloads),
    },
    EventSpec {
        name: event::DOWNLOAD_PROGRESS,
        payload: "ProgressData",
        topic: Some(Topic::Progress),
    },
    EventSpec {
        name: event::ATTENTION_REQUIRED,
        payload: "AttentionRequired",
        topic: Some(Topic::Downloads),
    },
    EventSpec {
        name: event::ENGINE_MODE_CHANGED,
        payload: "ModeChanged",
        topic: Some(Topic::Settings),
    },
    EventSpec {
        name: event::ENGINE_DATABASE_MOVED_ASIDE,
        payload: "DatabaseMovedAside",
        topic: Some(Topic::Downloads),
    },
    EventSpec {
        name: event::EVENTS_LOST,
        payload: "EventsLost",
        topic: None,
    },
    EventSpec {
        name: event::QUEUE_ADDED,
        payload: "Queue",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::QUEUE_UPDATED,
        payload: "Queue",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::QUEUE_REMOVED,
        payload: "Queue",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::SCHEDULE_ADDED,
        payload: "Schedule",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::SCHEDULE_UPDATED,
        payload: "Schedule",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::SCHEDULE_REMOVED,
        payload: "Schedule",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::SCHEDULE_FIRED,
        payload: "ScheduleFired",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::CATEGORY_ADDED,
        payload: "Category",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::CATEGORY_UPDATED,
        payload: "Category",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::CATEGORY_REMOVED,
        payload: "Category",
        topic: Some(Topic::Queues),
    },
    EventSpec {
        name: event::BROWSER_URLS_OFFERED,
        payload: "UrlsOffered",
        topic: Some(Topic::Browser),
    },
    // Phase 8, subphase 8A (docs/phase-8-plan.md, section 4.6).
    EventSpec {
        name: event::BROWSER_MEDIA_OFFERED,
        payload: "MediaOffered",
        topic: Some(Topic::Browser),
    },
    EventSpec {
        name: event::TOOLS_PROGRESS,
        payload: "ToolProgress",
        topic: Some(Topic::Tools),
    },
    EventSpec {
        name: event::TOOLS_CHANGED,
        payload: "ToolsResult",
        topic: Some(Topic::Tools),
    },
    EventSpec {
        name: event::MEDIA_PLAYLIST_UPDATED,
        payload: "Playlist",
        topic: Some(Topic::Media),
    },
    // Phase 9, subphase 9A (docs/phase-9-plan.md, section 4.2).
    EventSpec {
        name: event::MEDIA_JOB_UPDATED,
        payload: "MediaJob",
        topic: Some(Topic::Jobs),
    },
    // Phase 10, subphase 10A (docs/phase-10-plan.md, section 4.1).
    EventSpec {
        name: event::ENGINE_STATS,
        payload: "StatsSample",
        topic: Some(Topic::Stats),
    },
];
