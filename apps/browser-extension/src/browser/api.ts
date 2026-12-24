import type { BrowserName } from "@dlm/protocol";

/**
 * What the extension asks of the browser, and nothing more (docs/phase-7-plan.md, section 4.8).
 *
 * Every other module of the extension takes a `BrowserApi` and names no browser: the one module
 * that calls the browser's own APIs is `real.ts`, and the tests put a browser of their own behind
 * this interface. What the extension can do to anything outside itself is therefore what stands
 * here: it can hand one message to the bridge, cancel and erase a download of the browser, keep
 * a few values in the browser's storage for extensions, show three entries in the browser's
 * menu, and read the links of the tab the user clicked in, or the media of the tab the user
 * is looking at. There is no way here to send anything anywhere else.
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
  /**
   * The media of the page in a tab the user is looking at and has just clicked the extension
   * on (Phase 8, subphase 8G): the one script of the package, `find-media.js`, run once in that
   * tab, which the browser allows for that tab and that click, and for nothing else. What it
   * reads is the addresses of the page's media elements, and nothing else of the page.
   */
  mediaOfTab(tabId: number): Promise<FoundMedia>;

  /** The extension was installed or updated: the moment to put its entries into the menu. */
  onInstalled(handler: () => void): void;

  /**
   * The browser's session, for the hosts the user granted (Phase 8, subphase 8B;
   * docs/phase-8-plan.md, section 4.1): the grant, its record, and the cookies of one address.
   */
  readonly session: SessionApi;
}

/**
 * What the extension may ask of the browser about the user's session, and no more: a grant for
 * a host, which the browser gives only in the handler of a click and after its own prompt; the
 * list of grants, which is the browser's own record; the cookies the browser would send to one
 * address, read at the moment of a capture and handed to the bridge in the one message; and the
 * browser's name for itself. Nothing read here is kept anywhere.
 */
export interface SessionApi {
  /** The origins the user granted, as patterns, from the browser's own record. */
  grantedOrigins(): Promise<readonly string[]>;
  /**
   * Asks the browser for the permission to read cookies on these origins. The browser asks the
   * user, and allows the asking in the handler of a click alone. Resolves with whether the
   * permission is held afterwards.
   */
  request(origins: readonly string[]): Promise<boolean>;
  /** Gives these origins back, and the permission to read cookies with them when `cookiesToo`. */
  remove(origins: readonly string[], cookiesToo: boolean): Promise<void>;
  /** Whether the permission to read cookies is held for this origin pattern. */
  contains(origin: string): Promise<boolean>;
  /**
   * The cookies the browser would send to `url`: from the store named, or from the browser's
   * default store; under `partitionKey` alone where one is given, and unpartitioned otherwise.
   */
  cookiesFor(
    url: string,
    storeId: string | undefined,
    partitionKey?: PartitionKey,
  ): Promise<readonly BrowserCookie[]>;
  /**
   * The partition key of the page in a tab, where the browser can say one; `undefined` where it
   * cannot (Firefox, and a Chromium browser before 132).
   */
  partitionKeyOf(tabId: number): Promise<PartitionKey | undefined>;
  /** The store of the cookies of private windows, where the browser has one open. */
  privateStoreId(): Promise<string | undefined>;
  /** The tab the user is looking at, in the window the user is in. */
  activeTab(): Promise<ActiveTab | undefined>;
  /** The browser's own user agent, as it sends it. */
  readonly userAgent: string;
}

/** A cookie as the browser tells of it. */
export interface BrowserCookie {
  readonly name: string;
  readonly value: string;
  /** As the browser holds it: with a leading dot for a cookie set with a `Domain` attribute. */
  readonly domain: string;
  readonly hostOnly: boolean;
  readonly path: string;
  readonly secure: boolean;
  /** The `SameSite` attribute; Chromium says `unspecified` for a cookie set without one. */
  readonly sameSite?: string | undefined;
}

/** The partition a cookie is kept under (CHIPS): the site of the top-level page. */
export interface PartitionKey {
  readonly topLevelSite?: string | undefined;
}

export interface ActiveTab {
  readonly id: number;
  /** The address of the page, where the browser lets the extension read it. */
  readonly url?: string | undefined;
  readonly incognito: boolean;
}

/** What the script of the package read in a page: the addresses of its media elements. */
export interface FoundMedia {
  readonly urls: readonly string[];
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
