import type { BrowserName } from "@dlm/protocol";

/**
 * What the extension asks of the browser, and nothing more (docs/phase-7-plan.md, section 4.8).
 *
 * Every other module of the extension takes a `BrowserApi` and names no browser: the one module
 * that calls the browser's own APIs is `real.ts`, and the tests put a browser of their own behind
 * this interface. What the extension can do to anything outside itself is therefore what stands
 * here: it can hand one message to the bridge, cancel and erase a download of the browser, keep
 * a few values in the browser's storage for extensions, show three entries in the browser's
 * menu, and read the links of the tab the user clicked in. There is no way here to send
 * anything anywhere else.
 */
export interface BrowserApi {
  /** The browser, as the extension names it in a message to the bridge. */
  readonly name: BrowserName;
  /** The id of this extension, by which it knows a download of its own making. */
  readonly ownId: string;

  /**
   * A download has begun in the browser. In a Chromium browser the handler is called when the
   * name of the file is being determined, and the browser waits with the file for what the
   * handler decides; in Firefox when the download is made. `taken` says that the download is
   * the application's now and the browser's was cancelled; `left` that the browser goes on.
   */
  onDownload(handler: (download: BrowserDownload) => Promise<Decision>): void;
  /** Hands one message to the bridge and resolves with its one answer. */
  sendToBridge(message: object): Promise<unknown>;
  cancelDownload(id: number): Promise<void>;
  /** Takes a download out of the browser's list. Its file, if it has one, is not touched. */
  eraseDownload(id: number): Promise<void>;
  /** How far a download of the browser is, or `undefined` where the browser has none of that id. */
  stateOfDownload(id: number): Promise<DownloadState | undefined>;

  /** What outlasts the browser: the switch, and nothing else. */
  readonly kept: StorageArea;
  /** What is kept until the browser ends, in memory: the rules last read, the last answer. */
  readonly forNow: StorageArea;

  /** Puts these entries, and no others, into the browser's menu. */
  setMenus(entries: readonly MenuEntry[]): Promise<void>;
  onMenu(handler: (click: MenuClick) => Promise<void>): void;
  /**
   * The addresses of the links of a tab the user has just clicked in: all of them, or those the
   * selection touches. The browser allows it for that tab and that click, and for nothing else.
   */
  linksOfTab(tabId: number, selectionOnly: boolean): Promise<readonly string[]>;

  /** The extension was installed or updated: the moment to put its entries into the menu. */
  onInstalled(handler: () => void): void;
}

export type DownloadState = "in_progress" | "interrupted" | "complete";

export type Decision = "taken" | "left";

/** A download as the browser tells of it. Every field but the first two may be missing. */
export interface BrowserDownload {
  readonly id: number;
  /** The address the browser was given. */
  readonly url: string;
  /** Where the browser was sent, where it says so. */
  readonly finalUrl?: string | undefined;
  /** The page the download was started from. */
  readonly referrer?: string | undefined;
  /** The name the browser determined: a name in a Chromium browser, a whole path in Firefox. */
  readonly filename?: string | undefined;
  readonly mime?: string | undefined;
  /** The size the server stated, or a number below one where it stated none. */
  readonly totalBytes?: number | undefined;
  readonly fileSize?: number | undefined;
  readonly incognito: boolean;
  readonly state?: DownloadState | undefined;
  /** The extension that started the download, where one did. */
  readonly byExtensionId?: string | undefined;
}

/** A place of the browser's storage for extensions: a value under a key. */
export interface StorageArea {
  get(key: string): Promise<unknown>;
  set(key: string, value: unknown): Promise<void>;
}

/** Where an entry of the menu is shown: on a link, on a selection, or anywhere on a page. */
export type MenuContext = "link" | "selection" | "page";

export interface MenuEntry {
  readonly id: string;
  readonly title: string;
  readonly context: MenuContext;
}

export interface MenuClick {
  readonly menuId: string;
  /** The address of the link the menu was opened on. */
  readonly linkUrl?: string | undefined;
  /** The address of the page the menu was opened in. */
  readonly pageUrl?: string | undefined;
  readonly tabId?: number | undefined;
}
