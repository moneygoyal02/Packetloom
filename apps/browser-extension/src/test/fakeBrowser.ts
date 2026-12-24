import type { BrowserName } from "@dlm/protocol";

import type {
  ActiveTab,
  BrowserApi,
  BrowserCookie,
  BrowserDownload,
  Decision,
  DownloadState,
  FoundMedia,
  MenuClick,
  MenuEntry,
  PartitionKey,
  SessionApi,
  StorageArea,
} from "../browser/api";

/**
 * A browser of the tests' own behind `BrowserApi`: it records everything the extension does to
 * it, and a test says what its bridge answers, and when.
 *
 * What the extension can do to anything outside itself is what this class records, since the
 * extension has no other way out: the messages it hands the bridge, the downloads it cancels
 * and erases, what it keeps, the entries of its menu, and the tabs whose links it reads.
 */
export class FakeBrowser implements BrowserApi {
  name: BrowserName = "edge";
  readonly ownId = "the-extension-itself";

  /** Every message handed to the bridge, in order. */
  readonly sent: Record<string, unknown>[] = [];
  /** What was done to the browser's downloads, in order. */
  readonly done: string[] = [];
  /** The entries of the menu, as last set. */
  menus: readonly MenuEntry[] = [];
  /** The tabs whose links were read, and whether the selection's alone. */
  readonly read: { tabId: number; selectionOnly: boolean }[] = [];
  /** The tabs whose media were read, by the script of the package (Phase 8, subphase 8G). */
  readonly mediaRead: number[] = [];
  /** What the script of the package finds in the tab that is read. */
  media: FoundMedia = { urls: [] };
  /** Whether the page can be read at all: the browser refuses a page of its own. */
  pageReadable = true;

  /** What the bridge answers to a message. Until a test says otherwise, nothing, ever. */
  bridge: (message: Record<string, unknown>) => Promise<unknown> = () => new Promise(() => {});
  /** How far each download of the browser is. One the test does not name is under way. */
  readonly states = new Map<number, DownloadState | undefined>();
  /** The links of the tab that is read. */
  links: readonly string[] = [];

  readonly kept = new MemoryArea();
  readonly forNow = new MemoryArea();
  readonly session = new FakeSession();

  private download: ((download: BrowserDownload) => Promise<Decision>) | undefined;
  private menu: ((click: MenuClick) => Promise<void>) | undefined;
  private installed: (() => void) | undefined;

  onDownload(handler: (download: BrowserDownload) => Promise<Decision>): void {
    this.download = handler;
  }

  sendToBridge(message: object): Promise<unknown> {
    // As the browser carries a message: what JSON can say of it, and nothing else.
    const carried = JSON.parse(JSON.stringify(message)) as Record<string, unknown>;
    this.sent.push(carried);
    return this.bridge(carried);
  }

  cancelDownload(id: number): Promise<void> {
    this.done.push(`cancel ${id}`);
    return Promise.resolve();
  }

  eraseDownload(id: number): Promise<void> {
    this.done.push(`erase ${id}`);
    return Promise.resolve();
  }

  stateOfDownload(id: number): Promise<DownloadState | undefined> {
    return Promise.resolve(this.states.has(id) ? this.states.get(id) : "in_progress");
  }

  setMenus(entries: readonly MenuEntry[]): Promise<void> {
    this.menus = entries;
    return Promise.resolve();
  }

  onMenu(handler: (click: MenuClick) => Promise<void>): void {
    this.menu = handler;
  }

  linksOfTab(tabId: number, selectionOnly: boolean): Promise<readonly string[]> {
    this.read.push({ tabId, selectionOnly });
    return Promise.resolve(this.links);
  }

  mediaOfTab(tabId: number): Promise<FoundMedia> {
    this.mediaRead.push(tabId);
    return this.pageReadable
      ? Promise.resolve(this.media)
      : Promise.reject(new Error("Cannot access contents of the page"));
  }

  onInstalled(handler: () => void): void {
    this.installed = handler;
  }

  /** The browser begins a download, and says what the extension decided of it. */
  begin(download: Partial<BrowserDownload> & { url: string }): Promise<Decision> {
    if (this.download === undefined) {
      throw new Error("the extension listens for no download");
    }
    return this.download({ id: 1, incognito: false, state: "in_progress", ...download });
  }

  /** The user clicks an entry of the menu. */
  click(click: MenuClick): Promise<void> {
    if (this.menu === undefined) {
      throw new Error("the extension listens for no click on its menu");
    }
    return this.menu(click);
  }

  /** The browser installs the extension. */
  install(): void {
    this.installed?.();
  }

  /** The messages of one type that were handed to the bridge. */
  sentOf(type: string): Record<string, unknown>[] {
    return this.sent.filter((message) => message.type === type);
  }
}

/** A cookie of the fake browser's jar: as the browser tells of one, with its store and partition. */
export interface JarCookie extends BrowserCookie {
  /** The store the cookie is in; the default store where it names none. */
  readonly storeId?: string | undefined;
  /** The site the cookie is partitioned under; unpartitioned where it names none. */
  readonly partition?: string | undefined;
}

/**
 * The browser's session as the fake browser keeps it: the grants, which a test gives or the
 * extension asks for; a jar of cookies, which the fake answers from by host, path and the
 * secure attribute as a browser would (expiry is the browser's and is not played); the tabs.
 * Every call is recorded, with what it was given.
 */
export class FakeSession implements SessionApi {
  /** The origins granted with the permission to read cookies. */
  granted: string[] = [];
  /** Whether the browser's prompt says yes to a request. */
  prompt = true;
  /** The cookies the browser holds. */
  jar: JarCookie[] = [];
  /** The tab the user looks at. */
  active: ActiveTab | undefined;
  /** The partition key of each tab, where the browser can say one. */
  readonly partitions = new Map<number, PartitionKey>();
  /** Whether the browser can say the partition key of a tab at all. */
  canPartition = true;
  /** The store of private windows, where one is open. */
  privateStore: string | undefined;
  userAgent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Fake/1.0";
  /** Every call, in order, with its arguments as JSON. */
  readonly calls: string[] = [];

  grantedOrigins(): Promise<readonly string[]> {
    this.calls.push("grantedOrigins");
    return Promise.resolve([...this.granted]);
  }

  request(origins: readonly string[]): Promise<boolean> {
    this.calls.push(`request ${JSON.stringify(origins)}`);
    if (!this.prompt) {
      return Promise.resolve(false);
    }
    for (const origin of origins) {
      if (!this.granted.includes(origin)) {
        this.granted.push(origin);
      }
    }
    return Promise.resolve(true);
  }

  remove(origins: readonly string[], cookiesToo: boolean): Promise<void> {
    this.calls.push(`remove ${JSON.stringify(origins)}${cookiesToo ? " and cookies" : ""}`);
    this.granted = this.granted.filter((origin) => !origins.includes(origin));
    return Promise.resolve();
  }

  contains(origin: string): Promise<boolean> {
    this.calls.push(`contains ${origin}`);
    return Promise.resolve(this.granted.includes(origin));
  }

  cookiesFor(
    url: string,
    storeId: string | undefined,
    partitionKey?: PartitionKey,
  ): Promise<readonly BrowserCookie[]> {
    this.calls.push(
      `cookiesFor ${url} store=${storeId ?? "default"} partition=${partitionKey?.topLevelSite ?? "none"}`,
    );
    const address = new URL(url);
    const host = address.hostname.toLowerCase();
    const secure = address.protocol === "https:";
    const matches = (cookie: JarCookie): boolean => {
      if ((cookie.storeId ?? undefined) !== storeId) {
        return false;
      }
      if ((cookie.partition ?? undefined) !== partitionKey?.topLevelSite) {
        return false;
      }
      const domain = cookie.domain.replace(/^\./u, "").toLowerCase();
      const domainMatches = cookie.hostOnly
        ? host === domain
        : host === domain || host.endsWith(`.${domain}`);
      const pathMatches =
        address.pathname === cookie.path ||
        (address.pathname.startsWith(cookie.path) &&
          (cookie.path.endsWith("/") || address.pathname[cookie.path.length] === "/"));
      return domainMatches && pathMatches && (!cookie.secure || secure);
    };
    return Promise.resolve(
      this.jar.filter(matches).map((cookie) => ({
        name: cookie.name,
        value: cookie.value,
        domain: cookie.domain,
        hostOnly: cookie.hostOnly,
        path: cookie.path,
        secure: cookie.secure,
        sameSite: cookie.sameSite,
      })),
    );
  }

  partitionKeyOf(tabId: number): Promise<PartitionKey | undefined> {
    this.calls.push(`partitionKeyOf ${tabId}`);
    if (!this.canPartition || tabId < 0) {
      return Promise.resolve(undefined);
    }
    return Promise.resolve(this.partitions.get(tabId));
  }

  privateStoreId(): Promise<string | undefined> {
    this.calls.push("privateStoreId");
    return Promise.resolve(this.privateStore);
  }

  activeTab(): Promise<ActiveTab | undefined> {
    this.calls.push("activeTab");
    return Promise.resolve(this.active);
  }

  /** The calls of one kind, in order. */
  callsOf(kind: string): string[] {
    return this.calls.filter((call) => call.startsWith(kind));
  }
}

/** A storage of the browser, in memory: it holds what JSON can say, as the browser's does. */
export class MemoryArea implements StorageArea {
  readonly values = new Map<string, unknown>();
  /** How often a value was written. */
  writes = 0;

  get(key: string): Promise<unknown> {
    return Promise.resolve(this.values.get(key));
  }

  set(key: string, value: unknown): Promise<void> {
    this.writes += 1;
    this.values.set(key, JSON.parse(JSON.stringify(value)));
    return Promise.resolve();
  }
}

/** An answer of the bridge to a message that it took: `ok: true`, and these fields. */
export function answered(message: Record<string, unknown>, fields: object): unknown {
  return { v: 1, id: message.id, ok: true, ...fields };
}

/** A bridge with an application behind it that runs, captures, and takes everything. */
export function anApplication(
  rules: object = {},
  enabled = true,
): (message: Record<string, unknown>) => Promise<unknown> {
  let next = 17;
  return (message) => {
    switch (message.type) {
      case "status":
        return Promise.resolve(answered(message, { running: true, enabled, rules }));
      case "capture":
        next += 1;
        return Promise.resolve(answered(message, { accepted: true, download_id: next }));
      case "add_urls":
      case "offer_media":
        return Promise.resolve(answered(message, { accepted: true }));
      default:
        return Promise.resolve({ v: 1, id: message.id, ok: false, reason: "message_invalid" });
    }
  };
}

/** The scheme of the addresses of these tests, put together here so that no file names one. */
export const SECURE = "https" + "://";
export const PLAIN = "http" + "://";
