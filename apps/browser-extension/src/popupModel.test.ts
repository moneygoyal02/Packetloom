import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { switchTo, viewOf } from "./popupModel";
import { isSwitchedOn, keepLastAnswer } from "./state";
import { anApplication, answered, FakeBrowser } from "./test/fakeBrowser";
import { lastInWords, whyNot } from "./words";

describe("the popup", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("says that the application runs, shows the switch on, and nothing of a last answer where there was none", async () => {
    const browser = new FakeBrowser();
    browser.bridge = anApplication();

    expect(await viewOf(browser)).toEqual({
      application: "Packetloom is running.",
      on: true,
      rules: undefined,
      last: undefined,
      // No tab to offer the session on, nothing granted, nothing captured without it.
      session: { tab: undefined, tabGranted: false, granted: [], without: undefined },
    });
    // The application was asked for its status, once, and nothing else was sent.
    expect(browser.sent.map((message) => message.type)).toEqual(["status"]);
  });

  it("says in plain words why downloads stay with the browser", async () => {
    const browser = new FakeBrowser();

    browser.bridge = (message) =>
      Promise.resolve(answered(message, { running: false, reason: "app_not_running" }));
    expect((await viewOf(browser)).application).toBe(
      "Packetloom is not running. Downloads stay with the browser.",
    );

    browser.bridge = () => Promise.reject(new Error("no such host"));
    expect((await viewOf(browser)).application).toBe(
      "This browser is not connected to Packetloom: open Packetloom, then Settings, then Browsers. Downloads stay with the browser.",
    );

    browser.bridge = (message) =>
      Promise.resolve({ v: 1, id: message.id, ok: false, reason: "caller_refused" });
    expect((await viewOf(browser)).application).toBe(
      "Packetloom cannot take downloads now, because this extension is not one Packetloom was built for. Downloads stay with the browser.",
    );

    // An application that says nothing is waited for as a capture is, and no longer.
    browser.bridge = () => new Promise(() => {});
    const viewing = viewOf(browser);
    await vi.advanceTimersByTimeAsync(1_500);
    expect((await viewing).application).toBe(
      "Packetloom cannot take downloads now, because Packetloom did not answer in time. Downloads stay with the browser.",
    );
  });

  it("says when capture is switched off in the application's own settings", async () => {
    const browser = new FakeBrowser();
    browser.bridge = anApplication({}, false);

    const view = await viewOf(browser);

    expect(view.application).toBe("Packetloom is running.");
    expect(view.rules).toBe("Capture is switched off in the settings of Packetloom.");
    expect(view.on).toBe(true);
  });

  it("keeps the user's word on the switch, and asks the application again", async () => {
    const browser = new FakeBrowser();
    browser.bridge = anApplication();

    expect((await switchTo(browser, false)).on).toBe(false);
    expect(await isSwitchedOn(browser)).toBe(false);
    expect([...browser.kept.values]).toEqual([["capture", false]]);
    expect((await switchTo(browser, true)).on).toBe(true);
    expect(await isSwitchedOn(browser)).toBe(true);
    expect(browser.sentOf("status")).toHaveLength(2);
  });

  it("says what became of the last download or the last links", async () => {
    const browser = new FakeBrowser();
    browser.bridge = anApplication();

    await keepLastAnswer(browser, { what: "capture", outcome: "accepted" });
    expect((await viewOf(browser)).last).toBe("The last download was handed to Packetloom.");

    expect(lastInWords({ what: "capture", outcome: "already_on_record" })).toBe(
      "The last download stayed with the browser, because Packetloom has that download already.",
    );
    expect(lastInWords({ what: "capture", outcome: "no_answer_in_time" })).toBe(
      "The last download stayed with the browser, because Packetloom did not answer in time.",
    );
    // A login the engine is not past, a page in place of the file, a server that is slow: the
    // engine's own first request did not show the file, and the browser kept its download.
    expect(lastInWords({ what: "capture", outcome: "address_refused" })).toBe(
      "The last download stayed with the browser, because Packetloom could not get the file itself, or does not take that address.",
    );
    expect(lastInWords({ what: "links", outcome: "accepted", count: 1, beyond: 0 })).toBe(
      "1 link was offered to Packetloom.",
    );
    expect(lastInWords({ what: "links", outcome: "accepted", count: 1_000, beyond: 250 })).toBe(
      "1000 links were offered to Packetloom. 250 links more than one offer holds were left out.",
    );
    expect(lastInWords({ what: "links", outcome: "no_window", count: 3 })).toBe(
      "The links were not offered, because the window of Packetloom is not open.",
    );
    expect(lastInWords({ what: "links", outcome: "no_links" })).toBe(
      "No link that can be downloaded was found there.",
    );
    // A reason this build has no words for is said as it is.
    expect(whyNot("something_new")).toBe('of "something_new"');
  });
});
