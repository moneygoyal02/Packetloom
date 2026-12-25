import { describe, expect, it } from "vitest";

import { findMedia, pageOf, prepareMedia } from "./media";
import { lastAnswer } from "./state";
import { anApplication, answered, FakeBrowser, PLAIN, SECURE } from "./test/fakeBrowser";

/** A browser whose user looks at a page of the web, in the tab 7. */
function lookingAt(url: string | undefined, incognito = false): FakeBrowser {
  const browser = new FakeBrowser();
  browser.bridge = anApplication();
  browser.session.active = { id: 7, url, incognito };
  browser.media = { urls: [`${SECURE}cdn.example/film.mp4`, `${SECURE}cdn.example/film.mp3`] };
  return browser;
}

describe("what of a page is offered", () => {
  it("is a page of the web alone: nothing on a page of the browser, of a file, or of no address", () => {
    expect(pageOf(`${SECURE}example.org/watch`)).toEqual({
      host: "example.org",
      url: `${SECURE}example.org/watch`,
    });
    expect(pageOf(`${PLAIN}Example.ORG./a`)?.host).toBe("example.org");
    for (const url of [
      undefined,
      "",
      "about:blank",
      "chrome://extensions",
      "chrome-extension://abcdef/popup.html",
      "moz-extension://abcdef/popup.html",
      "file:///C:/film.mp4",
      "ftp" + "://example.org/a",
      "javascript:alert(1)",
      `${SECURE}example.org/${"a".repeat(16 * 1024)}`,
    ]) {
      expect(pageOf(url), String(url)).toBeUndefined();
    }
  });

  it("holds the addresses the bridge takes, each once, in the order of the page, at most a hundred", () => {
    const found = [
      `${SECURE}cdn.example/a.mp4`,
      `blob:${SECURE}example.org/3f1c`,
      "data:audio/mp3;base64,AAAA",
      `${SECURE}cdn.example/a.mp4`,
      `${PLAIN}cdn.example/b.mp3`,
      "ftp" + "://cdn.example/c.mp4",
      `${SECURE}cdn.example/${"x".repeat(16 * 1024)}`,
    ];
    expect(prepareMedia(found)).toEqual([
      `${SECURE}cdn.example/a.mp4`,
      `${PLAIN}cdn.example/b.mp3`,
    ]);
    const many = Array.from({ length: 150 }, (_, index) => `${SECURE}cdn.example/${index}.mp4`);
    expect(prepareMedia(many)).toEqual(many.slice(0, 100));
  });
});

describe("a click on Find media on this page", () => {
  it("reads the page the user looks at and offers it with the addresses of its media, with nothing of the session and nothing else of the page", async () => {
    const browser = lookingAt(`${SECURE}example.org/watch?v=1`);
    browser.session.granted = [`${SECURE}example.org/*`];
    browser.session.jar = [
      {
        name: "sid",
        value: "canary-value-3c1a",
        domain: "example.org",
        hostOnly: true,
        path: "/",
        secure: true,
      },
    ];

    await findMedia(browser);

    expect(browser.mediaRead).toEqual([7]);
    // The page, the addresses, and no other field: no title of the page (D150), no session.
    expect(browser.sent).toEqual([
      {
        v: 1,
        id: expect.stringMatching(/^[0-9a-f]{12}$/u) as string,
        type: "offer_media",
        browser: "edge",
        page: `${SECURE}example.org/watch?v=1`,
        urls: [`${SECURE}cdn.example/film.mp4`, `${SECURE}cdn.example/film.mp3`],
      },
    ]);
    // Nothing of the session was read, let alone sent: the offer is of addresses alone.
    expect(browser.session.callsOf("cookiesFor")).toEqual([]);
    expect(JSON.stringify(browser.sent)).not.toContain("canary");
    expect(await lastAnswer(browser)).toEqual({ what: "media", outcome: "accepted", count: 2 });
  });

  it("offers the page with no addresses where none was found: the page itself is to be looked up", async () => {
    const browser = lookingAt(`${SECURE}example.org/show`);
    browser.media = { urls: [`blob:${SECURE}example.org/3f1c`] };

    await findMedia(browser);

    const [sent] = browser.sent;
    expect(sent).toMatchObject({
      type: "offer_media",
      page: `${SECURE}example.org/show`,
      urls: [],
    });
    expect(await lastAnswer(browser)).toEqual({ what: "media", outcome: "accepted", count: 0 });
  });

  it("is offered on every page of the web alike, a page of a video site among them (D152), and refused on a page of the browser, which it says", async () => {
    // A page whose player holds its media in no element with an address: offered with none,
    // and the window looks the page itself up.
    const player = lookingAt(`${SECURE}www.video.example/watch?v=1`);
    player.media = { urls: [] };
    await findMedia(player);
    expect(player.mediaRead).toEqual([7]);
    expect(player.sent).toHaveLength(1);
    expect(player.sent[0]).toMatchObject({
      type: "offer_media",
      page: `${SECURE}www.video.example/watch?v=1`,
      urls: [],
    });
    expect(await lastAnswer(player)).toEqual({ what: "media", outcome: "accepted", count: 0 });
    for (const url of [undefined, "about:blank", "chrome://downloads", "file:///C:/a.mp4"]) {
      const browser = lookingAt(url);
      await findMedia(browser);
      expect(browser.mediaRead, String(url)).toEqual([]);
      expect(browser.sent, String(url)).toEqual([]);
      expect(await lastAnswer(browser), String(url)).toEqual({ what: "media", outcome: "no_page" });
    }
    const noTab = new FakeBrowser();
    noTab.bridge = anApplication();
    await findMedia(noTab);
    expect(noTab.sent).toEqual([]);
    expect(await lastAnswer(noTab)).toEqual({ what: "media", outcome: "no_page" });
  });

  it("keeps the browser's refusal to read the page, and the application's answer, as the reason", async () => {
    const unreadable = lookingAt(`${SECURE}example.org/`);
    unreadable.pageReadable = false;
    await findMedia(unreadable);
    expect(unreadable.sent).toEqual([]);
    expect(await lastAnswer(unreadable)).toEqual({ what: "media", outcome: "page_not_read" });

    const noWindow = lookingAt(`${SECURE}example.org/`);
    noWindow.bridge = (message) =>
      Promise.resolve(answered(message, { accepted: false, reason: "no_window" }));
    await findMedia(noWindow);
    expect(await lastAnswer(noWindow)).toEqual({ what: "media", outcome: "no_window", count: 2 });

    const notConnected = lookingAt(`${SECURE}example.org/`);
    notConnected.bridge = () => Promise.reject(new Error("no such host"));
    await findMedia(notConnected);
    expect(await lastAnswer(notConnected)).toEqual({
      what: "media",
      outcome: "bridge_unreachable",
      count: 2,
    });
  });
});
