import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { LINKS_WAIT_MS } from "./bridge";
import { LINK_MENU, PAGE_MENU, prepareLinks, SELECTION_MENU } from "./links";
import { lastAnswer, setSwitch } from "./state";
import { start } from "./start";
import { anApplication, answered, FakeBrowser, PLAIN, SECURE } from "./test/fakeBrowser";

const PAGE = `${SECURE}files.example/downloads`;

function aBrowser(): FakeBrowser {
  const browser = new FakeBrowser();
  browser.name = "firefox";
  browser.bridge = anApplication();
  start(browser);
  return browser;
}

describe("the entries of the menu", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("offers the link under the pointer, with the page it stands on", async () => {
    const browser = aBrowser();

    await browser.click({
      menuId: LINK_MENU,
      linkUrl: `${SECURE}files.example/a.zip`,
      pageUrl: PAGE,
      tabId: 4,
    });

    expect(browser.sent).toEqual([
      {
        v: 1,
        id: expect.stringMatching(/^[0-9a-f]{12}$/u),
        type: "add_urls",
        browser: "firefox",
        urls: [`${SECURE}files.example/a.zip`],
        page: PAGE,
      },
    ]);
    // No tab is read for a link, and no download of the browser is touched.
    expect(browser.read).toEqual([]);
    expect(browser.done).toEqual([]);
    expect(await lastAnswer(browser)).toEqual({
      what: "links",
      outcome: "accepted",
      count: 1,
      beyond: 0,
    });
  });

  it("reads the links of the tab that was clicked in, all of them or the selection's, and offers the addresses among them once each", async () => {
    const browser = aBrowser();
    browser.links = [
      `${SECURE}files.example/a.zip`,
      `${PLAIN}files.example/b.zip`,
      `${SECURE}files.example/a.zip`,
      "mailto:somebody@files.example",
      "javascript:void(0)",
      `${"ftp" + "://"}files.example/c.zip`,
      `${SECURE}files.example/${"a".repeat(16 * 1024)}`,
      `${SECURE}files.example/c.zip`,
    ];

    await browser.click({ menuId: PAGE_MENU, pageUrl: PAGE, tabId: 5 });
    await browser.click({ menuId: SELECTION_MENU, pageUrl: "about:blank", tabId: 6 });

    expect(browser.read).toEqual([
      { tabId: 5, selectionOnly: false },
      { tabId: 6, selectionOnly: true },
    ]);
    const offered = [
      `${SECURE}files.example/a.zip`,
      `${PLAIN}files.example/b.zip`,
      `${SECURE}files.example/c.zip`,
    ];
    expect(browser.sent.map((message) => [message.urls, message.page])).toEqual([
      [offered, PAGE],
      // A page whose address is none the bridge takes is not named.
      [offered, undefined],
    ]);
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "accepted", count: 3 });
  });

  it("offers a thousand links at the most, and says how many it left out", async () => {
    const browser = aBrowser();
    browser.links = Array.from(
      { length: 1_250 },
      (_, index) => `${SECURE}files.example/${index}.zip`,
    );

    await browser.click({ menuId: PAGE_MENU, pageUrl: PAGE, tabId: 5 });

    expect(browser.sent).toHaveLength(1);
    const urls = browser.sent[0]?.urls as string[];
    expect(urls).toHaveLength(1_000);
    expect(urls[0]).toBe(`${SECURE}files.example/0.zip`);
    expect(urls[999]).toBe(`${SECURE}files.example/999.zip`);
    expect(await lastAnswer(browser)).toEqual({
      what: "links",
      outcome: "accepted",
      count: 1_000,
      beyond: 250,
    });
    expect(prepareLinks([])).toEqual({ urls: [], beyond: 0 });
  });

  it("sends nothing where no link was found, or the click was on nothing of its own", async () => {
    const browser = aBrowser();
    browser.links = ["mailto:somebody@files.example", "#top"];

    await browser.click({ menuId: PAGE_MENU, pageUrl: PAGE, tabId: 5 });
    expect(await lastAnswer(browser)).toEqual({ what: "links", outcome: "no_links" });
    await browser.click({ menuId: LINK_MENU, pageUrl: PAGE, tabId: 5 });
    await browser.click({ menuId: LINK_MENU, linkUrl: "javascript:void(0)", pageUrl: PAGE });
    // An entry that is none of the three, and a page without a tab to read.
    await browser.click({ menuId: "another", linkUrl: `${SECURE}files.example/a.zip` });
    await browser.click({ menuId: PAGE_MENU, pageUrl: PAGE });

    expect(browser.sent).toEqual([]);
  });

  it("says what became of the offer: taken by a window, kept for want of one, or unanswered", async () => {
    const browser = aBrowser();
    const link = { menuId: LINK_MENU, linkUrl: `${SECURE}files.example/a.zip`, pageUrl: PAGE };

    browser.bridge = (message) =>
      Promise.resolve(answered(message, { accepted: false, reason: "no_window" }));
    await browser.click(link);
    expect(await lastAnswer(browser)).toMatchObject({ what: "links", outcome: "no_window" });

    browser.bridge = () => Promise.reject(new Error("no such host"));
    await browser.click(link);
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "bridge_unreachable" });

    // An offer waits longer than a capture, since nothing of the browser waits on it.
    browser.bridge = () => new Promise(() => {});
    let finished = false;
    const clicking = browser.click(link).then(() => {
      finished = true;
    });
    await vi.advanceTimersByTimeAsync(LINKS_WAIT_MS - 1);
    expect(finished).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    await clicking;
    expect(await lastAnswer(browser)).toMatchObject({ outcome: "no_answer_in_time" });
    expect(browser.done).toEqual([]);
  });

  it("offers links whatever the switch says, since the user asked for them", async () => {
    const browser = aBrowser();
    await setSwitch(browser, false);

    await browser.click({ menuId: LINK_MENU, linkUrl: `${SECURE}files.example/a.zip` });

    expect(browser.sentOf("add_urls")).toHaveLength(1);
  });

  it("comes to nothing, and to no error, when the tab cannot be read", async () => {
    const browser = aBrowser();
    browser.linksOfTab = () => Promise.reject(new Error("the page is the browser's own"));

    await expect(
      browser.click({ menuId: PAGE_MENU, pageUrl: PAGE, tabId: 5 }),
    ).resolves.toBeUndefined();

    expect(browser.sent).toEqual([]);
  });
});
