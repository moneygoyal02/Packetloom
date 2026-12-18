import type { ErrorBody } from "@dlm/protocol";

import { EngineError, type EngineConnection } from "../bridge/engine";

/** What became of moving downloads to another queue. */
export interface MovedToQueue {
  /** How many were moved. */
  readonly moved: number;
  /** The downloads the engine did not move, each with its reason, in the order they were named. */
  readonly refused: readonly { readonly id: number; readonly error: ErrorBody }[];
}

function bodyOf(error: unknown): ErrorBody {
  if (error instanceof EngineError) {
    return {
      code: error.code === "transport" ? "engine_unavailable" : error.code,
      message: error.message,
      retryable: error.retryable,
    };
  }
  return {
    code: "internal",
    message: error instanceof Error ? error.message : String(error),
    retryable: false,
  };
}

/**
 * Tells the engine to move downloads: one within its queue, to a place counted from 0, or
 * several to another queue, at its end (Phase 6, subphase 6F; docs/phase-6-plan.md, section
 * 4.8). The engine orders the queues and says what became of each download as an event, like
 * every other change; nothing here moves a row.
 */
export class Mover {
  private readonly connection: EngineConnection;

  constructor(connection: EngineConnection) {
    this.connection = connection;
  }

  /**
   * Moves one download to a place within its queue. One beyond the last is the end. Rejects
   * with the engine's reason where it refuses.
   */
  async moveWithin(queue: number, download: number, to: number): Promise<void> {
    await this.connection.call("queues.reorder", { id: queue, move: { download, to } });
  }

  /**
   * Moves downloads to a queue, each at its end, in the order they are named. A download the
   * engine refuses is counted and the others are moved all the same.
   */
  async moveToQueue(ids: readonly number[], queue: number): Promise<MovedToQueue> {
    let moved = 0;
    const refused: { id: number; error: ErrorBody }[] = [];
    for (const id of ids) {
      try {
        await this.connection.call("downloads.update", { id, queue });
        moved += 1;
      } catch (error) {
        refused.push({ id, error: bodyOf(error) });
      }
    }
    return { moved, refused };
  }
}
