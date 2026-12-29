import {
  EVENT_TOPICS,
  LIMITS,
  type AddBatchParams,
  type AddBatchResult,
  type AddOptions,
  type BatchItem,
  type BrowserName,
  type BrowserRules,
  type BrowsersResult,
  type Category,
  type ChecksumText,
  type CreateCategoryParams,
  type CreateQueueParams,
  type CreateScheduleParams,
  type Credentials,
  type DeleteQueueParams,
  type DownloadCounts,
  type DownloadDetail,
  type DownloadState,
  type DownloadSummary,
  type EngineInfo,
  type ErrorBody,
  type ErrorCode,
  type EventMap,
  type EventName,
  type IdsResult,
  type JobKind,
  type ListParams,
  type ListResult,
  type MediaConvertParams,
  type MediaEnqueueParams,
  type MediaJob,
  type MediaJobBrief,
  type MediaOffered,
  type MediaOperations,
  type MediaProbeResult,
  type MethodMap,
  type MethodName,
  type Playlist,
  type PlaylistItem,
  type ProbeResult,
  type ProgressRow,
  type ProxyChange,
  type ProxyChoice,
  type Queue,
  type QueueCounts,
  type Recurrence,
  type ReorderQueueParams,
  type Schedule,
  type ScheduleFired,
  type Settings,
  type SnapshotEntry,
  type SettingsPatch,
  type StatsSample,
  type Thumbnail,
  type Tool,
  type ToolCheck,
  type ToolSource,
  type ToolState,
  type ToolsResult,
  type Topic,
  type UpdateCategoryParams,
  type UpdateParams,
  type UpdateQueueParams,
  type UpdateScheduleParams,
  type UrlsOffered,
  type Weekday,
} from "@dlm/protocol";

import type { Transport } from "../bridge/transport";

interface PlannedFailure {
  method: string;
  code: ErrorCode;
  message: string;
}

/** A request the engine refuses, with the code it refuses it with. */
class Refusal extends Error {
  readonly code: ErrorCode;
  /** The download the refusal points to, where it points to one. */
  readonly download: number | undefined;

  constructor(code: ErrorCode, message: string, download?: number) {
    super(message);
    this.code = code;
    this.download = download;
  }

  /** The refusal as an answer carries it. */
  body(): ErrorBody {
    return {
      code: this.code,
      message: this.message,
      retryable: false,
      ...(this.download === undefined ? {} : { download: this.download }),
    };
  }
}

/** Whether a folder is named by an absolute path, of this system or of another. */
function isAbsolute(folder: string): boolean {
  return /^(?:[A-Za-z]:[\\/]|[\\/])/u.test(folder);
}

/**
 * What the fake answers each method with. The parameters and the result of a method are the
 * generated ones, so the type checker holds every answer to the protocol: a method whose
 * declaration changes no longer fits here until this file follows.
 */
type Answers = { [M in MethodName]?: (params: MethodMap[M]["params"]) => MethodMap[M]["result"] };

/**
 * The words of Phase 6 (docs/phase-6-plan.md, section 4.7): the queues, the limits, the
 * schedules, the categories, and the checksum file a dialog has the engine fetch. The engine
 * knew them since subphase 6A and served them subphase by subphase, each with its capability;
 * until then it answered each with `unsupported`, and so did this fake, so that a page built
 * against the words found the engine honest. The subphase that served a word took it out of
 * this list and answered it below: the queues since 6B, the limits since 6C, the schedules
 * since 6D, the categories since 6E, and the checksum file since 6G, with which the list was
 * empty. It stays, with `notServed`, for a test of a page on an engine of an earlier build.
 *
 * The words of Phase 8 (docs/phase-8-plan.md, section 4.6) filled it again since subphase 8A:
 * the tools, served since 8C, the probe and the thumbnails since 8D, the transfers since 8E,
 * and the playlists of the media manager since 8F, with which the list was empty again; the
 * media a browser offers is the bridge's word, which no page asks.
 *
 * The words of Phase 9 (docs/phase-9-plan.md, section 4.2) fill it since subphase 9A: the jobs
 * of the media manager, served from 9B (the list and the cancel, with the merge of a pair) and
 * 9C (the operations and the conversion). Each was taken out as its subphase served it: the
 * list and the cancel since 9B, the operations and the conversion since 9C, with which the
 * list is empty again.
 */
const NOT_SERVED_YET: readonly MethodName[] = [];

/** What the tool lists of a playlist when it is imported (Phase 8, subphase 8F). */
export interface PlaylistListing {
  readonly title?: string;
  readonly creator?: string;
  readonly entries: readonly {
    readonly url: string;
    readonly title?: string;
    readonly duration?: number;
  }[];
}

/** A playlist as the fake keeps it: its row without the counts, and its items. */
interface PlaylistKept {
  row: Omit<Playlist, "count" | "selected" | "completed" | "failed" | "queued">;
  items: PlaylistItem[];
}

/**
 * The rules of the browser as the engine writes them on the wire: what holds its default is
 * left out (an empty list, a switch that is off), whatever the declaration says of it.
 */
function rulesOnTheWire(rules: BrowserRules): BrowserRules {
  const wire: Partial<BrowserRules> = { ...rules };
  if (rules.file_types.length === 0) delete wire.file_types;
  if (rules.excluded_sites.length === 0) delete wire.excluded_sites;
  if (!rules.private_windows) delete wire.private_windows;
  if (!rules.local_network) delete wire.local_network;
  return wire as BrowserRules;
}

/** The rules with what the wire leaves out put back. */
function rulesOf(rules: Partial<BrowserRules>): BrowserRules {
  return {
    file_types: rules.file_types ?? [],
    excluded_sites: rules.excluded_sites ?? [],
    private_windows: rules.private_windows === true,
    local_network: rules.local_network === true,
    ...(rules.min_size === undefined ? {} : { min_size: rules.min_size }),
  };
}

/** The four browsers the engine registers its bridge with, in the order it lists them. */
const THE_FOUR: readonly BrowserName[] = ["chrome", "edge", "brave", "firefox"];

/** A limit on bytes a second, as the engine holds it to its range. */
function checkLimit(field: string, value: number): void {
  if (!Number.isInteger(value) || value < 8192 || value > 1099511627776) {
    throw new Refusal(
      "bad_request",
      `${field} must be between 8192 and 1099511627776 bytes a second`,
    );
  }
}

/**
 * The six categories that come with the program, as the engine puts them on record at a start
 * (Phase 6, subphase 6E; docs/phase-6-plan.md, section 4.6): none with a folder, a rule or a
 * policy.
 */
export const BUILT_IN_CATEGORIES: readonly Category[] = [
  [
    "Documents",
    "pdf doc docx odt rtf txt xls xlsx ods ppt pptx odp epub md csv",
    "application/pdf text/",
  ],
  ["Video", "mp4 mkv webm avi mov wmv flv m4v mpg mpeg ts", "video/"],
  ["Audio", "mp3 m4a aac flac wav ogg opus wma aiff", "audio/"],
  ["Images", "jpg jpeg png gif webp bmp tiff tif svg heic avif", "image/"],
  [
    "Archives",
    "zip rar 7z tar gz bz2 xz zst iso",
    "application/zip application/x-7z-compressed application/gzip",
  ],
  [
    "Programs",
    "exe msi msix appx dmg pkg deb rpm apk jar",
    "application/x-msdownload application/vnd.microsoft.portable-executable",
  ],
].map(([name, extensions, kinds], index) => ({
  id: index + 1,
  name: name ?? "",
  extensions: (extensions ?? "").split(" "),
  mime_prefixes: (kinds ?? "").split(" "),
  is_builtin: true,
  sort_order: index + 1,
}));

/** The ending of the name of a file, in lowercase and without the dot, or none. */
function endingOf(name: string): string | undefined {
  const dot = name.lastIndexOf(".");
  if (dot <= 0 || dot === name.length - 1) {
    return undefined;
  }
  return name.slice(dot + 1).toLowerCase();
}

/** Answers to one method that are held back until a test lets them go. */
export interface HeldAnswers {
  /** How many answers wait. */
  waiting(): number;
  /** Lets the oldest answers go, in the order they were asked for: all of them, or so many. */
  release(count?: number): void;
  /** Lets go of everything that waits, and holds nothing back from here on. */
  end(): void;
}

// The tests name no remote address as it is written (`cargo xtask check-architecture`): an
// address is put together from its parts.
const SCHEME = "https";

/** Why one download of a request for many was left alone, as the engine says it. */
function refusalOf(code: ErrorCode, message: string): IdsResult["refused"][number]["error"] {
  return { code, message, retryable: false };
}

const WEEKDAYS: readonly Weekday[] = [
  "sunday",
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
];

/**
 * The moment a time of a schedule names, by the clock of the machine the test runs on: a
 * `YYYY-MM-DDTHH:MM` as it stands, and an `HH:MM` on `day` (today where none is given). The
 * fake takes the clock as the test's platform has it, and knows nothing of the days the clock
 * changes: the engine's own evaluation is tested in the engine.
 */
function clockOf(time: string, day = new Date()): number {
  if (time.length === 16) {
    return new Date(time).getTime();
  }
  const [hours, minutes] = time.split(":").map(Number);
  const moment = new Date(day);
  moment.setHours(hours ?? 0, minutes ?? 0, 0, 0);
  return moment.getTime();
}

/** The next moment at or after `from` a recurrence has an occurrence of `time`, or none. */
function nextOccurrence(time: string, recurrence: Recurrence, from: number): number | undefined {
  if (recurrence.kind === "once") {
    const moment = clockOf(time);
    return moment >= from ? moment : undefined;
  }
  for (let ahead = 0; ahead <= 8; ahead += 1) {
    const day = new Date(from);
    day.setDate(day.getDate() + ahead);
    const weekday = WEEKDAYS[day.getDay()];
    if (
      recurrence.kind === "weekly" &&
      (weekday === undefined || !recurrence.days.includes(weekday))
    ) {
      continue;
    }
    const moment = clockOf(time, day);
    if (moment >= from) {
      return moment;
    }
  }
  return undefined;
}

/** A schedule with the next moments of its start and its stop, as `schedules.list` says it. */
function withNextMoments(schedule: Schedule): Schedule {
  const rest: Schedule = { ...schedule };
  delete rest.next_start;
  delete rest.next_stop;
  if (!schedule.enabled) {
    return rest;
  }
  const nextStart = nextOccurrence(schedule.start, schedule.recurrence, Date.now());
  const nextStop =
    schedule.stop === undefined || nextStart === undefined
      ? undefined
      : nextOccurrence(schedule.stop, schedule.recurrence, nextStart + 60_000);
  return {
    ...rest,
    ...(nextStart === undefined ? {} : { next_start: nextStart }),
    ...(nextStop === undefined ? {} : { next_stop: nextStop }),
  };
}

/** Every state of the vocabulary, for a test that wants a download in each. */
export const EVERY_STATE: readonly DownloadState[] = [
  "queued",
  "connecting",
  "downloading",
  "waiting_retry",
  "needs_attention",
  "paused",
  "stopped",
  "verifying",
  "processing",
  "completed",
  "failed",
];

/** The states in which the engine is at work on a download. */
const AT_WORK: readonly DownloadState[] = [
  "connecting",
  "downloading",
  "waiting_retry",
  "verifying",
];

/** What a download that waits for the user can wait for and be started all the same. */
const TRY_AGAIN_ANSWERS = ["url_expired", "disk_full", "proxy_setting"];

type Verb = "start" | "pause" | "resume" | "stop";

/**
 * What a command does to a download in a state, by the table of docs/api.md, section 1.9: the
 * state it leads to, nothing where the download is there already, or a refusal.
 */
function stepOf(verb: Verb, row: DownloadSummary): DownloadState | "nothing" | "refused" {
  const { state } = row;
  if (AT_WORK.includes(state)) {
    return verb === "pause" ? "paused" : verb === "stop" ? "stopped" : "nothing";
  }
  if (state === "queued") {
    return verb === "pause" ? "paused" : verb === "stop" ? "stopped" : "nothing";
  }
  switch (verb) {
    case "start":
      if (state === "paused" || state === "stopped" || state === "failed") {
        return "queued";
      }
      return state === "needs_attention" && TRY_AGAIN_ANSWERS.includes(row.attention ?? "")
        ? "queued"
        : "refused";
    case "resume":
      return state === "paused" ? "queued" : "refused";
    case "pause":
      return state === "paused" ? "nothing" : "refused";
    case "stop":
      return state === "stopped" ? "nothing" : state === "paused" ? "stopped" : "refused";
  }
}

/** Why nothing is done to a download that rests in a state, in the engine's words. */
function restsIn(state: DownloadState): string {
  switch (state) {
    case "completed":
      return "is complete";
    case "failed":
      return "has failed";
    case "stopped":
      return "is stopped";
    case "paused":
      return "is paused";
    case "needs_attention":
      return "waits for an answer";
    default:
      return "is not at rest";
  }
}

/**
 * A stand-in for the engine that follows the same protocol rules: the handshake comes first,
 * events go only to a client that follows their topic, a list is a window of what matches in
 * the order that was asked for, the counts are those of the record, and a command does to a
 * download what the table of the protocol says. Used by the tests of the interface in place of
 * the desktop shell; it is the one place where those tests say what an engine does.
 */
/** One sample of the resource monitor as the fake engine says it, with what a test sets over it. */
export function statsSample(over: Partial<StatsSample> = {}): StatsSample {
  return {
    at: 1_798_000_000_000,
    processor_ms: 1_234,
    logical_processors: 16,
    private_bytes: 9_000_000,
    private_peak_bytes: 11_000_000,
    system_memory_bytes: 34_000_000_000,
    system_memory_free_bytes: 20_000_000_000,
    read_bytes: 5_000,
    written_bytes: 4_000,
    network_bytes_per_second: 2_048,
    pool_blocks_in_use: 2,
    pool_blocks_most: 5,
    pool_blocks_capacity: 16,
    pool_bytes_in_use: 2_097_152,
    pool_bytes_capacity: 16_777_216,
    connections: 3,
    downloads_active: 1,
    downloads_waiting: 2,
    jobs_active: 0,
    worker_threads: 4,
    tasks_alive: 7,
    gpu: "unavailable",
    ...over,
  };
}

export class FakeEngine implements Transport {
  /** The settings of an engine that was told nothing: those of the window, and those of its downloads. */
  settings: Settings = {
    general: { theme: "system", close_button: "tray" },
    engine: {
      mode: "balanced",
      proxy: { kind: "system" },
      changed_source: "start_over",
      history: { days: 30, entries: 10000 },
      snapshots: true,
      background: false,
    },
    // As the engine sends it: on, with rules that hold their defaults and are left out.
    browser: { enabled: true, rules: rulesOnTheWire(rulesOf({})) },
    // Not acknowledged, the first runtime found, the best file (Phase 8, subphase 8C).
    media: { js_runtime: "auto", playlist_policy: "best_file" },
  };
  /**
   * The tools of the media manager as the engine finds them (Phase 8, subphase 8C): for each,
   * where a copy is, or nothing. A test puts a copy here before the page asks; a fetch puts
   * the pinned release, or the one named, into the tools folder.
   */
  readonly toolsFound = new Map<Tool, Omit<ToolState, "tool" | "pin">>();
  /** The pinned releases, as the engine names them. */
  readonly pins: Record<Tool, ToolState["pin"]> = {
    yt_dlp: { version: "2026.12.12", size: 23_676_803, fetchable: true },
    js_runtime: { version: "2.9.10", size: 44_231_544, fetchable: true },
    ffmpeg: { version: "9.1", size: 82_792_900, fetchable: false },
    ffprobe: { version: "9.1", size: 82_792_900, fetchable: false },
  };
  /** What each project's release page names as the latest, for `tools.check`. */
  readonly latestReleases = new Map<Tool, string>([
    ["yt_dlp", "2026.12.12"],
    ["js_runtime", "2.9.10"],
  ]);
  /** Paths of the user's own copies that do not answer `--version`, which `tools.use_own` refuses. */
  readonly toolsNotAnswering = new Set<string>();
  /**
   * What the tool says of each address a probe asks about (Phase 8, subphase 8D), or the
   * refusal the probe ends in. An address that is not here is one the tool does not know, which
   * it fails on as the engine words it.
   */
  readonly mediaSources = new Map<string, MediaProbeResult | Refusal>();
  /** Every item queued through `media.enqueue`, with what was asked for it (subphase 8E). */
  readonly enqueued: MediaEnqueueParams[] = [];
  /** The thumbnails of the downloads on record, by number: what `media.thumbnail` answers. */
  readonly thumbnails = new Map<number, Thumbnail>();
  /** What `media.operations` answers for a download (Phase 9, subphase 9C): put here by a
   * test; a download without an entry is offered nothing. */
  readonly operations = new Map<number, MediaOperations>();
  /** The jobs of the media manager, by their number, in the order made. */
  readonly jobs = new Map<number, MediaJob>();
  private nextJob = 1;
  /** What `media.convert` was asked, in order. */
  readonly converted: MediaConvertParams[] = [];
  /** Every address `media.probe` was asked about, in order. */
  readonly probed: string[] = [];
  /**
   * What the tool lists of each playlist address an import asks about (subphase 8F). An
   * address that is not here is one the tool does not know.
   */
  readonly playlistSources = new Map<string, PlaylistListing>();
  /** The playlists on record, by number. */
  readonly playlists = new Map<number, PlaylistKept>();
  /** Every playlist whose line was asked for, in order. */
  readonly linesAsked: number[] = [];
  private nextPlaylist = 1;
  /** Where the engine keeps fetched tools. */
  readonly toolsFolder = "/data/tools";
  toolsFolderBytes = 0;
  /**
   * The browsers of the machine as the engine finds them (Phase 7, subphase 7F): which are
   * there, which the bridge of this program is registered with, and which another copy's is,
   * with the path that copy wrote.
   */
  readonly browsersThere = new Set<BrowserName>(["edge", "firefox"]);
  readonly browsersRegistered = new Set<BrowserName>();
  readonly browsersOfAnother = new Map<BrowserName, string>();
  /**
   * As the engine on Windows: Brave reads Google Chrome's key, so a registration with either is
   * the registration of both, kept here under Chrome (docs/roadmap.md, D129).
   */
  braveReadsChrome = false;
  /** The bridge the engine registers, and whether it is there; `null`: an engine with none. */
  bridge: string | null = "C:\\Programs\\Packetloom\\packetloom-bridge.exe";
  bridgeFound = true;
  extensions: string | null = "C:\\Programs\\Packetloom\\extensions";
  /**
   * What the engine says about itself: as an engine that runs downloads says it. A test that wants
   * an engine that says less, or more, puts another value here before the interface asks.
   */
  info: EngineInfo = {
    engine_version: "9.9.9",
    protocol: 1,
    capabilities: [
      "settings",
      "downloads",
      "queues",
      "limits",
      "scheduler",
      "categories",
      "browser",
      // Phase 8, subphase 8B: a capture goes with the browser's session; 8C: the tools; 8D:
      // the media manager's probe and thumbnails. Phase 9, subphase 9B: the jobs of the media
      // manager.
      "session",
      "tools",
      "media",
      "jobs",
      // Phase 11, subphase 11D: the copies of the database, listed and put back.
      "snapshots",
    ],
    schema_version: 1,
    paths: {
      data_dir: "/data",
      logs_dir: "/logs",
      cache_dir: "/cache",
      database_file: "/data/dlm.sqlite3",
    },
    mode: "balanced",
    credentials_kept: true,
  };
  /** The user and the password of the proxy, as the engine holds them: never in an answer. */
  proxyCredentials: Credentials | null = null;
  /** Every request received, in order. */
  readonly requests: { method: string; params: unknown }[] = [];
  /** The name of every event that was sent to the client, in order. */
  readonly sent: EventName[] = [];
  /** When true, requests fail before reaching the engine, as if the shell were gone. */
  unreachable = false;
  /**
   * While true, a download at work that is told to pause or to stop, or is removed, goes on
   * as it is until the test lets it come to rest (`comeToRest`): the engine answers such a
   * command at once, and the download hands its bytes to the disk first.
   */
  restsLater = false;
  /** The completed downloads whose files a removal deleted, by their numbers, in that order. */
  readonly deletedFiles: number[] = [];
  /**
   * Completed downloads whose file is no longer the one the download left. A removal that is to
   * delete the file is refused for them, and they stay on record.
   */
  readonly filesOfOthers = new Set<number>();
  /** Addresses the engine does not take, each with the code and the words it refuses them with. */
  readonly notTaken = new Map<string, { code: ErrorCode; message: string }>();
  /** Folders that are not there. A download that names one is refused, and so is the setting. */
  readonly foldersNotThere = new Set<string>();
  /**
   * The methods this engine knows and does not serve, refused as `unsupported` with no
   * capability listed for them: none since subphase 6G, and whatever a test adds, for a page
   * on an engine of an earlier build.
   */
  readonly notServed = new Set<MethodName>(NOT_SERVED_YET);
  /** What each download was given beside its address, by its number: the options of its request. */
  readonly optionsGiven = new Map<number, AddOptions>();
  /** The user and the password a download was given, by its number. No answer carries them. */
  readonly credentialsGiven = new Map<number, Credentials>();
  /** What the servers say of their files, by address, or the refusal a question ends in. */
  private readonly servers = new Map<string, Partial<ProbeResult> | Refusal>();
  /**
   * The checksum files the servers have, by address: the text each answers when the engine
   * fetches it for the dialog (Phase 6, subphase 6G). An address that is not here is a file
   * that does not exist, as the engine says of a 404.
   */
  private readonly checksumFiles = new Map<string, string>();

  private handshakeDone = false;
  private planned: PlannedFailure | null = null;
  private deliver: ((event: unknown) => void) | null = null;
  private readonly topics = new Set<Topic>();
  /** The downloads on record, by number. */
  private readonly rows = new Map<number, DownloadSummary>();
  private nextDownload = 1;
  /**
   * The queues on record, by number, without their counts, which are counted when they are
   * asked for (Phase 6, subphase 6B). The default queue is there from the start.
   */
  private readonly queues = new Map<number, Omit<Queue, "counts">>([
    [
      1,
      {
        id: 1,
        name: "Downloads",
        priority: "normal",
        max_active: 5,
        enabled: true,
        running: true,
        is_default: true,
      },
    ],
  ]);
  private nextQueue = 2;
  /**
   * The schedules on record, by number (Phase 6, subphase 6D). The fake keeps them and says
   * when each fires next, by the clock of the machine the test runs on; it fires nothing of
   * its own, having no timer: a test that wants a firing says it with `fireSchedule`.
   */
  private readonly schedules = new Map<number, Schedule>();
  private nextSchedule = 1;
  /**
   * The categories on record, by number (Phase 6, subphase 6E): the six that come with the
   * program from the start, and the user's own. A download is sorted into one when it is added,
   * by the ending of the name it will have; its category's folder is its folder where its request
   * names none.
   */
  private readonly categories = new Map<number, Category>(
    BUILT_IN_CATEGORIES.map((category) => [category.id, { ...category }]),
  );
  private nextCategory = BUILT_IN_CATEGORIES.length + 1;
  /** The first free place of each queue, by the number of the queue: behind its last row. */
  private readonly places = new Map<number, number>();
  /**
   * The copies of the database (Phase 11, subphase 11D), as `snapshots.list` says them: the
   * newest first, those of the database in use before those of a database moved aside. A test
   * puts its own here before the page asks.
   */
  snapshots: SnapshotEntry[] = [
    {
      name: "snapshot-1796644800.sqlite3",
      made_at: 1_796_644_800_000,
      bytes: 65_536,
      of_the_database_moved_aside: false,
    },
    {
      name: "snapshot-1796558400.sqlite3",
      made_at: 1_796_558_400_000,
      bytes: 61_440,
      of_the_database_moved_aside: false,
    },
  ];
  /** The copy that is to be put in the database's place at the next start, where one was asked for. */
  restoreAsked: SnapshotEntry | null = null;
  private readonly held = new Map<MethodName, (() => void)[]>();
  /** While true, what happens to the record is told to nobody. */
  private quiet = false;
  /** What each download becomes that was told to come to rest and has not yet: a state, or gone. */
  private readonly resting = new Map<number, { state: DownloadState } | { deleteFile: boolean }>();

  readonly answers: Answers = {
    "engine.hello": () => {
      if (this.handshakeDone) {
        throw new Refusal("bad_request", "the handshake has already been completed");
      }
      this.handshakeDone = true;
      return {
        protocol: 1,
        engine_version: this.info.engine_version,
        role: "ui",
        capabilities: this.info.capabilities,
      };
    },
    "engine.info": () => this.info,
    "settings.get": () => this.settings,
    "settings.set": (patch) => this.changeSettings(patch),
    "downloads.probe": ({ url }) => this.probe(url),
    "downloads.fetch_checksum": ({ url }) => this.fetchChecksumFile(url),
    "downloads.add": ({ url, options }) => {
      const [item] = this.addAll([url], options ?? {}, false);
      if (item?.outcome === "added") {
        return item.download;
      }
      throw item?.outcome === "refused"
        ? new Refusal(item.error.code, item.error.message, item.error.download)
        : new Refusal("internal", "one address was given and no download was added");
    },
    "downloads.add_batch": (params) => this.addBatch(params),
    "downloads.get": ({ id }) => this.detail(id),
    "events.subscribe": ({ topics }) => {
      for (const topic of topics) {
        this.topics.add(topic);
      }
      return { topics: [...this.topics] };
    },
    "events.unsubscribe": ({ topics }) => {
      for (const topic of topics) {
        this.topics.delete(topic);
      }
      return { topics: [...this.topics] };
    },
    "downloads.list": (params) => this.list(params),
    "downloads.counts": () => this.counts(),
    "downloads.start": ({ ids }) => this.command("start", ids),
    "downloads.pause": ({ ids }) => this.command("pause", ids),
    "downloads.resume": ({ ids }) => this.command("resume", ids),
    "downloads.stop": ({ ids }) => this.command("stop", ids),
    "downloads.remove": ({ ids, delete_file: deleteFile }) => this.removeMany(ids, deleteFile),
    "downloads.update": (params) => this.update(params),
    "queues.list": () => ({ queues: this.queuesSaid() }),
    "queues.create": (params) => this.createQueue(params),
    "queues.update": (params) => this.updateQueue(params),
    "queues.delete": (params) => this.deleteQueue(params),
    "queues.reorder": (params) => this.reorderQueue(params),
    "queues.start": ({ ids }) => this.runQueues(ids, true),
    "queues.stop": ({ ids }) => this.runQueues(ids, false),
    "schedules.list": () => ({ schedules: [...this.schedules.values()].map(withNextMoments) }),
    "schedules.create": (params) => this.createSchedule(params),
    "schedules.update": (params) => this.updateSchedule(params),
    "schedules.delete": ({ id }) => {
      const schedule = this.schedule(id);
      this.schedules.delete(id);
      this.send("schedule.removed", withNextMoments(schedule));
      return {};
    },
    "categories.list": () => ({ categories: this.categoriesSaid() }),
    "categories.create": (params) => this.createCategory(params),
    "categories.update": (params) => this.updateCategory(params),
    "categories.delete": ({ id }) => this.deleteCategory(id),
    "browsers.list": () => this.browsersSaid(),
    "browsers.register": ({ browser }) => {
      if (this.bridge === null) {
        throw new Refusal("conflict", "this engine registers with no browser");
      }
      if (!this.bridgeFound) {
        throw new Refusal("conflict", "the bridge is not beside the application");
      }
      if (!this.browsersThere.has(browser)) {
        throw new Refusal("conflict", `${browser} was not found for this user`);
      }
      this.browsersRegistered.add(this.keyOf(browser));
      this.browsersOfAnother.delete(this.keyOf(browser));
      return this.browsersSaid();
    },
    "browsers.unregister": ({ browser }) => {
      if (this.bridge === null) {
        throw new Refusal("conflict", "this engine registers with no browser");
      }
      this.browsersRegistered.delete(this.keyOf(browser));
      this.browsersOfAnother.delete(this.keyOf(browser));
      return this.browsersSaid();
    },
    // The tools of the media manager (Phase 8, subphase 8C; docs/phase-8-plan.md, section 4.4).
    "tools.list": () => this.toolsSaid(),
    "tools.install": ({ tool, version }) => this.installTool(tool, version),
    "tools.remove": ({ tool, version }) => {
      const found = this.toolsFound.get(tool);
      if (found?.source !== "fetched" || found.version !== version) {
        throw new Refusal("not_found", "no fetched copy of that tool has that version");
      }
      this.toolsFound.delete(tool);
      this.toolsFolderBytes = Math.max(0, this.toolsFolderBytes - this.pins[tool].size);
      const tools = this.toolsSaid();
      this.send("tools.changed", tools);
      return tools;
    },
    "tools.use_own": ({ tool, path }) => {
      if (path === undefined) {
        if (this.toolsFound.get(tool)?.source === "own") {
          this.toolsFound.delete(tool);
        }
      } else {
        if (!isAbsolute(path)) {
          throw new Refusal("path_invalid", "the path is not absolute");
        }
        if (this.toolsNotAnswering.has(path)) {
          // As the engine words it since the fix after the eighty-fourth run: with why it did not.
          throw new Refusal(
            "bad_request",
            "the program did not say its version: the program ended with code 2",
          );
        }
        this.toolsFound.set(tool, {
          found: true,
          path,
          version: this.pins[tool].version,
          source: "own",
          too_old: false,
          ...(tool === "js_runtime" ? { runtime: "deno" as const } : {}),
        });
      }
      const tools = this.toolsSaid();
      this.send("tools.changed", tools);
      return tools;
    },
    "tools.check": ({ tool }) => {
      const latest = this.latestReleases.get(tool);
      if (latest === undefined) {
        throw new Refusal("unsupported", "tools.check for that tool");
      }
      const installed = this.toolsFound.get(tool)?.version;
      const compared = installed ?? this.pins[tool].version;
      const result: ToolCheck = { tool, latest, newer: latest > compared };
      if (installed !== undefined) {
        result.installed = installed;
      }
      return result;
    },
    // The media manager's probe and thumbnails (Phase 8, subphase 8D; docs/phase-8-plan.md,
    // section 4.7): the acknowledgement first, then the tool, then what the tool says.
    "media.probe": ({ url }) => {
      if (this.settings.media?.acknowledged === undefined) {
        throw new Refusal(
          "not_acknowledged",
          "the words of the Media page have not been acknowledged",
        );
      }
      const ytDlp = this.toolsFound.get("yt_dlp");
      if (ytDlp === undefined || ytDlp.too_old) {
        throw new Refusal(
          "tool_missing",
          "yt-dlp is not installed: fetch it on the Media page, or name your own copy",
        );
      }
      this.probed.push(url);
      const said = this.mediaSources.get(url);
      if (said === undefined) {
        throw new Refusal(
          "tool_failed",
          'the tool ended with code 1, saying "ERROR: [generic] Unsupported URL: <address>"',
        );
      }
      if (said instanceof Refusal) {
        throw said;
      }
      return said;
    },
    // A probed item queued (subphase 8E; section 4.8): the acknowledgement, the probe that
    // was made, the format the page offers, then a download on record with the item's row,
    // the tool's where the format is not one the engine fetches itself.
    "media.enqueue": (params) => {
      if (this.settings.media?.acknowledged === undefined) {
        throw new Refusal(
          "not_acknowledged",
          "the words of the Media page have not been acknowledged",
        );
      }
      const said = this.mediaSources.get(params.url);
      if (said === undefined || said instanceof Refusal || said.item === undefined) {
        throw new Refusal(
          "not_found",
          "the address was not looked up: probe it first, and queue what the probe answered",
        );
      }
      const item = said.item;
      const format =
        params.format === undefined
          ? [...item.formats].reverse().find((candidate) => candidate.shape === "file")
          : item.formats.find((candidate) => candidate.id === params.format);
      if (format === undefined) {
        throw new Refusal("bad_request", "format: the page offers no format of that name");
      }
      if (
        format.shape === "pair" &&
        !(this.toolsFound.has("ffmpeg") && this.toolsFound.has("ffprobe"))
      ) {
        // The engine queues a pair where it finds FFmpeg and FFprobe (Phase 9, subphase 9B),
        // and refuses one without them: this fake does the same by its own list of the tools
        // found (a test puts both there to have the pair queued). The dialog offers the pair
        // from 9C.
        throw new Refusal(
          "tool_missing",
          "the two streams of this format are merged by FFmpeg after the transfer, and FFmpeg and FFprobe are not installed: fetch them on the Media page, or name your own copy, and queue the format again",
        );
      }
      const delegated = format.transfer === "delegated";
      const name = params.file_name ?? `${item.title ?? "media"}.${format.container ?? "bin"}`;
      this.enqueued.push(params);
      return this.add({
        url: params.url,
        file_name: name,
        folder: params.folder ?? this.settings.engine?.download_folder ?? "D:\\Downloads",
        state: params.start_paused === true ? "paused" : "queued",
        ...(params.queue === undefined ? {} : { queue: params.queue }),
        ...(params.category === undefined ? {} : { category: params.category }),
        ...(params.speed_limit === undefined ? {} : { speed_limit: params.speed_limit }),
        media: {
          kind: item.kind,
          ...(item.title === undefined ? {} : { title: item.title }),
          ...(item.creator === undefined ? {} : { creator: item.creator }),
          ...(item.duration === undefined ? {} : { duration: item.duration }),
          ...(format.resolution === undefined ? {} : { resolution: format.resolution }),
          ...(delegated ? { delegated: true } : {}),
        },
      });
    },
    "media.thumbnail": ({ download, playlist }) => {
      if (download !== undefined && playlist !== undefined) {
        throw new Refusal(
          "bad_request",
          "one of download and playlist must be named, and not both",
        );
      }
      const thumbnail = download === undefined ? undefined : this.thumbnails.get(download);
      if (thumbnail === undefined) {
        throw new Refusal("not_found", "nothing on record names a thumbnail for that");
      }
      return thumbnail;
    },
    // The playlists of the media manager (subphase 8F; section 4.9): each word wants the
    // acknowledgement; an import reads what the tool lists and puts the playlist on record;
    // the line queues the selected items that are new, each with a download, at once.
    "media.playlist.import": ({ url }) => {
      this.mustBeAcknowledged();
      return this.playlistChanged(this.importPlaylist(url));
    },
    "media.playlist.list": () => {
      this.mustBeAcknowledged();
      const playlists = [...this.playlists.values()]
        .sort(
          (one, other) => other.row.imported_at - one.row.imported_at || other.row.id - one.row.id,
        )
        .map((kept) => this.playlistSaid(kept));
      return { playlists };
    },
    "media.playlist.items": ({ id, offset, length }) => {
      this.mustBeAcknowledged();
      const kept = this.playlistOnRecord(id);
      const from = offset ?? 0;
      const window = length ?? 50;
      if (window < 1 || window > 500) {
        throw new Refusal("bad_request", "length must be between 1 and 500");
      }
      return { id, total: kept.items.length, items: kept.items.slice(from, from + window) };
    },
    "media.playlist.select": ({ id, positions, selected }) => {
      this.mustBeAcknowledged();
      const kept = this.playlistOnRecord(id);
      for (const item of kept.items) {
        if (positions === undefined || positions.includes(item.position)) {
          item.selected = selected;
        }
      }
      return this.playlistChanged(kept);
    },
    "media.playlist.enqueue": ({ id }) => {
      this.mustBeAcknowledged();
      const kept = this.playlistOnRecord(id);
      const ytDlp = this.toolsFound.get("yt_dlp");
      if (ytDlp === undefined || ytDlp.too_old) {
        throw new Refusal(
          "tool_missing",
          "yt-dlp is not installed: fetch it on the Media page, or name your own copy",
        );
      }
      this.linesAsked.push(id);
      const audioOnly = this.settings.media?.playlist_policy === "audio_only";
      for (const item of kept.items) {
        if (!item.selected || item.state !== "new") {
          continue;
        }
        const title = item.title ?? "media";
        const row = this.add({
          url: item.url,
          file_name: `${title}.${audioOnly ? "m4a" : "mp4"}`,
          folder: this.settings.engine?.download_folder ?? "D:\\Downloads",
          state: "queued",
          media: {
            kind: audioOnly ? "audio" : "video",
            title,
            delegated: true,
            ...(item.duration === undefined ? {} : { duration: item.duration }),
          },
        });
        item.state = "queued";
        item.download = row.id;
      }
      return this.playlistChanged(kept);
    },
    "media.playlist.refresh": ({ id }) => {
      this.mustBeAcknowledged();
      const kept = this.playlistOnRecord(id);
      const listing = this.playlistSources.get(kept.row.url);
      if (listing === undefined) {
        throw new Refusal(
          "tool_failed",
          'the tool ended with code 1, saying "ERROR: [generic] Unsupported URL: <address>"',
        );
      }
      const before = new Map(kept.items.map((item) => [item.url, item]));
      const listed = new Set(listing.entries.map((entry) => entry.url));
      const items: PlaylistItem[] = listing.entries.map((entry, position) => {
        const was = before.get(entry.url);
        return {
          position,
          url: entry.url,
          ...(entry.title === undefined ? {} : { title: entry.title }),
          ...(entry.duration === undefined ? {} : { duration: entry.duration }),
          selected: was?.selected ?? true,
          state: was?.state ?? "new",
          ...(was?.download === undefined ? {} : { download: was.download }),
        };
      });
      for (const item of kept.items) {
        if (!listed.has(item.url)) {
          items.push({ ...item, position: items.length, state: "unavailable" });
        }
      }
      kept.items = items;
      kept.row = {
        ...kept.row,
        ...(listing.title === undefined ? {} : { title: listing.title }),
        ...(listing.creator === undefined ? {} : { creator: listing.creator }),
        refreshed_at: Date.now(),
      };
      return this.playlistChanged(kept);
    },
    "media.playlist.delete": ({ id }) => {
      this.mustBeAcknowledged();
      const kept = this.playlistOnRecord(id);
      const asItWas = this.playlistSaid(kept);
      this.playlists.delete(id);
      this.send("media.playlist.updated", asItWas);
      return {};
    },
    // The jobs of the media manager (Phase 9, subphases 9B and 9C): what a test put here as
    // offered, a job queued for it and said as a test runs it on (`jobRuns`, `jobEnds`), the
    // list with the queued and the running first, then those that ended, newest first.
    "media.operations": ({ download }) => {
      const row = this.row(download);
      if (row === undefined) {
        throw new Refusal("not_found", `no download ${String(download)} is on record`);
      }
      if (row.state !== "completed") {
        throw new Refusal(
          "bad_request",
          `download ${String(download)} is not completed: a job takes a completed download`,
        );
      }
      return this.operations.get(download) ?? { remux: [], audio: [] };
    },
    "media.convert": (params) => {
      const row = this.row(params.download);
      if (row === undefined) {
        throw new Refusal("not_found", `no download ${String(params.download)} is on record`);
      }
      const active = [...this.jobs.values()].find(
        (job) =>
          job.download === params.download &&
          job.kind !== "thumbnail" &&
          (job.state === "queued" || job.state === "running"),
      );
      if (active !== undefined) {
        throw new Refusal(
          "job_active",
          `a job of this download is at work: ${active.kind} (job ${String(active.id)}); cancel it, or wait for its end`,
        );
      }
      this.converted.push(params);
      const kind: JobKind =
        params.operation === "remux" || params.operation === "extract_audio"
          ? "remux"
          : params.operation === "convert"
            ? "convert"
            : "split";
      const job: MediaJob = {
        id: this.nextJob,
        download: params.download,
        kind,
        state: "queued",
        created_at: Date.now(),
      };
      this.nextJob += 1;
      this.jobs.set(job.id, job);
      this.jobSaid(job);
      return job;
    },
    "media.jobs.list": () => {
      const all = [...this.jobs.values()];
      const atWork = all.filter((job) => job.state === "queued" || job.state === "running");
      const ended = all
        .filter((job) => job.state !== "queued" && job.state !== "running")
        .reverse();
      return { jobs: [...atWork, ...ended] };
    },
    "media.job.cancel": ({ id }) => {
      const job = this.jobs.get(id);
      if (job === undefined) {
        throw new Refusal("not_found", `no job ${String(id)} is on record`);
      }
      if (job.state === "queued" || job.state === "running") {
        const cancelled: MediaJob = { ...job, state: "cancelled", finished_at: Date.now() };
        this.jobs.set(id, cancelled);
        this.jobSaid(cancelled);
        return cancelled;
      }
      return job;
    },
    // The resource monitor (Phase 10, subphase 10A): one sample of the moment, with no rate.
    "stats.get": () => {
      this.statsAsked += 1;
      return statsSample({ at: Date.now() });
    },
    // The copies of the database (Phase 11, subphase 11D): listed, and one of them asked to be
    // put in the database's place at the next start, or the word taken back. The engine refuses
    // while a download is at work, as the real one does.
    "snapshots.list": () => ({
      snapshots: [...this.snapshots],
      ...(this.restoreAsked === null ? {} : { restore_at_next_start: this.restoreAsked }),
    }),
    "snapshots.restore": (params) => {
      if (params.name === undefined) {
        this.restoreAsked = null;
        return {};
      }
      const atWork = [...this.rows.values()].find((row) => AT_WORK.includes(row.state));
      if (atWork !== undefined) {
        throw new Refusal(
          "conflict",
          `download ${String(atWork.id)} is at work; a copy is put back only while no download is`,
        );
      }
      const chosen = this.snapshots.find(
        (entry) =>
          entry.name === params.name &&
          entry.of_the_database_moved_aside === params.of_the_database_moved_aside,
      );
      if (chosen === undefined) {
        throw new Refusal("not_found", `no copy is named ${params.name}`);
      }
      this.restoreAsked = chosen;
      return { restore_at_next_start: chosen };
    },
  };

  /** How many one-shot samples were asked for. */
  statsAsked = 0;

  /**
   * A test sends a sample of the monitor, as the engine sends one a second to whoever follows
   * the topic `stats`: one over a second unless the test hands in another.
   */
  statsSaid(sample: StatsSample = statsSample({ interval_ms: 1_000, processor_tenths: 12 })): void {
    this.send("engine.stats", sample);
  }

  /** Whether a session follows the topic `stats` at this moment. */
  followsStats(): boolean {
    return this.topics.has("stats");
  }

  /** A test runs a job on: running, so far. */
  jobRuns(id: number, percent?: number): void {
    const job = this.jobs.get(id);
    if (job === undefined) {
      throw new Error(`no job ${String(id)}`);
    }
    const running: MediaJob = {
      ...job,
      state: "running",
      ...(percent === undefined ? {} : { percent }),
    };
    this.jobs.set(id, running);
    this.jobSaid(running);
  }

  /** A test ends a job: completed with its output, or failed with a reason. */
  jobEnds(id: number, end: { output: string } | { error: string }): void {
    const job = this.jobs.get(id);
    if (job === undefined) {
      throw new Error(`no job ${String(id)}`);
    }
    const ended: MediaJob =
      "output" in end
        ? { ...job, state: "completed", percent: 100, output: end.output, finished_at: Date.now() }
        : {
            ...job,
            state: "failed",
            error: { code: "tool_failed", message: end.error, retryable: false },
            finished_at: Date.now(),
          };
    this.jobs.set(id, ended);
    this.jobSaid(ended);
  }

  /** Says a job under the topic, and on the row of its download, as the engine does. */
  private jobSaid(job: MediaJob): void {
    this.send("media.job.updated", job);
    if (job.download === undefined || job.kind === "thumbnail") {
      return;
    }
    const row = this.row(job.download);
    if (row?.media !== undefined) {
      const brief: MediaJobBrief = {
        id: job.id,
        kind: job.kind,
        state: job.state,
        ...(job.percent === undefined ? {} : { percent: job.percent }),
      };
      this.change(job.download, { media: { ...row.media, job: brief } });
    }
  }

  private mustBeAcknowledged(): void {
    if (this.settings.media?.acknowledged === undefined) {
      throw new Refusal(
        "not_acknowledged",
        "the words of the Media page have not been acknowledged",
      );
    }
  }

  /** Puts the playlist at `url` on record from what the tool lists of it, as an import does. */
  private importPlaylist(url: string): PlaylistKept {
    for (const kept of this.playlists.values()) {
      if (kept.row.url === url) {
        throw new Refusal(
          "conflict",
          `the playlist is on record already, as playlist ${String(kept.row.id)}: refresh it`,
        );
      }
    }
    const listing = this.playlistSources.get(url);
    if (listing === undefined) {
      throw new Refusal(
        "tool_failed",
        'the tool ended with code 1, saying "ERROR: [generic] Unsupported URL: <address>"',
      );
    }
    const id = this.nextPlaylist;
    this.nextPlaylist += 1;
    const kept: PlaylistKept = {
      row: {
        id,
        url,
        extractor: "youtube:tab",
        ...(listing.title === undefined ? {} : { title: listing.title }),
        ...(listing.creator === undefined ? {} : { creator: listing.creator }),
        has_thumbnail: false,
        imported_at: Date.now(),
      },
      items: listing.entries.map((entry, position) => ({
        position,
        url: entry.url,
        ...(entry.title === undefined ? {} : { title: entry.title }),
        ...(entry.duration === undefined ? {} : { duration: entry.duration }),
        selected: true,
        state: "new",
      })),
    };
    this.playlists.set(id, kept);
    return kept;
  }

  /**
   * A playlist on record before the page was, imported from what the tool lists of its
   * address, without a word about it: a history that was there before the page was.
   */
  seedPlaylist(url: string): Playlist {
    return this.playlistSaid(this.importPlaylist(url));
  }

  private playlistOnRecord(id: number): PlaylistKept {
    const kept = this.playlists.get(id);
    if (kept === undefined) {
      throw new Refusal("not_found", `there is no playlist ${String(id)}`);
    }
    return kept;
  }

  /** A playlist as the engine says it: its row with its items counted. */
  private playlistSaid(kept: PlaylistKept): Playlist {
    const count = (wanted: (item: PlaylistItem) => boolean) => kept.items.filter(wanted).length;
    return {
      ...kept.row,
      count: kept.items.length,
      selected: count((item) => item.selected),
      completed: count((item) => item.state === "completed"),
      failed: count((item) => item.state === "failed" || item.state === "unavailable"),
      queued: count((item) => item.state === "queued"),
    };
  }

  /** Says a playlist as it is now to whoever follows the media, and answers with it. */
  private playlistChanged(kept: PlaylistKept): Playlist {
    const said = this.playlistSaid(kept);
    this.send("media.playlist.updated", said);
    return said;
  }

  /** What the tool lists of a playlist address when it is imported (subphase 8F). */
  toolLists(url: string, listing: PlaylistListing): void {
    this.playlistSources.set(url, listing);
  }

  /**
   * The download of an item of a playlist has ended, as the engine records it: the item is
   * completed or failed, and whoever follows the media is told.
   */
  playlistItemEnded(
    id: number,
    position: number,
    state: "completed" | "failed",
    failure?: { code: string; detail?: string },
  ): void {
    const kept = this.playlistOnRecord(id);
    const item = kept.items.find((candidate) => candidate.position === position);
    if (item !== undefined) {
      item.state = state;
      // Why it failed goes on record with the failure (Phase 11, subphase 11D), and is gone
      // with any other state.
      delete item.failure_code;
      delete item.failure_detail;
      if (state === "failed" && failure !== undefined) {
        item.failure_code = failure.code;
        if (failure.detail !== undefined) {
          item.failure_detail = failure.detail;
        }
      }
      this.playlistChanged(kept);
    }
  }

  /** Every tool as it stands, as `tools.list` says it. */
  private toolsSaid(): ToolsResult {
    const tools: ToolState[] = (["yt_dlp", "js_runtime", "ffmpeg", "ffprobe"] as const).map(
      (tool) => {
        const found = this.toolsFound.get(tool);
        return {
          tool,
          pin: this.pins[tool],
          ...(found ?? { found: false, too_old: false }),
        };
      },
    );
    return { tools, folder: this.toolsFolder, folder_bytes: this.toolsFolderBytes };
  }

  /** `tools.install`: the pinned release, or the one named, fetched at once with one report of progress. */
  private installTool(tool: Tool, version: string | undefined): ToolsResult {
    const pin = this.pins[tool];
    if (!pin.fetchable) {
      throw new Refusal("unsupported", "tools.install for that tool or version");
    }
    const fetched = version ?? pin.version;
    const source: ToolSource = "fetched";
    this.send("tools.progress", { tool, version: fetched, bytes: pin.size, total: pin.size });
    this.toolsFound.set(tool, {
      found: true,
      path: `${this.toolsFolder}/${tool}/${fetched}/${tool === "js_runtime" ? "deno.exe" : `${tool.replace("_", "-")}.exe`}`,
      version: fetched,
      source,
      too_old: false,
      ...(tool === "js_runtime" ? { runtime: "deno" as const } : {}),
    });
    this.toolsFolderBytes += pin.size;
    const tools = this.toolsSaid();
    this.send("tools.changed", tools);
    return tools;
  }

  /** The browser whose key holds the registration of `browser`. */
  private keyOf(browser: BrowserName): BrowserName {
    return this.braveReadsChrome && browser === "brave" ? "chrome" : browser;
  }

  /** How the four browsers stand, as `browsers.list` says it. */
  private browsersSaid(): BrowsersResult {
    if (this.bridge === null) {
      return { browsers: [], bridge_found: false };
    }
    return {
      browsers: THE_FOUR.map((browser) => {
        const other = this.browsersOfAnother.get(this.keyOf(browser));
        return {
          browser,
          installed: this.browsersThere.has(browser),
          registered: this.browsersRegistered.has(this.keyOf(browser)),
          ...(other === undefined ? {} : { other }),
        };
      }),
      bridge: this.bridge,
      bridge_found: this.bridgeFound,
      ...(this.extensions === null ? {} : { extensions: this.extensions }),
    };
  }

  /** A browser offers links through its menu, as the bridge hands them to the engine. */
  offerLinks(offer: UrlsOffered): void {
    this.send("browser.urls_offered", offer);
  }

  /** A browser offers the media of a page from its popup (Phase 8, subphase 8G). */
  offerMedia(offer: MediaOffered): void {
    this.send("browser.media_offered", offer);
  }

  /** Whether a session of the window follows the links a browser offers. */
  followsTheBrowser(): boolean {
    return this.topics.has("browser");
  }

  /**
   * Says that a schedule fired, as the engine says it when its timer comes to a moment of the
   * schedule: its start, its stop, or the end of a window with nothing left, with what holds in
   * force from then on and, for the end of a window, what the schedule does then.
   */
  fireSchedule(fired: ScheduleFired): void {
    this.send("schedule.fired", fired);
  }

  /** Makes the next request for `method` fail with the given error. */
  failNext(method: string, code: ErrorCode, message: string): void {
    this.planned = { method, code, message };
  }

  /** Sends a `settings.changed` event, as the engine does when another client changes a setting. */
  announceSettings(settings: Settings): void {
    this.settings = settings;
    this.send("settings.changed", settings);
  }

  /**
   * Sends an `events.lost` event, as the engine does when it dropped events that were meant for
   * this session. It is sent under no topic: a session is told, whatever it follows.
   */
  announceLost(count: number): void {
    this.send("events.lost", { count });
  }

  count(method: string): number {
    return this.requests.filter((request) => request.method === method).length;
  }

  /** The topics the client follows at this moment. */
  following(): Topic[] {
    return [...this.topics].sort();
  }

  /** What the server of an address says of its file when the engine asks it. */
  serverSays(url: string, said: Partial<ProbeResult>): void {
    this.servers.set(url, said);
  }

  /** The question about an address ends in a refusal: a server that is not there, or asks who is asking. */
  serverRefuses(url: string, code: ErrorCode, message: string): void {
    this.servers.set(url, new Refusal(code, message));
  }

  /** The server of an address has a checksum file there, with this text. */
  serverHasChecksumFile(url: string, text: string): void {
    this.checksumFiles.set(url, text);
  }

  /** What the tool says of a media address when the engine probes it (Phase 8, subphase 8D). */
  toolSays(url: string, said: MediaProbeResult): void {
    this.mediaSources.set(url, said);
  }

  /** The probe of an address ends in a refusal, with the code and the words the engine gives it. */
  probeRefuses(url: string, code: ErrorCode, message: string): void {
    this.mediaSources.set(url, new Refusal(code, message));
  }

  // --- The downloads on record, and what a test does to them -------------------------------

  /** A download on record, as its row is now. */
  row(id: number): DownloadSummary | undefined {
    return this.rows.get(id);
  }

  /**
   * Puts a download on record and tells whoever follows the downloads, as the engine does. What
   * the row is not given it has as a download that was just added.
   */
  add(given: Partial<DownloadSummary> = {}): DownloadSummary {
    const row = this.record(given);
    this.send("download.added", row);
    return row;
  }

  /**
   * Puts downloads on record without a word about them: a history that was there before the
   * page was. `make` says what the download at each place is given.
   */
  seed(count: number, make: (index: number) => Partial<DownloadSummary> = () => ({})): void {
    for (let index = 0; index < count; index += 1) {
      this.record(make(index));
    }
  }

  /** Changes the row of a download and tells whoever follows the downloads. */
  change(id: number, patch: Partial<DownloadSummary>): DownloadSummary {
    const before = this.rows.get(id);
    if (before === undefined) {
      throw new Error(`the fake engine has no download ${String(id)}`);
    }
    const row = this.withHeld({ ...before, ...patch, id });
    this.rows.set(id, row);
    this.send("download.updated", row);
    return row;
  }

  /**
   * Takes a download off the record and tells whoever follows the downloads, with the row as it
   * was.
   */
  remove(id: number): void {
    const row = this.rows.get(id);
    if (row === undefined) {
      throw new Error(`the fake engine has no download ${String(id)}`);
    }
    this.rows.delete(id);
    this.send("download.removed", row);
  }

  /**
   * Lets every download come to rest that was told to and has not yet (`restsLater`): each is
   * in the state its command led to, or gone, and whoever follows the downloads is told.
   */
  comeToRest(): void {
    const resting = [...this.resting];
    this.resting.clear();
    for (const [id, becomes] of resting) {
      if ("state" in becomes) {
        this.change(id, { state: becomes.state });
      } else {
        this.removeWithItsFile(id, becomes.deleteFile);
      }
    }
  }

  /** Sends the numbers of downloads at work, to a client that follows them. */
  progress(rows: ProgressRow[], t = 1_796_124_537_000): void {
    this.send("download.progress", { t, rows });
  }

  /**
   * Changes the record without a word to the client: what happened while the client fell behind
   * and the engine dropped the events that would have told it.
   */
  quietly(change: () => void): void {
    this.quiet = true;
    try {
      change();
    } finally {
      this.quiet = false;
    }
  }

  /**
   * Holds back every answer to `method` from here on, until the test lets it go. An answer is
   * made when it is asked for, as the engine reads at that moment, and travels late.
   */
  hold(method: MethodName): HeldAnswers {
    const waiting: (() => void)[] = [];
    this.held.set(method, waiting);
    const release = (count = waiting.length) => {
      for (const answer of waiting.splice(0, count)) {
        answer();
      }
    };
    return {
      waiting: () => waiting.length,
      release,
      end: () => {
        this.held.delete(method);
        release();
      },
    };
  }

  // --- The transport ------------------------------------------------------------------------

  request(envelope: unknown): Promise<unknown> {
    if (this.unreachable) {
      return Promise.reject(new Error("the shell did not answer"));
    }
    const { id, method, params } = envelope as { id: number; method: string; params?: unknown };
    this.requests.push({ method, params: params ?? null });

    const fail = (code: ErrorCode, message: string) =>
      Promise.resolve({ v: 1, id, ok: false, error: { code, message, retryable: false } });

    if (this.planned?.method === method) {
      const { code, message } = this.planned;
      this.planned = null;
      return fail(code, message);
    }
    if (!this.handshakeDone && method !== "engine.hello") {
      return fail("handshake_required", "engine.hello must be the first request");
    }

    if (this.notServed.has(method as MethodName)) {
      // A word of Phase 6 that this engine knows and does not serve: refused as the engine
      // refuses it, with no capability for it listed (docs/phase-6-plan.md, section 5, 6A).
      return fail("unsupported", `this engine build does not serve ${method}`);
    }
    const answer = this.answers[method as MethodName] as ((params: unknown) => unknown) | undefined;
    if (answer === undefined) {
      return fail("unknown_method", `unknown method: ${method}`);
    }
    let result: unknown;
    try {
      // What travels is a copy, as over a wire: the client holds nothing of the engine's own.
      result = structuredClone(answer(params ?? null));
    } catch (error) {
      if (error instanceof Refusal) {
        return Promise.resolve({ v: 1, id, ok: false, error: error.body() });
      }
      throw error;
    }
    const response = { v: 1, id, ok: true, result };
    const waiting = this.held.get(method as MethodName);
    if (waiting !== undefined) {
      return new Promise((resolve) => {
        waiting.push(() => {
          resolve(response);
        });
      });
    }
    return Promise.resolve(response);
  }

  subscribe(onEvent: (event: unknown) => void): Promise<() => void> {
    this.deliver = onEvent;
    return Promise.resolve(() => {
      this.deliver = null;
    });
  }

  // --- What the engine does -----------------------------------------------------------------

  /** Sends an event to the client, if it follows the topic of the event or the event has none. */
  private send<E extends EventName>(event: E, data: EventMap[E]): void {
    const topic = EVENT_TOPICS[event];
    if (this.quiet || (topic !== null && !this.topics.has(topic))) {
      return;
    }
    if (this.deliver !== null) {
      this.sent.push(event);
      this.deliver({ v: 1, event, data: structuredClone(data) });
    }
  }

  /** The numbers a request names, each once; a request that names too many is refused. */
  private named(ids: number[]): number[] {
    if (ids.length > LIMITS.many) {
      throw new Refusal("bad_request", "ids must name at most 1000 downloads");
    }
    return [...new Set(ids)];
  }

  /**
   * `settings.set`: what is to change of the settings of the window, and of those of the
   * engine, as the engine takes them: each value within its limits, a folder that is there, a
   * proxy at an address it can read, and a sign-in that is stored and never said back.
   */
  private changeSettings(patch: SettingsPatch): Settings {
    const next: Settings = {
      ...this.settings,
      general: { ...this.settings.general, ...patch.general },
    };
    const asked = patch.engine;
    if (asked !== undefined && this.settings.engine !== undefined) {
      const engine = { ...this.settings.engine };
      const folder = asked.download_folder;
      if (folder !== undefined) {
        if (!isAbsolute(folder)) {
          throw new Refusal("path_invalid", "engine.download_folder must be an absolute path");
        }
        if (this.foldersNotThere.has(folder)) {
          throw new Refusal(
            "path_invalid",
            "engine.download_folder: the destination folder does not exist",
          );
        }
        engine.download_folder = folder;
      }
      const within = (name: string, value: number | undefined, most: number) => {
        if (value !== undefined && (!Number.isInteger(value) || value < 1 || value > most)) {
          throw new Refusal("bad_request", `engine.${name} must be between 1 and ${String(most)}`);
        }
      };
      within("max_active_downloads", asked.max_active_downloads, LIMITS.activeDownloads);
      within(
        "max_connections_per_download",
        asked.max_connections_per_download,
        LIMITS.connectionsPerDownload,
      );
      if (asked.history !== undefined) {
        const { days, entries } = asked.history;
        if (!Number.isInteger(days) || days < 1 || days > LIMITS.historyDays) {
          throw new Refusal(
            "bad_request",
            `engine.history.days must be between 1 and ${String(LIMITS.historyDays)}`,
          );
        }
        if (!Number.isInteger(entries) || entries < 0 || entries > LIMITS.historyKept) {
          throw new Refusal(
            "bad_request",
            `engine.history.entries must not exceed ${String(LIMITS.historyKept)}`,
          );
        }
        engine.history = asked.history;
      }
      if (asked.mode !== undefined) {
        engine.mode = asked.mode;
      }
      if (asked.changed_source !== undefined) {
        engine.changed_source = asked.changed_source;
      }
      if (asked.max_active_downloads !== undefined) {
        engine.max_active_downloads = asked.max_active_downloads;
      }
      if (asked.max_connections_per_download !== undefined) {
        engine.max_connections_per_download = asked.max_connections_per_download;
      }
      if (asked.snapshots !== undefined) {
        engine.snapshots = asked.snapshots;
      }
      if (asked.background !== undefined) {
        engine.background = asked.background;
      }
      if (asked.proxy !== undefined) {
        engine.proxy = this.proxyOf(asked.proxy, engine.proxy);
      }
      if (asked.speed_limit !== undefined) {
        checkLimit("engine.speed_limit", asked.speed_limit);
        engine.speed_limit = asked.speed_limit;
      }
      for (const what of asked.clear ?? []) {
        if (what === "proxy_credentials") {
          this.proxyCredentials = null;
          if (engine.proxy.kind === "named") {
            engine.proxy = { ...engine.proxy, credentials_stored: false };
          }
        } else if (what === "download_folder") {
          delete engine.download_folder;
        } else if (what === "max_active_downloads") {
          delete engine.max_active_downloads;
        } else if (what === "speed_limit") {
          delete engine.speed_limit;
        } else {
          delete engine.max_connections_per_download;
        }
      }
      next.engine = engine;
    }
    // What the interface remembers (docs/phase-5b-plan.md, section 4.9; Phase 6, subphase 6F
    // for the last limit and the groups): each part replaced as a whole, a list of no columns
    // remembering none.
    const ofTheInterface = patch.interface;
    if (ofTheInterface !== undefined) {
      const remembered = { ...this.settings.interface };
      if (ofTheInterface.columns !== undefined) {
        if (ofTheInterface.columns.length === 0) {
          delete remembered.columns;
        } else {
          remembered.columns = ofTheInterface.columns;
        }
      }
      if (ofTheInterface.sort !== undefined) {
        remembered.sort = ofTheInterface.sort;
      }
      if (ofTheInterface.order !== undefined) {
        remembered.order = ofTheInterface.order;
      }
      if (ofTheInterface.limit_last !== undefined) {
        checkLimit("interface.limit_last", ofTheInterface.limit_last);
        remembered.limit_last = ofTheInterface.limit_last;
      }
      if (ofTheInterface.groups !== undefined) {
        remembered.groups = ofTheInterface.groups;
      }
      if (Object.keys(remembered).length > 0) {
        next.interface = remembered;
      } else {
        delete next.interface;
      }
    }
    // The browser's settings (Phase 7): the switch, and the rules replaced as a whole, held
    // to what the engine holds them to and sent back as it sends them.
    const ofTheBrowser = patch.browser;
    if (ofTheBrowser !== undefined && this.settings.browser !== undefined) {
      const browser = { ...this.settings.browser };
      if (ofTheBrowser.enabled !== undefined) {
        browser.enabled = ofTheBrowser.enabled;
      }
      if (ofTheBrowser.rules !== undefined) {
        const rules = rulesOf(ofTheBrowser.rules);
        for (const ending of rules.file_types) {
          if (!/^[a-z0-9]{1,32}$/u.test(ending)) {
            throw new Refusal(
              "bad_request",
              `browser.rules.file_types holds \`${ending}\`, which is no ending of a file name`,
            );
          }
        }
        browser.rules = rulesOnTheWire(rules);
      }
      next.browser = browser;
    }
    // The settings of the media manager (Phase 8, subphase 8C): the acknowledgement by the
    // engine's clock, taken back with `false`; the runtime and the policy as given.
    const ofTheMedia = patch.media;
    if (ofTheMedia !== undefined && this.settings.media !== undefined) {
      const media = { ...this.settings.media };
      if (ofTheMedia.acknowledged === true) {
        media.acknowledged = Date.now();
      } else if (ofTheMedia.acknowledged === false) {
        delete media.acknowledged;
      }
      if (ofTheMedia.js_runtime !== undefined) {
        media.js_runtime = ofTheMedia.js_runtime;
      }
      if (ofTheMedia.playlist_policy !== undefined) {
        media.playlist_policy = ofTheMedia.playlist_policy;
      }
      next.media = media;
    }
    this.settings = next;
    return this.settings;
  }

  /**
   * The way of the connections a `settings.set` asks for, as the engine keeps it. A sign-in
   * that comes with a proxy is kept here, as the engine stores it, and only that it is stored
   * is said.
   */
  private proxyOf(asked: ProxyChange, before: ProxyChoice): ProxyChoice {
    if (asked.kind !== "named") {
      return { kind: asked.kind };
    }
    let read: URL;
    try {
      read = new URL(asked.address);
    } catch {
      throw new Refusal(
        "bad_request",
        "engine.proxy.address: the address of the proxy cannot be read",
      );
    }
    if (!["http:", "https:", "socks5:"].includes(read.protocol) || read.port === "") {
      throw new Refusal(
        "bad_request",
        "engine.proxy.address: a proxy is named by its kind, its host and its port",
      );
    }
    const address = `${read.protocol}//${read.host}`;
    const sameProxy = before.kind === "named" && before.address === address;
    if (asked.credentials !== undefined) {
      this.proxyCredentials = asked.credentials;
    } else if (!sameProxy) {
      this.proxyCredentials = null;
    }
    return {
      kind: "named",
      address,
      exceptions: asked.exceptions ?? "",
      credentials_stored: this.proxyCredentials !== null,
    };
  }

  /** An address as a record holds it: read, and without a user and a password. Or a refusal. */
  private read(url: string): { recorded: string; credentials: Credentials | null } {
    const planned = this.notTaken.get(url);
    if (planned !== undefined) {
      throw new Refusal(planned.code, planned.message);
    }
    let read: URL;
    try {
      read = new URL(url);
    } catch {
      throw new Refusal("url_invalid", "the address cannot be read: relative URL without a base");
    }
    if (read.protocol !== "http:" && read.protocol !== "https:") {
      throw new Refusal("url_invalid", "only http and https addresses are accepted");
    }
    if (read.hostname === "") {
      throw new Refusal("url_invalid", "the address names no host");
    }
    const credentials =
      read.username === "" && read.password === ""
        ? null
        : {
            user: decodeURIComponent(read.username),
            password: decodeURIComponent(read.password),
          };
    read.username = "";
    read.password = "";
    return { recorded: read.href, credentials };
  }

  /** The name an address gives a file: the last part of its path, or `download` where it has none. */
  private nameIn(recorded: string): string {
    const last = new URL(recorded).pathname
      .split("/")
      .filter((part) => part !== "")
      .at(-1);
    return last === undefined ? "download" : decodeURIComponent(last);
  }

  /**
   * `downloads.fetch_checksum`: the text of the checksum file at an address, as a test put it
   * there (Phase 6, subphase 6G). The address is judged as every address is; a server that
   * refuses the question refuses this one too; and where no file is, the engine's words for a
   * 404. The engine holds the text to 64 KiB and refuses what is no text; this fake answers
   * what a test put on the server, and a test that wants a refusal has the server refuse.
   */
  private fetchChecksumFile(url: string): ChecksumText {
    this.read(url);
    const said = this.servers.get(url);
    if (said instanceof Refusal) {
      throw said;
    }
    const text = this.checksumFiles.get(url);
    if (text === undefined) {
      throw new Refusal("http_404", "the file does not exist (404)");
    }
    return { text };
  }

  /** `downloads.probe`: what the server says, as a test has it say, or what an address says by itself. */
  private probe(url: string): ProbeResult {
    const { recorded } = this.read(url);
    const said = this.servers.get(url);
    if (said instanceof Refusal) {
      throw said;
    }
    const withoutQuery = recorded.split("?")[0] ?? recorded;
    const probed: ProbeResult = {
      file_name: this.nameIn(recorded),
      hides_an_executable: false,
      claims_ranges: false,
      range_support: "unknown",
      final_url: withoutQuery,
      redirects: 0,
      ...said,
    };
    // The category the file would be sorted into: by the ending of the name it would get, else
    // by the kind the server states.
    const category = this.categoryFor(undefined, probed.file_name, probed.content_type);
    return category === undefined ? probed : { ...probed, category: category.id };
  }

  /**
   * The folder a download goes into: the one its request names, else its category's, else the
   * one of the settings.
   */
  private folderOf(options: AddOptions, category: Category | undefined): string {
    const folder = options.folder ?? category?.folder ?? this.settings.engine?.download_folder;
    if (folder === undefined) {
      throw new Refusal(
        "path_invalid",
        "the download has no folder to go into: options.folder names none, its category names none, and neither do the settings (engine.download_folder)",
      );
    }
    return folder;
  }

  /** `downloads.add_batch`: what a batch is held to before any address of it is looked at. */
  private addBatch(params: AddBatchParams): AddBatchResult {
    if (params.urls.length === 0 || params.urls.length > LIMITS.many) {
      throw new Refusal("bad_request", "urls must name between 1 and 1000 addresses");
    }
    const options = params.options ?? {};
    if (
      params.urls.length > 1 &&
      (options.file_name !== undefined || options.digest !== undefined)
    ) {
      throw new Refusal(
        "bad_request",
        "options.file_name and options.digest are for one file, not for a batch of several",
      );
    }
    return { items: this.addAll(params.urls, options, params.check_only === true) };
  }

  /**
   * Checks addresses and, unless they are only to be checked, puts on record those that are
   * taken (docs/api.md, section 1.9): an address is refused if the engine does not take it, or
   * the folder; if a download on record has it, unless the request says `again`; and if it is
   * in the request a second time, whatever the request says.
   */
  private addAll(urls: readonly string[], options: AddOptions, checkOnly: boolean): BatchItem[] {
    if (options.digest !== undefined && options.checksum_text !== undefined) {
      throw new Refusal(
        "bad_request",
        "options.digest and options.checksum_text cannot both be given",
      );
    }
    if (options.category !== undefined && !this.categories.has(options.category)) {
      throw new Refusal("not_found", `there is no category ${String(options.category)}`);
    }
    if (options.folder !== undefined && !isAbsolute(options.folder)) {
      throw new Refusal("path_invalid", "options.folder must be an absolute path");
    }
    // A request whose downloads could have no folder to go into at all is refused as a whole:
    // the request names none, the settings name none, and no category could give one.
    const aCategoryMight =
      options.category === undefined
        ? [...this.categories.values()].some((category) => category.folder !== undefined)
        : this.categories.get(options.category)?.folder !== undefined;
    if (
      options.folder === undefined &&
      this.settings.engine?.download_folder === undefined &&
      !aCategoryMight
    ) {
      throw new Refusal(
        "path_invalid",
        "the download has no folder to go into: options.folder names none, and neither do the settings (engine.download_folder)",
      );
    }
    const seen = new Set<string>();
    return urls.map((url): BatchItem => {
      try {
        const { recorded, credentials } = this.read(url);
        // Sorted into its category first, which gives it a folder where the request names
        // none (Phase 6, subphase 6E).
        const category = this.categoryFor(
          options.category,
          options.file_name ?? this.nameIn(recorded),
          undefined,
        );
        const folder = this.folderOf(options, category);
        if (this.foldersNotThere.has(folder)) {
          throw new Refusal("path_invalid", "the destination folder does not exist");
        }
        if (options.again !== true) {
          const has = [...this.rows.values()].find((row) => row.url === recorded);
          if (has !== undefined) {
            throw new Refusal(
              "conflict",
              `the address is on record already, as download ${String(has.id)}`,
              has.id,
            );
          }
        }
        if (seen.has(recorded)) {
          throw new Refusal("conflict", "the address is in this request more than once");
        }
        seen.add(recorded);
        if (checkOnly) {
          return { outcome: "accepted" };
        }
        const row = this.add({
          url: recorded,
          folder,
          file_name: options.file_name ?? this.nameIn(recorded),
          state: options.start_paused === true ? "paused" : "queued",
          priority: options.priority ?? "normal",
          ...(options.queue === undefined ? {} : { queue: options.queue }),
          ...(options.speed_limit === undefined ? {} : { speed_limit: options.speed_limit }),
          ...(category === undefined ? {} : { category: category.id }),
        });
        this.optionsGiven.set(row.id, options);
        // What the request gives goes before what was written into the address.
        const given = options.credentials ?? credentials;
        if (given !== null) {
          this.credentialsGiven.set(row.id, given);
        }
        return { outcome: "added", download: row };
      } catch (error) {
        if (error instanceof Refusal) {
          return { outcome: "refused", error: error.body() };
        }
        throw error;
      }
    });
  }

  /** `downloads.get`: everything on record of one download, as far as a test has given it any. */
  private detail(id: number): DownloadDetail {
    const row = this.rows.get(id);
    if (row === undefined) {
      throw new Refusal("not_found", `there is no download ${String(id)}`);
    }
    return {
      download: row,
      parts: [],
      history: [],
      identity: "none",
      generation: 0,
      retry_count: 0,
      conflict_policy: this.optionsGiven.get(id)?.conflict_policy ?? "ask",
      private_allowed: false,
      credentials_stored: this.credentialsGiven.has(id),
      runs_when_opened: false,
      hides_an_executable: false,
    };
  }

  /** One of the four commands that change the state of downloads, for those a request names. */
  private command(verb: Verb, ids: number[]): IdsResult {
    const result: IdsResult = { accepted: [], refused: [] };
    for (const id of this.named(ids)) {
      const row = this.rows.get(id);
      if (row === undefined) {
        result.refused.push({
          id,
          error: refusalOf("not_found", `there is no download ${String(id)}`),
        });
        continue;
      }
      const step = stepOf(verb, row);
      if (step === "refused") {
        const why = `download ${String(id)} ${restsIn(row.state)}`;
        result.refused.push({ id, error: refusalOf("conflict", why) });
        continue;
      }
      result.accepted.push(id);
      if (step === "nothing") {
        continue;
      }
      if (this.restsLater && AT_WORK.includes(row.state)) {
        this.resting.set(id, { state: step });
      } else if (step === "queued") {
        // A download that is put back in the line waits for nothing, and has failed in nothing.
        const queued: DownloadSummary = { ...row, state: "queued" };
        delete queued.error;
        delete queued.attention;
        this.rows.set(id, queued);
        this.send("download.updated", queued);
      } else {
        this.change(id, { state: step });
      }
    }
    return result;
  }

  /** `downloads.remove`, for the downloads a request names. */
  private removeMany(ids: number[], deleteFile: boolean): IdsResult {
    if (typeof deleteFile !== "boolean") {
      throw new Refusal("bad_request", "delete_file has to be said either way");
    }
    const result: IdsResult = { accepted: [], refused: [] };
    for (const id of this.named(ids)) {
      const row = this.rows.get(id);
      if (row === undefined) {
        result.refused.push({
          id,
          error: refusalOf("not_found", `there is no download ${String(id)}`),
        });
        continue;
      }
      if (deleteFile && row.state === "completed" && this.filesOfOthers.has(id)) {
        const why = `the file of download ${String(id)} is not the one the download left; nothing is deleted`;
        result.refused.push({ id, error: refusalOf("conflict", why) });
        continue;
      }
      result.accepted.push(id);
      if (this.restsLater && AT_WORK.includes(row.state)) {
        this.resting.set(id, { deleteFile });
      } else {
        this.removeWithItsFile(id, deleteFile);
      }
    }
    return result;
  }

  /** Takes a download off the record, and notes the file of a completed one that went with it. */
  private removeWithItsFile(id: number, deleteFile: boolean): void {
    if (deleteFile && this.rows.get(id)?.state === "completed") {
      this.deletedFiles.push(id);
    }
    this.remove(id);
  }

  private record(given: Partial<DownloadSummary>): DownloadSummary {
    const id = this.nextDownload;
    this.nextDownload += 1;
    const queue = given.queue ?? 1;
    const place = this.places.get(queue) ?? 0;
    const row: DownloadSummary = {
      url: `${SCHEME}://files.example/file-${String(id)}.bin`,
      folder: "D:/Downloads",
      state: "queued",
      downloaded_size: 0,
      priority: "normal",
      range_support: "unknown",
      integrity: "pending",
      added_at: 1_796_124_000_000 + id * 1000,
      // At the end of its queue, unless the test says where.
      queue,
      queue_position: place,
      ...given,
      id,
    };
    this.places.set(queue, Math.max(place, row.queue_position ?? 0) + 1);
    const said = this.withHeld(row);
    this.rows.set(id, said);
    return said;
  }

  /**
   * `downloads.update`, as far as the page asks for it (Phase 6, subphase 6F): the queue, at
   * whose end the download goes, the category, the priority and the limit of the download's
   * own. The queue it leaves closes its ranks, and both queues say that they changed.
   */
  private update(params: UpdateParams): DownloadSummary {
    const row = this.rows.get(params.id);
    if (row === undefined) {
      throw new Refusal("not_found", `there is no download ${String(params.id)}`);
    }
    const patch: Partial<DownloadSummary> = {};
    if (params.priority !== undefined) {
      patch.priority = params.priority;
    }
    if (params.speed_limit !== undefined) {
      checkLimit("speed_limit", params.speed_limit);
      patch.speed_limit = params.speed_limit;
    }
    if (params.category !== undefined) {
      this.category(params.category);
      patch.category = params.category;
    }
    const from = row.queue ?? 1;
    const to = params.queue;
    if (to !== undefined && to !== from) {
      this.queue(to);
      const place = this.places.get(to) ?? 0;
      patch.queue = to;
      patch.queue_position = place;
      this.places.set(to, place + 1);
    }
    let after = { ...row, ...patch };
    for (const what of params.clear ?? []) {
      if (what === "category") {
        delete after.category;
      } else if (what === "speed_limit") {
        delete after.speed_limit;
      }
    }
    after = this.withHeld(after);
    this.rows.set(after.id, after);
    this.send("download.updated", after);
    if (to !== undefined && to !== from) {
      // The queue that was left closes its ranks.
      this.rowsOfQueue(from).forEach((one, index) => {
        if (one.queue_position !== index) {
          this.change(one.id, { queue_position: index });
        }
      });
      this.places.set(from, this.rowsOfQueue(from).length);
      this.sayQueueChanged(from);
      this.sayQueueChanged(to);
    }
    return after;
  }

  // --- The queues (docs/phase-6-plan.md, sections 4.2 and 4.7) --------------------------------

  /** The rows of a queue, in the order of their places. */
  private rowsOfQueue(queue: number): DownloadSummary[] {
    return [...this.rows.values()]
      .filter((row) => (row.queue ?? 1) === queue)
      .sort(
        (left, right) =>
          (left.queue_position ?? 0) - (right.queue_position ?? 0) || left.id - right.id,
      );
  }

  /**
   * The row with the word on whether its queue holds it back: a download that is `queued` in a
   * queue that is idle waits for the queue, and the row says so; otherwise the row says nothing
   * of it.
   */
  private withHeld(row: DownloadSummary): DownloadSummary {
    const queue = this.queues.get(row.queue ?? 1);
    const held = row.state === "queued" && queue !== undefined && !(queue.running && queue.enabled);
    const rest: DownloadSummary = { ...row };
    delete rest.held_by_queue;
    return held ? { ...rest, held_by_queue: true } : rest;
  }

  /** A queue as `queues.list` gives it: with how many downloads it holds at this moment. */
  private queueSaid(queue: Omit<Queue, "counts">): Queue {
    const counts: QueueCounts = { waiting: 0, active: 0, all: 0 };
    for (const row of this.rowsOfQueue(queue.id)) {
      counts.all += 1;
      if (row.state === "queued") {
        counts.waiting += 1;
      } else if (AT_WORK.includes(row.state) || row.state === "processing") {
        counts.active += 1;
      }
    }
    return { ...queue, counts };
  }

  /** Every queue, the default first, then in the order they were made. */
  private queuesSaid(): Queue[] {
    return [...this.queues.values()]
      .sort(
        (left, right) => Number(right.is_default) - Number(left.is_default) || left.id - right.id,
      )
      .map((queue) => this.queueSaid(queue));
  }

  /** A queue that must be there. */
  private queue(id: number): Omit<Queue, "counts"> {
    const queue = this.queues.get(id);
    if (queue === undefined) {
      throw new Refusal("not_found", `there is no queue ${String(id)}`);
    }
    return queue;
  }

  /** A name a queue can have, that no other queue has. */
  private checkQueueName(name: string, except?: number): void {
    if (name.length === 0 || name.length > 64) {
      throw new Refusal("bad_request", "name must be between 1 and 64 characters");
    }
    for (const queue of this.queues.values()) {
      if (queue.name === name && queue.id !== except) {
        throw new Refusal("conflict", `a queue is called ${JSON.stringify(name)} already`);
      }
    }
  }

  private createQueue(params: CreateQueueParams): Queue {
    this.checkQueueName(params.name);
    const maxActive = params.max_active ?? LIMITS.activeDownloads;
    if (!Number.isInteger(maxActive) || maxActive < 1 || maxActive > LIMITS.activeDownloads) {
      throw new Refusal("bad_request", "max_active must be between 1 and 5");
    }
    if (params.speed_limit !== undefined && params.speed_limit < 8192) {
      throw new Refusal("bad_request", "speed_limit must be at least 8192");
    }
    const id = this.nextQueue;
    this.nextQueue += 1;
    const queue: Omit<Queue, "counts"> = {
      id,
      name: params.name,
      priority: params.priority ?? "normal",
      max_active: maxActive,
      ...(params.speed_limit === undefined ? {} : { speed_limit: params.speed_limit }),
      enabled: params.enabled ?? true,
      running: params.running ?? true,
      is_default: false,
    };
    this.queues.set(id, queue);
    const said = this.queueSaid(queue);
    this.send("queue.added", said);
    return said;
  }

  private updateQueue(params: UpdateQueueParams): Queue {
    const before = this.queue(params.id);
    if (params.name !== undefined) {
      this.checkQueueName(params.name, params.id);
    }
    if (before.is_default && params.enabled === false) {
      throw new Refusal("conflict", "the default queue cannot be disabled or removed");
    }
    const clears = params.clear?.includes("speed_limit") === true;
    if (clears && params.speed_limit !== undefined) {
      throw new Refusal(
        "bad_request",
        "speed_limit cannot be given a value and be cleared in one request",
      );
    }
    const { speed_limit: limitBefore, ...rest } = before;
    const limit = clears ? undefined : (params.speed_limit ?? limitBefore);
    const after: Omit<Queue, "counts"> = {
      ...rest,
      name: params.name ?? before.name,
      priority: params.priority ?? before.priority,
      max_active: params.max_active ?? before.max_active,
      ...(limit === undefined ? {} : { speed_limit: limit }),
      enabled: params.enabled ?? before.enabled,
    };
    this.queues.set(params.id, after);
    this.sayQueueChanged(params.id);
    return this.queueSaid(after);
  }

  private deleteQueue(params: DeleteQueueParams): Record<string, never> {
    const queue = this.queue(params.id);
    if (queue.is_default) {
      throw new Refusal("conflict", "the default queue cannot be disabled or removed");
    }
    const held = this.rowsOfQueue(params.id);
    if (held.length > 0) {
      if (params.move_to === undefined || params.move_to === params.id) {
        throw new Refusal(
          "conflict",
          `queue ${String(params.id)} holds ${String(held.length)} download(s): move_to has to say where they go`,
        );
      }
      const target = this.queue(params.move_to);
      let place = this.places.get(target.id) ?? 0;
      this.queues.delete(params.id);
      this.places.delete(params.id);
      for (const row of held) {
        this.change(row.id, { queue: target.id, queue_position: place });
        place += 1;
      }
      this.places.set(target.id, place);
      this.send("queue.removed", this.queueSaid(queue));
      this.sayQueueChanged(target.id);
    } else {
      this.queues.delete(params.id);
      this.send("queue.removed", this.queueSaid(queue));
    }
    return {};
  }

  private reorderQueue(params: ReorderQueueParams): Record<string, never> {
    this.queue(params.id);
    const rows = this.rowsOfQueue(params.id);
    let order: DownloadSummary[];
    if (params.ids !== undefined) {
      const named = [...new Set(params.ids)].map((id) => {
        const row = this.rows.get(id);
        if (row === undefined) {
          throw new Refusal("not_found", `there is no download ${String(id)}`);
        }
        if ((row.queue ?? 1) !== params.id) {
          throw new Refusal(
            "bad_request",
            `download ${String(id)} is not in queue ${String(params.id)}`,
          );
        }
        return row;
      });
      order = [...named, ...rows.filter((row) => !named.includes(row))];
    } else if (params.move !== undefined) {
      const moved = this.rows.get(params.move.download);
      if (moved === undefined) {
        throw new Refusal("not_found", `there is no download ${String(params.move.download)}`);
      }
      if ((moved.queue ?? 1) !== params.id) {
        throw new Refusal(
          "bad_request",
          `download ${String(moved.id)} is not in queue ${String(params.id)}`,
        );
      }
      const others = rows.filter((row) => row.id !== moved.id);
      const to = Math.min(params.move.to, others.length);
      order = [...others.slice(0, to), moved, ...others.slice(to)];
    } else {
      throw new Refusal("bad_request", "exactly one of ids and move has to be given");
    }
    order.forEach((row, place) => {
      if (row.queue_position !== place) {
        this.change(row.id, { queue_position: place });
      }
    });
    this.places.set(params.id, order.length);
    return {};
  }

  /**
   * `queues.start` and `queues.stop`: the one word of each queue named. A stop takes the
   * queue's downloads at work out of their places: they are `queued` again, held by the queue.
   */
  private runQueues(ids: number[], running: boolean): IdsResult {
    const result: IdsResult = { accepted: [], refused: [] };
    for (const id of this.named(ids)) {
      const queue = this.queues.get(id);
      if (queue === undefined) {
        result.refused.push({
          id,
          error: refusalOf("not_found", `there is no queue ${String(id)}`),
        });
        continue;
      }
      if (queue.running !== running) {
        this.queues.set(id, { ...queue, running });
        if (!running) {
          for (const row of this.rowsOfQueue(id)) {
            if (AT_WORK.includes(row.state)) {
              this.change(row.id, { state: "queued" });
            }
          }
        }
        this.sayQueueChanged(id);
      }
      result.accepted.push(id);
    }
    return result;
  }

  // --- The categories (docs/phase-6-plan.md, sections 4.6 and 4.7) ---------------------------

  /** Every category, in their order. */
  private categoriesSaid(): Category[] {
    return [...this.categories.values()].sort(
      (left, right) => left.sort_order - right.sort_order || left.id - right.id,
    );
  }

  /** A category that must be there. */
  private category(id: number): Category {
    const category = this.categories.get(id);
    if (category === undefined) {
      throw new Refusal("not_found", `there is no category ${String(id)}`);
    }
    return category;
  }

  /**
   * The category a download is sorted into: the one named, else the one the ending of its name
   * belongs to, else the one the kind the server stated belongs to, else none.
   */
  private categoryFor(
    named: number | undefined,
    fileName: string,
    contentType: string | undefined,
  ): Category | undefined {
    if (named !== undefined) {
      return this.categories.get(named);
    }
    const ending = endingOf(fileName);
    const byEnding =
      ending === undefined
        ? undefined
        : this.categoriesSaid().find((category) => category.extensions.includes(ending));
    if (byEnding !== undefined) {
      return byEnding;
    }
    const kind = contentType?.split(";")[0]?.trim().toLowerCase();
    if (kind === undefined || kind === "") {
      return undefined;
    }
    return this.categoriesSaid().find((category) =>
      category.mime_prefixes.some((prefix) =>
        prefix.endsWith("/") ? kind.startsWith(prefix) : kind === prefix,
      ),
    );
  }

  /** An ending belongs to one category: one another has refuses the request. */
  private endingsMustBeFree(extensions: readonly string[], except?: number): void {
    for (const ending of extensions) {
      const owner = this.categoriesSaid().find(
        (category) => category.id !== except && category.extensions.includes(ending),
      );
      if (owner !== undefined) {
        throw new Refusal(
          "conflict",
          `the ending ${JSON.stringify(ending)} belongs to the category ${JSON.stringify(owner.name)} already`,
        );
      }
    }
  }

  private checkCategoryName(name: string, except?: number): void {
    if (name.length === 0 || name.length > 64) {
      throw new Refusal("bad_request", "name must be between 1 and 64 characters");
    }
    for (const category of this.categories.values()) {
      if (category.name === name && category.id !== except) {
        throw new Refusal("conflict", `a category is called ${JSON.stringify(name)} already`);
      }
    }
  }

  private createCategory(params: CreateCategoryParams): Category {
    this.checkCategoryName(params.name);
    const extensions = params.extensions ?? [];
    this.endingsMustBeFree(extensions);
    if (params.folder !== undefined && !isAbsolute(params.folder)) {
      throw new Refusal("path_invalid", "folder must be an absolute path");
    }
    const id = this.nextCategory;
    this.nextCategory += 1;
    const after = Math.max(
      0,
      ...[...this.categories.values()].map((category) => category.sort_order),
    );
    const category: Category = {
      id,
      name: params.name,
      ...(params.folder === undefined ? {} : { folder: params.folder }),
      extensions,
      mime_prefixes: params.mime_prefixes ?? [],
      ...(params.name_rule === undefined ? {} : { name_rule: params.name_rule }),
      ...(params.conflict_policy === undefined ? {} : { conflict_policy: params.conflict_policy }),
      is_builtin: false,
      sort_order: params.sort_order ?? after + 1,
    };
    this.categories.set(id, category);
    this.send("category.added", category);
    return category;
  }

  private updateCategory(params: UpdateCategoryParams): Category {
    const before = this.category(params.id);
    if (params.name !== undefined) {
      this.checkCategoryName(params.name, params.id);
    }
    if (params.extensions !== undefined) {
      this.endingsMustBeFree(params.extensions, params.id);
    }
    if (params.folder !== undefined && !isAbsolute(params.folder)) {
      throw new Refusal("path_invalid", "folder must be an absolute path");
    }
    const clears = params.clear ?? [];
    const folder = clears.includes("folder") ? undefined : (params.folder ?? before.folder);
    const rule = clears.includes("name_rule") ? undefined : (params.name_rule ?? before.name_rule);
    const policy = clears.includes("conflict_policy")
      ? undefined
      : (params.conflict_policy ?? before.conflict_policy);
    const after: Category = {
      id: before.id,
      name: params.name ?? before.name,
      ...(folder === undefined ? {} : { folder }),
      extensions: params.extensions ?? before.extensions,
      mime_prefixes: params.mime_prefixes ?? before.mime_prefixes,
      ...(rule === undefined ? {} : { name_rule: rule }),
      ...(policy === undefined ? {} : { conflict_policy: policy }),
      is_builtin: before.is_builtin,
      sort_order: params.sort_order ?? before.sort_order,
    };
    this.categories.set(params.id, after);
    this.send("category.updated", after);
    return after;
  }

  /** `categories.delete`: the category goes, and its downloads are of none from then on. */
  private deleteCategory(id: number): Record<string, never> {
    const category = this.category(id);
    if (category.is_builtin) {
      throw new Refusal("conflict", "a category that came with the program cannot be removed");
    }
    this.categories.delete(id);
    for (const row of this.rows.values()) {
      if (row.category === id) {
        const ofNone = { ...row };
        delete ofNone.category;
        this.rows.set(row.id, ofNone);
      }
    }
    this.send("category.removed", category);
    return {};
  }

  // --- The schedules (docs/phase-6-plan.md, sections 4.3 and 4.7) ----------------------------

  /** A schedule that must be there. */
  private schedule(id: number): Schedule {
    const schedule = this.schedules.get(id);
    if (schedule === undefined) {
      throw new Refusal("not_found", `there is no schedule ${String(id)}`);
    }
    return schedule;
  }

  /** What the engine holds a schedule to beside the form of its words. */
  private checkSchedule(schedule: Omit<Schedule, "id" | "enabled">): void {
    if (schedule.name.length === 0 || schedule.name.length > 64) {
      throw new Refusal("bad_request", "name must be between 1 and 64 characters");
    }
    if (schedule.on_complete === "sleep" || schedule.on_complete === "shutdown") {
      throw new Refusal(
        "unsupported",
        `this engine build does not serve on_complete ${schedule.on_complete}: it serves none and quit_app`,
      );
    }
    if (schedule.stop !== undefined && schedule.stop === schedule.start) {
      throw new Refusal("bad_request", "stop must be another time than start");
    }
    if (schedule.recurrence.kind === "once" && clockOf(schedule.start) <= Date.now()) {
      throw new Refusal(
        "bad_request",
        "start has passed: a schedule that fires once names a moment to come",
      );
    }
    for (const queue of schedule.queues) {
      if (!this.queues.has(queue)) {
        throw new Refusal("not_found", `there is no queue ${String(queue)}`);
      }
    }
  }

  private createSchedule(params: CreateScheduleParams): Schedule {
    const schedule: Schedule = {
      id: this.nextSchedule,
      name: params.name,
      start: params.start,
      ...(params.stop === undefined ? {} : { stop: params.stop }),
      recurrence: params.recurrence,
      queues: params.queues,
      on_start: params.on_start ?? {},
      on_complete: params.on_complete ?? "none",
      enabled: params.enabled ?? true,
    };
    this.checkSchedule(schedule);
    this.nextSchedule += 1;
    this.schedules.set(schedule.id, schedule);
    const said = withNextMoments(schedule);
    this.send("schedule.added", said);
    return said;
  }

  private updateSchedule(params: UpdateScheduleParams): Schedule {
    const before = this.schedule(params.id);
    const clears = params.clear ?? [];
    const { stop: stopBefore, ...rest } = before;
    const stop = clears.includes("stop") ? undefined : (params.stop ?? stopBefore);
    const onStart = params.on_start ?? before.on_start;
    const after: Schedule = {
      ...rest,
      name: params.name ?? before.name,
      start: params.start ?? before.start,
      ...(stop === undefined ? {} : { stop }),
      recurrence: params.recurrence ?? before.recurrence,
      queues: params.queues ?? before.queues,
      on_start: {
        ...(clears.includes("speed_limit") || onStart.speed_limit === undefined
          ? {}
          : { speed_limit: onStart.speed_limit }),
        ...(clears.includes("mode") || onStart.mode === undefined ? {} : { mode: onStart.mode }),
      },
      on_complete: params.on_complete ?? before.on_complete,
      enabled: params.enabled ?? before.enabled,
    };
    this.checkSchedule(after);
    this.schedules.set(params.id, after);
    const said = withNextMoments(after);
    this.send("schedule.updated", said);
    return said;
  }

  /**
   * Tells whoever follows the queues of a queue as it is now, with its counts. Its rows say
   * afresh whether the queue holds them, without a word of their own: whoever shows them reads
   * them again on the queue's word, as the engine has it.
   */
  private sayQueueChanged(id: number): void {
    const queue = this.queues.get(id);
    if (queue !== undefined) {
      for (const row of this.rowsOfQueue(id)) {
        this.rows.set(row.id, this.withHeld(row));
      }
      this.send("queue.updated", this.queueSaid(queue));
    }
  }

  /**
   * A window of a list, as the engine reads one (docs/api.md, section 1.9): the downloads in the
   * states asked for whose name or address holds the text, sorted by the key and then by their
   * numbers, a descending list being the ascending one read from its end.
   */
  private list(params: ListParams): ListResult {
    if (
      !Number.isInteger(params.length) ||
      params.length < 0 ||
      params.length > LIMITS.listWindow
    ) {
      throw new Refusal("bad_request", "length must be between 0 and 500");
    }
    const offset = params.offset ?? 0;
    if (!Number.isInteger(offset) || offset < 0) {
      throw new Refusal("bad_request", "offset must be a whole number that is not negative");
    }
    const text = params.text ?? "";
    if (new TextEncoder().encode(text).length > LIMITS.listTextBytes) {
      throw new Refusal("bad_request", "text must be at most 1024 bytes long");
    }
    // A list of one queue is in the queue's order unless a sort is named.
    const sort = params.sort ?? (params.queue === undefined ? "added" : "position");
    const key = (row: DownloadSummary): number | string => {
      switch (sort) {
        case "position":
          return row.queue_position ?? 0;
        case "added":
          return row.added_at;
        case "name":
          return (row.file_name ?? "").toLowerCase();
        case "size":
          // A size that is not known comes before every size that is.
          return row.total_size ?? -1;
        case "state":
          return row.state;
        case "completed":
          // A download that is not complete comes before every one that is.
          return row.completed_at ?? -1;
      }
    };
    const looked = text.toLowerCase();
    const matching = [...this.rows.values()]
      .filter((row) => params.queue === undefined || (row.queue ?? 1) === params.queue)
      .filter((row) => params.category === undefined || row.category === params.category)
      .filter((row) => params.states === undefined || params.states.includes(row.state))
      .filter(
        (row) =>
          looked === "" ||
          (row.file_name ?? "").toLowerCase().includes(looked) ||
          row.url.toLowerCase().includes(looked),
      )
      .sort((left, right) => {
        const [first, second] = [key(left), key(right)];
        if (first !== second) {
          return first < second ? -1 : 1;
        }
        return left.id - right.id;
      });
    if (params.order === "descending") {
      matching.reverse();
    }
    return { rows: matching.slice(offset, offset + params.length), matching: matching.length };
  }

  private counts(): DownloadCounts {
    const counts: DownloadCounts = {
      all: this.rows.size,
      queued: 0,
      connecting: 0,
      downloading: 0,
      waiting_retry: 0,
      needs_attention: 0,
      paused: 0,
      stopped: 0,
      verifying: 0,
      processing: 0,
      completed: 0,
      failed: 0,
    };
    for (const row of this.rows.values()) {
      counts[row.state] += 1;
    }
    return counts;
  }
}
