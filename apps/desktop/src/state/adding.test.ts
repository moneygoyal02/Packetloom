import { LIMITS, type AddOptions, type EngineInfo, type Settings } from "@dlm/protocol";
import { describe, expect, it } from "vitest";

import { EngineConnection } from "../bridge/engine";
import { FakeEngine } from "../test/fakeEngine";
import {
  addMany,
  addOne,
  checkMany,
  folderShown,
  NO_OPTIONS,
  optionsOf,
  partsOf,
  probe,
  type Given,
} from "./adding";

// No remote address is written here as it is written elsewhere: each is put together.
const SECURE = "https" + "://";

function address(name: string): string {
  return `${SECURE}files.example/${name}`;
}

function connected(engine = new FakeEngine()) {
  return { engine, connection: new EngineConnection(engine, { name: "test", version: "1" }) };
}

const FOLDER: AddOptions = { folder: "D:/Downloads" };

function given(change: Partial<Given> = {}): Given {
  return {
    folder: "D:/Downloads",
    values: NO_OPTIONS,
    user: "",
    password: "",
    again: false,
    ...change,
  };
}

/** The settings of an engine whose user has chosen a folder for downloads. */
function settingsWithTheFolder(folder: string): Settings {
  const { settings } = new FakeEngine();
  if (settings.engine === undefined) {
    throw new Error("the fake engine runs downloads, and has settings for them");
  }
  return { ...settings, engine: { ...settings.engine, download_folder: folder } };
}

/** What an engine says of itself where the system names a folder for what its user downloads. */
function infoWithTheSystemsFolder(folder: string): EngineInfo {
  const { info } = new FakeEngine();
  return { ...info, paths: { ...info.paths, downloads_dir: folder } };
}

describe("folderShown", () => {
  it("is the folder of the settings where they name one", () => {
    const shown = folderShown(
      settingsWithTheFolder("E:/Films"),
      infoWithTheSystemsFolder("C:/Users/u/Downloads"),
    );
    expect(shown).toEqual({ folder: "E:/Films", source: "setting" });
  });

  it("is the folder the system names, as a proposal, where the settings name none", () => {
    const shown = folderShown(
      new FakeEngine().settings,
      infoWithTheSystemsFolder("C:/Users/u/Downloads"),
    );
    expect(shown).toEqual({ folder: "C:/Users/u/Downloads", source: "proposal" });
  });

  it("is no folder where neither names one, and before the engine has answered", () => {
    const engine = new FakeEngine();
    expect(folderShown(engine.settings, engine.info)).toEqual({ folder: "", source: "none" });
    expect(folderShown(null, null)).toEqual({ folder: "", source: "none" });
    // An engine that runs no downloads has no settings for them.
    expect(folderShown({ general: engine.settings.general }, engine.info)).toEqual({
      folder: "",
      source: "none",
    });
  });
});

describe("optionsOf", () => {
  it("names the folder and nothing else for a dialog in which nothing was changed", () => {
    expect(optionsOf(given())).toEqual({ options: { folder: "D:/Downloads" } });
  });

  it("puts every field that was filled in into the request, as the protocol calls it", () => {
    const read = optionsOf(
      given({
        values: {
          fileName: "  report.pdf ",
          conflictPolicy: "rename",
          priority: "high",
          maxConnections: " 4 ",
          sizeCap: "700",
          referrer: ` ${address("page.html")} `,
          digest: " sha-256:00ff ",
          checksumText: "",
          startPaused: true,
          speedLimit: " 2 ",
          speedLimitUnit: 1024 * 1024,
        },
        user: "ada",
        password: " with spaces ",
        again: true,
        queue: 3,
        category: 5,
      }),
    );

    expect(read).toEqual({
      options: {
        folder: "D:/Downloads",
        file_name: "report.pdf",
        conflict_policy: "rename",
        priority: "high",
        max_connections: 4,
        size_cap: 700 * 1024 * 1024,
        referrer: address("page.html"),
        digest: "sha-256:00ff",
        start_paused: true,
        // A password is sent as it was typed: a space can be part of one.
        credentials: { user: "ada", password: " with spaces " },
        again: true,
        // Phase 6, subphase 6F: the limit in whole bytes, and the queue and the category.
        speed_limit: 2 * 1024 * 1024,
        queue: 3,
        category: 5,
      },
    });
  });

  it("says what is wrong with a speed limit before the engine is asked, and sends none for nothing typed", () => {
    for (const speedLimit of ["0", "-1", "fast", "1e400"]) {
      expect(optionsOf(given({ values: { ...NO_OPTIONS, speedLimit } }))).toEqual({
        problem: "The speed limit is a number above zero, or nothing.",
      });
    }
    expect(optionsOf(given({ values: { ...NO_OPTIONS, speedLimit: " " } }))).toEqual({
      options: { folder: "D:/Downloads" },
    });
    // A part of a unit is whole bytes to the engine.
    expect(
      optionsOf(given({ values: { ...NO_OPTIONS, speedLimit: "1.5", speedLimitUnit: 1024 } })),
    ).toEqual({ options: { folder: "D:/Downloads", speed_limit: 1536 } });
  });

  it("sends the text of a checksum file as it was pasted, in place of a digest", () => {
    const text = "00ff  report.pdf\n11aa  other.bin\n";
    const read = optionsOf(given({ values: { ...NO_OPTIONS, checksumText: text } }));
    expect(read).toEqual({ options: { folder: "D:/Downloads", checksum_text: text } });
  });

  it("sends a user without a password, and a password without a user", () => {
    expect(optionsOf(given({ user: "ada" }))).toEqual({
      options: { folder: "D:/Downloads", credentials: { user: "ada", password: "" } },
    });
    expect(optionsOf(given({ password: "secret" }))).toEqual({
      options: { folder: "D:/Downloads", credentials: { user: "", password: "secret" } },
    });
  });

  it("never says `again` unless the user did", () => {
    const read = optionsOf(given());
    expect("options" in read && "again" in read.options).toBe(false);
  });

  it("says what is wrong with a number before the engine is asked", () => {
    for (const maxConnections of ["0", "17", "2.5", "-1", "four", "1e1"]) {
      const read = optionsOf(given({ values: { ...NO_OPTIONS, maxConnections } }));
      expect(read, maxConnections).toEqual({
        problem: "The most connections is a whole number from 1 to 16, or nothing.",
      });
    }
    for (const sizeCap of ["0", "1.5", "-3", "many", "99999999999999"]) {
      const read = optionsOf(given({ values: { ...NO_OPTIONS, sizeCap } }));
      expect(read, sizeCap).toEqual({
        problem: "The limit is a whole number of mebibytes, 1 or more, or nothing.",
      });
    }
    // The largest and the smallest that are taken.
    expect(
      optionsOf(given({ values: { ...NO_OPTIONS, maxConnections: "16", sizeCap: "1" } })),
    ).toEqual({
      options: { folder: "D:/Downloads", max_connections: 16, size_cap: 1024 * 1024 },
    });
  });

  it("does not send a digest and the text of a checksum file together", () => {
    const read = optionsOf(
      given({ values: { ...NO_OPTIONS, digest: "sha-256:00ff", checksumText: "00ff  a.bin" } }),
    );
    expect(read).toEqual({ problem: "Give a digest or the text of a checksum file, not both." });
  });
});

describe("partsOf", () => {
  const many = (count: number) =>
    Array.from({ length: count }, (_, index) => address(`${String(index)}.bin`));

  it("sends a thousand addresses in a request, in their order", () => {
    expect(partsOf([])).toEqual([]);
    expect(partsOf(many(3))).toEqual([many(3)]);
    expect(partsOf(many(LIMITS.many)).map((part) => part.length)).toEqual([1000]);
    expect(partsOf(many(2500)).map((part) => part.length)).toEqual([1000, 1000, 500]);
    expect(partsOf(many(2500)).flat()).toEqual(many(2500));
  });

  it("leaves no address alone in a last request of a batch of several", () => {
    const parts = partsOf(many(2001));
    expect(parts.map((part) => part.length)).toEqual([1000, 999, 2]);
    expect(parts.flat()).toEqual(many(2001));
    // One address by itself is a request for one file, and is sent as that.
    expect(partsOf(many(1)).map((part) => part.length)).toEqual([1]);
  });
});

describe("what the dialogs ask of the engine", () => {
  it("asks what a server says, and reads a refusal as one", async () => {
    const { engine, connection } = connected();
    engine.serverSays(address("a.zip"), { total_size: 1234, content_type: "application/zip" });
    engine.serverRefuses(address("gone.zip"), "http_404", "the server answered 404");

    expect(await probe(connection, address("a.zip"))).toEqual({
      kind: "said",
      said: {
        file_name: "a.zip",
        hides_an_executable: false,
        total_size: 1234,
        content_type: "application/zip",
        claims_ranges: false,
        range_support: "unknown",
        final_url: address("a.zip"),
        redirects: 0,
        // Into the Archives, by its ending (Phase 6, subphase 6E).
        category: 5,
      },
    });
    expect(await probe(connection, address("gone.zip"))).toEqual({
      kind: "refused",
      code: "http_404",
      message: "the server answered 404",
    });
    expect(await probe(connection, "ftp" + "://files.example/a.zip")).toEqual({
      kind: "refused",
      code: "url_invalid",
      message: "only http and https addresses are accepted",
    });
    // Asking puts nothing on record.
    expect(engine.count("downloads.add")).toBe(0);
    expect(engine.row(1)).toBeUndefined();
  });

  it("adds one address, and tells an address that is on record from every other refusal", async () => {
    const { engine, connection } = connected();

    const first = await addOne(connection, address("a.zip"), FOLDER);
    expect(first.kind).toBe("added");
    expect(first.kind === "added" && first.row).toMatchObject({
      id: 1,
      url: address("a.zip"),
      folder: "D:/Downloads",
      state: "queued",
      file_name: "a.zip",
    });

    expect(await addOne(connection, address("a.zip"), FOLDER)).toEqual({
      kind: "on_record",
      id: 1,
    });
    expect(engine.row(2)).toBeUndefined();

    const again = await addOne(connection, address("a.zip"), { ...FOLDER, again: true });
    expect(again.kind === "added" && again.row.id).toBe(2);

    expect(await addOne(connection, "not an address", FOLDER)).toEqual({
      kind: "refused",
      code: "url_invalid",
      message: "the address cannot be read: relative URL without a base",
    });
    engine.unreachable = true;
    expect(await addOne(connection, address("b.zip"), FOLDER)).toEqual({
      kind: "refused",
      code: "transport",
      message: "the shell did not answer",
    });
  });

  it("checks a batch without adding any of it, and says of each address why it would not be taken", async () => {
    const { engine, connection } = connected();
    engine.add({ url: address("have.zip") });
    engine.notTaken.set(address("blocked.zip"), {
      code: "url_blocked",
      message: "the host is not reached",
    });
    const urls = [
      address("new.zip"),
      address("have.zip"),
      "ftp" + "://files.example/old.zip",
      address("blocked.zip"),
      address("new.zip"),
    ];

    const checked = await checkMany(connection, urls, FOLDER);

    expect(checked.map((one) => one.url)).toEqual(urls);
    expect(checked.map((one) => one.error?.code ?? null)).toEqual([
      null,
      "conflict",
      "url_invalid",
      "url_blocked",
      "conflict",
    ]);
    // The download that has the address is named; an address that is twice in the request is not one of those.
    expect(checked[1]?.error?.download).toBe(1);
    expect(checked[4]?.error?.download).toBeUndefined();
    expect(checked[4]?.error?.message).toBe("the address is in this request more than once");
    // Nothing was added, and every request said that it was only a check.
    expect(engine.row(2)).toBeUndefined();
    const sent = engine.requests.filter((request) => request.method === "downloads.add_batch");
    expect(sent).toHaveLength(1);
    expect(sent[0]?.params).toMatchObject({ check_only: true, options: FOLDER });
  });

  it("sends no user and no password with a check, and sends them with what adds", async () => {
    const { engine, connection } = connected();
    const options: AddOptions = {
      ...FOLDER,
      priority: "high",
      credentials: { user: "ada", password: "a secret" },
    };
    const urls = [address("a.zip"), address("b.zip")];

    await checkMany(connection, urls, options);
    await addMany(connection, urls, options);

    const sent = engine.requests
      .filter((request) => request.method === "downloads.add_batch")
      .map((request) => request.params);
    expect(sent).toEqual([
      { urls, options: { ...FOLDER, priority: "high" }, check_only: true },
      { urls, options },
    ]);
    // What the caller holds is as it was.
    expect(options.credentials).toEqual({ user: "ada", password: "a secret" });
  });

  it("adds a batch a thousand addresses in a request, and says how far it is", async () => {
    const { engine, connection } = connected();
    const urls = Array.from({ length: 2300 }, (_, index) => address(`${String(index)}.bin`));
    engine.add({ url: address("7.bin") });
    const progress: number[] = [];

    const outcome = await addMany(connection, urls, FOLDER, (asked) => progress.push(asked));

    expect(progress).toEqual([1000, 2000, 2300]);
    expect(outcome.added).toHaveLength(2299);
    expect(outcome.refused).toEqual([
      {
        url: address("7.bin"),
        error: {
          code: "conflict",
          message: "the address is on record already, as download 1",
          retryable: false,
          download: 1,
        },
      },
    ]);
    expect(outcome.failure).toBeNull();
    expect(outcome.notAsked).toBe(0);
    const sent = engine.requests.filter((request) => request.method === "downloads.add_batch");
    expect(sent.map((request) => (request.params as { urls: string[] }).urls.length)).toEqual([
      1000, 1000, 300,
    ]);
    // None of them was a check, and none asked for an address to be added again.
    for (const request of sent) {
      expect(request.params).not.toHaveProperty("check_only");
      expect((request.params as { options: AddOptions }).options).toEqual(FOLDER);
    }
  });

  it("stops where a request fails as a whole, and says what it had done and what it has not asked for", async () => {
    const { engine, connection } = connected();
    const urls = Array.from({ length: 2300 }, (_, index) => address(`${String(index)}.bin`));
    let requests = 0;
    const progress: number[] = [];

    const adding = addMany(connection, urls, FOLDER, (asked) => {
      progress.push(asked);
      requests += 1;
      if (requests === 1) {
        engine.failNext("downloads.add_batch", "internal", "internal error (reference 7)");
      }
    });
    const outcome = await adding;

    expect(progress).toEqual([1000]);
    expect(outcome.added).toHaveLength(1000);
    expect(outcome.failure).toBe("internal error (reference 7)");
    expect(outcome.notAsked).toBe(1300);
  });

  it("refuses a whole check where its options are refused, with the engine's reason", async () => {
    const { connection } = connected();
    await expect(
      checkMany(connection, [address("a.zip"), address("b.zip")], {}),
    ).rejects.toMatchObject({
      code: "path_invalid",
    });
  });
});
