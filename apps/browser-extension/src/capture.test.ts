import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { CAPTURE_WAIT_MS } from "./bridge";
import { lastAnswer, setSwitch } from "./state";
import { start } from "./start";
import { STATUS_AGE_MS } from "./status";
import { anApplication, answered, FakeBrowser, PLAIN, SECURE } from "./test/fakeBrowser";

const REPORT = `${SECURE}files.example/reports/report.pdf`;

/** A browser with the extension started in it. */
function aBrowser(): FakeBrowser {
  const browser = new FakeBrowser();
  start(browser);
  return browser;
}

/** A bridge that answers each message as `respond` says, after `ms`. */
function after(
  ms: number,
  respond: (message: Record<string, unknown>) => Promise<unknown>,
): (message: Record<string, unknown>) => Promise<unknown> {
  return (message) =>
    new Promise((resolve) => {
      setTimeout(() => resolve(respond(message)), ms);
    });
}

/** Lets everything that waits on a promise, and on no clock, come to its end. */
async function settle(): Promise<void> {
  await vi.advanceTimersByTimeAsync(0);
}

describe("the capture of a download", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-21T06:00:00Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("hands a download to the application and, once it is taken in time, cancels the browser's and takes it out of the list", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();

    const decision = await browser.begin({
      id: 7,
      url: REPORT,
      finalUrl: `${SECURE}cdn.files.example/f/abc`,
      referrer: `${SECURE}files.example/reports`,
      filename: "report.pdf",
      mime: "application/pdf",
      totalBytes: 4096,
    });

    expect(decision).toBe("taken");
    // The message, whole: the fields the bridge takes, and nothing else.
    expect(browser.sentOf("capture")).toEqual([
      {
        v: 1,
        id: expect.stringMatching(/^[0-9a-f]{12}$/u),
        type: "capture",
        browser: "edge",
        item: {
          url: REPORT,
          final_url: `${SECURE}cdn.files.example/f/abc`,
          referrer: `${SECURE}files.example/reports`,
          filename: "report.pdf",
          mime: "application/pdf",
          size: 4096,
          incognito: false,
        },
      },
    ]);
    // Cancelled first, then taken out of the list; nothing else was done to any download.
    expect(browser.done).toEqual(["cancel 7", "erase 7"]);
    expect(await lastAnswer(browser)).toMatchObject({ what: "capture", outcome: "accepted" });
  });

  it("leaves the download with the browser when no answer comes within 1,500 ms, and does nothing with one that comes later", async () => {
    // The wait is the plan's (section 4.8), in its own number: a wait that is changed
    // changes this test.
    expect(CAPTURE_WAIT_MS).toBe(1_500);
    const browser = aBrowser();
    browser.bridge = after(2_000, anApplication());

    let decided: string | undefined;
    const deciding = browser.begin({ id: 3, url: REPORT }).then((decision) => {
      decided = decision;
    });
    await vi.advanceTimersByTimeAsync(1_499);
    expect(decided).toBeUndefined();
    await vi.advanceTimersByTimeAsync(1);
    await deciding;

    expect(decided).toBe("left");
    expect(browser.done).toEqual([]);
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "no_answer_in_time" });
    // The application's answer, taken and all, comes after the wait: the download is the
    // browser's by then, and stays so.
    await vi.advanceTimersByTimeAsync(10_000);
    expect(browser.sentOf("capture")).toHaveLength(1);
    expect(browser.done).toEqual([]);
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "no_answer_in_time" });
  });

  it("takes an answer that comes just within the 1,500 ms", async () => {
    const browser = aBrowser();
    browser.bridge = after(1_499, anApplication());

    const deciding = browser.begin({ id: 4, url: REPORT });
    await vi.advanceTimersByTimeAsync(1_499);

    expect(await deciding).toBe("taken");
    expect(browser.done).toEqual(["cancel 4", "erase 4"]);
  });

  it("leaves the download with the browser whatever the bridge says that is not a taking of it", async () => {
    const refusals: [string, (message: Record<string, unknown>) => Promise<unknown>][] = [
      [
        "app_not_running",
        (message) =>
          Promise.resolve(answered(message, { accepted: false, reason: "app_not_running" })),
      ],
      [
        "already_on_record",
        (message) =>
          Promise.resolve(
            answered(message, { accepted: false, reason: "already_on_record", download_id: 5 }),
          ),
      ],
      [
        "capture_disabled",
        (message) =>
          Promise.resolve(answered(message, { accepted: false, reason: "capture_disabled" })),
      ],
      // The bridge refuses the message itself.
      [
        "caller_refused",
        (message) => Promise.resolve({ v: 1, id: message.id, ok: false, reason: "caller_refused" }),
      ],
      // The browser cannot start the bridge.
      ["bridge_unreachable", () => Promise.reject(new Error("no such host"))],
      // What is no answer: nothing, a text, another version, the answer to another message,
      // and a taking that names no download.
      ["answer_invalid", () => Promise.resolve(null)],
      ["answer_invalid", () => Promise.resolve("accepted")],
      [
        "answer_invalid",
        (message) =>
          Promise.resolve({ v: 2, id: message.id, ok: true, accepted: true, download_id: 1 }),
      ],
      [
        "answer_invalid",
        () => Promise.resolve({ v: 1, id: "another", ok: true, accepted: true, download_id: 1 }),
      ],
      ["answer_invalid", (message) => Promise.resolve(answered(message, { accepted: true }))],
      ["answer_invalid", (message) => Promise.resolve(answered(message, { accepted: "yes" }))],
    ];
    for (const [reason, bridge] of refusals) {
      const browser = aBrowser();
      browser.bridge = bridge;

      expect(await browser.begin({ id: 9, url: REPORT }), reason).toBe("left");

      expect(browser.sentOf("capture"), reason).toHaveLength(1);
      expect(browser.done, reason).toEqual([]);
      expect(await lastAnswer(browser), reason).toMatchObject({ what: "capture", outcome: reason });
    }
  });

  it("sends nothing while the switch is off, and hands over again once it is on", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();
    await setSwitch(browser, false);

    expect(await browser.begin({ id: 1, url: REPORT })).toBe("left");
    expect(browser.sent).toEqual([]);
    expect(browser.done).toEqual([]);

    await setSwitch(browser, true);
    expect(await browser.begin({ id: 2, url: REPORT })).toBe("taken");
  });

  it("sends nothing for an address the bridge would not take", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();
    const tooLong = `${SECURE}files.example/${"a".repeat(16 * 1024)}`;

    for (const url of [
      "data:text/plain;base64,aGVsbG8=",
      `blob:${SECURE}files.example/0d7a`,
      `${"ftp" + "://"}files.example/report.pdf`,
      "file:///C:/reports/report.pdf",
      "about:blank",
      "",
      tooLong,
      `${SECURE}files.example/a\nb`,
    ]) {
      expect(await browser.begin({ url }), url.slice(0, 40)).toBe("left");
    }

    expect(browser.sent).toEqual([]);
    expect(browser.done).toEqual([]);
    // The longest address the bridge takes is taken, in letters of either case.
    const longest = `${PLAIN.toUpperCase()}files.example/${"a".repeat(16 * 1024 - 21)}`;
    expect(await browser.begin({ url: longest })).toBe("taken");
  });

  it("names the file by the last part of a path, and leaves out what is beyond a limit of the bridge", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();

    // Firefox gives the whole path of the file, with the separators of its system.
    await browser.begin({ id: 1, url: REPORT, filename: "C:\\Downloads\\report.pdf" });
    await browser.begin({
      id: 2,
      url: REPORT,
      filename: "/home/somebody/Downloads/report (1).pdf",
    });
    // What the bridge would refuse is not sent: the engine asks the server instead.
    await browser.begin({
      id: 3,
      url: REPORT,
      finalUrl: REPORT,
      referrer: "about:blank",
      filename: "n".repeat(256),
      mime: "m".repeat(256),
      totalBytes: -1,
      fileSize: 0,
    });
    await browser.begin({ id: 4, url: REPORT, filename: "..", totalBytes: -1, fileSize: 8192 });
    await browser.begin({ id: 5, url: REPORT, filename: "/home/somebody/Downloads/" });

    const items = browser.sentOf("capture").map((message) => message.item);
    expect(items).toEqual([
      { url: REPORT, filename: "report.pdf", incognito: false },
      { url: REPORT, filename: "report (1).pdf", incognito: false },
      { url: REPORT, incognito: false },
      { url: REPORT, size: 8192, incognito: false },
      { url: REPORT, incognito: false },
    ]);
  });

  it("leaves a download the browser has finished, one of its own making, and one that finishes while the application is asked", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();

    expect(await browser.begin({ id: 1, url: REPORT, state: "complete" })).toBe("left");
    expect(await browser.begin({ id: 2, url: REPORT, state: "interrupted" })).toBe("left");
    expect(await browser.begin({ id: 3, url: REPORT, byExtensionId: browser.ownId })).toBe("left");
    expect(browser.sent).toEqual([]);

    // The application takes it, and the browser has finished it meanwhile: the file is the
    // user's, and neither it nor its entry in the browser's list is touched.
    browser.states.set(4, "complete");
    expect(await browser.begin({ id: 4, url: REPORT })).toBe("left");
    expect(browser.sentOf("capture")).toHaveLength(1);
    // And one the browser no longer knows.
    browser.states.set(5, undefined);
    expect(await browser.begin({ id: 5, url: REPORT })).toBe("left");
    expect(browser.done).toEqual([]);
  });

  it("leaves a download of a private window to the browser unless the rules of the application take those, and reads nothing of its session until then", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();
    // The host is granted: a session would be read for a capture that is made.
    browser.session.granted = [`${SECURE}files.example/*`];

    // Nothing is known of the rules yet: a private window is not offered.
    expect(await browser.begin({ id: 1, url: REPORT, incognito: true })).toBe("left");
    await settle();
    // The rules are known now, and take none.
    expect(await browser.begin({ id: 2, url: REPORT, incognito: true })).toBe("left");
    expect(browser.sentOf("capture")).toEqual([]);
    // Neither the private windows' store nor a cookie was asked for: a download that is left
    // to the browser has nothing of its session read (Phase 8, subphase 8H).
    expect(browser.session.callsOf("privateStoreId")).toEqual([]);
    expect(browser.session.callsOf("cookiesFor")).toEqual([]);

    const allowing = aBrowser();
    allowing.bridge = anApplication({ private_windows: true });
    expect(await allowing.begin({ id: 1, url: REPORT, incognito: true })).toBe("left");
    await settle();
    expect(await allowing.begin({ id: 2, url: REPORT, incognito: true })).toBe("taken");
    expect(allowing.sentOf("capture")).toHaveLength(1);
    expect(allowing.sentOf("capture")[0]?.item).toMatchObject({ incognito: true });
  });

  it("applies the rules it read within the last minute before it asks, and asks nothing for what they leave to the browser", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication({
      file_types: ["zip", "pdf"],
      min_size: 1000,
      excluded_sites: ["left.example"],
    });
    // The first download finds nothing known, is offered, and has the rules read beside it.
    expect(await browser.begin({ id: 1, url: `${SECURE}files.example/tool.exe` })).toBe("taken");
    await settle();
    expect(browser.sentOf("status")).toHaveLength(1);
    expect(browser.sentOf("capture")).toHaveLength(1);

    for (const left of [
      // A site that is left out, and a host below it.
      { url: `${SECURE}left.example/report.pdf` },
      { url: `${SECURE}CDN.Left.Example/report.pdf` },
      // A kind that is not captured: by the name the browser determined, or by the address.
      { url: `${SECURE}files.example/get?id=7`, filename: "tool.exe" },
      { url: `${SECURE}files.example/tool.exe` },
      { url: `${SECURE}files.example/readme` },
      // A file smaller than the least size.
      { url: REPORT, totalBytes: 999 },
    ]) {
      expect(await browser.begin({ id: 2, ...left }), left.url).toBe("left");
    }
    expect(browser.sentOf("capture")).toHaveLength(1);

    // What the rules take is offered: the kind by either name, the size at the least or unknown.
    for (const taken of [
      { url: REPORT, totalBytes: 1000 },
      { url: `${SECURE}files.example/get?id=7`, filename: "Archive.ZIP" },
      { url: `${SECURE}notleft.example/report.pdf` },
    ]) {
      expect(await browser.begin({ id: 3, ...taken }), taken.url).toBe("taken");
    }
    expect(browser.sentOf("capture")).toHaveLength(4);
    expect(browser.sentOf("status")).toHaveLength(1);
  });

  it("asks nothing while capture is switched off in the application", async () => {
    const browser = aBrowser();
    const off = anApplication({}, false);
    browser.bridge = (message) =>
      message.type === "capture"
        ? Promise.resolve(answered(message, { accepted: false, reason: "capture_disabled" }))
        : off(message);

    expect(await browser.begin({ id: 1, url: REPORT })).toBe("left");
    await settle();
    expect(await browser.begin({ id: 2, url: REPORT })).toBe("left");
    expect(await browser.begin({ id: 3, url: REPORT })).toBe("left");

    expect(browser.sentOf("capture")).toHaveLength(1);
    expect(browser.done).toEqual([]);
  });

  it("reads the status once for downloads that begin together, not again within a minute, and again after it", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();

    const together = await Promise.all([
      browser.begin({ id: 1, url: `${SECURE}files.example/a.zip` }),
      browser.begin({ id: 2, url: `${SECURE}files.example/b.zip` }),
      browser.begin({ id: 3, url: `${SECURE}files.example/c.zip` }),
    ]);
    await settle();
    expect(together).toEqual(["taken", "taken", "taken"]);
    expect(browser.sentOf("status")).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(STATUS_AGE_MS - 1);
    await browser.begin({ id: 4, url: `${SECURE}files.example/d.zip` });
    await settle();
    expect(browser.sentOf("status")).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(1);
    await browser.begin({ id: 5, url: `${SECURE}files.example/e.zip` });
    await settle();
    expect(browser.sentOf("status")).toHaveLength(2);
    expect(browser.sentOf("capture")).toHaveLength(5);
  });

  it("offers a download as any other when the application says nothing of itself, and lets its answer decide", async () => {
    const browser = aBrowser();
    // The status is never answered; the capture is.
    const application = anApplication();
    browser.bridge = (message) =>
      message.type === "status" ? new Promise(() => {}) : application(message);

    expect(await browser.begin({ id: 1, url: REPORT })).toBe("taken");
    // The reading gives up after its own wait, and what is kept is that nothing runs: the
    // next download is offered all the same.
    await vi.advanceTimersByTimeAsync(1_500);
    expect(await browser.begin({ id: 2, url: REPORT })).toBe("taken");
    expect(browser.done).toEqual(["cancel 1", "erase 1", "cancel 2", "erase 2"]);
  });

  it("keeps nothing of a download but what became of the last one", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication();

    await browser.begin({
      id: 1,
      url: REPORT,
      referrer: `${SECURE}files.example/reports`,
      filename: "report.pdf",
    });
    await settle();

    const kept = JSON.stringify([...browser.kept.values, ...browser.forNow.values]);
    // The host of a download captured without the browser's session is kept, by its name
    // alone, for the popup to offer the session on it (Phase 8, subphase 8B); nothing of the
    // address beyond that, and nothing of the name of the file.
    expect(kept).not.toContain("files.example/");
    expect(kept).not.toContain("reports");
    expect(kept).not.toContain("report");
    expect(await lastAnswer(browser)).toMatchObject({
      session: "not_granted",
      host: "files.example",
      scheme: "https",
    });
    // What outlasts the browser is the switch alone, and that only once the user moved it.
    expect([...browser.kept.values.keys()]).toEqual([]);
    expect([...browser.forNow.values.keys()].sort()).toEqual(["last", "status"]);
  });
});

describe("the start of the background script", () => {
  it("puts its three entries into the menu when the extension is installed, and no other", () => {
    const browser = new FakeBrowser();
    start(browser);
    expect(browser.menus).toEqual([]);

    browser.install();

    expect(browser.menus.map((entry) => [entry.id, entry.context, entry.title])).toEqual([
      ["packetloom-link", "link", "Download link with Packetloom"],
      ["packetloom-selection", "selection", "Download selected links with Packetloom"],
      ["packetloom-page", "page", "Download all links with Packetloom"],
    ]);
    // Being installed sends nothing anywhere.
    expect(browser.sent).toEqual([]);
  });
});
