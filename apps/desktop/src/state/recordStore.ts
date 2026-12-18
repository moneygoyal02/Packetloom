import type { Category, EventMap, EventName, MethodName, Queue, Schedule } from "@dlm/protocol";
import { createStore, type StoreApi } from "zustand/vanilla";

import { EngineError, type EngineConnection } from "../bridge/engine";
import { Reader } from "./reader";

/**
 * What the page holds of the records of one kind: the queues, the schedules or the categories
 * (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8).
 */
export interface Records<T> {
  /** The records, in the order the engine lists them. */
  readonly rows: readonly T[];
  /**
   * `loading`: the engine has not answered yet. `ready`: the rows are held. `failed`: the last
   * reading failed, and `failure` says why; what was held before it is still held.
   * `not_served`: this engine does not serve records of this kind, and the page says so.
   */
  readonly phase: "loading" | "ready" | "failed" | "not_served";
  readonly failure: string | null;
}

/** A record the engine numbers. */
interface Numbered {
  readonly id: number;
}

/** The words of one kind of record: how its list is asked for, and the events that tell of it. */
export interface RecordKind<T extends Numbered, L extends MethodName> {
  readonly list: L;
  /** The rows out of what the list answers with. */
  readonly rowsOf: (result: unknown) => readonly T[];
  readonly added: EventName;
  readonly updated: EventName;
  readonly removed: EventName;
}

export const QUEUES: RecordKind<Queue, "queues.list"> = {
  list: "queues.list",
  rowsOf: (result) => (result as { queues: readonly Queue[] }).queues,
  added: "queue.added",
  updated: "queue.updated",
  removed: "queue.removed",
};

export const SCHEDULES: RecordKind<Schedule, "schedules.list"> = {
  list: "schedules.list",
  rowsOf: (result) => (result as { schedules: readonly Schedule[] }).schedules,
  added: "schedule.added",
  updated: "schedule.updated",
  removed: "schedule.removed",
};

export const CATEGORIES: RecordKind<Category, "categories.list"> = {
  list: "categories.list",
  rowsOf: (result) => (result as { categories: readonly Category[] }).categories,
  added: "category.added",
  updated: "category.updated",
  removed: "category.removed",
};

/**
 * The records of one kind, as the page holds them: read in one request, and kept right by the
 * three events of their kind while the page can be seen.
 *
 * An event that changes a record changes it in place, at no cost in requests: a thousand
 * `queue.updated` in a second cost no reading. An event that adds a record, or removes one, has
 * the list read again, so that the records stand in the engine's order; at most twice a second,
 * however many arrive. Nothing is read while the page cannot be seen.
 *
 * An engine that does not serve records of this kind refuses their list as `unsupported`: the
 * store says so, and asks no more.
 */
export class RecordStore<T extends Numbered> {
  readonly state: StoreApi<Records<T>>;

  private readonly connection: EngineConnection;
  private readonly kind: RecordKind<T, MethodName>;
  private readonly reader: Reader;
  /** Counts the readings, so that an answer for an earlier one is dropped. */
  private generation = 0;

  constructor(
    connection: EngineConnection,
    visible: () => boolean,
    kind: RecordKind<T, MethodName>,
  ) {
    this.connection = connection;
    this.kind = kind;
    this.state = createStore<Records<T>>()(() => ({ rows: [], phase: "loading", failure: null }));
    this.reader = new Reader({ read: () => this.readTheRows(), visible });
  }

  /** The record with this number, where it is held. */
  byId(id: number): T | undefined {
    return this.state.getState().rows.find((row) => row.id === id);
  }

  /** Reads the records again without waiting. */
  readAgain(): void {
    if (this.state.getState().phase !== "not_served") {
      this.reader.atOnce();
    }
  }

  /** Something arrived that can have changed which records there are, or their order. */
  stale(): void {
    if (this.state.getState().phase !== "not_served") {
      this.reader.stale();
    }
  }

  /** The page cannot be seen: nothing is read until it can be, and it is read again then. */
  hidden(): void {
    this.reader.hidden();
  }

  /** Whether a reading is under way or waited for. */
  isBusy(): boolean {
    return this.reader.isBusy();
  }

  /**
   * Follows the events of the kind. Resolves with what ends that, or rejects where the engine
   * could not be told.
   */
  async follow(): Promise<() => void> {
    const endings = await Promise.all([
      this.connection.on(this.kind.added, () => {
        this.stale();
      }),
      this.connection.on(this.kind.updated, (data: EventMap[EventName]) => {
        this.updated(data as unknown as T);
      }),
      this.connection.on(this.kind.removed, (data: EventMap[EventName]) => {
        this.removed((data as unknown as T).id);
      }),
    ]);
    return () => {
      for (const end of endings) {
        end();
      }
    };
  }

  /** A record changed: it is replaced where it is held, and read where it is not. */
  updated(row: T): void {
    const { rows } = this.state.getState();
    const at = rows.findIndex((held) => held.id === row.id);
    if (at < 0) {
      this.stale();
      return;
    }
    this.state.setState({ rows: rows.map((held, index) => (index === at ? row : held)) });
  }

  /** A record was removed: it is taken out of what is held. */
  removed(id: number): void {
    const { rows } = this.state.getState();
    if (rows.some((held) => held.id === id)) {
      this.state.setState({ rows: rows.filter((held) => held.id !== id) });
    }
  }

  private async readTheRows(): Promise<void> {
    this.generation += 1;
    const generation = this.generation;
    try {
      const result: unknown = await this.connection.call(this.kind.list as "queues.list");
      if (generation === this.generation) {
        this.state.setState({ rows: this.kind.rowsOf(result), phase: "ready", failure: null });
      }
    } catch (error) {
      if (generation !== this.generation) {
        return;
      }
      if (error instanceof EngineError && error.code === "unsupported") {
        this.state.setState({ rows: [], phase: "not_served", failure: error.message });
        return;
      }
      this.state.setState({
        phase: "failed",
        failure: error instanceof Error ? error.message : String(error),
      });
    }
  }
}
