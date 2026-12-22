import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { CookieRecord } from "./bridge";
import type { BrowserCookie } from "./browser/api";
import { forget, grant, viewOf } from "./popupModel";
import { goesWithADownload, patternsFor, recordOf, sessionFor } from "./session";
import { lastAnswer } from "./state";
import { start } from "./start";
import { readStatus } from "./status";
import { anApplication, FakeBrowser, type JarCookie, PLAIN, SECURE } from "./test/fakeBrowser";

const HOST = "files.example";
const PRIVATE = `${SECURE}${HOST}/private/report.pdf`;
const PAGE = `${SECURE}${HOST}/reports`;
const ORIGIN = `${SECURE}${HOST}/*`;

/** A browser with the extension started in it, and an application that takes everything. */
function aBrowser(): FakeBrowser {
  const browser = new FakeBrowser();
  start(browser);
  browser.bridge = anApplication();
  return browser;
}

/** A cookie of the jar, for the host of these tests unless the fields say otherwise. */
function cookie(fields: Partial<JarCookie> & { name: string; value: string }): JarCookie {
  return {
    domain: HOST,
    hostOnly: true,
    path: "/",
    secure: true,
    sameSite: "lax",
    ...fields,
  };
}

/** The records the last capture carried, or `undefined` where it carried none. */
function sentCookies(browser: FakeBrowser): CookieRecord[] | undefined {
  const item = browser.sentOf("capture").at(-1)?.item as { cookies?: CookieRecord[] } | undefined;
  return item?.cookies;
}

function sentAgent(browser: FakeBrowser): string | undefined {
  const item = browser.sentOf("capture").at(-1)?.item as { user_agent?: string } | undefined;
  return item?.user_agent;
}

/** Everything the extension keeps, written out. */
function everythingKept(browser: FakeBrowser): string {
  return JSON.stringify([...browser.kept.values.entries(), ...browser.forNow.values.entries()]);
}

describe("the browser's session with a capture", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-12-22T06:00:00Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("goes with the message for a granted host: the cookies of the address as records, and the user agent; and is kept nowhere", async () => {
    const browser = aBrowser();
    browser.session.granted = [ORIGIN];
    browser.session.jar = [
      cookie({ name: "sid", value: "canary-cookie-7a1e" }),
      // Set with a Domain attribute: the browser writes a leading dot, the record none.
      cookie({ name: "theme", value: "dark", domain: `.${HOST}`, hostOnly: false, secure: false }),
      // Of another path: the browser does not answer with it for the address.
      cookie({ name: "elsewhere", value: "no", path: "/elsewhere" }),
      // Of another host.
      cookie({ name: "other", value: "no", domain: "other.example" }),
    ];

    expect(await browser.begin({ id: 7, url: PRIVATE, referrer: PAGE })).toBe("taken");

    expect(sentCookies(browser)).toEqual([
      {
        name: "sid",
        value: "canary-cookie-7a1e",
        domain: HOST,
        host_only: true,
        path: "/",
        secure: true,
      },
      { name: "theme", value: "dark", domain: HOST, host_only: false, path: "/", secure: false },
    ]);
    expect(sentAgent(browser)).toBe(browser.session.userAgent);
    // Asked of the browser: whether the host is granted, then the cookies of the address from
    // the default store, unpartitioned. No grant was asked for.
    expect(browser.session.callsOf("contains")).toEqual([`contains ${ORIGIN}`]);
    expect(browser.session.callsOf("cookiesFor")).toEqual([
      `cookiesFor ${PRIVATE} store=default partition=none`,
    ]);
    expect(browser.session.callsOf("request")).toEqual([]);
    // Nothing of the session is kept: not a cookie, not the user agent.
    const kept = everythingKept(browser);
    expect(kept).not.toContain("canary-cookie");
    expect(kept).not.toContain("dark");
    expect(kept).not.toContain("Fake/1.0");
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "accepted", session: "sent" });
  });

  it("goes nowhere for a host that is not granted, and names the host for the popup, and nothing else of the address", async () => {
    const browser = aBrowser();
    browser.session.granted = [`${SECURE}other.example/*`];
    browser.session.jar = [cookie({ name: "sid", value: "canary-cookie-7a1e" })];

    expect(await browser.begin({ id: 8, url: PRIVATE, referrer: PAGE })).toBe("taken");

    const item = browser.sentOf("capture")[0]?.item as Record<string, unknown>;
    expect(item.cookies).toBeUndefined();
    expect(item.user_agent).toBeUndefined();
    expect(browser.session.callsOf("cookiesFor")).toEqual([]);
    expect(await lastAnswer(browser)).toMatchObject({
      session: "not_granted",
      host: HOST,
      scheme: "https",
    });
    const kept = everythingKept(browser);
    expect(kept).not.toContain("canary-cookie");
    expect(kept).not.toContain("/private/report.pdf");
  });

  it("sends a strict cookie only where the page and the download are of one site, and lax, none and Chromium's unspecified always", async () => {
    const strict = cookie({ name: "strict", value: "s", sameSite: "strict" });
    const lax = cookie({ name: "lax", value: "l", sameSite: "lax" });
    const none = cookie({ name: "none", value: "n", sameSite: "no_restriction" });
    const unspecified = cookie({ name: "unspecified", value: "u", sameSite: "unspecified" });
    const unsaid = cookie({ name: "unsaid", value: "x", sameSite: undefined });
    for (const [referrer, names] of [
      [PAGE, ["strict", "lax", "none", "unspecified", "unsaid"]],
      [`${SECURE}www.${HOST}/page`, ["strict", "lax", "none", "unspecified", "unsaid"]],
      [`${SECURE}other.example/page`, ["lax", "none", "unspecified", "unsaid"]],
      [undefined, ["lax", "none", "unspecified", "unsaid"]],
    ] as const) {
      const browser = aBrowser();
      browser.session.granted = [ORIGIN];
      browser.session.jar = [strict, lax, none, unspecified, unsaid];

      await browser.begin({ id: 1, url: PRIVATE, referrer });

      expect(
        sentCookies(browser)?.map((record) => record.name),
        referrer,
      ).toEqual(names);
    }
    // A download of a subdomain, from the page of the parent: one site.
    expect(goesWithADownload(strict, `cdn.${HOST}`, HOST)).toBe(true);
    expect(goesWithADownload(strict, HOST, `cdn.${HOST}`)).toBe(true);
    expect(goesWithADownload(strict, `notfiles.example`, HOST)).toBe(false);
    expect(
      goesWithADownload(cookie({ name: "odd", value: "o", sameSite: "other" }), HOST, HOST),
    ).toBe(false);
  });

  it("adds the cookies partitioned under the page's site where the browser names the partition of the tab the user is in, each cookie once, and never asks for every partition", async () => {
    const browser = aBrowser();
    browser.session.granted = [ORIGIN];
    browser.session.active = { id: 5, url: PAGE, incognito: false };
    browser.session.partitions.set(5, { topLevelSite: `${SECURE}${HOST}` });
    browser.session.jar = [
      cookie({ name: "sid", value: "plain" }),
      cookie({ name: "embedded", value: "partitioned", partition: `${SECURE}${HOST}` }),
      // The same cookie in both lists: once in the message.
      cookie({ name: "sid", value: "plain", partition: `${SECURE}${HOST}` }),
      cookie({ name: "other", value: "elsewhere", partition: `${SECURE}other.example` }),
    ];

    await browser.begin({ id: 1, url: PRIVATE, referrer: PAGE });

    expect(sentCookies(browser)?.map((record) => [record.name, record.value])).toEqual([
      ["sid", "plain"],
      ["embedded", "partitioned"],
    ]);
    expect(browser.session.callsOf("cookiesFor")).toEqual([
      `cookiesFor ${PRIVATE} store=default partition=none`,
      `cookiesFor ${PRIVATE} store=default partition=${SECURE}${HOST}`,
    ]);
    expect(browser.session.callsOf("partitionKeyOf")).toEqual(["partitionKeyOf 5"]);
  });

  it("reads no partition where the browser cannot name one, where the tab is none or shows another page, or where the page is not known", async () => {
    const cases: [string, (browser: FakeBrowser) => void, string | undefined][] = [
      [
        "a browser without the call",
        (browser) => {
          browser.session.canPartition = false;
          browser.session.active = { id: 5, url: PAGE, incognito: false };
        },
        PAGE,
      ],
      ["no tab", (browser) => (browser.session.active = undefined), PAGE],
      [
        "a tab the browser does not number",
        (browser) => (browser.session.active = { id: -1, url: PAGE, incognito: false }),
        PAGE,
      ],
      [
        "a tab of another page",
        (browser) =>
          (browser.session.active = { id: 5, url: `${SECURE}other.example/`, incognito: false }),
        PAGE,
      ],
      [
        "a tab whose address the browser does not say",
        (browser) => (browser.session.active = { id: 5, incognito: false }),
        PAGE,
      ],
      [
        "a private tab for an ordinary download",
        (browser) => (browser.session.active = { id: 5, url: PAGE, incognito: true }),
        PAGE,
      ],
      [
        "no page",
        (browser) => (browser.session.active = { id: 5, url: PAGE, incognito: false }),
        undefined,
      ],
    ];
    for (const [why, arrange, referrer] of cases) {
      const browser = aBrowser();
      browser.session.granted = [ORIGIN];
      browser.session.partitions.set(5, { topLevelSite: `${SECURE}${HOST}` });
      browser.session.jar = [
        cookie({ name: "sid", value: "plain" }),
        cookie({ name: "embedded", value: "partitioned", partition: `${SECURE}${HOST}` }),
      ];
      arrange(browser);

      await browser.begin({ id: 1, url: PRIVATE, referrer });

      expect(
        sentCookies(browser)?.map((record) => record.name),
        why,
      ).toEqual(["sid"]);
      expect(browser.session.callsOf("cookiesFor"), why).toEqual([
        `cookiesFor ${PRIVATE} store=default partition=none`,
      ]);
    }
  });

  it("reads the store of private windows for a download of one, where private captures are on, and nothing where the browser names no such store", async () => {
    const browser = aBrowser();
    browser.bridge = anApplication({ private_windows: true });
    browser.session.granted = [ORIGIN];
    browser.session.privateStore = "1";
    browser.session.jar = [
      cookie({ name: "sid", value: "of-the-user" }),
      cookie({ name: "sid", value: "of-the-private-window", storeId: "1" }),
    ];
    // The rules are read first, and say that private windows are captured.
    await readStatus(browser);
    await browser.begin({ id: 1, url: PRIVATE, referrer: PAGE });
    expect(sentCookies(browser)?.map((record) => record.value)).toEqual(["of-the-user"]);

    expect(await browser.begin({ id: 2, url: PRIVATE, referrer: PAGE, incognito: true })).toBe(
      "taken",
    );
    expect(sentCookies(browser)?.map((record) => record.value)).toEqual(["of-the-private-window"]);
    expect(browser.session.callsOf("cookiesFor").at(-1)).toBe(
      `cookiesFor ${PRIVATE} store=1 partition=none`,
    );

    // No private window's store: the capture goes without a session, never with the user's.
    browser.session.privateStore = undefined;
    expect(await browser.begin({ id: 3, url: PRIVATE, referrer: PAGE, incognito: true })).toBe(
      "taken",
    );
    expect(sentCookies(browser)).toBeUndefined();
    expect(await lastAnswer(browser)).toMatchObject({ session: "no_private_store" });
  });

  it("holds the records to the limits of the bridge: the first 200 by the browser's order, a header of at most 16 KiB, and no cookie the bridge would refuse", async () => {
    const browser = aBrowser();
    browser.session.granted = [ORIGIN];
    browser.session.jar = Array.from({ length: 205 }, (_, number) =>
      cookie({ name: `c${number}`, value: "v" }),
    );
    await browser.begin({ id: 1, url: PRIVATE });
    const records = sentCookies(browser) ?? [];
    expect(records).toHaveLength(200);
    expect(records[0]?.name).toBe("c0");
    expect(records[199]?.name).toBe("c199");
    expect(await lastAnswer(browser)).toMatchObject({ session: "trimmed" });

    // Beyond 16 KiB as a header: the capture goes, the session does not.
    browser.session.jar = Array.from({ length: 5 }, (_, number) =>
      cookie({ name: `big${number}`, value: "v".repeat(4000) }),
    );
    expect(await browser.begin({ id: 2, url: PRIVATE })).toBe("taken");
    expect(sentCookies(browser)).toBeUndefined();
    expect(sentAgent(browser)).toBeUndefined();
    expect(await lastAnswer(browser)).toMatchObject({ session: "too_large" });

    // A header within 16 KiB goes: 200 records of 81 bytes each, with `=` and `; ` counted.
    browser.session.jar = Array.from({ length: 200 }, (_, number) =>
      cookie({ name: `k${String(number).padStart(3, "0")}`, value: "v".repeat(74) }),
    );
    await browser.begin({ id: 3, url: PRIVATE });
    expect(sentCookies(browser)).toHaveLength(200);

    // What the bridge would refuse is left out, record by record.
    browser.session.jar = [
      cookie({ name: "good", value: "yes" }),
      cookie({ name: "semi;colon", value: "no" }),
      cookie({ name: "equals=", value: "no" }),
      cookie({ name: "spaced name", value: "no" }),
      cookie({ name: "value", value: "with;semicolon" }),
      cookie({ name: "control", value: "a\u0007b" }),
      cookie({ name: "unicode", value: "caf\u00e9" }),
      cookie({ name: "empty", value: "" }),
      cookie({ name: "longname" + "n".repeat(4096), value: "no" }),
      cookie({ name: "longvalue", value: "v".repeat(4097) }),
      cookie({ name: "longpath", value: "no", path: `/${"p".repeat(1024)}` }),
      cookie({ name: "oddpath", value: "no", path: "private" }),
    ];
    await browser.begin({ id: 4, url: PRIVATE });
    expect(sentCookies(browser)?.map((record) => record.name)).toEqual(["good", "empty"]);
  });

  it("writes the domain of a record in lower case without a dot first or last, strips the brackets of an address of IPv6, and keeps host_only as the browser said it", () => {
    const records = (
      [
        { domain: ".Files.Example", hostOnly: false },
        { domain: "files.example.", hostOnly: true },
        { domain: "..files.example..", hostOnly: false },
        { domain: "[::1]", hostOnly: true },
        { domain: "127.0.0.1", hostOnly: true },
      ] as const
    ).map((fields) =>
      recordOf({ name: "n", value: "v", path: "/", secure: false, ...fields } as BrowserCookie),
    );
    expect(records.map((record) => [record?.domain, record?.host_only])).toEqual([
      ["files.example", false],
      ["files.example", true],
      ["files.example", false],
      ["::1", true],
      ["127.0.0.1", true],
    ]);
    expect(
      recordOf({ name: "n", value: "v", domain: ".", hostOnly: false, path: "/", secure: false }),
    ).toBeUndefined();
    expect(
      recordOf({
        name: "n",
        value: "v",
        domain: "a..b",
        hostOnly: false,
        path: "/",
        secure: false,
      }),
    ).toBeUndefined();
  });

  it("sends the user agent as the bridge takes one, and none that is not printable ASCII or is too long", async () => {
    for (const [agent, sent] of [
      [
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edge/159",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edge/159",
      ],
      ["Mozilla/5.0 (caf\u00e9)", undefined],
      ["u".repeat(1025), undefined],
      ["", undefined],
    ] as const) {
      const browser = aBrowser();
      browser.session.granted = [ORIGIN];
      browser.session.userAgent = agent;
      await browser.begin({ id: 1, url: PRIVATE });
      expect(sentAgent(browser), agent.slice(0, 20)).toBe(sent);
    }
  });

  it("leaves the download with the browser where the session cannot be read, as whatever fails does", async () => {
    const browser = aBrowser();
    browser.session.granted = [ORIGIN];
    browser.session.cookiesFor = () => Promise.reject(new Error("the browser refused"));

    expect(await browser.begin({ id: 1, url: PRIVATE })).toBe("left");
    // Nothing was sent, and nothing was done to the browser's download.
    expect(browser.sentOf("capture")).toEqual([]);
    expect(browser.done).toEqual([]);
  });
});

describe("the grant of the session, from the popup", () => {
  it("asks the browser in the handler of the click, before anything else, with the host under its scheme, both schemes for a page over plain HTTP, and its subdomains when ticked", async () => {
    expect(patternsFor("https", HOST, false)).toEqual([`${SECURE}${HOST}/*`]);
    expect(patternsFor("https", HOST, true)).toEqual([`${SECURE}*.${HOST}/*`]);
    expect(patternsFor("http", HOST, false)).toEqual([`${PLAIN}${HOST}/*`, `${SECURE}${HOST}/*`]);
    expect(patternsFor("http", HOST, true)).toEqual([
      `${PLAIN}*.${HOST}/*`,
      `${SECURE}*.${HOST}/*`,
    ]);

    const browser = aBrowser();
    const asked = grant(browser, { scheme: "https", host: HOST }, true);
    // Synchronously, in the handler: the request is the first call, made before the promise
    // was waited on.
    expect(browser.session.calls[0]).toBe(`request ${JSON.stringify([`${SECURE}*.${HOST}/*`])}`);
    const view = await asked;
    expect(view.session.granted).toEqual([`${SECURE}*.${HOST}/*`]);
    // The browser's record is the record: nothing of the grant is kept by the extension.
    expect(everythingKept(browser)).not.toContain(HOST);

    // A prompt the user refuses leaves nothing behind.
    const refused = new FakeBrowser();
    refused.session.prompt = false;
    const after = await grant(refused, { scheme: "https", host: HOST }, false);
    expect(after.session.granted).toEqual([]);
  });

  it("shows the host of the tab the user looks at with the offer, or that it is granted; and the host of a download captured without the session, until it is granted", async () => {
    const browser = aBrowser();
    browser.session.active = { id: 3, url: `${SECURE}${HOST}/reports`, incognito: false };
    let view = await viewOf(browser);
    expect(view.session).toEqual({
      tab: { scheme: "https", host: HOST },
      tabGranted: false,
      granted: [],
      without: undefined,
    });

    // Captured without the session: the popup names the host and nothing else.
    await browser.begin({ id: 1, url: PRIVATE, referrer: PAGE });
    view = await viewOf(browser);
    expect(view.session.without).toEqual({ scheme: "https", host: HOST });

    view = await grant(browser, view.session.without ?? { scheme: "https", host: HOST }, false);
    expect(view.session).toEqual({
      tab: { scheme: "https", host: HOST },
      tabGranted: true,
      granted: [ORIGIN],
      without: undefined,
    });

    // A tab of a page that is no site, or none: no offer.
    browser.session.active = { id: 4, url: "about:blank", incognito: false };
    expect((await viewOf(browser)).session.tab).toBeUndefined();
    browser.session.active = undefined;
    expect((await viewOf(browser)).session.tab).toBeUndefined();

    // A grant for the subdomains covers the tab of one, and of the host itself, as the browser
    // reads the pattern; not a tab of another host, or of the host under the other scheme.
    browser.session.granted = [`${SECURE}*.${HOST}/*`];
    browser.session.active = { id: 5, url: `${SECURE}cdn.${HOST}/x`, incognito: false };
    expect((await viewOf(browser)).session.tabGranted).toBe(true);
    browser.session.active = { id: 5, url: `${SECURE}${HOST}/x`, incognito: false };
    expect((await viewOf(browser)).session.tabGranted).toBe(true);
    browser.session.active = { id: 5, url: `${SECURE}notfiles.example/x`, incognito: false };
    expect((await viewOf(browser)).session.tabGranted).toBe(false);
    browser.session.active = { id: 5, url: `${PLAIN}${HOST}/x`, incognito: false };
    expect((await viewOf(browser)).session.tabGranted).toBe(false);
  });

  it("forgets a grant, and the permission to read cookies with the last of them", async () => {
    const browser = aBrowser();
    browser.session.granted = [ORIGIN, `${SECURE}other.example/*`];

    let view = await forget(browser, ORIGIN);
    expect(view.session.granted).toEqual([`${SECURE}other.example/*`]);
    expect(browser.session.callsOf("remove")).toEqual([`remove ${JSON.stringify([ORIGIN])}`]);

    view = await forget(browser, `${SECURE}other.example/*`);
    expect(view.session.granted).toEqual([]);
    expect(browser.session.callsOf("remove").at(-1)).toBe(
      `remove ${JSON.stringify([`${SECURE}other.example/*`])} and cookies`,
    );
    // Forgetting asks for nothing.
    expect(browser.session.callsOf("request")).toEqual([]);
  });

  it("reads nothing of the session for a capture whose host is not granted, and asks for no grant anywhere but in the popup's click", async () => {
    const browser = aBrowser();
    browser.session.jar = [cookie({ name: "sid", value: "canary-cookie-7a1e" })];
    await browser.begin({ id: 1, url: PRIVATE, referrer: PAGE });
    await browser.click({ menuId: "all", tabId: 1, pageUrl: PAGE });
    await viewOf(browser);
    expect(browser.session.callsOf("request")).toEqual([]);
    expect(browser.session.callsOf("cookiesFor")).toEqual([]);
    expect(JSON.stringify(browser.sent)).not.toContain("canary-cookie");
  });
});

describe("the reading of the session by itself", () => {
  it("names the reasons it has: not granted, no private store, trimmed, too large, sent", async () => {
    const browser = aBrowser();
    const item = { url: PRIVATE, incognito: false };
    expect((await sessionFor(browser, item)).note).toBe("not_granted");
    browser.session.granted = [ORIGIN];
    expect((await sessionFor(browser, item)).note).toBe("sent");
    expect((await sessionFor(browser, { ...item, incognito: true })).note).toBe("no_private_store");
    expect((await sessionFor(browser, { url: "not an address", incognito: false })).note).toBe(
      "not_granted",
    );
  });
});
