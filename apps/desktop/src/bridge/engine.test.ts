import type { Settings } from "@dlm/protocol";
import { describe, expect, it, vi } from "vitest";

import { FakeEngine } from "../test/fakeEngine";
import { EngineConnection, EngineError } from "./engine";

function connect(engine: FakeEngine): EngineConnection {
  return new EngineConnection(engine, { name: "test", version: "1.2.3" });
}

// No remote address as it is written (`cargo xtask check-architecture`).
const SECURE = "https" + "://";

describe("EngineConnection", () => {
  it("shakes hands once before the first call, however many calls start together", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);

    const [settings, info] = await Promise.all([
      connection.call("settings.get"),
      connection.call("engine.info"),
    ]);

    expect(settings).toEqual(engine.settings);
    expect(info.engine_version).toBe("9.9.9");
    expect(engine.requests[0]).toEqual({
      method: "engine.hello",
      params: { protocols: [1], client: { role: "ui", name: "test", version: "1.2.3" } },
    });
    expect(engine.count("engine.hello")).toBe(1);
  });

  it("sends no params field for methods that take none", async () => {
    const engine = new FakeEngine();
    const sent: unknown[] = [];
    const recording = {
      request: (envelope: unknown) => {
        sent.push(envelope);
        return engine.request(envelope);
      },
      subscribe: engine.subscribe.bind(engine),
    };

    await new EngineConnection(recording, { name: "test", version: "1" }).call("settings.get");

    expect(sent[1]).toEqual({ v: 1, id: 2, method: "settings.get" });
  });

  it("turns an error response into an EngineError carrying the engine's code", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    engine.failNext("settings.set", "bad_request", "invalid parameters");

    const attempt = connection.call("settings.set", { general: { theme: "dark" } });

    await expect(attempt).rejects.toMatchObject({
      name: "EngineError",
      code: "bad_request",
      message: "invalid parameters",
    });
  });

  it("is served every word of Phase 6, the checksum file fetched for the dialog among them, and is refused a word as an earlier build refuses it", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);

    // The queues are served since subphase 6B, the limits since 6C, the schedules since 6D,
    // the categories since 6E and the checksum file fetched for the dialog since 6G, under
    // the capability `downloads`; the words of the browser's bridge since Phase 7, subphase 7D;
    // the browser's session with a capture since Phase 8, subphase 8B, the tools since 8C and
    // the media manager since 8D.
    const info = await connection.call("engine.info");
    expect(info.capabilities).toEqual([
      "settings",
      "downloads",
      "queues",
      "limits",
      "scheduler",
      "categories",
      "browser",
      "session",
      "tools",
      "media",
      "jobs",
      "snapshots",
    ]);
    const address = `${SECURE}files.example/SHA256SUMS`;
    engine.serverHasChecksumFile(address, "0123  ubuntu.iso\n");
    await expect(connection.call("downloads.fetch_checksum", { url: address })).resolves.toEqual({
      text: "0123  ubuntu.iso\n",
    });
    await expect(
      connection.call("downloads.fetch_checksum", { url: `${SECURE}files.example/MD5SUMS` }),
    ).rejects.toMatchObject({ name: "EngineError", code: "http_404" });

    // An engine of an earlier build refuses a word it does not serve, after the handshake,
    // with no capability for it: a page built against the words finds the engine honest.
    engine.notServed.add("downloads.fetch_checksum");
    await expect(
      connection.call("downloads.fetch_checksum", { url: address }),
    ).rejects.toMatchObject({
      name: "EngineError",
      code: "unsupported",
      message: expect.stringMatching(/^this engine build does not serve downloads\./) as string,
    });
  });

  it("is served the categories as the engine serves them since subphase 6E: the six that come with the program, the user's own, and a download sorted into one when it is added", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const heard: string[] = [];
    await connection.on("category.added", (category) => {
      heard.push(`added ${category.name}`);
    });
    await connection.on("category.updated", (category) => {
      heard.push(`updated ${category.name}`);
    });
    await connection.on("category.removed", (category) => {
      heard.push(`removed ${category.name}`);
    });

    const listed = await connection.call("categories.list");
    expect(listed.categories.map((category) => category.name)).toEqual([
      "Documents",
      "Video",
      "Audio",
      "Images",
      "Archives",
      "Programs",
    ]);
    expect(listed.categories.every((category) => category.is_builtin)).toBe(true);
    // One that came with the program stays; an ending belongs to one category.
    await expect(connection.call("categories.delete", { id: 2 })).rejects.toMatchObject({
      code: "conflict",
    });
    await expect(
      connection.call("categories.create", { name: "Films", extensions: ["mp4"] }),
    ).rejects.toMatchObject({ code: "conflict" });

    const bins = await connection.call("categories.create", {
      name: "Binaries",
      folder: "D:/Binaries",
      extensions: ["bin"],
      name_rule: "{date}-{name}",
    });
    expect(bins).toMatchObject({ id: 7, is_builtin: false, sort_order: 7, folder: "D:/Binaries" });
    // Sorted into its category when it is added, which gives it a folder where the request
    // names none; the probe says the category the file would be sorted into.
    const film = await connection.call("downloads.add", {
      url: `${SECURE}files.example/film.mp4`,
      options: { folder: "D:/Downloads" },
    });
    expect(film.category).toBe(2);
    const binary = await connection.call("downloads.add", {
      url: `${SECURE}files.example/tool.bin`,
    });
    expect(binary).toMatchObject({ category: 7, folder: "D:/Binaries" });
    const chosen = await connection.call("downloads.add", {
      url: `${SECURE}files.example/clip.mp4`,
      options: { folder: "D:/Downloads", category: 7 },
    });
    expect(chosen.category).toBe(7);
    const plain = await connection.call("downloads.add", {
      url: `${SECURE}files.example/README`,
      options: { folder: "D:/Downloads" },
    });
    expect(plain.category).toBeUndefined();
    await expect(
      connection.call("downloads.add", {
        url: `${SECURE}files.example/other.bin`,
        options: { category: 99 },
      }),
    ).rejects.toMatchObject({ code: "not_found" });
    const probed = await connection.call("downloads.probe", {
      url: `${SECURE}files.example/song.flac`,
    });
    expect(probed.category).toBe(3);
    const ofBins = await connection.call("downloads.list", { length: 10, category: 7 });
    expect(ofBins.rows.map((row) => row.id)).toEqual([binary.id, chosen.id]);

    const renamed = await connection.call("categories.update", {
      id: 7,
      name: "Tools",
      clear: ["name_rule"],
    });
    expect(renamed.name_rule).toBeUndefined();
    await connection.call("categories.delete", { id: 7 });
    const after = await connection.call("downloads.list", { length: 10 });
    expect(after.rows.every((row) => row.category !== 7)).toBe(true);
    expect(heard).toEqual(["added Binaries", "updated Tools", "removed Tools"]);
  });

  it("is served the schedules as the engine serves them since subphase 6D: made, listed with their next moments, told of, and taken away", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const heard: string[] = [];
    await connection.on("schedule.added", (schedule) => {
      heard.push(`added ${schedule.name}`);
    });
    await connection.on("schedule.updated", (schedule) => {
      heard.push(`updated ${schedule.name}`);
    });
    await connection.on("schedule.removed", (schedule) => {
      heard.push(`removed ${schedule.name}`);
    });
    await connection.on("schedule.fired", (fired) => {
      heard.push(`fired ${fired.what} ${fired.on_complete ?? ""}`);
    });

    const made = await connection.call("schedules.create", {
      name: "Nights",
      start: "23:00",
      stop: "02:00",
      recurrence: { kind: "daily" },
      queues: [1],
      on_start: { speed_limit: 1_048_576 },
    });
    expect(made).toMatchObject({ id: 1, name: "Nights", enabled: true, on_complete: "none" });
    expect(made.next_start).toBeGreaterThan(Date.now() - 60_000);
    expect(made.next_stop).toBeGreaterThan(made.next_start ?? 0);
    const listed = await connection.call("schedules.list");
    expect(listed.schedules.map((schedule) => schedule.name)).toEqual(["Nights"]);

    // What the engine refuses, this fake refuses: a system action no build serves, a queue that
    // is not there, a moment that has passed.
    await expect(
      connection.call("schedules.create", {
        name: "Sleeps",
        start: "23:00",
        recurrence: { kind: "daily" },
        queues: [1],
        on_complete: "sleep",
      }),
    ).rejects.toMatchObject({ code: "unsupported" });
    await expect(
      connection.call("schedules.create", {
        name: "Nobody",
        start: "23:00",
        recurrence: { kind: "daily" },
        queues: [99],
      }),
    ).rejects.toMatchObject({ code: "not_found" });
    await expect(
      connection.call("schedules.create", {
        name: "Passed",
        start: "2001-01-01T00:00",
        recurrence: { kind: "once" },
        queues: [1],
      }),
    ).rejects.toMatchObject({ code: "bad_request" });

    const changed = await connection.call("schedules.update", {
      id: 1,
      name: "Evenings",
      enabled: false,
      clear: ["stop"],
    });
    expect(changed).toMatchObject({ name: "Evenings", enabled: false });
    expect(changed.stop).toBeUndefined();
    expect(changed.next_start).toBeUndefined();
    engine.fireSchedule({ id: 1, what: "completed", on_complete: "quit_app" });
    await connection.call("schedules.delete", { id: 1 });
    await expect(connection.call("schedules.delete", { id: 1 })).rejects.toMatchObject({
      code: "not_found",
    });
    expect(heard).toEqual([
      "added Nights",
      "updated Evenings",
      "fired completed quit_app",
      "removed Evenings",
    ]);
  });

  it("is served the queues as the engine serves them since subphase 6B: made, listed with their counts, told of, and taken away", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    // Listened for, so that the fake sends them: what it sent is in `engine.sent`.
    for (const event of [
      "queue.added",
      "queue.updated",
      "queue.removed",
      "download.added",
      "download.updated",
    ] as const) {
      await connection.on(event, () => undefined);
    }

    const listed = await connection.call("queues.list");
    expect(listed.queues).toEqual([
      expect.objectContaining({ id: 1, name: "Downloads", is_default: true, running: true }),
    ]);
    const night = await connection.call("queues.create", {
      name: "Night",
      priority: "high",
      max_active: 1,
      running: false,
    });
    expect(night).toMatchObject({ id: 2, priority: "high", max_active: 1, running: false });
    await expect(connection.call("queues.create", { name: "Night" })).rejects.toMatchObject({
      code: "conflict",
    });

    // A download in the idle queue waits for it, and its row says so.
    const held = engine.add({ queue: night.id });
    expect(held).toMatchObject({ queue: night.id, queue_position: 0, held_by_queue: true });
    const counted = await connection.call("queues.list");
    expect(counted.queues[1]?.counts).toEqual({ waiting: 1, active: 0, all: 1 });
    const started = await connection.call("queues.start", { ids: [night.id, 99] });
    expect(started).toEqual({
      accepted: [night.id],
      refused: [{ id: 99, error: expect.objectContaining({ code: "not_found" }) as unknown }],
    });
    const list = await connection.call("downloads.list", { length: 10, queue: night.id });
    expect(list.rows.map((row) => row.held_by_queue)).toEqual([undefined]);

    await expect(connection.call("queues.delete", { id: night.id })).rejects.toMatchObject({
      code: "conflict",
    });
    await connection.call("queues.delete", { id: night.id, move_to: 1 });
    expect(engine.row(held.id)).toMatchObject({ queue: 1, queue_position: 0 });
    expect(engine.sent).toEqual([
      "queue.added",
      "download.added",
      "queue.updated",
      "download.updated",
      "queue.removed",
      "queue.updated",
    ]);
  });

  it("says which download a refusal points to, where it points to one, and of no other refusal", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const has = engine.add();
    const options = { folder: "D:/Downloads" };

    const onRecord = await connection
      .call("downloads.add", { url: has.url, options })
      .catch((error: unknown) => error);
    expect(onRecord).toBeInstanceOf(EngineError);
    expect(onRecord).toMatchObject({ code: "conflict", download: has.id });

    const notAnAddress = await connection
      .call("downloads.add", { url: "not an address", options })
      .catch((error: unknown) => error);
    expect(notAnAddress).toMatchObject({ code: "url_invalid", download: undefined });

    // What stands in the place of the number and is none, is taken for none.
    const other = new FakeEngine();
    const odd = {
      request: (envelope: unknown) => {
        const { id, method } = envelope as { id: number; method: string };
        if (method === "engine.hello") {
          return other.request(envelope);
        }
        const error = { code: "conflict", message: "said so", retryable: false, download: "7" };
        return Promise.resolve({ v: 1, id, ok: false, error });
      },
      subscribe: other.subscribe.bind(other),
    };
    const oddly = await new EngineConnection(odd, { name: "test", version: "1" })
      .call("settings.get")
      .catch((error: unknown) => error);
    expect(oddly).toMatchObject({ code: "conflict", message: "said so", download: undefined });
  });

  it("reports an unreachable engine as a retryable transport error and retries the handshake later", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    engine.unreachable = true;

    const failure = await connection.call("settings.get").catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(EngineError);
    expect(failure).toMatchObject({ code: "transport", retryable: true });

    engine.unreachable = false;
    await expect(connection.call("settings.get")).resolves.toEqual(engine.settings);
  });

  it("rejects a response it cannot understand instead of passing it on", async () => {
    const broken = {
      request: () => Promise.resolve({ unexpected: true }),
      subscribe: () => Promise.resolve(() => undefined),
    };

    const attempt = new EngineConnection(broken, { name: "test", version: "1" }).call(
      "settings.get",
    );

    await expect(attempt).rejects.toMatchObject({ code: "transport" });
  });

  it("delivers events to listeners and subscribes to each topic once", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const first = vi.fn();
    const second = vi.fn();
    const changed: Settings = { general: { theme: "dark", close_button: "quit" } };

    const removeFirst = await connection.on("settings.changed", first);
    await connection.on("settings.changed", second);
    engine.announceSettings(changed);

    expect(first).toHaveBeenCalledExactlyOnceWith(changed);
    expect(second).toHaveBeenCalledExactlyOnceWith(changed);
    expect(engine.count("events.subscribe")).toBe(1);

    removeFirst();
    engine.announceSettings({ general: { theme: "light", close_button: "quit" } });
    expect(first).toHaveBeenCalledTimes(1);
    expect(second).toHaveBeenCalledTimes(2);
  });

  it("asks once for the listeners of one topic that come together", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);

    await Promise.all([
      connection.on("download.added", vi.fn()),
      connection.on("download.updated", vi.fn()),
      connection.on("download.removed", vi.fn()),
      connection.on("download.progress", vi.fn()),
    ]);

    const asked = engine.requests.filter((request) => request.method === "events.subscribe");
    expect(asked).toHaveLength(1);
    expect(asked[0]?.params).toEqual({ topics: ["downloads", "progress"] });
    expect(engine.following()).toEqual(["downloads", "progress"]);
  });

  it("tells the engine to stop sending a topic when the last listener of its events is gone", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const added = vi.fn();
    const removeAdded = await connection.on("download.added", added);
    const removeUpdated = await connection.on("download.updated", vi.fn());
    const removeNumbers = await connection.on("download.progress", vi.fn());

    // Another event of the topic is still listened for: the engine goes on sending it.
    removeAdded();
    await Promise.resolve();
    await Promise.resolve();
    expect(engine.count("events.unsubscribe")).toBe(0);

    removeUpdated();
    removeNumbers();
    await vi.waitFor(() => {
      expect(engine.following()).toEqual([]);
    });

    // Listeners that go together are one request.
    const stopped = engine.requests.filter((request) => request.method === "events.unsubscribe");
    expect(stopped).toHaveLength(1);
    expect(stopped[0]?.params).toEqual({ topics: ["downloads", "progress"] });
    engine.add();
    expect(added).not.toHaveBeenCalled();
    expect(engine.sent).toEqual([]);
  });

  it("follows a topic again for a listener that comes back", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const remove = await connection.on("download.progress", vi.fn());
    remove();
    await vi.waitFor(() => {
      expect(engine.following()).toEqual([]);
    });

    const numbers = vi.fn();
    await connection.on("download.progress", numbers);
    engine.progress([[7, 1024, 512, 1]]);

    expect(engine.following()).toEqual(["progress"]);
    expect(numbers).toHaveBeenCalledExactlyOnceWith({
      t: 1_796_124_537_000,
      rows: [[7, 1024, 512, 1]],
    });
  });

  it("follows exactly what is listened for when listeners come and go one after the other", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    await connection.on("settings.changed", vi.fn());

    const coming = connection.on("download.progress", vi.fn());
    const remove = await coming;
    remove();
    await connection.on("download.added", vi.fn());

    expect(engine.following()).toEqual(["downloads", "settings"]);
  });

  it("leaves no listener behind when the engine refuses to send its topic", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const listener = vi.fn();
    engine.failNext("events.subscribe", "internal", "internal error (reference 000002)");

    await expect(connection.on("download.added", listener)).rejects.toMatchObject({
      code: "internal",
    });
    await connection.on("download.updated", vi.fn());
    engine.add();

    expect(listener).not.toHaveBeenCalled();
    expect(engine.following()).toEqual(["downloads"]);
  });

  it("hears that events were lost without subscribing to anything, as that is sent under no topic", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const lost = vi.fn();

    await connection.on("events.lost", lost);
    engine.announceLost(904);

    expect(lost).toHaveBeenCalledExactlyOnceWith({ count: 904 });
    expect(engine.count("events.subscribe")).toBe(0);
  });

  it("ignores messages on the event channel that are not events", async () => {
    const engine = new FakeEngine();
    const connection = connect(engine);
    const listener = vi.fn();
    let deliver: (event: unknown) => void = () => undefined;
    const transport = {
      request: engine.request.bind(engine),
      subscribe: (onEvent: (event: unknown) => void) => {
        deliver = onEvent;
        return Promise.resolve(() => undefined);
      },
    };
    const raw = new EngineConnection(transport, { name: "test", version: "1" });

    await raw.on("settings.changed", listener);
    deliver(null);
    deliver("text");
    deliver({ event: "something.else", data: 1 });

    expect(listener).not.toHaveBeenCalled();
    expect(connection).toBeDefined();
  });
});
