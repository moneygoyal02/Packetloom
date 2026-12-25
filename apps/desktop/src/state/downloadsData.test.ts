import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { FakeEngine } from "../test/fakeEngine";
import { settle } from "../test/settle";
import { SAID_AFTER_MS } from "./announcer";
import { DownloadsData } from "./downloadsData";
import { STALE_READ_INTERVAL_MS } from "./reader";
import { ManualVisibility } from "./visibility";

function setup(options: { visible?: boolean } = {}) {
  const engine = new FakeEngine();
  const connection = new EngineConnection(engine, { name: "test", version: "1" });
  const visibility = new ManualVisibility(options.visible ?? true);
  const data = new DownloadsData(connection, visibility);
  const asked = (method: string) => engine.count(method);
  return { engine, connection, visibility, data, asked };
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

/** The topics the page follows while it can be seen: the downloads, their numbers, the queues'
 * records, and since Phase 9 (subphase 9C) the jobs, for the picture the engine takes from a file. */
const FOLLOWED = ["downloads", "jobs", "progress", "queues"];

/** What is read once the engine is followed, in the order of the names. */
const FIRST_READINGS = [
  "categories.list",
  "downloads.counts",
  "downloads.list",
  "queues.list",
  "schedules.list",
];

describe("the page's data about the downloads", () => {
  it("follows the downloads and their numbers first, and reads the list and the counts then", async () => {
    const { engine, data } = setup();
    engine.seed(3, () => ({ state: "completed" }));

    await data.start();
    await settle();

    const methods = engine.requests.map((request) => request.method);
    expect(methods.slice(0, 2)).toEqual(["engine.hello", "events.subscribe"]);
    // The queues, the schedules and the categories are read beside the list and the counts
    // (Phase 6, subphase 6F), one request each.
    expect(methods.slice(2).sort()).toEqual(FIRST_READINGS);
    expect(engine.following()).toEqual(FOLLOWED);
    expect(data.list.window.getState()).toMatchObject({ phase: "ready", matching: 3 });
    expect(data.queues.state.getState()).toMatchObject({ phase: "ready" });
    expect(data.queues.state.getState().rows.map((queue) => queue.name)).toEqual(["Downloads"]);
    expect(data.categories.state.getState().rows).toHaveLength(6);
    expect(data.schedules.state.getState()).toMatchObject({ phase: "ready", rows: [] });
    expect(data.counts.state.getState().counts).toMatchObject({ all: 3, completed: 3 });
  });

  it("does nothing more when it is started twice", async () => {
    const { engine, data } = setup();

    await Promise.all([data.start(), data.start()]);
    await settle();

    expect(engine.count("events.subscribe")).toBe(1);
    expect(engine.count("downloads.list")).toBe(1);
  });

  it("makes a bounded number of requests of a thousand events in a second", async () => {
    const { engine, data, asked } = setup();
    await data.start();
    // The first readings are a while ago when the downloads begin to pass.
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    const before = {
      list: asked("downloads.list"),
      counts: asked("downloads.counts"),
      queues: asked("queues.list"),
    };
    const requests = engine.requests.length;

    // A thousand events in a second: five hundred small downloads are added, and each completes.
    for (let event = 0; event < 500; event += 1) {
      const added = engine.add({ state: "downloading" });
      await vi.advanceTimersByTimeAsync(1);
      engine.change(added.id, { state: "completed" });
      await vi.advanceTimersByTimeAsync(1);
    }
    expect(engine.sent).toHaveLength(1000);
    await vi.advanceTimersByTimeAsync(1000);

    // What arrived in a second is read at once, and then once for each half second: the list,
    // the counts, and the queues with their counts (Phase 6, subphase 6F).
    expect(asked("downloads.list") - before.list).toBe(3);
    expect(asked("downloads.counts") - before.counts).toBe(3);
    expect(asked("queues.list") - before.queues).toBe(3);
    expect(engine.requests.length - requests).toBe(9);
    // And what is held in the end is what the engine holds.
    expect(data.list.window.getState().matching).toBe(500);
    expect(data.counts.state.getState().counts).toMatchObject({ all: 500, completed: 500 });
    expect(vi.getTimerCount()).toBe(0);
  });

  it("changes a row of the list at once when the engine says that it changed, without a request", async () => {
    const { engine, data } = setup();
    engine.seed(2, () => ({ state: "downloading" }));
    await data.start();
    await settle();
    const requests = engine.requests.length;

    engine.change(2, { file_name: "known-now.iso", total_size: 1_048_576 });
    await vi.advanceTimersByTimeAsync(2000);

    expect(data.list.rows.get(2)).toMatchObject({
      file_name: "known-now.iso",
      total_size: 1_048_576,
    });
    expect(engine.requests.length).toBe(requests);
  });

  it("takes the numbers of the downloads at work as they come", async () => {
    const { engine, data } = setup();
    await data.start();
    await settle();

    engine.progress([[17, 2048, 512, 2]]);

    expect(data.progress.numbers.get(17)).toEqual({
      bytesDone: 2048,
      bytesPerSecond: 512,
      connections: 2,
    });
    expect(data.progress.totals.getState().last?.bytesPerSecond).toBe(512);
  });

  it("asks for nothing and follows no numbers while the page cannot be seen", async () => {
    const { engine, visibility, data } = setup();
    engine.seed(2, () => ({ state: "downloading" }));
    await data.start();
    await settle();
    engine.progress([[1, 1024, 512, 1]]);
    expect(data.progress.numbers.size).toBe(1);

    visibility.set(false);
    await settle();

    // The engine was told to stop, in one request, and makes nothing more for this page.
    expect(engine.requests.at(-1)).toEqual({
      method: "events.unsubscribe",
      params: { topics: FOLLOWED },
    });
    expect(engine.following()).toEqual([]);
    // The numbers of a moment ago are forgotten: they are not those of the moment it is seen again.
    expect(data.progress.numbers.size).toBe(0);
    expect(data.progress.totals.getState().last).toBeNull();

    const requests = engine.requests.length;
    const sent = engine.sent.length;
    for (let second = 0; second < 60; second += 1) {
      engine.progress([[1, 2048 + second, 512, 1]]);
      engine.change(2, { state: second % 2 === 0 ? "paused" : "queued" });
      engine.add();
      await vi.advanceTimersByTimeAsync(1000);
    }

    expect(engine.requests.length).toBe(requests);
    expect(engine.sent.length).toBe(sent);
    expect(data.progress.numbers.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);

    // Not even the word that events were lost makes a page read that nobody can see. It reads
    // when it is seen again, as it does then in any case.
    engine.announceLost(12);
    await vi.advanceTimersByTimeAsync(5000);
    expect(engine.requests.length).toBe(requests);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("follows again and reads everything when the page is seen again", async () => {
    const { engine, visibility, data } = setup();
    engine.seed(2);
    await data.start();
    await settle();
    visibility.set(false);
    await settle();
    engine.seed(3);
    const requests = engine.requests.length;

    visibility.set(true);
    await settle();

    const since = engine.requests.slice(requests).map((request) => request.method);
    expect(since[0]).toBe("events.subscribe");
    expect(since.slice(1).sort()).toEqual(FIRST_READINGS);
    expect(engine.following()).toEqual(FOLLOWED);
    expect(data.list.window.getState().matching).toBe(5);
    expect(data.counts.state.getState().counts?.all).toBe(5);

    engine.progress([[1, 4096, 1024, 1]]);
    expect(data.progress.numbers.get(1)?.bytesDone).toBe(4096);
  });

  it("neither follows nor reads when it is started while the page cannot be seen", async () => {
    const { engine, visibility, data } = setup({ visible: false });
    engine.seed(2);

    await data.start();
    await vi.advanceTimersByTimeAsync(5000);

    expect(engine.following()).toEqual([]);
    expect(engine.count("downloads.list")).toBe(0);
    expect(engine.count("downloads.counts")).toBe(0);
    expect(data.list.window.getState().phase).toBe("loading");

    visibility.set(true);
    await settle();
    expect(data.list.window.getState()).toMatchObject({ phase: "ready", matching: 2 });
  });

  it("ends up following nothing when the page is hidden while the engine is still being told to send", async () => {
    const { engine, visibility, data } = setup();
    await data.start();
    await settle();
    visibility.set(false);
    await settle();
    const held = engine.hold("events.subscribe");

    visibility.set(true);
    await settle();
    visibility.set(false);
    held.end();
    await settle();

    expect(engine.following()).toEqual([]);
    engine.progress([[1, 1024, 512, 1]]);
    engine.add();
    expect(data.progress.numbers.size).toBe(0);
    expect(engine.sent).toEqual([]);
  });

  it("reads everything again when the engine says that events were lost", async () => {
    const { engine, data, asked } = setup();
    engine.seed(3, () => ({ state: "downloading" }));
    await data.start();
    await settle();
    engine.progress([[1, 1024, 512, 1]]);
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    const before = { list: asked("downloads.list"), counts: asked("downloads.counts") };
    // What happened while the page fell behind, and it was not told of.
    engine.quietly(() => {
      engine.change(1, { state: "completed" });
      engine.change(2, { state: "failed", error: "http_404" });
      engine.remove(3);
    });
    expect(data.list.rows.get(1)?.state).toBe("downloading");

    engine.announceLost(904);
    await settle();

    expect(asked("downloads.list") - before.list).toBe(1);
    expect(asked("downloads.counts") - before.counts).toBe(1);
    expect(data.list.window.getState()).toMatchObject({ matching: 2, order: [2, 1] });
    expect(data.list.rows.get(1)?.state).toBe("completed");
    expect(data.list.rows.get(2)?.state).toBe("failed");
    expect(data.counts.state.getState().counts).toMatchObject({ all: 2, completed: 1, failed: 1 });
    // The numbers that were missed cannot be told from those that arrived: none is kept.
    expect(data.progress.numbers.size).toBe(0);
  });

  it("holds lost events to the same bound as every other: a word a moment after a reading waits for its time", async () => {
    const { engine, data, asked } = setup();
    await data.start();
    await settle();
    const before = asked("downloads.list");

    for (let word = 0; word < 10; word += 1) {
      engine.announceLost(1);
      await vi.advanceTimersByTimeAsync(10);
    }
    await vi.advanceTimersByTimeAsync(1000);

    expect(asked("downloads.list") - before).toBeLessThanOrEqual(2);
  });

  it("reads the rows again when the counts know of fewer downloads at work than the rows say", async () => {
    // Seen on a runner of the workflow (docs/roadmap.md, D96): a download finished while the
    // page was starting, the word of it never reached the page, and its row said for as long
    // as the window was open that the file was being checked, beside counts that had nothing
    // at work. The counts come by a request; the rows are kept right by events.
    const { engine, data, asked } = setup();
    engine.seed(3, (index) => ({ state: index === 0 ? "verifying" : "paused" }));
    await data.start();
    await settle();
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    expect(data.list.rows.get(1)?.state).toBe("verifying");
    const before = { list: asked("downloads.list"), counts: asked("downloads.counts") };

    // The engine finishes the download and its word of it is lost on the way; the next thing
    // the page reads is the counts.
    engine.quietly(() => {
      engine.change(1, { state: "completed" });
    });
    data.counts.readAgain();
    await settle();
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);

    expect(asked("downloads.counts") - before.counts).toBe(1);
    expect(asked("downloads.list") - before.list).toBe(1);
    expect(data.list.rows.get(1)?.state).toBe("completed");
    expect(data.counts.state.getState().counts).toMatchObject({ verifying: 0, completed: 1 });
    expect(vi.getTimerCount()).toBe(0);
  });

  it("compares the rows with the counts when the rows arrive after them, and reads the rows again then", async () => {
    // The list and the counts are answered beside each other, in any order: on a runner of the
    // workflow the counts of a page that was starting were there before its first rows, and
    // when those rows arrived they were older than the counts (docs/roadmap.md, D96).
    const { engine, data, asked } = setup();
    engine.seed(3, (index) => ({ state: index === 0 ? "verifying" : "paused" }));
    const lateRows = engine.hold("downloads.list");
    await data.start();
    await settle();
    expect(data.counts.state.getState().counts).toMatchObject({ verifying: 1 });
    expect(lateRows.waiting()).toBe(1);

    // The download finishes while the first rows are on their way, the word of it is lost, and
    // the counts are read once more before the rows arrive.
    engine.quietly(() => {
      engine.change(1, { state: "completed" });
    });
    data.counts.readAgain();
    await settle();
    expect(data.counts.state.getState().counts).toMatchObject({ verifying: 0, completed: 1 });
    expect(data.list.rows.size).toBe(0);
    const before = asked("downloads.list");
    lateRows.end();
    await settle();
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);

    expect(asked("downloads.list") - before).toBe(1);
    expect(data.list.rows.get(1)?.state).toBe("completed");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("reads nothing more for counts that agree with the rows, however often they are read", async () => {
    const { engine, data, asked } = setup();
    engine.seed(4, (index) => ({ state: index < 2 ? "downloading" : "completed" }));
    await data.start();
    await settle();
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    const before = asked("downloads.list");

    for (let reading = 0; reading < 5; reading += 1) {
      data.counts.readAgain();
      await settle();
      await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    }
    // A download that completes and says so changes its row at once; the counts that follow
    // agree with the rows, and ask for no reading of the list beyond the one its change made.
    engine.change(1, { state: "completed" });
    await settle();
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);

    expect(asked("downloads.list") - before).toBe(1);
    expect(data.list.rows.get(1)?.state).toBe("completed");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("drops the answer that arrives late for a list that was left, and shows the one that is looked at", async () => {
    const { engine, data } = setup();
    engine.seed(6, (index) => ({ state: index < 4 ? "completed" : "paused" }));
    await data.start();
    await settle();
    const held = engine.hold("downloads.list");

    data.list.setQuery({ group: "completed" });
    await settle();
    data.list.setQuery({ group: "paused" });
    await settle();
    // The answer for the completed downloads comes now, when the paused ones are looked at.
    held.release(1);
    await settle();
    expect(data.list.window.getState()).toMatchObject({
      query: { group: "paused" },
      phase: "loading",
      order: [],
    });

    held.end();
    await settle();
    expect(data.list.window.getState()).toMatchObject({
      phase: "ready",
      matching: 2,
      order: [6, 5],
    });
  });

  it("has no timer while nothing arrives", async () => {
    const { engine, data } = setup();
    engine.seed(100);
    await data.start();
    await settle();
    const requests = engine.requests.length;

    await vi.advanceTimersByTimeAsync(600_000);

    expect(vi.getTimerCount()).toBe(0);
    expect(engine.requests.length).toBe(requests);
  });

  it("says in the list why the engine cannot be followed, and follows when it can be", async () => {
    const { engine, visibility, data } = setup();
    engine.unreachable = true;

    await data.start();
    await settle();
    expect(data.list.window.getState()).toMatchObject({
      phase: "failed",
      failure: "the shell did not answer",
    });

    engine.unreachable = false;
    visibility.set(false);
    visibility.set(true);
    await settle();
    expect(engine.following()).toEqual(FOLLOWED);
    expect(data.list.window.getState().phase).toBe("ready");
  });

  it("reads the list it was asked for before it was started, once, when it follows the engine", async () => {
    const { engine, data } = setup();
    engine.seed(3, (index) => ({ file_name: ["b.bin", "c.bin", "a.bin"][index] ?? "" }));

    // What the interface remembers of the sort is put to the list before anything is read.
    data.list.setQuery({ sort: "name", order: "ascending" });
    await settle();
    expect(engine.requests).toEqual([]);

    await data.start();
    await settle();

    const lists = engine.requests.filter((request) => request.method === "downloads.list");
    expect(lists).toHaveLength(1);
    expect(lists[0]?.params).toMatchObject({ sort: "name", order: "ascending" });
    expect(data.list.window.getState().order).toEqual([3, 1, 2]);
    // The engine was followed before the list was read.
    const methods = engine.requests.map((request) => request.method);
    expect(methods.indexOf("events.subscribe")).toBeLessThan(methods.indexOf("downloads.list"));
  });

  it("follows the engine when it is asked to try again after it could not", async () => {
    const { engine, data } = setup();
    engine.seed(2);
    engine.unreachable = true;
    await data.start();
    await settle();
    expect(data.list.window.getState().phase).toBe("failed");

    engine.unreachable = false;
    await data.tryAgain();
    await settle();

    expect(engine.following()).toEqual(FOLLOWED);
    expect(data.list.window.getState()).toMatchObject({
      phase: "ready",
      matching: 2,
      failure: null,
    });
    expect(data.counts.state.getState().counts?.all).toBe(2);
  });

  it("reads the list and the counts again when it is asked to try again while it follows", async () => {
    const { engine, data, asked } = setup();
    await data.start();
    await settle();
    engine.failNext("downloads.list", "internal", "internal error (reference 000009)");
    data.list.readAgain();
    await settle();
    expect(data.list.window.getState().phase).toBe("failed");
    const before = {
      list: asked("downloads.list"),
      counts: asked("downloads.counts"),
      follow: asked("events.subscribe"),
    };

    await data.tryAgain();
    await settle();

    expect(asked("downloads.list") - before.list).toBe(1);
    expect(asked("downloads.counts") - before.counts).toBe(1);
    expect(asked("events.subscribe")).toBe(before.follow);
    expect(data.list.window.getState().phase).toBe("ready");
  });

  it("tries nothing while the page cannot be seen", async () => {
    const { engine, visibility, data } = setup();
    await data.start();
    await settle();
    visibility.set(false);
    await settle();
    const requests = engine.requests.length;

    await data.tryAgain();
    await vi.advanceTimersByTimeAsync(2000);

    expect(engine.requests.length).toBe(requests);
  });

  it("listens for nothing any more when it is stopped", async () => {
    const { engine, visibility, data } = setup();
    await data.start();
    await settle();

    data.stop();
    await settle();
    visibility.set(false);
    visibility.set(true);
    await settle();

    expect(engine.following()).toEqual([]);
    const requests = engine.requests.length;
    engine.announceLost(3);
    await vi.advanceTimersByTimeAsync(1000);
    expect(engine.requests.length).toBe(requests);
  });

  it("begins nothing when it is stopped before it had begun, and can be started again", async () => {
    const { engine, data } = setup();
    engine.seed(2);

    const starting = data.start();
    data.stop();
    await starting;
    await settle();

    expect(engine.following()).toEqual([]);
    expect(engine.count("downloads.list")).toBe(0);

    await data.start();
    await settle();
    expect(engine.following()).toEqual(FOLLOWED);
    expect(data.list.window.getState()).toMatchObject({ phase: "ready", matching: 2 });
  });
});

describe("what is selected, in the page's data", () => {
  /** A page that follows an engine with five paused downloads, and has read them. */
  async function withFive() {
    const all = setup();
    all.engine.seed(5, (index) => ({
      file_name: `file-${String(index + 1)}.bin`,
      state: "paused",
    }));
    await all.data.start();
    await settle();
    const rowOf = (id: number) => {
      const row = all.data.list.rows.get(id);
      if (row === undefined) {
        throw new Error(`the list does not hold download ${String(id)}`);
      }
      return row;
    };
    const said = () => all.data.announcer.said.getState().messages.map((message) => message.kind);
    return { ...all, rowOf, said };
  }

  it("gives up the selection when another group or another text is asked for, and keeps it through another sort", async () => {
    const { data, rowOf } = await withFive();
    data.selection.these([rowOf(1), rowOf(2)]);

    data.list.setQuery({ sort: "name", order: "ascending" });
    await settle();
    expect([...data.selection.state.getState().rows.keys()]).toEqual([1, 2]);

    data.list.setQuery({ group: "paused" });
    await settle();
    expect(data.selection.state.getState().rows.size).toBe(0);

    data.selection.everything();
    data.list.setQuery({ text: "file-1" });
    await settle();
    expect(data.selection.state.getState().everything).toBe(false);
  });

  it("says the state a selected download has come to, half a second later, and nothing of the others", async () => {
    const { engine, data, rowOf } = await withFive();
    data.selection.only(rowOf(2));

    engine.change(2, { state: "queued" });
    engine.change(2, { state: "downloading" });
    engine.change(3, { state: "failed" });
    await settle();
    expect(data.announcer.said.getState().messages).toEqual([]);

    await vi.advanceTimersByTimeAsync(SAID_AFTER_MS);
    expect(data.announcer.said.getState().messages).toMatchObject([
      { kind: "state", name: "file-2.bin", state: "downloading" },
    ]);
    // The selection holds the row as it is now.
    expect(data.selection.state.getState().rows.get(2)?.state).toBe("downloading");
  });

  it("follows the download the keys are on in the same way", async () => {
    const { engine, data, rowOf } = await withFive();
    data.selection.setCursor(rowOf(4));

    engine.change(4, { state: "stopped" });
    await vi.advanceTimersByTimeAsync(SAID_AFTER_MS);

    expect(data.announcer.said.getState().messages).toMatchObject([
      { kind: "state", name: "file-4.bin", state: "stopped" },
    ]);
  });

  it("says nothing of a change that is no change of state", async () => {
    const { engine, data, rowOf, said } = await withFive();
    data.selection.only(rowOf(2));

    engine.change(2, { downloaded_size: 4096 });
    await vi.advanceTimersByTimeAsync(SAID_AFTER_MS * 2);

    expect(said()).toEqual([]);
  });

  it("lets go of a selected download that was taken off the record", async () => {
    const { engine, data, rowOf } = await withFive();
    data.selection.these([rowOf(1), rowOf(2)]);
    data.selection.setCursor(rowOf(2));

    engine.remove(2);
    await settle();

    expect([...data.selection.state.getState().rows.keys()]).toEqual([1]);
    expect(data.selection.state.getState().cursor).toBeNull();
  });

  it("shows and says nothing of a download it never listed that is taken off the record, as one a browser kept", async () => {
    const { engine, data, rowOf, said } = await withFive();
    data.selection.only(rowOf(2));
    data.selection.setCursor(rowOf(2));
    const countsBefore = data.counts.state.getState().counts;
    // A capture that was on record for a moment and left to the browser (Phase 7, subphase 7F):
    // nobody was told that it came, and the one word is that it is gone.
    engine.seed(1, () => ({ file_name: "archive.zip", state: "downloading" }));
    engine.remove(6);
    await vi.advanceTimersByTimeAsync(SAID_AFTER_MS * 2);

    expect(said()).toEqual([]);
    expect([...data.selection.state.getState().rows.keys()]).toEqual([2]);
    expect(data.selection.state.getState().cursor?.id).toBe(2);
    expect(data.list.rows.get(6)).toBeUndefined();
    expect(data.list.window.getState().matching).toBe(5);
    // The counts are the engine's, read again, and as they were: nothing is taken from them.
    expect(data.counts.state.getState().counts).toEqual(countsBefore);
  });

  it("takes what the list reads of a selected download when it could not be told of a change", async () => {
    const { engine, data, rowOf } = await withFive();
    data.selection.only(rowOf(3));

    // The engine dropped the events of these changes, and says so.
    engine.quietly(() => {
      engine.change(3, { state: "completed" });
    });
    engine.announceLost(1);
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);

    expect(data.selection.state.getState().rows.get(3)?.state).toBe("completed");
  });

  it("shows one download: the list is asked for what its address finds among all, and the download is selected", async () => {
    const { engine, data, rowOf } = await withFive();
    const [first, second, shown] = [rowOf(1), rowOf(2), rowOf(3)];
    data.list.setQuery({ group: "paused", text: "file" });
    await settle();
    data.selection.these([first, second]);

    data.show(shown);
    await settle();

    expect(data.list.window.getState().query).toMatchObject({ group: "all", text: shown.url });
    // Selected after the list was asked for, which clears what was selected in the part before.
    expect([...data.selection.state.getState().rows.keys()]).toEqual([3]);
    expect(data.list.window.getState()).toMatchObject({ phase: "ready", matching: 1, order: [3] });
    const last = engine.requests.filter((request) => request.method === "downloads.list").at(-1);
    expect(last?.params).toMatchObject({ text: shown.url });
    expect(last?.params).not.toHaveProperty("states");
  });

  it("shows all downloads after one was added where the part that is shown cannot hold it, and leaves the list alone where it can", async () => {
    const { engine, data, asked } = await withFive();
    const queued = engine.add({ state: "queued" });
    const paused = engine.add({ state: "paused" });
    await vi.advanceTimersByTimeAsync(STALE_READ_INTERVAL_MS);
    const query = () => data.list.window.getState().query;

    // Everything is shown: there is room for anything, and nothing is asked for.
    let lists = asked("downloads.list");
    data.makeRoomFor([queued, paused]);
    await settle();
    expect(query()).toMatchObject({ group: "all", text: "" });
    expect(asked("downloads.list")).toBe(lists);

    // A group that holds the state of what was added stays.
    data.list.setQuery({ group: "paused" });
    await settle();
    lists = asked("downloads.list");
    data.makeRoomFor([paused]);
    await settle();
    expect(query()).toMatchObject({ group: "paused", text: "" });
    expect(asked("downloads.list")).toBe(lists);

    // One that does not hold the state of one of them gives way to all.
    data.makeRoomFor([paused, queued]);
    await settle();
    expect(query()).toMatchObject({ group: "all", text: "" });

    // And so does a search: what was added may not hold its text.
    data.list.setQuery({ text: "file-1" });
    await settle();
    data.makeRoomFor([queued]);
    await settle();
    expect(query()).toMatchObject({ group: "all", text: "" });
    // The sort is the user's, and stays through all of it.
    data.list.setQuery({ sort: "name", order: "ascending", group: "completed" });
    data.makeRoomFor([queued]);
    expect(query()).toEqual({
      group: "all",
      text: "",
      sort: "name",
      order: "ascending",
      queue: null,
      category: null,
    });

    // The list of one queue, or of one category, gives way likewise where what was added is
    // not of it (Phase 6, subphase 6F).
    const night = engine.change(queued.id, { queue: 2, category: 3 });
    data.list.setQuery({ queue: 1 });
    data.makeRoomFor([night]);
    expect(query()).toMatchObject({ group: "all", queue: null, category: null });
    data.list.setQuery({ queue: 2 });
    data.makeRoomFor([night]);
    expect(query()).toMatchObject({ queue: 2 });
    data.list.setQuery({ category: 5 });
    data.makeRoomFor([night]);
    expect(query()).toMatchObject({ queue: null, category: null });
  });

  it("forgets what waited to be said when the page can no longer be seen", async () => {
    const { engine, visibility, data, rowOf, said } = await withFive();
    data.selection.only(rowOf(2));
    engine.change(2, { state: "queued" });
    await settle();

    visibility.set(false);
    await vi.advanceTimersByTimeAsync(SAID_AFTER_MS * 2);

    expect(said()).toEqual([]);
    // The selection is the user's, and stays.
    expect(data.selection.state.getState().rows.has(2)).toBe(true);
  });
});

describe("the open detail record", () => {
  it("reads once, follows its own events and checkpoints, and never polls", async () => {
    const { data, engine, asked } = setup();
    const target = engine.add({ state: "downloading" });
    const other = engine.add();
    await data.start();
    await settle();
    expect(asked("downloads.get")).toBe(0);
    data.detail.open(target.id);
    await settle();
    await vi.advanceTimersByTimeAsync(9999);
    engine.progress([[target.id, 10, 200, 1]]);
    engine.change(other.id, { state: "failed" });
    await settle();
    expect(asked("downloads.get")).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    engine.progress([[target.id, 11, 200, 1]]);
    await settle();
    expect(asked("downloads.get")).toBe(2);
    await vi.advanceTimersByTimeAsync(60000);
    expect(asked("downloads.get")).toBe(2);
    engine.change(target.id, { state: "completed" });
    await settle();
    expect(data.detail.state.getState().detail?.download.state).toBe("completed");
    data.detail.open(null);
    engine.announceLost(3);
    await settle();
    expect(asked("downloads.get")).toBe(3);
  });

  it("reads after event loss and restoration but not while hidden", async () => {
    const { data, engine, visibility, asked } = setup();
    const row = engine.add();
    await data.start();
    data.detail.open(row.id);
    await settle();
    engine.announceLost(1);
    await settle();
    expect(asked("downloads.get")).toBe(2);
    visibility.set(false);
    engine.change(row.id, { state: "failed" });
    engine.announceLost(1);
    await vi.advanceTimersByTimeAsync(20000);
    expect(asked("downloads.get")).toBe(2);
    visibility.set(true);
    await settle();
    expect(asked("downloads.get")).toBe(3);
    expect(data.detail.state.getState().detail?.download.state).toBe("failed");
  });

  it("discards a delayed read for another record", async () => {
    const { data, engine } = setup();
    const first = engine.add();
    const second = engine.add();
    await data.start();
    const held = engine.hold("downloads.get");
    data.detail.open(first.id);
    await settle();
    data.detail.open(second.id);
    held.release();
    await settle();
    expect(data.detail.state.getState().detail).toBeNull();
    held.end();
    await settle();
    expect(data.detail.state.getState().detail?.download.id).toBe(second.id);
  });
});
