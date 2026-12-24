import { describe, expect, it } from "vitest";

import { EXCLUDED_HOSTS, findMedia, isExcludedHost, pageOf, prepareMedia } from "./media";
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

describe("the hosts the action is not offered on", () => {
  it("are the four of the plan, each with every host below it, read in lower case and without a trailing dot", () => {
    expect(EXCLUDED_HOSTS).toEqual([
      "youtube.com",
      "youtu.be",
      "youtube-nocookie.com",
      "googlevideo.com",
    ]);
    for (const host of EXCLUDED_HOSTS) {
      expect(isExcludedHost(host), host).toBe(true);
      expect(isExcludedHost(`www.${host}`), host).toBe(true);
      expect(isExcludedHost(`m.media.${host}`), host).toBe(true);
      expect(isExcludedHost(host.toUpperCase()), host).toBe(true);
      expect(isExcludedHost(`${host}.`), host).toBe(true);
      expect(isExcludedHost(`www.${host}..`), host).toBe(true);
    }
    expect(isExcludedHost("m.youtube.com")).toBe(true);
    expect(isExcludedHost("music.youtube.com")).toBe(true);
    expect(isExcludedHost("www.youtube.com.")).toBe(true);
    expect(isExcludedHost("rr1---sn-x.googlevideo.com")).toBe(true);
  });

  it("are matched on the boundary of their labels: a name that merely ends with one, or holds one above, is not on the list", () => {
    for (const host of [
      "youtube.example.org",
      "evil-youtube.com",
      "notyoutube.com",
      "youtube.com.example",
      "youtu.be.example.org",
      "example.org",
      "127.0.0.1",
      "",
    ]) {
      expect(isExcludedHost(host), host).toBe(false);
    }
  });
});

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

  it("is refused on a host of the list before anything is read, and on a page of the browser, and says so", async () => {
    for (const url of [
      `${SECURE}www.youtube.com/watch?v=1`,
      `${SECURE}YOUTU.BE./x`,
      `${SECURE}music.youtube.com/`,
      `${SECURE}www.youtube-nocookie.com/embed/x`,
      `${SECURE}rr1---sn-x.googlevideo.com/videoplayback`,
    ]) {
      const browser = lookingAt(url);
      await findMedia(browser);
      expect(browser.mediaRead, url).toEqual([]);
      expect(browser.sent, url).toEqual([]);
      expect(await lastAnswer(browser), url).toEqual({
        what: "media",
        outcome: "not_available_here",
      });
    }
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
