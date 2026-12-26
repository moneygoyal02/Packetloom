import type { Category, DownloadSummary, Queue, Schedule } from "@dlm/protocol";

import type { EngineConnection } from "../bridge/engine";
import { DetailStore } from "./detailStore";
import { Announcer } from "./announcer";
import { CommandRunner } from "./commandRunner";
import { CountsStore } from "./countsStore";
import { GROUP_STATES, countOf, isAtWork } from "./groups";
import { ListStore, sameDownloads, textThatFinds } from "./listStore";
import { Jobs } from "./jobs";
import { Thumbnails } from "./media";
import { Mover } from "./moving";
import { nameOf } from "./names";
import { ProgressStore } from "./progressStore";
import { CATEGORIES, QUEUES, RecordStore, SCHEDULES } from "./recordStore";
import { SelectionStore } from "./selectionStore";
import type { Visibility } from "./visibility";

/**
 * The page's data about the downloads, and what keeps it right: the list, the counts and the
 * numbers at work (docs/phase-5b-plan.md, sections 4.2 and 4.3). No component is needed for
 * any of it.
 *
 * **While the page can be seen** it follows the downloads and their numbers. An event for a row
 * that is held changes that row; an event that can change which downloads there are, or how
 * many of a state, makes the list and the counts out of date, and they are read again, at most
 * twice a second however many events arrive.
 *
 * **While it cannot be seen** it follows neither and asks for nothing: the engine is told to
 * stop sending both, and makes no numbers for a page nobody looks at. When the page is seen
 * again it follows first and reads then, so that no change falls between the two.
 *
 * **When the engine says that events were lost,** nothing the page holds is known to be right:
 * the numbers are forgotten, and the list and the counts are read again.
 *
 * **When the counts disagree with the rows,** the rows are read again. The counts come by a
 * request and the rows are kept right by events, and an event can fail to reach the page
 * where a request does not: seen on a runner of the workflow, where a download that
 * finished while the page was starting stayed shown as being checked for as long as the
 * window was open (docs/roadmap.md, D96). The rows the page holds are among all the
 * downloads, so more of them at work than the counts know of means that the rows are out of
 * date. The two are compared whenever either of them has been read: each comes by a request
 * of its own, the engine answers the two beside each other, and the counts can be there
 * before the first rows are. The check costs one reading of the list at the most for each
 * reading of the counts, and nothing while the two agree.
 *
 * **What is selected** is held here too, by the numbers of the downloads, with what a command
 * did and what is said of it (docs/phase-5b-plan.md, section 4.4). A download that is selected,
 * or has the keys, is followed: when its state changes, that is said to whoever listens.
 *
 * **The queues, the schedules and the categories** are held beside the downloads (Phase 6,
 * subphase 6F; docs/phase-6-plan.md, section 4.8), each read in one request and kept right by
 * its events while the page can be seen. A queue that changed has the list read again, so that
 * the rows it shows say afresh whether their queue holds them, however far down the list they
 * stand (docs/roadmap.md, D104); at most twice a second, however many queues change. The
 * counts of a queue change with its downloads, of which no event of the queue tells: the
 * queues are read again, as the counts of the states are, when a download was added, removed
 * or entered another state, at most twice a second.
 */
export class DownloadsData {
  readonly detail: DetailStore;
  readonly list: ListStore;
  readonly counts: CountsStore;
  readonly progress: ProgressStore;
  readonly selection: SelectionStore;
  readonly commands: CommandRunner;
  readonly announcer: Announcer;
  readonly queues: RecordStore<Queue>;
  readonly schedules: RecordStore<Schedule>;
  readonly categories: RecordStore<Category>;
  readonly moving: Mover;
  /** The thumbnails of the media the downloads are, kept in memory (Phase 8, subphase 8D). */
  readonly thumbnails: Thumbnails;
  /** The jobs of the media manager (Phase 9, subphase 9C). */
  readonly jobs: Jobs;

  private readonly connection: EngineConnection;
  /** Whether the page can be seen, as the document says; the settings' monitor follows it too. */
  readonly visibility: Visibility;
  private started = false;
  /** Counts the starts and the stops, so that a start that was overtaken by a stop ends. */
  private run = 0;
  /** Whether the page is to follow the downloads: it can be seen, and has been started. */
  private following = false;
  /**
   * Whether the engine is being followed, so that what is read is kept right by what arrives.
   * Nothing is read before that: what the list is asked for meanwhile is read when it holds.
   */
  private mayRead = false;
  /** Counts every turn from seen to unseen and back, so that a turn that was overtaken ends. */
  private turn = 0;
  /** What ends the listeners of the events that are followed while the page can be seen. */
  private listeners: (() => void)[] = [];
  /** What ends everything else that `start` began. */
  private endings: (() => void)[] = [];
  /** How many readings of the counts have arrived. */
  private countsReadings = 0;
  /** The reading of the counts the rows were last read again for, so that they are once. */
  private rowsReadAgainFor = 0;

  constructor(connection: EngineConnection, visibility: Visibility) {
    this.connection = connection;
    this.visibility = visibility;
    const mayRead = () => this.mayRead && visibility.isVisible();
    this.detail = new DetailStore(connection, mayRead);
    this.list = new ListStore(connection, mayRead);
    this.counts = new CountsStore(connection, mayRead);
    this.progress = new ProgressStore();
    this.selection = new SelectionStore();
    this.commands = new CommandRunner(connection);
    this.announcer = new Announcer();
    this.queues = new RecordStore(connection, mayRead, QUEUES);
    this.schedules = new RecordStore(connection, mayRead, SCHEDULES);
    this.categories = new RecordStore(connection, mayRead, CATEGORIES);
    this.moving = new Mover(connection);
    this.thumbnails = new Thumbnails(connection);
    this.jobs = new Jobs(connection);
    this.list.window.subscribe((now, before) => {
      // Another group, another text, another queue or another category is another set of
      // downloads. What was selected of the one before may not be in it, and a command must
      // not reach what nobody sees.
      if (!sameDownloads(now.query, before.query)) {
        this.selection.clear();
      }
      // What the list has read of a selected download is newer than what was kept of it.
      if (now.phase === "ready") {
        this.selection.refreshed((id) => this.list.rows.get(id));
        this.reconcileRowsWithTheCounts();
      }
    });
    this.counts.state.subscribe((now, before) => {
      if (now.counts !== null && now.counts !== before.counts) {
        this.countsReadings += 1;
        this.reconcileRowsWithTheCounts();
      }
    });
  }

  /**
   * Begins to keep the data right, once: a call while it is being kept right does nothing. It
   * does not reject: where the engine cannot be followed, the list says so.
   */
  async start(): Promise<void> {
    if (this.started) {
      return;
    }
    this.started = true;
    this.run += 1;
    const run = this.run;
    let endLost: () => void;
    try {
      // Sent under no topic: listening is all there is to do, and nothing is asked for it.
      endLost = await this.connection.on("events.lost", () => {
        this.lost();
      });
    } catch (error) {
      if (run === this.run) {
        // Nothing was begun: a later call begins from nothing.
        this.started = false;
        this.list.failed(messageOf(error));
      }
      return;
    }
    if (run !== this.run) {
      // It was stopped before it had begun.
      endLost();
      return;
    }
    this.endings.push(
      endLost,
      this.visibility.onChange((visible) => {
        if (visible) {
          void this.seen();
        } else {
          this.unseen();
        }
      }),
    );
    if (this.visibility.isVisible()) {
      await this.seen();
    }
  }

  /**
   * Tries again what failed, for a user who asks for it: to follow the engine where it is not
   * followed, and to read the list and the counts where it is. A page that cannot be seen
   * tries nothing; it follows and reads when it is seen.
   */
  async tryAgain(): Promise<void> {
    if (!this.started) {
      await this.start();
      return;
    }
    if (!this.visibility.isVisible()) {
      return;
    }
    if (!this.following) {
      await this.seen();
      return;
    }
    this.list.readAgain();
    this.counts.readAgain();
  }

  /**
   * Shows one download in the list, for a user who asks where it is: the list is asked for
   * every download whose address holds the address of this one, and the download is selected.
   * The engine has no word for where a download stands in a list, so the list is made short
   * enough to hold it in sight.
   */
  show(row: DownloadSummary): void {
    // Asked for first: another part of the list clears what was selected in the one before.
    this.list.setQuery({ group: "all", text: textThatFinds(row), queue: null, category: null });
    this.selection.only(row);
  }

  /**
   * Downloads were added. Where the part of the list that is shown cannot hold them, because
   * it is a group their state is not in, is searched for a text, or is one queue or one
   * category and not all of theirs, all downloads are shown: who adds a download sees it in
   * the list. What is shown is left as it is where it holds them.
   */
  makeRoomFor(rows: readonly DownloadSummary[]): void {
    const { group, text, queue, category } = this.list.window.getState().query;
    const states = GROUP_STATES[group];
    const held =
      text === "" &&
      (states === null || rows.every((row) => states.includes(row.state))) &&
      (queue === null || rows.every((row) => row.queue === queue)) &&
      (category === null || rows.every((row) => row.category === category));
    if (!held) {
      this.list.setQuery({ group: "all", text: "", queue: null, category: null });
    }
  }

  /** Ends everything `start` began. The data stays as it is. */
  stop(): void {
    this.unseen();
    for (const end of this.endings.splice(0)) {
      end();
    }
    this.started = false;
    this.run += 1;
  }

  /**
   * Has the rows read again where they hold more downloads at work than the engine counts: the
   * counts are newer than the rows then, and the word that would have brought the rows up to
   * date did not arrive. Called when either has been read; the rows are read again once for
   * a reading of the counts, however many times the two are compared.
   */
  private reconcileRowsWithTheCounts(): void {
    const counts = this.counts.state.getState().counts;
    if (counts === null || this.rowsReadAgainFor === this.countsReadings) {
      return;
    }
    const atWorkAmongTheCounts = countOf("at_work", counts);
    let atWorkAmongTheRows = 0;
    for (const id of this.list.rows.keys()) {
      const row = this.list.rows.get(id);
      if (row !== undefined && isAtWork(row.state)) {
        atWorkAmongTheRows += 1;
        if (atWorkAmongTheRows > atWorkAmongTheCounts) {
          this.rowsReadAgainFor = this.countsReadings;
          this.list.everythingIsStale();
          return;
        }
      }
    }
  }

  private async seen(): Promise<void> {
    if (this.following) {
      return;
    }
    this.following = true;
    this.turn += 1;
    const turn = this.turn;

    const begun = await Promise.allSettled([
      this.connection.on("download.added", () => {
        this.list.added();
        this.counts.stale();
        // The counts of its queue changed; no event of the queue says so.
        this.queues.stale();
      }),
      this.connection.on("download.updated", (row) => {
        // A download that is selected or has the keys is followed: a change of its state is
        // said. Of every other download the row on screen says what there is to say.
        this.detail.changed(row.id);
        if (this.selection.updated(row) !== null) {
          this.announcer.stateChanged(row.id, nameOf(row), row.state);
        }
        if (this.list.updated(row)) {
          this.counts.stale();
          this.queues.stale();
        }
      }),
      this.connection.on("download.removed", (row) => {
        this.detail.removed(row.id);
        this.selection.removed(row.id);
        this.thumbnails.forget(row.id);
        this.list.removed();
        this.counts.stale();
        this.queues.stale();
      }),
      // A thumbnail the engine took from a file (Phase 9, subphase 9C): the picture that was
      // asked for and not there is asked for again.
      this.jobs.follow((job) => {
        if (job.kind === "thumbnail" && job.state === "completed" && job.download !== undefined) {
          this.thumbnails.again(job.download);
        }
      }),
      this.connection.on("download.progress", (data) => {
        this.detail.progress(data);
        this.progress.message(data);
      }),
      this.queues.follow(),
      this.schedules.follow(),
      this.categories.follow(),
      // A queue that changed can have let its downloads go, or taken them back: the rows say
      // whether their queue holds them, and the counts of the states can have changed.
      this.connection.on("queue.updated", () => {
        this.list.everythingIsStale();
        this.counts.stale();
      }),
    ]);
    const listeners: (() => void)[] = [];
    let failure: string | null = null;
    for (const outcome of begun) {
      if (outcome.status === "fulfilled") {
        listeners.push(outcome.value);
      } else {
        failure ??= messageOf(outcome.reason);
      }
    }

    if (turn !== this.turn || failure !== null) {
      // The page was hidden again while the engine was being told, or the engine could not be
      // told: nothing stays behind that listens.
      for (const end of listeners) {
        end();
      }
      if (turn === this.turn && failure !== null) {
        this.following = false;
        this.list.failed(failure);
      }
      return;
    }
    this.listeners = listeners;
    // Followed first and read then, so that no change falls between the two. What the list
    // was asked for before this is read with it, once.
    this.mayRead = true;
    this.detail.refresh();
    this.list.readAgain();
    this.counts.readAgain();
    this.queues.readAgain();
    this.schedules.readAgain();
    this.categories.readAgain();
  }

  private unseen(): void {
    if (!this.following) {
      return;
    }
    this.following = false;
    this.mayRead = false;
    this.turn += 1;
    for (const end of this.listeners.splice(0)) {
      end();
    }
    // The numbers of a moment ago are not the numbers of the moment the page is seen again.
    this.progress.clear();
    this.detail.hidden();
    this.list.hidden();
    this.counts.hidden();
    this.queues.hidden();
    this.schedules.hidden();
    this.categories.hidden();
    // Nor is what waited to be said: the page says what is so when it is seen again.
    this.announcer.forget();
  }

  private lost(): void {
    this.progress.clear();
    this.detail.refresh();
    this.list.everythingIsStale();
    this.counts.stale();
    this.queues.stale();
    this.schedules.stale();
    this.categories.stale();
  }
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
