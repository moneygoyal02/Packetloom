import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { FakeEngine } from "../test/fakeEngine";
import { STALE_READ_INTERVAL_MS } from "./reader";
import { QUEUES, RecordStore, SCHEDULES } from "./recordStore";
import { ManualVisibility } from "./visibility";

function setup(engine = new FakeEngine()) {
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const visibility = new ManualVisibility(true);
  const queues = new RecordStore(connection, () => visibility.isVisible(), QUEUES);
  return { engine, connection, visibility, queues };
}

/** Lets every answer that is on its way arrive. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 10; turn += 1) {
    await Promise.resolve();
  }
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the records of one kind, as the page holds them (Phase 6, subphase 6F)", () => {
  it("reads them in one request, in the engine's order, and follows their events", async () => {
    const { engine, connection, queues } = setup();
    await connection.call("queues.create", { name: "Night", priority: "low" });

    await queues.follow();
    queues.readAgain();
    await settle();

    expect(queues.state.getState()).toMatchObject({ phase: "ready", failure: null });
    expect(queues.state.getState().rows.map((queue) => queue.name)).toEqual(["Downloads", "Night"]);
    expect(engine.count("queues.list")).toBe(1);
    expect(engine.following()).toEqual(["queues"]);
    expect(queues.byId(2)?.name).toBe("Night");
  });

  it("changes a record in place on its event, at no cost in requests, however many arrive", async () => {
    const { engine, connection, queues } = setup();
    await connection.call("queues.create", { name: "Night" });
    await queues.follow();
    queues.readAgain();
    await settle();
    const lists = engine.count("queues.list");

    for (let turn = 0; turn < 1000; turn += 1) {
      await connection.call("queues.update", { id: 2, name: `Night ${String(turn)}` });
    }
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS * 3);

    expect(queues.byId(2)?.name).toBe("Night 999");
    expect(engine.count("queues.list")).toBe(lists);
  });

  it("reads the list again, a bounded number of times, when a record is added, and takes one out when it is removed", async () => {
    const { engine, connection, queues } = setup();
    await queues.follow();
    queues.readAgain();
    await settle();
    const lists = engine.count("queues.list");

    for (let turn = 0; turn < 20; turn += 1) {
      await connection.call("queues.create", { name: `Queue ${String(turn)}` });
    }
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS * 3);

    expect(queues.state.getState().rows).toHaveLength(21);
    expect(engine.count("queues.list") - lists).toBeLessThanOrEqual(3);

    await connection.call("queues.delete", { id: 2 });
    expect(queues.byId(2)).toBeUndefined();
    expect(queues.state.getState().rows).toHaveLength(20);
  });

  it("asks for nothing while the page cannot be seen, and reads when it can", async () => {
    const { engine, connection, visibility, queues } = setup();
    await queues.follow();
    visibility.set(false);
    queues.readAgain();
    await settle();
    expect(engine.count("queues.list")).toBe(0);
    await connection.call("queues.create", { name: "Night" });
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS * 3);
    expect(engine.count("queues.list")).toBe(0);

    visibility.set(true);
    queues.readAgain();
    await settle();

    expect(engine.count("queues.list")).toBe(1);
    expect(queues.state.getState().rows).toHaveLength(2);
  });

  it("says that the engine does not serve records of its kind, and asks no more", async () => {
    const engine = new FakeEngine();
    engine.failNext(
      "schedules.list",
      "unsupported",
      "this engine build does not serve schedules.list",
    );
    const connection = new EngineConnection(engine, { name: "test", version: "1" });
    const schedules = new RecordStore(connection, () => true, SCHEDULES);

    schedules.readAgain();
    await settle();

    expect(schedules.state.getState()).toEqual({
      rows: [],
      phase: "not_served",
      failure: "this engine build does not serve schedules.list",
    });
    schedules.readAgain();
    schedules.stale();
    await settle();
    expect(engine.count("schedules.list")).toBe(1);
  });

  it("keeps what it holds when a reading fails, and says why", async () => {
    const { engine, queues } = setup();
    queues.readAgain();
    await settle();
    expect(queues.state.getState().rows).toHaveLength(1);

    engine.failNext("queues.list", "internal", "the database did not answer");
    queues.readAgain();
    await settle();

    expect(queues.state.getState()).toMatchObject({
      phase: "failed",
      failure: "the database did not answer",
    });
    expect(queues.state.getState().rows).toHaveLength(1);
  });
});
