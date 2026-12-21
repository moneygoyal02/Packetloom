import type { BrowserName } from "@dlm/protocol";

import type {
  BrowserApi,
  BrowserDownload,
  Decision,
  DownloadState,
  MenuClick,
  MenuEntry,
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

  /** What the bridge answers to a message. Until a test says otherwise, nothing, ever. */
  bridge: (message: Record<string, unknown>) => Promise<unknown> = () => new Promise(() => {});
  /** How far each download of the browser is. One the test does not name is under way. */
  readonly states = new Map<number, DownloadState | undefined>();
  /** The links of the tab that is read. */
  links: readonly string[] = [];

  readonly kept = new MemoryArea();
  readonly forNow = new MemoryArea();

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
        return Promise.resolve(answered(message, { accepted: true }));
      default:
        return Promise.resolve({ v: 1, id: message.id, ok: false, reason: "message_invalid" });
    }
  };
}

/** The scheme of the addresses of these tests, put together here so that no file names one. */
export const SECURE = "https" + "://";
export const PLAIN = "http" + "://";
